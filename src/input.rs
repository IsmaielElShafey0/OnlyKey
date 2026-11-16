//! The mouse pointer and synthetic mouse / keyboard input.

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    MOUSE_EVENT_FLAGS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::session::{Button, Point};

/// Marks the events we inject, so our own keyboard hook lets them through untouched.
pub const TAG: usize = 0x4F4E_4B59; // "ONKY"

/// An unassigned virtual key. Pressing it while Win is down stops the Start menu opening.
const VK_MASK: u16 = 0xE8;

const WHEEL_NOTCH: i32 = 120;

pub fn cursor() -> Point {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn set_cursor((x, y): Point) {
    unsafe { SetCursorPos(x, y) };
}

pub fn click(button: Button, count: u32) {
    let (down, up) = button_flags(button);
    let inputs: Vec<INPUT> = (0..count).flat_map(|_| [mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]).collect();
    send(&inputs);
}

pub fn press_left() {
    send(&[mouse(button_flags(Button::Left).0, 0, 0, 0)]);
}

/// Moves with real mouse input (not `SetCursorPos`) so the app sees the drag happen.
pub fn drag_to(p: Point) {
    send(&[move_input(p)]);
}

pub fn release_left(p: Point) {
    // A last 1 px wiggle makes the drop target register the final spot before the release.
    send(&[move_input((p.0 - 1, p.1)), move_input(p), mouse(button_flags(Button::Left).1, 0, 0, 0)]);
}

/// Turns the wheel under the pointer; positive is right / up.
pub fn scroll(dx: i32, dy: i32) {
    let mut inputs = Vec::new();
    if dy != 0 {
        inputs.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, dy * WHEEL_NOTCH));
    }
    if dx != 0 {
        inputs.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx * WHEEL_NOTCH));
    }
    send(&inputs);
}

/// Releases a Win key that was tapped alone, with a dummy key in between so Windows
/// doesn't open the Start menu for it.
pub fn suppress_start_menu(win_vk: u16) {
    send(&[key(VK_MASK, 0), key(VK_MASK, KEYEVENTF_KEYUP), key(win_vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)]);
}

/// Button flags, honouring "switch primary and secondary buttons".
fn button_flags(button: Button) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    match button {
        Button::Left if swapped => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Right if swapped => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

/// An absolute move to `p`, in the 0..65535 coordinates of the whole virtual desktop.
fn move_input((x, y): Point) -> INPUT {
    let metric = |index| unsafe { GetSystemMetrics(index) } as i64;
    let normalize = |value: i32, origin: i64, size: i64| ((value as i64 - origin) * 65536 + size - 1) / size.max(1);
    let nx = normalize(x, metric(SM_XVIRTUALSCREEN), metric(SM_CXVIRTUALSCREEN));
    let ny = normalize(y, metric(SM_YVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN));
    mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, nx as i32, ny as i32, 0)
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    let mi = MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: TAG };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}

fn key(vk: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    let ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: TAG };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    }
}
