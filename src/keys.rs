//! Which key events OnlyKey takes, and which grid command each key means. Pure logic, so
//! the delicate parts are unit-tested: telling a Win tap from a Win shortcut, and never
//! leaving an app with half a key press.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_CLEAR, VK_DOWN, VK_ESCAPE, VK_F1, VK_F4, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_NEXT, VK_NUMPAD0, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD8,
    VK_NUMPAD9, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE, VK_TAB, VK_UP,
};

use crate::layout::{self, Keyboard};
use crate::session::{Command, Mods, ScreenPick};

/// Wheel notches for PgUp / PgDn.
const PAGE: i32 = 5;

/// Longer than Windows' longest auto-repeat delay (1 s). A held key keeps sending presses
/// faster than this, so a press after a longer gap is a new one, even if we never saw the
/// release (it went to an admin window, which hooks can't see).
const REPEAT_WINDOW_MS: u32 = 1500;

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub vk: u32,
    pub scan: u32,
    pub extended: bool,
    pub down: bool,
    /// Event time in milliseconds.
    pub time: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Let the event through to Windows and the apps.
    Pass,
    /// Swallow it.
    Swallow,
    /// Swallow it: Win was tapped on its own, so open the grid.
    Open,
    /// Swallow it and run it as a grid key.
    Grid { repeat: bool },
}

/// A Win key that is down, and whether another key was pressed with it (a shortcut).
struct WinPress {
    vk: u32,
    combo: bool,
}

pub struct Keys {
    /// Keys that are physically down.
    held: KeySet,
    /// Keys whose press we swallowed; their release (and auto-repeat) is swallowed too.
    eaten: KeySet,
    /// When each key last went (or repeated) down.
    last_down: [u32; 256],
    win: Option<WinPress>,
}

impl Default for Keys {
    fn default() -> Self {
        Self { held: KeySet::default(), eaten: KeySet::default(), last_down: [0; 256], win: None }
    }
}

impl Keys {
    pub fn on_key(&mut self, key: Key, grid_open: bool) -> Verdict {
        let since = key.time.wrapping_sub(self.last_down[(key.vk & 0xFF) as usize]);
        let repeat = key.down && self.held.contains(key.vk) && since < REPEAT_WINDOW_MS;
        if key.down {
            self.held.insert(key.vk);
            self.last_down[(key.vk & 0xFF) as usize] = key.time;
        } else {
            self.held.remove(key.vk);
        }
        if !key.down && self.eaten.remove(key.vk) {
            return Verdict::Swallow;
        }
        if grid_open {
            // Releases of keys pressed before the grid opened, and volume / media keys, pass.
            if !key.down || is_media_key(key.vk) {
                return Verdict::Pass;
            }
            self.eaten.insert(key.vk);
            return Verdict::Grid { repeat };
        }
        if key.down && self.eaten.contains(key.vk) {
            if repeat {
                return Verdict::Swallow; // still holding the key that clicked
            }
            self.eaten.remove(key.vk); // we missed its release
        }
        if !is_win(key.vk) {
            if key.down {
                if let Some(win) = &mut self.win {
                    win.combo = true;
                }
            }
            return Verdict::Pass;
        }
        if key.down {
            if !repeat {
                self.win = Some(WinPress { vk: key.vk, combo: false });
            }
            return Verdict::Pass; // Windows sees Win go down, so Win+E and friends keep working
        }
        match self.win.take() {
            Some(win) if !win.combo && win.vk == key.vk => Verdict::Open,
            _ => Verdict::Pass,
        }
    }

    pub fn mods(&self) -> Mods {
        let held = |a: u16, b: u16| self.held.contains(a as u32) || self.held.contains(b as u32);
        Mods {
            shift: held(VK_LSHIFT, VK_RSHIFT),
            ctrl: held(VK_LCONTROL, VK_RCONTROL),
            alt: held(VK_LMENU, VK_RMENU),
        }
    }

    /// Drops keys we think are down but whose release we missed (it went to an admin
    /// window), so a stale Shift can't turn every click into a right-click. `is_down` is
    /// Windows' own key state; keys we swallowed never reach it, so for those we go by
    /// whether they are still auto-repeating at time `now`.
    pub fn forget_released(&mut self, now: u32, is_down: impl Fn(u32) -> bool) {
        for vk in 0..256 {
            if !self.held.contains(vk) {
                continue;
            }
            let released = if self.eaten.contains(vk) {
                now.wrapping_sub(self.last_down[vk as usize]) >= REPEAT_WINDOW_MS
            } else {
                !is_down(vk)
            };
            if released {
                self.held.remove(vk);
                self.eaten.remove(vk);
            }
        }
    }
}

/// The grid command for a key press, if it has one on this keyboard.
pub fn command(key: Key, mods: Mods, keyboard: Keyboard) -> Option<Command> {
    if let Some((row, col)) = layout::grid_position(key.scan, key.extended) {
        return Some(Command::Aim(row, col));
    }
    // Shift turns vertical scrolling sideways.
    let wheel = |notches: i32| if mods.shift { Command::Scroll(-notches, 0) } else { Command::Scroll(0, notches) };
    if !key.extended {
        match key.scan {
            layout::SCAN_LEFT_BRACKET => return Some(wheel(1)),
            layout::SCAN_RIGHT_BRACKET => return Some(wheel(-1)),
            _ => {}
        }
    }
    let numpad = keyboard.has_numpad();
    let command = match key.vk as u16 {
        VK_SPACE => Command::Click,
        VK_RETURN => Command::Drag,
        VK_BACK => Command::Back,
        VK_ESCAPE | VK_LWIN | VK_RWIN => Command::Close,
        VK_TAB if mods.shift => Command::Screen(ScreenPick::Prev),
        VK_TAB => Command::Screen(ScreenPick::Next),
        VK_LEFT => Command::Nudge(-1, 0),
        VK_RIGHT => Command::Nudge(1, 0),
        VK_UP => Command::Nudge(0, -1),
        VK_DOWN => Command::Nudge(0, 1),
        // The numpad works as a mouse pad, with Num Lock on (digits) or off (the
        // non-extended navigation keys it then sends).
        VK_PRIOR if numpad && !key.extended => wheel(1),
        VK_NEXT if numpad && !key.extended => wheel(-1),
        VK_PRIOR => wheel(PAGE),
        VK_NEXT => wheel(-PAGE),
        vk @ VK_F1..=VK_F4 if keyboard.has_f_keys() => Command::Screen(ScreenPick::Index((vk - VK_F1) as usize)),
        VK_NUMPAD5 | VK_CLEAR if numpad => Command::Click,
        VK_NUMPAD0 if numpad => Command::Drag,
        VK_INSERT if numpad && !key.extended => Command::Drag,
        VK_NUMPAD8 if numpad => Command::Nudge(0, -1),
        VK_NUMPAD2 if numpad => Command::Nudge(0, 1),
        VK_NUMPAD4 if numpad => Command::Nudge(-1, 0),
        VK_NUMPAD6 if numpad => Command::Nudge(1, 0),
        VK_NUMPAD9 if numpad => wheel(1),
        VK_NUMPAD3 if numpad => wheel(-1),
        _ => return None,
    };
    Some(command)
}

fn is_win(vk: u32) -> bool {
    vk == VK_LWIN as u32 || vk == VK_RWIN as u32
}

/// Browser, volume, media and launch keys keep working while the grid is open.
fn is_media_key(vk: u32) -> bool {
    (0xA6..=0xB7).contains(&vk)
}

/// A set of virtual-key codes.
#[derive(Default)]
struct KeySet([u64; 4]);

impl KeySet {
    fn slot(vk: u32) -> (usize, u64) {
        ((vk as usize >> 6) & 3, 1u64 << (vk & 63))
    }

    fn insert(&mut self, vk: u32) {
        let (i, bit) = Self::slot(vk);
        self.0[i] |= bit;
    }

    fn remove(&mut self, vk: u32) -> bool {
        let (i, bit) = Self::slot(vk);
        let had = self.0[i] & bit != 0;
        self.0[i] &= !bit;
        had
    }

    fn contains(&self, vk: u32) -> bool {
        let (i, bit) = Self::slot(vk);
        self.0[i] & bit != 0
    }
}

#[cfg(test)]
mod tests {
    use super::Verdict::*;
    use super::*;

    // (virtual key, scan code)
    const LWIN: (u32, u32) = (0x5B, 0x5B);
    const LSHIFT: (u32, u32) = (0xA0, 0x2A);
    const RCTRL: (u32, u32) = (0xA3, 0x1D);
    const E: (u32, u32) = (0x45, 0x12);
    const D: (u32, u32) = (0x44, 0x20);
    const VOLUME_UP: (u32, u32) = (0xAF, 0x30);

    fn down((vk, scan): (u32, u32), time: u32) -> Key {
        Key { vk, scan, extended: false, down: true, time }
    }

    fn up((vk, scan): (u32, u32), time: u32) -> Key {
        Key { vk, scan, extended: false, down: false, time }
    }

    #[test]
    fn win_tap_opens_the_grid() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(LWIN, 0), false), Pass);
        assert_eq!(keys.on_key(up(LWIN, 90), false), Open);
    }

    #[test]
    fn holding_win_alone_is_still_a_tap() {
        let mut keys = Keys::default();
        for time in [0, 500, 530, 560] {
            assert_eq!(keys.on_key(down(LWIN, time), false), Pass); // press, then auto-repeat
        }
        assert_eq!(keys.on_key(up(LWIN, 600), false), Open);
    }

    #[test]
    fn win_shortcuts_pass_through() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(LWIN, 0), false), Pass);
        assert_eq!(keys.on_key(down(E, 50), false), Pass);
        assert_eq!(keys.on_key(up(E, 100), false), Pass);
        assert_eq!(keys.on_key(up(LWIN, 150), false), Pass);
        // and the next lone tap still opens the grid
        keys.on_key(down(LWIN, 900), false);
        assert_eq!(keys.on_key(up(LWIN, 980), false), Open);
    }

    #[test]
    fn the_grid_takes_presses_and_their_releases() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(D, 0), true), Grid { repeat: false });
        assert_eq!(keys.on_key(down(D, 500), true), Grid { repeat: true });
        assert_eq!(keys.on_key(up(D, 520), true), Swallow);
    }

    #[test]
    fn releases_of_keys_pressed_before_the_grid_pass() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(LSHIFT, 0), false), Pass);
        assert_eq!(keys.on_key(up(LSHIFT, 300), true), Pass);
    }

    #[test]
    fn the_key_that_clicked_stays_out_of_the_app() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(D, 0), true), Grid { repeat: false });
        // the click closed the grid; D is still held and auto-repeats
        assert_eq!(keys.on_key(down(D, 500), false), Swallow);
        assert_eq!(keys.on_key(down(D, 530), false), Swallow);
        assert_eq!(keys.on_key(up(D, 550), false), Swallow);
        // a new press is the app's again
        assert_eq!(keys.on_key(down(D, 700), false), Pass);
    }

    #[test]
    fn a_missed_release_does_not_eat_the_next_press() {
        let mut keys = Keys::default();
        keys.on_key(down(D, 0), true); // its release went to an admin window
        assert_eq!(keys.on_key(down(D, 4000), false), Pass);
        assert_eq!(keys.on_key(down(D, 9000), true), Grid { repeat: false }); // not taken for a repeat
    }

    #[test]
    fn win_closes_the_grid_without_reaching_windows() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(LWIN, 0), true), Grid { repeat: false });
        assert_eq!(keys.on_key(up(LWIN, 80), false), Swallow);
    }

    #[test]
    fn media_keys_work_while_the_grid_is_open() {
        let mut keys = Keys::default();
        assert_eq!(keys.on_key(down(VOLUME_UP, 0), true), Pass);
        assert_eq!(keys.on_key(up(VOLUME_UP, 80), true), Pass);
    }

    #[test]
    fn modifiers_follow_held_keys() {
        let mut keys = Keys::default();
        keys.on_key(down(LSHIFT, 0), true);
        keys.on_key(down(RCTRL, 10), true);
        assert_eq!(keys.mods(), Mods { shift: true, ctrl: true, alt: false });
        keys.on_key(up(LSHIFT, 200), true);
        assert!(!keys.mods().shift);
    }

    #[test]
    fn stale_modifiers_are_forgotten() {
        let mut keys = Keys::default();
        keys.on_key(down(LSHIFT, 0), false); // Windows saw this one
        keys.forget_released(100, |vk| vk != LSHIFT.0);
        assert!(!keys.mods().shift);

        keys.on_key(down(LSHIFT, 1000), true); // we swallowed this one
        keys.forget_released(1400, |_| false);
        assert!(keys.mods().shift, "still within the repeat window");
        keys.forget_released(9000, |_| false);
        assert!(!keys.mods().shift);
    }

    fn key(vk: u16, scan: u32, extended: bool) -> Key {
        Key { vk: vk as u32, scan, extended, down: true, time: 0 }
    }

    #[test]
    fn keys_map_to_commands() {
        let none = Mods::default();
        let shift = Mods { shift: true, ..none };
        let tkl = Keyboard::Tkl;
        assert_eq!(command(key(0x44, 0x20, false), none, tkl), Some(Command::Aim(2, 2))); // D
        assert_eq!(command(key(VK_SPACE, 0x39, false), none, tkl), Some(Command::Click));
        assert_eq!(command(key(VK_ESCAPE, 0x01, false), none, tkl), Some(Command::Close));
        assert_eq!(command(key(0xDB, layout::SCAN_LEFT_BRACKET, false), none, tkl), Some(Command::Scroll(0, 1)));
        assert_eq!(command(key(0xDB, layout::SCAN_LEFT_BRACKET, false), shift, tkl), Some(Command::Scroll(-1, 0)));
        assert_eq!(command(key(VK_TAB, 0x0F, false), shift, tkl), Some(Command::Screen(ScreenPick::Prev)));
        assert_eq!(command(key(0x41, 0x1E, true), none, tkl), None); // an extended key is never a grid key
    }

    #[test]
    fn extra_keys_depend_on_the_keyboard() {
        let none = Mods::default();
        let f2 = key(VK_F1 + 1, 0x3C, false);
        assert_eq!(command(f2, none, Keyboard::Sixty), None);
        assert_eq!(command(f2, none, Keyboard::Tkl), Some(Command::Screen(ScreenPick::Index(1))));
        let num5 = key(VK_NUMPAD5, 0x4C, false);
        assert_eq!(command(num5, none, Keyboard::Tkl), None);
        assert_eq!(command(num5, none, Keyboard::Full), Some(Command::Click));
        // PgUp scrolls a page; numpad 9 with Num Lock off sends the same key, but one notch.
        assert_eq!(command(key(VK_PRIOR, 0x49, true), none, Keyboard::Full), Some(Command::Scroll(0, PAGE)));
        assert_eq!(command(key(VK_PRIOR, 0x49, false), none, Keyboard::Full), Some(Command::Scroll(0, 1)));
    }
}
