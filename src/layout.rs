//! The physical keys that form the grid, their on-screen labels, and keyboard sizes.

use std::ptr::null_mut;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MapVirtualKeyExW, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::grid::{COLS, ROWS};

/// Scan code of the first key of each grid row (1, Q, A, Z); the rest of a row follows it
/// consecutively. Scan codes name physical positions, so the grid is the same on AZERTY,
/// QWERTZ or any other layout.
const ROW_START: [u32; ROWS] = [0x02, 0x10, 0x1E, 0x2C];

/// US labels, used where the active layout has no Latin character for a key.
const US: [&[u8; COLS]; ROWS] = [b"1234567890", b"QWERTYUIOP", b"ASDFGHJKL;", b"ZXCVBNM,./"];

/// The `[` and `]` keys (scroll), by position.
pub const SCAN_LEFT_BRACKET: u32 = 0x1A;
pub const SCAN_RIGHT_BRACKET: u32 = 0x1B;

pub type Labels = [[char; COLS]; ROWS];

/// Which grid cell a physical key is, if it is a grid key.
pub fn grid_position(scan: u32, extended: bool) -> Option<(usize, usize)> {
    if extended {
        return None;
    }
    ROW_START.iter().enumerate().find_map(|(row, &start)| {
        (start..start + COLS as u32).contains(&scan).then(|| (row, (scan - start) as usize))
    })
}

pub fn us_labels() -> Labels {
    let mut labels = [[' '; COLS]; ROWS];
    for (row, keys) in US.iter().enumerate() {
        for (col, &key) in keys.iter().enumerate() {
            labels[row][col] = key as char;
        }
    }
    labels
}

/// Labels as printed on the user's keycaps, read from the keyboard layout of the window
/// in front (so AZERTY shows A Z E R T Y on the second row).
pub fn active_labels() -> Labels {
    let mut labels = us_labels();
    unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let layout = GetKeyboardLayout(thread);
        for (row, (&start, keys)) in ROW_START.iter().zip(labels.iter_mut()).enumerate() {
            for (col, label) in keys.iter_mut().enumerate() {
                let vk = MapVirtualKeyExW(start + col as u32, MAPVK_VSC_TO_VK_EX, layout);
                // The top bit flags dead keys; the low word is the character.
                let ch = MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, layout) & 0xFFFF;
                *label = pick_label(char::from_u32(ch).filter(|&c| c != '\0'), row, col);
            }
        }
    }
    labels
}

/// The label for a grid key, given the character the active layout types with it.
pub fn pick_label(layout_char: Option<char>, row: usize, col: usize) -> char {
    let us = US[row][col] as char;
    if row == 0 {
        return us; // every keyboard prints the digits on this row
    }
    match layout_char.and_then(|c| c.to_uppercase().next()) {
        // Latin letters and ASCII punctuation; other scripts fall back to the US letter,
        // which such keyboards print as well.
        Some(c) if (c as u32) < 0x250 && (c.is_alphanumeric() || c.is_ascii_punctuation()) => c,
        _ => us,
    }
}

/// The size of the user's keyboard. The grid is the same on all of them (every keyboard has
/// the main block, so codes never change); the size decides which extra keys OnlyKey uses
/// and lists in its help.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// No arrows, F-keys or numpad of their own: everything stays on the main block.
    Sixty,
    /// Adds arrows (nudge), PgUp/PgDn (scroll) and F1-F4 (pick a screen).
    Tkl,
    /// Adds the numpad as a mouse pad on top of that.
    Full,
}

impl Keyboard {
    pub const ALL: [Keyboard; 3] = [Keyboard::Sixty, Keyboard::Tkl, Keyboard::Full];

    /// Name used in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Keyboard::Sixty => "60",
            Keyboard::Tkl => "tkl",
            Keyboard::Full => "full",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim().trim_end_matches('%');
        Self::ALL.into_iter().find(|k| k.id().eq_ignore_ascii_case(id))
    }

    /// Name shown in the tray menu.
    pub fn label(self) -> &'static str {
        match self {
            Keyboard::Sixty => "60% (no arrow keys)",
            Keyboard::Tkl => "TKL / 75% / laptop",
            Keyboard::Full => "Full-size (with numpad)",
        }
    }

    pub fn has_f_keys(self) -> bool {
        self != Keyboard::Sixty
    }

    pub fn has_numpad(self) -> bool {
        self == Keyboard::Full
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_codes_map_to_rows_and_columns() {
        assert_eq!(grid_position(0x02, false), Some((0, 0))); // 1
        assert_eq!(grid_position(0x0B, false), Some((0, 9))); // 0
        assert_eq!(grid_position(0x10, false), Some((1, 0))); // Q
        assert_eq!(grid_position(0x27, false), Some((2, 9))); // ;
        assert_eq!(grid_position(0x2C, false), Some((3, 0))); // Z
        assert_eq!(grid_position(0x35, false), Some((3, 9))); // /
    }

    #[test]
    fn other_keys_are_not_in_the_grid() {
        assert_eq!(grid_position(0x01, false), None); // Esc
        assert_eq!(grid_position(0x0C, false), None); // -
        assert_eq!(grid_position(0x1C, false), None); // Enter
        assert_eq!(grid_position(0x35, true), None); // numpad /
        assert_eq!(grid_position(SCAN_LEFT_BRACKET, false), None);
    }

    #[test]
    fn labels_follow_the_layout() {
        assert_eq!(pick_label(Some('a'), 1, 0), 'A'); // AZERTY: A where US has Q
        assert_eq!(pick_label(Some('ö'), 2, 9), 'Ö'); // German: Ö where US has ;
        assert_eq!(pick_label(Some(';'), 3, 8), ';');
    }

    #[test]
    fn labels_fall_back_to_us() {
        assert_eq!(pick_label(Some('ض'), 1, 0), 'Q'); // Arabic
        assert_eq!(pick_label(None, 2, 0), 'A');
        assert_eq!(pick_label(Some('&'), 0, 0), '1'); // AZERTY number row still says 1
    }

    #[test]
    fn keyboard_ids_round_trip() {
        for keyboard in Keyboard::ALL {
            assert_eq!(Keyboard::from_id(keyboard.id()), Some(keyboard));
        }
        assert_eq!(Keyboard::from_id(" 60% "), Some(Keyboard::Sixty));
        assert_eq!(Keyboard::from_id("TKL"), Some(Keyboard::Tkl));
        assert_eq!(Keyboard::from_id("tiny"), None);
    }
}
