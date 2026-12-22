// SPDX-License-Identifier: Apache-2.0

use crate::wide;
use kakitashi_doc::{Point, Rect, Style};
use kakitashi_render::{Canvas, TextRasterizer};
use std::ptr::{copy_nonoverlapping, null_mut};
use windows_sys::Win32::{
    Foundation::{POINT, SIZE},
    Graphics::Gdi::*,
};

pub struct Font(HFONT);
impl Font {
    pub fn new(px: i32) -> Self {
        unsafe {
            Self(CreateFontW(
                -px,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide("Yu Gothic UI").as_ptr(),
            ))
        }
    }
    pub fn handle(&self) -> HFONT {
        self.0
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}

/// Memory DC with an owned, top-down 32-bit DIB. No borrowed pixel slices
/// escape across GDI operations.
pub struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bmp);
        }
    }
}
impl Surface {
    pub fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 || (w as i64 * h as i64) > i32::MAX as i64 / 4 {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let s = Self {
                dc,
                bmp,
                bits: bits.cast(),
                w,
                h,
            };
            if dc.is_null() || bmp.is_null() || bits.is_null() || SelectObject(dc, bmp).is_null() {
                return None;
            }
            SetBkMode(dc, TRANSPARENT as _);
            Some(s)
        }
    }
    pub fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    pub fn load(&self, data: &[u8]) {
        assert_eq!(data.len(), (self.w * self.h * 4) as usize);
        unsafe {
            GdiFlush();
            copy_nonoverlapping(data.as_ptr(), self.bits, data.len());
        }
    }
    pub fn pixels(&self) -> Vec<u8> {
        let mut out = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize).to_vec()
        };
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 255
        }
        out
    }
    /// # Safety
    /// The destination must be a valid paint DC on the calling thread.
    pub unsafe fn blit(&self, to: HDC, at: Point, r: Rect) -> bool {
        unsafe { BitBlt(to, at.0, at.1, r.w, r.h, self.dc, r.x, r.y, SRCCOPY) != 0 }
    }
    pub fn copy(&self, from: &Self, at: Point, r: Rect) -> bool {
        unsafe { from.blit(self.dc, at, r) }
    }
    /// Draw using canvas coordinates within a destination clip (also for cropped output).
    pub fn draw_region(&self, clip: Rect, origin: Point, draw: impl FnOnce()) -> bool {
        unsafe {
            let saved = SaveDC(self.dc);
            if saved == 0 {
                return false;
            }
            let ok = IntersectClipRect(self.dc, clip.x, clip.y, clip.x + clip.w, clip.y + clip.h)
                != 0
                && SetViewportOrgEx(self.dc, -origin.0, -origin.1, null_mut()) != 0;
            if ok {
                draw();
            }
            RestoreDC(self.dc, saved);
            ok
        }
    }
    pub fn fill(&self, r: Rect, color: u32) {
        unsafe {
            let brush = GetStockObject(DC_BRUSH);
            let old = SelectObject(self.dc, brush);
            SetDCBrushColor(self.dc, color);
            PatBlt(self.dc, r.x, r.y, r.w, r.h, PATCOPY);
            SelectObject(self.dc, old);
        }
    }
    pub fn measure(&self, font: &Font, body: &str) -> Point {
        unsafe {
            let old = SelectObject(self.dc, font.0);
            let mut tm = TEXTMETRICW::default();
            GetTextMetricsW(self.dc, &mut tm);
            let mut size = Point(1, 0);
            for line in body.split('\n') {
                let wide = wide(line);
                let mut extent = SIZE::default();
                GetTextExtentPoint32W(self.dc, wide.as_ptr(), (wide.len() - 1) as i32, &mut extent);
                size.0 = size.0.max(extent.cx);
                size.1 += tm.tmHeight;
            }
            SelectObject(self.dc, old);
            size
        }
    }
    pub fn label(&self, p: Point, font: &Font, color: u32, body: &str) {
        unsafe {
            let old = SelectObject(self.dc, font.0);
            SetTextColor(self.dc, color);
            let mut tm = TEXTMETRICW::default();
            GetTextMetricsW(self.dc, &mut tm);
            let mut y = p.1;
            for line in body.split('\n') {
                let s = wide(line);
                TextOutW(self.dc, p.0, y, s.as_ptr(), (s.len() - 1) as i32);
                y += tm.tmHeight;
            }
            SelectObject(self.dc, old);
        }
    }
}
impl TextRasterizer for Surface {
    fn text(&self, p: Point, s: Style, body: &str) {
        self.label(p, &Font::new(s.font_px()), s.color, body)
    }
}
impl Canvas for Surface {
    fn stroke(&self, points: &[Point], style: Style) {
        let pts: Vec<_> = points.iter().map(|p| POINT { x: p.0, y: p.1 }).collect();
        unsafe {
            let pen = CreatePen(PS_SOLID, style.width, style.color);
            let old = SelectObject(self.dc, pen);
            Polyline(self.dc, pts.as_ptr(), pts.len() as i32);
            SelectObject(self.dc, old);
            DeleteObject(pen);
        }
    }
}
