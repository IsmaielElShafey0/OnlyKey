//! Screen geometry for the key grid. Pure math (no Win32), so it is unit-tested.

/// The grid is the 4 x 10 touch-typing block: 1-0, Q-P, A-;, Z-/.
pub const ROWS: usize = 4;
pub const COLS: usize = 10;

#[cfg(test)]
const EPSILON: f64 = 1e-6;

/// A rectangle in physical screen pixels. `f64` keeps deep zoom levels exact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    #[cfg(test)]
    pub fn contains(&self, other: &Rect) -> bool {
        other.x >= self.x - EPSILON
            && other.y >= self.y - EPSILON
            && other.right() <= self.right() + EPSILON
            && other.bottom() <= self.bottom() + EPSILON
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }

    /// The key cell at `row`, `col`.
    pub fn cell(&self, row: usize, col: usize) -> Rect {
        let w = self.w / COLS as f64;
        let h = self.h / ROWS as f64;
        Rect::new(self.x + col as f64 * w, self.y + row as f64 * h, w, h)
    }

    /// The area the grid covers after picking the cell at `row`, `col`: the same shape as
    /// `self`, exactly as tall as the cell, centred on it and kept inside `self`.
    ///
    /// Keeping the shape makes every level look like the first one and shrinks the area
    /// 4x per key in both directions. The new area is wider than the cell, so it always
    /// contains the whole cell.
    pub fn zoom(&self, row: usize, col: usize) -> Rect {
        let cell = self.cell(row, col);
        let h = cell.h;
        let w = self.w * h / self.h;
        let (cx, cy) = cell.center();
        let x = (cx - w / 2.0).clamp(self.x, self.right() - w);
        let y = (cy - h / 2.0).clamp(self.y, self.bottom() - h);
        Rect::new(x, y, w, h)
    }

    /// The whole pixel containing `point`, kept inside this rectangle.
    pub fn pixel(&self, (x, y): (f64, f64)) -> (i32, i32) {
        let x = x.clamp(self.x, self.right() - 1.0).floor();
        let y = y.clamp(self.y, self.bottom() - 1.0).floor();
        (x as i32, y as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0.0, 0.0, 1920.0, 1080.0);

    #[test]
    fn cells_tile_the_region() {
        assert_eq!(SCREEN.cell(0, 0), Rect::new(0.0, 0.0, 192.0, 270.0));
        assert_eq!(SCREEN.cell(3, 9), Rect::new(1728.0, 810.0, 192.0, 270.0));
    }

    #[test]
    fn zoom_keeps_the_shape_and_centres_on_the_cell() {
        // The T cell spans x 768..960, y 270..540.
        assert_eq!(SCREEN.zoom(1, 4), Rect::new(624.0, 270.0, 480.0, 270.0));
    }

    #[test]
    fn zoom_stays_inside_at_the_edges() {
        assert_eq!(SCREEN.zoom(0, 0), Rect::new(0.0, 0.0, 480.0, 270.0));
        assert_eq!(SCREEN.zoom(3, 9), Rect::new(1440.0, 810.0, 480.0, 270.0));
    }

    #[test]
    fn every_zoom_contains_its_cell_on_any_monitor() {
        let monitors = [
            SCREEN,
            Rect::new(-1080.0, -400.0, 1080.0, 1920.0), // portrait, left of and above primary
            Rect::new(1920.0, 0.0, 3440.0, 1440.0),     // ultrawide
        ];
        for monitor in monitors {
            let mut region = monitor;
            for depth in 0..4 {
                for row in 0..ROWS {
                    for col in 0..COLS {
                        let zoomed = region.zoom(row, col);
                        assert!(zoomed.contains(&region.cell(row, col)));
                        assert!(region.contains(&zoomed));
                    }
                }
                region = region.zoom(depth % ROWS, depth * 3 % COLS);
            }
        }
    }

    #[test]
    fn three_keys_reach_twelve_by_seventeen_pixels_on_1080p() {
        let cell = SCREEN.zoom(2, 3).zoom(1, 6).cell(0, 0);
        assert!((cell.w - 12.0).abs() < EPSILON);
        assert!((cell.h - 16.875).abs() < EPSILON);
    }

    #[test]
    fn pixel_rounds_down_and_stays_inside() {
        assert_eq!(SCREEN.pixel((96.0, 135.0)), (96, 135));
        assert_eq!(SCREEN.pixel((-5.0, 2000.0)), (0, 1079));
    }
}
