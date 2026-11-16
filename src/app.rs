//! Ties the keyboard hook to the aiming session, the pointer and the overlay.

use std::cell::{Cell, RefCell};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::input;
use crate::keys::{self, Key, Keys, Verdict};
use crate::layout::{self, Labels};
use crate::monitors::{self, Monitor};
use crate::overlay::{self, View};
use crate::session::{Command, Effect, ScreenPick, Session};
use crate::settings::{self, Settings};

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static HOOK: Cell<HHOOK> = const { Cell::new(null_mut()) };
}

pub fn init(settings: Settings) {
    APP.with(|app| *app.borrow_mut() = Some(App::new(settings)));
}

pub fn settings() -> Settings {
    APP.with(|app| app.borrow().as_ref().map(|app| app.settings).unwrap_or_default())
}

/// Changes the settings and saves them.
pub fn change_settings(change: impl FnOnce(&mut Settings)) {
    APP.with(|app| {
        if let Some(app) = app.borrow_mut().as_mut() {
            change(&mut app.settings);
            settings::save(&app.settings);
        }
    });
}

pub fn start_hook(instance: HINSTANCE) -> bool {
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), instance, 0) };
    HOOK.with(|h| h.set(hook));
    !hook.is_null()
}

pub fn stop_hook() {
    let hook = HOOK.with(|h| h.replace(null_mut()));
    if !hook.is_null() {
        unsafe { UnhookWindowsHookEx(hook) };
    }
}

/// Sees every key press in the system before any app does. Windows drops hooks that are
/// slow, so this only updates state and moves the mouse; drawing happens afterwards.
unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(lparam as *const KBDLLHOOKSTRUCT);
        if info.dwExtraInfo != input::TAG {
            let key = Key {
                vk: info.vkCode,
                scan: info.scanCode,
                extended: info.flags & LLKHF_EXTENDED != 0,
                down: matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN),
                time: info.time,
            };
            // If the state is somehow busy, let the key through rather than lose it.
            let swallow = APP.with(|app| match app.try_borrow_mut() {
                Ok(mut app) => app.as_mut().is_some_and(|app| app.on_key(key)),
                Err(_) => false,
            });
            if swallow {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

struct App {
    settings: Settings,
    keys: Keys,
    session: Option<Session>,
    /// Counts sessions, so the overlay knows when to take a fresh photo of the screen.
    sessions: u32,
    monitors: Vec<Monitor>,
    monitor: usize,
    labels: Labels,
    /// The left button is held by a drag.
    button_down: bool,
}

impl App {
    fn new(settings: Settings) -> Self {
        Self {
            settings,
            keys: Keys::default(),
            session: None,
            sessions: 0,
            monitors: Vec::new(),
            monitor: 0,
            labels: layout::us_labels(),
            button_down: false,
        }
    }

    /// Handles one key event; returns true to swallow it.
    fn on_key(&mut self, key: Key) -> bool {
        match self.keys.on_key(key, self.session.is_some()) {
            Verdict::Pass => false,
            Verdict::Swallow => true,
            Verdict::Open => {
                // Win was tapped alone: keep the Start menu shut and open the grid instead.
                input::suppress_start_menu(key.vk as u16);
                self.open(key.time);
                true
            }
            Verdict::Grid { repeat } => {
                self.on_grid_key(key, repeat);
                true
            }
        }
    }

    fn on_grid_key(&mut self, key: Key, repeat: bool) {
        let mods = self.keys.mods();
        let Some(command) = keys::command(key, mods, self.settings.keyboard) else { return };
        if repeat && !matches!(command, Command::Nudge(..) | Command::Scroll(..)) {
            return;
        }
        let Some(session) = &mut self.session else { return };
        let effects = session.press(command, mods);
        self.apply(effects);
        self.refresh_overlay();
    }

    fn open(&mut self, now: u32) {
        self.monitors = monitors::all();
        let cursor = input::cursor();
        self.monitor = monitors::index_at(&self.monitors, cursor);
        let Some(area) = self.monitors.get(self.monitor).map(Monitor::area) else { return };
        self.labels = layout::active_labels();
        self.keys.forget_released(now, |vk| unsafe { GetAsyncKeyState(vk as i32) } < 0);
        let click_after = if self.settings.auto_click { self.settings.click_after } else { 0 };
        self.session = Some(Session::new(area, cursor, click_after));
        self.sessions = self.sessions.wrapping_add(1);
        self.refresh_overlay();
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                // While a drag holds the button, move with real input so the app sees it.
                Effect::MoveTo(p) if self.button_down => input::drag_to(p),
                Effect::MoveTo(p) => input::set_cursor(p),
                Effect::Click(button, count) => input::click(button, count),
                Effect::Press => {
                    input::press_left();
                    self.button_down = true;
                }
                Effect::Release(p) => {
                    input::release_left(p);
                    self.button_down = false;
                }
                Effect::Scroll(dx, dy) => input::scroll(dx, dy),
                Effect::Screen(pick) => self.switch_monitor(pick),
                Effect::Close => self.session = None,
            }
        }
    }

    fn switch_monitor(&mut self, pick: ScreenPick) {
        self.monitors = monitors::all();
        let count = self.monitors.len();
        let index = match pick {
            _ if count == 0 => return,
            ScreenPick::Next => (self.monitor + 1) % count,
            ScreenPick::Prev => (self.monitor + count - 1) % count,
            ScreenPick::Index(i) if i < count => i,
            ScreenPick::Index(_) => return,
        };
        self.monitor = index;
        let area = self.monitors[index].area();
        if let Some(effects) = self.session.as_mut().map(|s| s.set_screen(area)) {
            self.apply(effects);
        }
    }

    fn refresh_overlay(&self) {
        let view = self.session.as_ref().and_then(|session| {
            let monitor = self.monitors.get(self.monitor)?;
            Some(View {
                session: self.sessions,
                screen: monitor.rect,
                work: monitor.work,
                region: session.region(),
                labels: self.labels,
                code: session.keys().map(|(row, col)| self.labels[row][col]).collect(),
                click_after: session.click_after(),
                dragging: session.dragging(),
                keyboard: self.settings.keyboard,
            })
        });
        overlay::set(view);
    }
}
