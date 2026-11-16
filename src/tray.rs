//! The tray icon and its menu: keyboard size, auto-click, start with Windows, help, exit.

use std::cell::Cell;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, FW_BOLD,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetSystemMetrics, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    TrackPopupMenu, HICON, HMENU, ICONINFO, MB_ICONINFORMATION, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, SM_CXSMICON, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU, WM_DESTROY,
    WM_NULL, WNDCLASSW, WS_OVERLAPPED,
};

use crate::app;
use crate::layout::Keyboard;
use crate::paint::{Painter, ACCENT, INK};
use crate::settings::{self, Settings};
use crate::win::{message_box, rgb, wide};

const WM_TRAY: u32 = WM_APP + 2;
const ICON_ID: u32 = 1;
/// Enter or Space on the icon when it has keyboard focus (Win+B); missing from windows-sys.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

const ID_KEYBOARD: usize = 100; // + index into Keyboard::ALL
const ID_AUTO_CLICK: usize = 110;
const ID_STARTUP: usize = 111;
const ID_HELP: usize = 120;
const ID_EXIT: usize = 130;

thread_local! {
    static ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    /// Sent by Explorer when the taskbar restarts; the icon has to be added again.
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Creates the hidden window that owns the tray icon, and the icon itself.
pub fn create(instance: HINSTANCE) -> HWND {
    let class = wide("OnlyKeyTray");
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        TASKBAR_CREATED.with(|t| t.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())));
        ICON.with(|icon| icon.set(make_icon()));
        add_icon(hwnd);
        if !app::settings().welcomed {
            notify(hwnd, "OnlyKey is running", "Tap the Windows key, then type where you want to click.");
            app::change_settings(|s| s.welcomed = true);
        }
        hwnd
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            // NOTIFYICON_VERSION_4: the event is in the low word of lparam, the anchor
            // point (mouse or keyboard) in wparam.
            let event = lparam as u32 & 0xFFFF;
            if event == WM_CONTEXTMENU || event == NIN_SELECT || event == NIN_KEYSELECT {
                let x = (wparam & 0xFFFF) as u16 as i16 as i32;
                let y = (wparam >> 16 & 0xFFFF) as u16 as i16 as i32;
                show_menu(hwnd, x, y);
            }
            0
        }
        WM_DESTROY => {
            Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
            PostQuitMessage(0);
            0
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.with(Cell::get) => {
            add_icon(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let current = app::settings();
    let keyboards = CreatePopupMenu();
    for (i, keyboard) in Keyboard::ALL.into_iter().enumerate() {
        append(keyboards, ID_KEYBOARD + i, keyboard.label(), current.keyboard == keyboard);
    }
    let menu = CreatePopupMenu();
    append_flags(menu, MF_STRING | MF_GRAYED, 0, "OnlyKey: tap Win to aim");
    append_flags(menu, MF_SEPARATOR, 0, "");
    append_flags(menu, MF_POPUP, keyboards as usize, "Keyboard");
    let auto_click = format!("Click on the {} key (no Space)", ordinal(current.click_after));
    append(menu, ID_AUTO_CLICK, &auto_click, current.auto_click);
    append(menu, ID_STARTUP, "Start with Windows", settings::autostart());
    append_flags(menu, MF_SEPARATOR, 0, "");
    append(menu, ID_HELP, "How to use", false);
    append(menu, ID_EXIT, "Exit", false);

    // Without this the menu would not close when clicking elsewhere.
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, x, y, 0, hwnd, null()) as usize;
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu); // also destroys the submenu

    match command {
        ID_AUTO_CLICK => app::change_settings(|s| s.auto_click = !s.auto_click),
        ID_STARTUP => settings::set_autostart(!settings::autostart()),
        ID_HELP => message_box(&help_text(&current), MB_ICONINFORMATION),
        ID_EXIT => {
            DestroyWindow(hwnd);
        }
        id if (ID_KEYBOARD..ID_KEYBOARD + Keyboard::ALL.len()).contains(&id) => {
            app::change_settings(|s| s.keyboard = Keyboard::ALL[id - ID_KEYBOARD]);
        }
        _ => {}
    }
}

unsafe fn append(menu: HMENU, id: usize, text: &str, checked: bool) {
    append_flags(menu, MF_STRING | if checked { MF_CHECKED } else { 0 }, id, text);
}

unsafe fn append_flags(menu: HMENU, flags: u32, id: usize, text: &str) {
    let text = wide(text);
    AppendMenuW(menu, flags, id, if flags & MF_SEPARATOR != 0 { null() } else { text.as_ptr() });
}

fn ordinal(n: usize) -> String {
    match n {
        1 => "1st".into(),
        2 => "2nd".into(),
        3 => "3rd".into(),
        n => format!("{n}th"),
    }
}

fn help_text(settings: &Settings) -> String {
    let click = if settings.auto_click {
        format!("The {} key clicks.", ordinal(settings.click_after))
    } else {
        "Press Space to click.".to_string()
    };
    let extra = match settings.keyboard {
        Keyboard::Sixty => "",
        Keyboard::Tkl => "\nArrow keys: nudge the pointer (with Shift: 1 pixel)\nPgUp / PgDn: scroll\nF1-F4: pick a screen\n",
        Keyboard::Full => {
            "\nArrow keys or Num 8 4 6 2: nudge the pointer (with Shift: 1 pixel)\nNum 5: click    Num 0: drag    Num 9 / Num 3: scroll\nPgUp / PgDn: scroll\nF1-F4: pick a screen\n"
        }
    };
    format!(
        "Tap the Windows key, then type where you want to click.\n\n\
         The grid is your keyboard laid over the screen: 1 2 3 ... 0 is the top band, \
         Q W E ... P the next, A S D ... ; the next, Z X C ... / the bottom. Each key moves the \
         pointer to its cell and zooms the grid into it. {click}\n\n\
         While the grid is open:\n\
         Space: click now (Shift+Space right-click, Ctrl+Space double-click, Alt+Space middle-click)\n\
         Shift or Ctrl on the last key: right-click or double-click\n\
         Alt on the last key: move only, no click\n\
         Enter: start a drag, aim at the drop point, then Space or Enter\n\
         [ and ]: scroll up / down (with Shift: left / right)\n\
         Backspace: undo the last key\n\
         Tab: next screen\n\
         Esc or the Windows key: close\n\
         {extra}\n\
         Shortcuts like Win+E or Win+D still work. Ctrl+Esc opens Start."
    )
}

unsafe fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = ICON_ID;
    data
}

unsafe fn add_icon(hwnd: HWND) {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = ICON.with(Cell::get);
    copy_wide(&mut data.szTip, "OnlyKey: tap Win to aim");
    Shell_NotifyIconW(NIM_ADD, &data);
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &data);
}

unsafe fn notify(hwnd: HWND, title: &str, text: &str) {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO;
    copy_wide(&mut data.szInfoTitle, title);
    copy_wide(&mut data.szInfo, text);
    Shell_NotifyIconW(NIM_MODIFY, &data);
}

/// Copies `text` into a fixed UTF-16 buffer, cutting it short if needed.
fn copy_wide(buffer: &mut [u16], text: &str) {
    let room = buffer.len() - 1;
    let mut len = 0;
    for (slot, unit) in buffer.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = unit;
        len += 1;
    }
    buffer[len] = 0;
}

/// Draws the tray icon: a small amber keycap with a K.
unsafe fn make_icon() -> HICON {
    let size = GetSystemMetrics(SM_CXSMICON).max(16);
    let radius = size / 3;
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let color = CreateCompatibleBitmap(screen, size, size);
    let mask = CreateBitmap(size, size, 1, 1, null());
    let p = Painter(dc);

    // Colour plane: the keycap, black around it (the mask makes that see-through).
    let old = SelectObject(dc, color);
    p.fill(0, 0, size, size, rgb(0, 0, 0));
    p.rounded(0, 0, size, size, radius, ACCENT);
    {
        let _font = p.font(size * 3 / 4, FW_BOLD);
        let (w, h) = p.measure("K");
        p.text((size - w) / 2, (size - h) / 2, "K", INK);
    }
    // Mask plane: 0 (opaque) on the keycap, 1 (see-through) around it.
    SelectObject(dc, mask);
    p.fill(0, 0, size, size, rgb(255, 255, 255));
    p.rounded(0, 0, size, size, radius, rgb(0, 0, 0));
    SelectObject(dc, old);

    let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&info);
    DeleteObject(color);
    DeleteObject(mask);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
    icon
}
