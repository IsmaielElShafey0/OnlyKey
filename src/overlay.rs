//! The click-through window that draws the grid over one monitor.

use std::cell::RefCell;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, EndPaint, GetDC, InvalidateRect, RedrawWindow, ReleaseDC, SetStretchBltMode, StretchBlt,
    COLORONCOLOR, FW_BOLD, FW_SEMIBOLD, PAINTSTRUCT, RDW_INVALIDATE, RDW_UPDATENOW, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, PostMessageW, RegisterClassW, SetLayeredWindowAttributes,
    SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_COLORKEY, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP,
    WM_DPICHANGED, WM_ERASEBKGND, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::grid::{Rect, COLS, ROWS};
use crate::layout::{Keyboard, Labels};
use crate::paint::{Painter, Surface, ACCENT, DRAG, INK, PAPER};
use crate::win::{rgb, wide};

/// Pure black shows what is underneath; nothing drawn uses it.
const CLEAR: u32 = rgb(0, 0, 0);
const WM_SYNC: u32 = WM_APP + 1;

/// Everything the overlay draws.
#[derive(Clone)]
pub struct View {
    /// Which grid session this is; each one starts with a fresh photo of the screen.
    pub session: u32,
    /// The monitor, in physical pixels.
    pub screen: RECT,
    /// The monitor minus the taskbar.
    pub work: RECT,
    /// The area the grid covers now.
    pub region: Rect,
    pub labels: Labels,
    /// Labels of the keys typed so far.
    pub code: Vec<char>,
    /// The key that clicks by itself (0: none).
    pub click_after: usize,
    pub dragging: bool,
    pub keyboard: Keyboard,
}

struct Overlay {
    hwnd: HWND,
    view: Option<View>,
    /// The monitor the overlay is showing on.
    shown_on: Option<RECT>,
    /// Off-screen bitmap we paint into, kept between frames.
    buffer: Option<Surface>,
    /// The monitor as it looked just before the grid covered it, for the magnifier,
    /// with the session and monitor it was taken for.
    photo: Option<(u32, RECT, Surface)>,
}

thread_local! {
    static OVERLAY: RefCell<Overlay> = const {
        RefCell::new(Overlay { hwnd: null_mut(), view: None, shown_on: None, buffer: None, photo: None })
    };
}

pub fn create(instance: HINSTANCE) {
    let class = wide("OnlyKeyOverlay");
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        // Layered + transparent: drawn on top of everything, but every click goes through,
        // and it never takes the focus from the app being clicked.
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        SetLayeredWindowAttributes(hwnd, CLEAR, 255, LWA_COLORKEY);
        OVERLAY.with(|o| o.borrow_mut().hwnd = hwnd);
    }
}

/// Shows `view`, or hides the overlay for `None`. Safe to call from the keyboard hook: it
/// only stores the view and posts a message, and the window work happens right after.
pub fn set(view: Option<View>) {
    let hwnd = OVERLAY.with(|o| {
        let mut o = o.borrow_mut();
        o.view = view;
        o.hwnd
    });
    unsafe { PostMessageW(hwnd, WM_SYNC, 0, 0) };
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SYNC => sync(hwnd),
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_DPICHANGED => {} // we size the window ourselves
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}

unsafe fn sync(hwnd: HWND) {
    let (target, shown_on, photo_of) = OVERLAY.with(|o| {
        let o = o.borrow();
        let target = o.view.as_ref().map(|v| (v.session, v.screen));
        (target, o.shown_on, o.photo.as_ref().map(|(session, screen, _)| (*session, *screen)))
    });
    let Some((session, screen)) = target else {
        if shown_on.is_some() {
            hide(hwnd);
        }
        OVERLAY.with(|o| o.borrow_mut().photo = None);
        return;
    };
    if photo_of.is_none_or(|(s, r)| s != session || !same(r, screen)) {
        // Photograph the monitor before the grid covers it: the magnifier shows this.
        if shown_on.is_some_and(|r| same(r, screen)) {
            hide(hwnd);
            DwmFlush(); // wait until the screen no longer shows the previous grid
        }
        let photo = photograph(screen);
        OVERLAY.with(|o| o.borrow_mut().photo = Some((session, screen, photo)));
    }
    let (w, h) = (screen.right - screen.left, screen.bottom - screen.top);
    SetWindowPos(hwnd, HWND_TOPMOST, screen.left, screen.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(hwnd, null(), 0);
    OVERLAY.with(|o| o.borrow_mut().shown_on = Some(screen));
}

/// Hides the overlay, painting it first so the next show can't flash an old frame.
unsafe fn hide(hwnd: HWND) {
    RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
    ShowWindow(hwnd, SW_HIDE);
    OVERLAY.with(|o| o.borrow_mut().shown_on = None);
}

/// Copies what the monitor shows right now.
unsafe fn photograph(screen: RECT) -> Surface {
    let desktop = GetDC(null_mut());
    let photo = Surface::compatible(desktop, screen.right - screen.left, screen.bottom - screen.top);
    BitBlt(photo.dc, 0, 0, photo.w, photo.h, desktop, screen.left, screen.top, SRCCOPY);
    ReleaseDC(null_mut(), desktop);
    photo
}

fn same(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let (w, h) = (client.right, client.bottom);
    OVERLAY.with(|o| {
        let o = &mut *o.borrow_mut();
        if o.buffer.as_ref().is_none_or(|b| (b.w, b.h) != (w, h)) {
            o.buffer = Some(Surface::compatible(dc, w, h));
        }
        let Some(back) = &o.buffer else { return };
        let p = Painter(back.dc);
        p.fill(0, 0, w, h, CLEAR);
        if let Some(view) = &o.view {
            draw(&p, view, o.photo.as_ref().map(|(_, _, photo)| photo));
        }
        BitBlt(dc, 0, 0, w, h, back.dc, 0, 0, SRCCOPY);
    });
    EndPaint(hwnd, &ps);
}

/// Draws `view`; `photo` is the monitor as it looked before the grid opened.
unsafe fn draw(p: &Painter, view: &View, photo: Option<&Surface>) {
    let s = view.screen;
    let screen_h = (s.bottom - s.top) as f64;
    let region = Rect::new(view.region.x - s.left as f64, view.region.y - s.top as f64, view.region.w, view.region.h);
    let color = if view.dragging { DRAG } else { ACCENT };
    let mut busy = vec![region];
    if !draw_grid(p, region, &view.labels, color, screen_h, false) {
        busy.push(magnifier(p, view, region, photo, color));
    }
    frame(p, region, color);
    help_bar(p, view, &busy, color);
}

/// Draws grid lines and key labels over `area`. Unless `always`, gives up and returns
/// false when the labels would hide most of each cell.
unsafe fn draw_grid(p: &Painter, area: Rect, labels: &Labels, color: u32, screen_h: f64, always: bool) -> bool {
    let cell = area.cell(0, 0);
    let px = (cell.w * 0.32).min(cell.h * 0.5).clamp(9.0, (screen_h * 0.028).max(18.0)).round() as i32;
    let _font = p.font(px, FW_BOLD);
    let (w, h) = p.measure("W");
    let badge = (w.max(h * 3 / 4) + px / 2, h);
    if !always && (badge.0 * badge.1) as f64 > cell.w * cell.h * 0.3 {
        return false;
    }
    grid_lines(p, area, color);
    key_labels(p, area, labels, badge, color);
    true
}

/// For a grid too small for labels: shows its area magnified, with the grid and labels on
/// it, in a lens a quarter of the screen in size. The lens sits above or below the grid,
/// towards the middle of the screen, joined to it by two lines. Returns the lens.
unsafe fn magnifier(p: &Painter, view: &View, region: Rect, photo: Option<&Surface>, color: u32) -> Rect {
    let s = view.screen;
    let (sw, sh) = ((s.right - s.left) as f64, (s.bottom - s.top) as f64);
    let (w, h) = (sw / 4.0, sh / 4.0);
    let gap = (sh * 0.03).max(16.0);
    let (cx, cy) = region.center();
    let y = if cy > sh / 2.0 { region.y - gap - h } else { region.bottom() + gap };
    let lens = Rect::new((cx - w / 2.0).clamp(0.0, sw - w), y.clamp(0.0, sh - h), w, h);

    let (rx, ry, rw, rh) = pixels(region);
    let (lx, ly, lw, lh) = pixels(lens);
    let (from_y, to_y) = if lens.y < region.y { (ry, ly + lh) } else { (ry + rh, ly) };
    for (from_x, to_x) in [(rx, lx), (rx + rw, lx + lw)] {
        p.line((from_x, from_y), (to_x, to_y), 3, INK);
        p.line((from_x, from_y), (to_x, to_y), 1, color);
    }

    // Each screen pixel becomes a crisp block, so you can see exactly where each key lands.
    let mut picture = Surface::dib(lw, lh);
    match photo {
        Some(photo) => {
            SetStretchBltMode(picture.dc, COLORONCOLOR);
            StretchBlt(picture.dc, 0, 0, lw, lh, photo.dc, rx, ry, rw.max(1), rh.max(1), SRCCOPY);
            // Pure black would turn see-through; one step up keeps the picture solid.
            for pixel in picture.pixels() {
                if *pixel & 0x00FF_FFFF == 0 {
                    *pixel = 0x0001_0101;
                }
            }
        }
        None => Painter(picture.dc).fill(0, 0, lw, lh, INK),
    }
    BitBlt(p.0, lx, ly, lw, lh, picture.dc, 0, 0, SRCCOPY);
    draw_grid(p, lens, &view.labels, color, sh, true);
    frame(p, lens, color);
    lens
}

/// A rectangle rounded to whole pixels: (x, y, w, h).
fn pixels(r: Rect) -> (i32, i32, i32, i32) {
    let (x, y) = (r.x.round() as i32, r.y.round() as i32);
    (x, y, r.right().round() as i32 - x, r.bottom().round() as i32 - y)
}

/// Two-tone lines (dark + accent) so they show on light and dark backgrounds alike.
unsafe fn grid_lines(p: &Painter, area: Rect, color: u32) {
    let (x, y, w, h) = pixels(area);
    for row in 1..ROWS {
        let ly = (area.y + area.h * row as f64 / ROWS as f64).round() as i32;
        p.fill(x, ly - 1, w, 1, INK);
        p.fill(x, ly, w, 1, color);
    }
    for col in 1..COLS {
        let lx = (area.x + area.w * col as f64 / COLS as f64).round() as i32;
        p.fill(lx - 1, y, 1, h, INK);
        p.fill(lx, y, 1, h, color);
    }
}

unsafe fn key_labels(p: &Painter, area: Rect, labels: &Labels, (bw, bh): (i32, i32), color: u32) {
    for (row, keys) in labels.iter().enumerate() {
        for (col, key) in keys.iter().enumerate() {
            let (cx, cy) = area.cell(row, col).center();
            let (x, y) = (cx.round() as i32 - bw / 2, cy.round() as i32 - bh / 2);
            p.rounded(x, y, bw, bh, bh / 3, INK);
            let text = key.to_string();
            let (tw, th) = p.measure(&text);
            p.text(x + (bw - tw) / 2, y + (bh - th) / 2, &text, color);
        }
    }
}

unsafe fn frame(p: &Painter, area: Rect, color: u32) {
    let (x, y, w, h) = pixels(area);
    outline(p, x - 1, y - 1, w + 2, h + 2, 1, INK);
    outline(p, x, y, w, h, 2, color);
    outline(p, x + 2, y + 2, w - 4, h - 4, 1, INK);
}

unsafe fn outline(p: &Painter, x: i32, y: i32, w: i32, h: i32, t: i32, color: u32) {
    p.fill(x, y, w, t, color);
    p.fill(x, y + h - t, w, t, color);
    p.fill(x, y, t, h, color);
    p.fill(x + w - t, y, t, h, color);
}

/// The typed code and the keys you can press, at the bottom of the screen, or at the top
/// when the grid or the magnifier is down there.
unsafe fn help_bar(p: &Painter, view: &View, busy: &[Rect], color: u32) {
    let (s, wa) = (view.screen, view.work);
    let work = Rect::new(
        (wa.left - s.left) as f64,
        (wa.top - s.top) as f64,
        (wa.right - wa.left) as f64,
        (wa.bottom - wa.top) as f64,
    );
    let code = code_text(view);
    let hint = hint_text(view);
    let mut px = ((s.bottom - s.top) as f64 * 0.0145).clamp(12.0, 28.0) as i32;
    loop {
        let _font = p.font(px, FW_SEMIBOLD);
        let (code_w, text_h) = p.measure(&code);
        let (hint_w, _) = p.measure(hint);
        let pad = px * 2 / 3;
        let (w, h) = (pad + code_w + px + hint_w + pad, text_h + pad);
        if w as f64 > work.w - 16.0 && px > 9 {
            px -= 1; // narrow screen: shrink until it fits
            continue;
        }
        let margin = (px * 3 / 4).max(8);
        let x = (work.x + work.w / 2.0) as i32 - w / 2;
        let mut y = work.bottom() as i32 - margin - h;
        let bar = Rect::new(x as f64, y as f64, w as f64, h as f64);
        if !view.code.is_empty() && busy.iter().any(|area| bar.intersects(area)) {
            y = work.y as i32 + margin;
        }
        p.rounded(x, y, w, h, h / 2, INK);
        p.text(x + pad, y + pad / 2, &code, color);
        p.text(x + pad + code_w + px, y + pad / 2, hint, PAPER);
        return;
    }
}

/// "D K _": the keys typed so far, and a blank for each key left before the click.
fn code_text(view: &View) -> String {
    let mut parts: Vec<String> = view.code.iter().map(char::to_string).collect();
    while parts.len() < view.click_after {
        parts.push("_".into());
    }
    if parts.is_empty() {
        parts.push("·".into());
    }
    let code = parts.join(" ");
    if view.dragging {
        format!("DRAG  {code}")
    } else {
        code
    }
}

fn hint_text(view: &View) -> &'static str {
    if view.dragging {
        return "Aim at the drop point  ·  Space or Enter drops  ·  Esc cancels";
    }
    match view.keyboard {
        Keyboard::Sixty => {
            "Space click  ·  Shift+Space right  ·  Ctrl+Space double  ·  Enter drag  ·  [ ] scroll  ·  Tab screen  ·  Backspace undo  ·  Esc close"
        }
        Keyboard::Tkl => {
            "Space click  ·  Shift+Space right  ·  Ctrl+Space double  ·  Enter drag  ·  Arrows nudge  ·  PgUp PgDn scroll  ·  F1-F4 screen  ·  Esc close"
        }
        Keyboard::Full => {
            "Space or Num 5 click  ·  Shift+Space right  ·  Ctrl+Space double  ·  Enter drag  ·  Arrows or Num 8 4 6 2 nudge  ·  PgUp PgDn scroll  ·  Esc close"
        }
    }
}

/// Development aid (debug builds): renders sample frames over a made-up desktop to BMP
/// files in `dir`, without touching the real screen.
#[cfg(debug_assertions)]
pub fn render_previews(dir: &std::path::Path) -> std::io::Result<()> {
    let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    let full = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    let base = View {
        session: 1,
        screen,
        work: RECT { bottom: 1032, ..screen },
        region: full,
        labels: crate::layout::us_labels(),
        code: Vec::new(),
        click_after: 3,
        dragging: false,
        keyboard: Keyboard::Tkl,
    };
    let f = full.zoom(2, 3);
    let frames = [
        ("1-open", base.clone()),
        ("2-after-F", View { region: f, code: vec!['F'], ..base.clone() }),
        ("3-after-FU", View { region: f.zoom(1, 6), code: vec!['F', 'U'], ..base.clone() }),
        ("4-after-XB", View { region: full.zoom(3, 1).zoom(3, 4), code: vec!['X', 'B'], ..base.clone() }),
        ("5-drag-60", View { dragging: true, keyboard: Keyboard::Sixty, ..base }),
    ];
    std::fs::create_dir_all(dir)?;
    unsafe {
        let desktop = fake_desktop(1920, 1080);
        for (name, view) in &frames {
            let mut frame = Surface::dib(1920, 1080);
            BitBlt(frame.dc, 0, 0, 1920, 1080, desktop.dc, 0, 0, SRCCOPY);
            draw(&Painter(frame.dc), view, Some(&desktop));
            std::fs::write(dir.join(format!("{name}.bmp")), bmp(&mut frame))?;
        }
    }
    Ok(())
}

/// A light app on the left and a dark one on the right, full of small buttons.
#[cfg(debug_assertions)]
unsafe fn fake_desktop(w: i32, h: i32) -> Surface {
    let desktop = Surface::dib(w, h);
    let p = Painter(desktop.dc);
    p.fill(0, 0, w / 2, h, rgb(243, 243, 243));
    p.fill(w / 2, 0, w - w / 2, h, rgb(32, 32, 32));
    let _font = p.font(13, FW_SEMIBOLD);
    let words = ["File", "Edit", "View", "Save", "Open", "Close", "Help"];
    for row in 0..h / 30 {
        for col in 0..w / 90 {
            let (x, y) = (col * 90 + 8 + row % 3 * 9, row * 30 + 6);
            let light = x < w / 2;
            p.rounded(x, y, 76, 22, 6, if light { rgb(214, 214, 220) } else { rgb(60, 60, 66) });
            let word = words[((row * 7 + col) % 7) as usize];
            // Pure black text checks that the magnifier keeps it solid.
            p.text(x + 8, y + 3, word, if light { rgb(0, 0, 0) } else { rgb(240, 240, 240) });
        }
    }
    drop(_font);
    desktop
}

/// A top-down 32-bit BMP file of a `dib` surface.
#[cfg(debug_assertions)]
unsafe fn bmp(surface: &mut Surface) -> Vec<u8> {
    let (w, h) = (surface.w, surface.h);
    let pixels = surface.pixels();
    let mut file = Vec::with_capacity(54 + pixels.len() * 4);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&(54 + pixels.len() as u32 * 4).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&54u32.to_le_bytes());
    file.extend_from_slice(&40u32.to_le_bytes());
    file.extend_from_slice(&w.to_le_bytes());
    file.extend_from_slice(&(-h).to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&32u16.to_le_bytes());
    file.extend_from_slice(&[0u8; 24]); // no compression, default size, resolution, palette
    for pixel in pixels {
        file.extend_from_slice(&pixel.to_le_bytes());
    }
    file
}
