//! Thin GDI drawing helpers shared by the overlay and the tray icon.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush,
    DeleteDC, DeleteObject, FillRect, GdiFlush, GetTextExtentPoint32W, LineTo, MoveToEx, RoundRect, SelectObject,
    SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, PS_SOLID, TRANSPARENT,
};

use crate::win::{rgb, wide};

pub const ACCENT: u32 = rgb(250, 204, 21);
pub const DRAG: u32 = rgb(56, 189, 248);
/// Dark, but never pure black: the overlay treats pure black as see-through.
pub const INK: u32 = rgb(24, 24, 27);
pub const PAPER: u32 = rgb(228, 228, 231);

pub struct Painter(pub HDC);

impl Painter {
    pub unsafe fn fill(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let brush = CreateSolidBrush(color);
        FillRect(self.0, &RECT { left: x, top: y, right: x + w, bottom: y + h }, brush);
        DeleteObject(brush);
    }

    pub unsafe fn line(&self, (x0, y0): (i32, i32), (x1, y1): (i32, i32), width: i32, color: u32) {
        let pen = CreatePen(PS_SOLID, width, color);
        let old = SelectObject(self.0, pen);
        MoveToEx(self.0, x0, y0, null_mut());
        LineTo(self.0, x1, y1);
        SelectObject(self.0, old);
        DeleteObject(pen);
    }

    pub unsafe fn rounded(&self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        let brush = CreateSolidBrush(color);
        let pen = CreatePen(PS_SOLID, 1, color);
        let old_brush = SelectObject(self.0, brush);
        let old_pen = SelectObject(self.0, pen);
        RoundRect(self.0, x, y, x + w, y + h, radius, radius);
        SelectObject(self.0, old_brush);
        SelectObject(self.0, old_pen);
        DeleteObject(brush);
        DeleteObject(pen);
    }

    /// Selects a Segoe UI font of `px` pixels until the returned guard drops.
    pub unsafe fn font(&self, px: i32, weight: u32) -> Font {
        let face = wide("Segoe UI");
        let font = CreateFontW(
            -px,
            0,
            0,
            0,
            weight as _,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            OUT_DEFAULT_PRECIS as _,
            CLIP_DEFAULT_PRECIS as _,
            ANTIALIASED_QUALITY as _,
            DEFAULT_PITCH as _,
            face.as_ptr(),
        );
        SetBkMode(self.0, TRANSPARENT as _);
        Font { dc: self.0, font, old: SelectObject(self.0, font) }
    }

    pub unsafe fn measure(&self, text: &str) -> (i32, i32) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(self.0, text.as_ptr(), text.len() as i32, &mut size);
        (size.cx, size.cy)
    }

    pub unsafe fn text(&self, x: i32, y: i32, text: &str, color: u32) {
        let text: Vec<u16> = text.encode_utf16().collect();
        SetTextColor(self.0, color);
        TextOutW(self.0, x, y, text.as_ptr(), text.len() as i32);
    }
}

/// An off-screen bitmap with its own memory DC, freed on drop.
pub struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
    /// Pixel memory, for `dib` surfaces only.
    bits: *mut u32,
}

impl Surface {
    /// A bitmap in the same format as `like`.
    pub unsafe fn compatible(like: HDC, w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(like);
        let bitmap = CreateCompatibleBitmap(like, w.max(1), h.max(1));
        Self { dc, bitmap, old: SelectObject(dc, bitmap), w, h, bits: null_mut() }
    }

    /// A 32-bit bitmap whose pixels can be read and written.
    pub unsafe fn dib(w: i32, h: i32) -> Self {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w.max(1),
            biHeight: -h.max(1), // rows from the top
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB as _,
            ..std::mem::zeroed()
        };
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        Self { dc, bitmap, old: SelectObject(dc, bitmap), w, h, bits: bits.cast() }
    }

    /// The pixels of a `dib` surface as 0x00RRGGBB, row by row from the top.
    pub unsafe fn pixels(&mut self) -> &mut [u32] {
        GdiFlush(); // finish pending drawing first
        if self.bits.is_null() {
            return &mut [];
        }
        std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// A font selected into a DC for as long as it lives.
pub struct Font {
    dc: HDC,
    font: HFONT,
    old: HGDIOBJ,
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.font);
        }
    }
}
