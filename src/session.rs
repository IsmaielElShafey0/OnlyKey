//! One aiming session, from tapping Win to the click. Pure logic, so it is unit-tested:
//! `press` returns the effects and the caller carries them out.

use crate::grid::Rect;

pub type Point = (i32, i32);

/// Most keys a code can have; a fifth level would be smaller than a pixel.
pub const MAX_KEYS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// A grid key: move the pointer to that cell and zoom the grid into it.
    Aim(usize, usize),
    /// Click where the pointer is (Space).
    Click,
    /// Press the button here to start a drag, or drop it (Enter).
    Drag,
    /// Undo the last grid key (Backspace).
    Back,
    /// Close the grid and leave the pointer where it is (Esc, Win).
    Close,
    /// Move the pointer by a quarter of a cell, or by 1 px with Shift (arrows).
    Nudge(i32, i32),
    /// Turn the wheel by this many notches; positive is right / up.
    Scroll(i32, i32),
    /// Move the grid to another monitor.
    Screen(ScreenPick),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenPick {
    Next,
    Prev,
    Index(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    MoveTo(Point),
    Click(Button, u32),
    /// Left button down where the pointer is.
    Press,
    /// Left button up at this point.
    Release(Point),
    Scroll(i32, i32),
    Screen(ScreenPick),
    Close,
}

struct Step {
    key: (usize, usize),
    region: Rect,
    cursor: Point,
}

pub struct Session {
    screen: Rect,
    start: Point,
    cursor: Point,
    steps: Vec<Step>,
    drag_from: Option<Point>,
    click_after: usize,
}

impl Session {
    /// `click_after` is the key that clicks by itself; 0 means only Space clicks.
    pub fn new(screen: Rect, cursor: Point, click_after: usize) -> Self {
        Self { screen, start: cursor, cursor, steps: Vec::new(), drag_from: None, click_after }
    }

    /// The area the grid covers right now.
    pub fn region(&self) -> Rect {
        self.steps.last().map_or(self.screen, |step| step.region)
    }

    /// The grid keys typed so far.
    pub fn keys(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.steps.iter().map(|step| step.key)
    }

    pub fn dragging(&self) -> bool {
        self.drag_from.is_some()
    }

    pub fn click_after(&self) -> usize {
        self.click_after
    }

    pub fn press(&mut self, command: Command, mods: Mods) -> Vec<Effect> {
        match command {
            Command::Aim(row, col) => self.aim(row, col, mods),
            Command::Click => self.fire(mods),
            Command::Drag if self.dragging() => self.drop(),
            Command::Drag => self.grab(),
            Command::Back => self.back(),
            Command::Close => self.close(),
            Command::Nudge(dx, dy) => self.nudge(dx, dy, mods.shift),
            Command::Scroll(dx, dy) => vec![Effect::Scroll(dx, dy)],
            Command::Screen(pick) => vec![Effect::Screen(pick)],
        }
    }

    /// Moves the grid to another monitor with the pointer in its centre. A drag keeps going.
    pub fn set_screen(&mut self, screen: Rect) -> Vec<Effect> {
        self.screen = screen;
        self.steps.clear();
        let effects = self.move_to(screen.center());
        self.start = self.cursor;
        effects
    }

    fn aim(&mut self, row: usize, col: usize, mods: Mods) -> Vec<Effect> {
        if self.steps.len() == MAX_KEYS {
            return Vec::new();
        }
        let region = self.region();
        let mut effects = self.move_to(region.cell(row, col).center());
        self.steps.push(Step { key: (row, col), region: region.zoom(row, col), cursor: self.cursor });
        // Alt on the last key only aims, so a drag or a scroll can start from there.
        if self.steps.len() == self.click_after && !mods.alt {
            effects.extend(self.fire(mods));
        }
        effects
    }

    fn fire(&mut self, mods: Mods) -> Vec<Effect> {
        if self.dragging() {
            return self.drop();
        }
        let (button, count) = if mods.shift {
            (Button::Right, 1)
        } else if mods.ctrl {
            (Button::Left, 2)
        } else if mods.alt {
            (Button::Middle, 1)
        } else {
            (Button::Left, 1)
        };
        vec![Effect::Click(button, count), Effect::Close]
    }

    fn grab(&mut self) -> Vec<Effect> {
        self.drag_from = Some(self.cursor);
        self.steps.clear(); // aim the drop point from the whole screen
        vec![Effect::Press]
    }

    fn drop(&mut self) -> Vec<Effect> {
        self.drag_from = None;
        vec![Effect::Release(self.cursor), Effect::Close]
    }

    fn back(&mut self) -> Vec<Effect> {
        if self.steps.pop().is_none() {
            return self.close();
        }
        self.cursor = match self.steps.last() {
            Some(step) => step.cursor,
            None => self.drag_from.unwrap_or(self.start),
        };
        vec![Effect::MoveTo(self.cursor)]
    }

    fn close(&mut self) -> Vec<Effect> {
        match self.drag_from.take() {
            // Cancelling a drag puts the thing back where it was picked up.
            Some(from) => {
                self.cursor = from;
                vec![Effect::MoveTo(from), Effect::Release(from), Effect::Close]
            }
            None => vec![Effect::Close],
        }
    }

    fn nudge(&mut self, dx: i32, dy: i32, fine: bool) -> Vec<Effect> {
        let cell = self.region().cell(0, 0);
        let (step_x, step_y) = if fine { (1.0, 1.0) } else { ((cell.w / 4.0).max(1.0), (cell.h / 4.0).max(1.0)) };
        let x = self.cursor.0 as f64 + 0.5 + dx as f64 * step_x;
        let y = self.cursor.1 as f64 + 0.5 + dy as f64 * step_y;
        self.move_to((x, y))
    }

    fn move_to(&mut self, point: (f64, f64)) -> Vec<Effect> {
        self.cursor = self.screen.pixel(point);
        vec![Effect::MoveTo(self.cursor)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Effect::*;

    const SCREEN: Rect = Rect::new(0.0, 0.0, 1920.0, 1080.0);
    const NONE: Mods = Mods { shift: false, ctrl: false, alt: false };
    const SHIFT: Mods = Mods { shift: true, ctrl: false, alt: false };
    const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false };
    const ALT: Mods = Mods { shift: false, ctrl: false, alt: true };

    fn session() -> Session {
        Session::new(SCREEN, (5, 5), 3)
    }

    #[test]
    fn three_keys_aim_then_click() {
        let mut s = session();
        assert_eq!(s.press(Command::Aim(2, 3), NONE), [MoveTo((672, 675))]); // F
        assert_eq!(s.press(Command::Aim(1, 6), NONE), [MoveTo((744, 641))]); // U
        assert_eq!(s.press(Command::Aim(2, 3), NONE), [MoveTo((726, 649)), Click(Button::Left, 1), Close]); // F
    }

    #[test]
    fn modifiers_on_the_last_key_pick_the_click() {
        let mut s = session();
        s.press(Command::Aim(0, 0), NONE);
        s.press(Command::Aim(0, 0), NONE);
        assert_eq!(s.press(Command::Aim(0, 0), SHIFT)[1..], [Click(Button::Right, 1), Close]);

        let mut s = session();
        s.press(Command::Aim(0, 0), NONE);
        s.press(Command::Aim(0, 0), NONE);
        assert_eq!(s.press(Command::Aim(0, 0), CTRL)[1..], [Click(Button::Left, 2), Close]);
    }

    #[test]
    fn alt_on_the_last_key_only_aims() {
        let mut s = session();
        s.press(Command::Aim(1, 1), NONE);
        s.press(Command::Aim(1, 1), NONE);
        assert_eq!(s.press(Command::Aim(1, 1), ALT).len(), 1);
        assert_eq!(s.keys().count(), 3);
        assert_eq!(s.press(Command::Click, ALT), [Click(Button::Middle, 1), Close]);
    }

    #[test]
    fn space_clicks_early_where_the_pointer_is() {
        let mut s = session();
        assert_eq!(s.press(Command::Click, NONE), [Click(Button::Left, 1), Close]);
        let mut s = session();
        s.press(Command::Aim(3, 9), NONE);
        assert_eq!(s.press(Command::Click, SHIFT), [Click(Button::Right, 1), Close]);
    }

    #[test]
    fn auto_click_can_be_off() {
        let mut s = Session::new(SCREEN, (0, 0), 0);
        for _ in 0..MAX_KEYS {
            assert_eq!(s.press(Command::Aim(2, 5), NONE).len(), 1);
        }
        assert!(s.press(Command::Aim(2, 5), NONE).is_empty()); // depth is capped
    }

    #[test]
    fn backspace_steps_back_and_returns_the_pointer() {
        let mut s = session();
        s.press(Command::Aim(2, 3), NONE);
        s.press(Command::Aim(1, 6), NONE);
        assert_eq!(s.press(Command::Back, NONE), [MoveTo((672, 675))]);
        assert_eq!(s.region(), SCREEN.zoom(2, 3));
        assert_eq!(s.press(Command::Back, NONE), [MoveTo((5, 5))]);
        assert_eq!(s.region(), SCREEN);
        assert_eq!(s.press(Command::Back, NONE), [Close]);
    }

    #[test]
    fn drag_grabs_then_the_last_key_drops() {
        let mut s = session();
        s.press(Command::Aim(0, 0), NONE);
        assert_eq!(s.press(Command::Drag, NONE), [Press]);
        assert!(s.dragging());
        assert_eq!(s.region(), SCREEN); // aim the drop from the whole screen
        s.press(Command::Aim(3, 9), NONE);
        s.press(Command::Aim(3, 9), NONE);
        let drop = s.press(Command::Aim(3, 9), NONE);
        assert!(matches!(drop[..], [MoveTo(p), Release(q), Close] if p == q));
        assert!(!s.dragging());
    }

    #[test]
    fn enter_or_space_drop_early() {
        let mut s = session();
        s.press(Command::Drag, NONE);
        s.press(Command::Aim(1, 1), NONE);
        assert_eq!(s.press(Command::Drag, NONE), [Release((288, 405)), Close]); // centre of W

        let mut s = session();
        s.press(Command::Drag, NONE);
        assert_eq!(s.press(Command::Click, SHIFT), [Release((5, 5)), Close]);
    }

    #[test]
    fn esc_cancels_a_drag_where_it_started() {
        let mut s = session();
        s.press(Command::Aim(0, 0), NONE);
        s.press(Command::Drag, NONE);
        s.press(Command::Aim(3, 9), NONE);
        assert_eq!(s.press(Command::Close, NONE), [MoveTo((96, 135)), Release((96, 135)), Close]);
    }

    #[test]
    fn nudge_moves_a_quarter_cell_or_one_pixel() {
        let mut s = session();
        s.press(Command::Aim(2, 3), NONE); // grid is now 480 x 270, cells 48 x 67.5
        assert_eq!(s.press(Command::Nudge(1, 0), NONE), [MoveTo((684, 675))]);
        assert_eq!(s.press(Command::Nudge(0, -1), NONE), [MoveTo((684, 658))]);
        assert_eq!(s.press(Command::Nudge(-1, 0), SHIFT), [MoveTo((683, 658))]);
    }

    #[test]
    fn pointer_stays_on_the_screen() {
        let mut s = Session::new(SCREEN, (0, 0), 0);
        assert_eq!(s.press(Command::Nudge(-1, -1), NONE), [MoveTo((0, 0))]);
    }

    #[test]
    fn switching_screens_restarts_the_grid_there() {
        let mut s = session();
        s.press(Command::Aim(1, 1), NONE);
        let right = Rect::new(1920.0, 0.0, 2560.0, 1440.0);
        assert_eq!(s.set_screen(right), [MoveTo((3200, 720))]);
        assert_eq!(s.region(), right);
        assert_eq!(s.press(Command::Aim(0, 9), NONE), [MoveTo((4352, 180))]);
    }
}
