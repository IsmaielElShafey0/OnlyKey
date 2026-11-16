//! OnlyKey: use your PC without a mouse. Tap the Windows key, then type where to click.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod grid;
mod input;
mod keys;
mod layout;
mod monitors;
mod overlay;
mod paint;
mod session;
mod settings;
mod tray;
mod win;

use std::ptr::{null, null_mut};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, TranslateMessage, MB_ICONERROR, MB_ICONINFORMATION, MSG,
};

fn main() {
    // Physical pixels on every monitor, whatever its scaling.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    // `onlykey --preview <folder>` (debug builds) draws sample overlay frames to files.
    #[cfg(debug_assertions)]
    {
        let args: Vec<String> = std::env::args().collect();
        if let [_, flag, dir] = &args[..] {
            if flag == "--preview" {
                if let Err(error) = overlay::render_previews(std::path::Path::new(dir)) {
                    eprintln!("preview failed: {error}");
                }
                return;
            }
        }
    }

    let Some(_instance) = win::SingleInstance::acquire("Local\\OnlyKey") else {
        win::message_box("OnlyKey is already running. Its K icon is in the tray.", MB_ICONINFORMATION);
        return;
    };
    // Keep "Start with Windows" pointing at this exe if it was moved.
    if settings::autostart() {
        settings::set_autostart(true);
    }

    let instance = unsafe { GetModuleHandleW(null()) };
    overlay::create(instance);
    app::init(settings::load());
    tray::create(instance);
    if !app::start_hook(instance) {
        win::message_box("OnlyKey could not install its keyboard hook.", MB_ICONERROR);
        return;
    }
    #[cfg(debug_assertions)]
    eprintln!("OnlyKey is running: tap the Windows key to aim. Ctrl+C here to quit.");

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    app::stop_hook();
}
