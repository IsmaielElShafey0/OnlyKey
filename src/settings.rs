//! Settings file (%APPDATA%\OnlyKey\settings.ini) and the "Start with Windows" switch.

use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

use crate::layout::Keyboard;
use crate::session::MAX_KEYS;
use crate::win::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "OnlyKey";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub keyboard: Keyboard,
    /// Click by itself on key number `click_after`, so no Space is needed.
    pub auto_click: bool,
    pub click_after: usize,
    /// The first-run tip has been shown.
    pub welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { keyboard: Keyboard::Tkl, auto_click: true, click_after: 3, welcomed: false }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let line = line.split([';', '#']).next().unwrap_or_default();
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "keyboard" => settings.keyboard = Keyboard::from_id(value).unwrap_or(settings.keyboard),
                "auto_click" => settings.auto_click = parse_bool(value).unwrap_or(settings.auto_click),
                "click_after" => {
                    if let Ok(n @ 1..=MAX_KEYS) = value.parse::<usize>() {
                        settings.click_after = n;
                    }
                }
                "welcomed" => settings.welcomed = parse_bool(value).unwrap_or(settings.welcomed),
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(self) -> String {
        format!(
            "; OnlyKey settings. Restart OnlyKey after editing this file by hand.\r\n\
             ; keyboard: 60, tkl or full\r\n\
             keyboard = {}\r\n\
             ; auto_click: click by itself on key number click_after (1-{MAX_KEYS}); otherwise press Space\r\n\
             auto_click = {}\r\n\
             click_after = {}\r\n\
             welcomed = {}\r\n",
            self.keyboard.id(),
            self.auto_click,
            self.click_after,
            self.welcomed,
        )
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("OnlyKey").join("settings.ini"))
}

pub fn load() -> Settings {
    path().and_then(|p| fs::read_to_string(p).ok()).map(|text| Settings::parse(&text)).unwrap_or_default()
}

pub fn save(settings: &Settings) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, settings.to_text());
}

pub fn autostart() -> bool {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut size = 0u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size)
    };
    result == ERROR_SUCCESS
}

/// Adds or removes OnlyKey (this exe, wherever it is now) from the per-user Run key.
pub fn set_autostart(on: bool) {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        if !on {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr());
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let command = wide(&format!("\"{}\"", exe.display()));
        let bytes = (command.len() * size_of::<u16>()) as u32;
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, command.as_ptr().cast(), bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
    }

    #[test]
    fn reads_values_and_skips_junk() {
        let text = "; comment\nkeyboard = 60%  ; trailing comment\nauto_click=no\nclick_after = 2\nnonsense\ncolor = red\n";
        let settings = Settings::parse(text);
        assert_eq!(settings.keyboard, Keyboard::Sixty);
        assert!(!settings.auto_click);
        assert_eq!(settings.click_after, 2);
    }

    #[test]
    fn bad_values_keep_defaults() {
        let settings = Settings::parse("keyboard = tiny\nclick_after = 9\nauto_click = maybe\n");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn round_trips() {
        let settings = Settings { keyboard: Keyboard::Full, auto_click: false, click_after: 4, welcomed: true };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }
}
