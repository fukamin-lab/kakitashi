// SPDX-License-Identifier: Apache-2.0

use crate::wide;
use kakitashi_doc::{Point, Rect, Style};
use kakitashi_render::{BLOCK, Canvas, TextRasterizer, mosaic_grid, stamp_ink};
use std::ptr::{copy_nonoverlapping, null_mut};
use windows_sys::Win32::{
    Foundation::{POINT, SIZE},
    Graphics::Gdi::*,
};

pub struct Font(HFONT);
impl Font {
    pub fn new(px: i32) -> Self {
        Self::face(px, "Yu Gothic UI", 400)
    }
    pub fn semibold(px: i32) -> Self {
        Self::face(px, "Yu Gothic UI Semibold", 600)
    }
    fn face(px: i32, name: &str, weight: i32) -> Self {
        unsafe {
            Self(CreateFontW(
                -px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide(name).as_ptr(),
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
    /// Copy only the requested top-down BGRA crop. No DC crosses threads.
    pub fn luma(&self, r: Rect) -> Option<Vec<u8>> {
        if r.x < 0
            || r.y < 0
            || r.w <= 0
            || r.h <= 0
            || r.x.checked_add(r.w)? > self.w
            || r.y.checked_add(r.h)? > self.h
        {
            return None;
        }
        let mut out = Vec::new();
        out.try_reserve_exact((r.w * r.h) as usize).ok()?;
        // SAFETY: the rectangle is inside this owned DIB and no GDI operations
        // occur while the read-only slices are live.
        unsafe {
            if GdiFlush() == 0 {
                return None;
            }
            for y in r.y..r.y + r.h {
                let start = self.bits.add(((y * self.w + r.x) * 4) as usize);
                let row = std::slice::from_raw_parts(start, (r.w * 4) as usize);
                out.extend(row.as_chunks::<4>().0.iter().map(|p| {
                    ((77 * p[2] as u32 + 150 * p[1] as u32 + 29 * p[0] as u32) >> 8) as u8
                }));
            }
        }
        Some(out)
    }
    pub fn load(&self, data: &[u8]) {
        assert_eq!(data.len(), (self.w * self.h * 4) as usize);
        unsafe {
            GdiFlush();
            copy_nonoverlapping(data.as_ptr(), self.bits, data.len());
        }
    }
    /// Sample the frozen top-down BGRA surface, independent of display transforms.
    pub fn rgb(&self, Point(x, y): Point) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        // SAFETY: size was checked by new, and the pixel is in bounds.
        unsafe {
            if GdiFlush() == 0 {
                return None;
            }
            let p = self.bits.add(((y * self.w + x) * 4) as usize);
            Some([*p.add(2), *p.add(1), *p])
        }
    }
    pub fn pixels(&self) -> Vec<u8> {
        self.try_pixels().expect("GDI readback failed")
    }
    pub(crate) fn try_pixels(&self) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let len = (self.w * self.h * 4) as usize;
        out.try_reserve_exact(len).ok()?;
        unsafe {
            // In particular, do not publish the source after a failed mask blit.
            if GdiFlush() == 0 {
                return None;
            }
            out.extend_from_slice(std::slice::from_raw_parts(self.bits, len));
        }
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 255
        }
        Some(out)
    }
    /// # Safety
    /// The destination must be a valid paint DC on the calling thread.
    pub unsafe fn blit(&self, to: HDC, at: Point, r: Rect) -> bool {
        unsafe { BitBlt(to, at.0, at.1, r.w, r.h, self.dc, r.x, r.y, SRCCOPY) != 0 }
    }
    pub fn copy(&self, from: &Self, at: Point, r: Rect) -> bool {
        unsafe { from.blit(self.dc, at, r) }
    }
    /// Integer scaling keeps every source pixel a solid square.
    pub fn magnify(&self, from: &Self, at: Point, r: Rect, zoom: i32) -> bool {
        unsafe {
            let old = SetStretchBltMode(self.dc, COLORONCOLOR);
            if old == 0 {
                return false;
            }
            let ok = StretchBlt(
                self.dc,
                at.0,
                at.1,
                r.w * zoom,
                r.h * zoom,
                from.dc,
                r.x,
                r.y,
                r.w,
                r.h,
                SRCCOPY,
            ) != 0;
            SetStretchBltMode(self.dc, old as _);
            ok
        }
    }
    /// Build a small opaque source for nearest-neighbor StretchBlt, once per session.
    pub fn mosaic_source(&self) -> Option<Self> {
        let grid = Self::new((self.w + BLOCK - 1) / BLOCK, (self.h + BLOCK - 1) / BLOCK)?;
        // The source is an owned top-down DIB. Finish queued GDI work before
        // reading its pixels, and never carry a borrowed slice across a GDI call.
        let data = unsafe {
            if GdiFlush() == 0 {
                return None;
            }
            let pixels = std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize);
            mosaic_grid(pixels, self.w as usize, self.h as usize)
        };
        grid.load(&data);
        Some(grid)
    }
    /// Draw using canvas coordinates within a destination clip (also for cropped output).
    pub fn draw_region(&self, clip: Rect, origin: Point, draw: impl FnOnce() -> bool) -> bool {
        unsafe {
            let saved = SaveDC(self.dc);
            if saved == 0 {
                return false;
            }
            let ok = IntersectClipRect(self.dc, clip.x, clip.y, clip.x + clip.w, clip.y + clip.h)
                != 0
                && SetViewportOrgEx(self.dc, -origin.0, -origin.1, null_mut()) != 0;
            let drawn = ok && draw();
            RestoreDC(self.dc, saved);
            drawn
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
    fn mosaic(&self, grid: &Self, r: Rect) -> bool {
        // Use the same full tiles even for a clipped crop or a thin dirty strip.
        unsafe {
            let saved = SaveDC(self.dc);
            if saved == 0 {
                return false;
            }
            let region = IntersectClipRect(self.dc, r.x, r.y, r.x + r.w, r.y + r.h);
            let x = r.x / BLOCK;
            let y = r.y / BLOCK;
            let w = (r.x + r.w + BLOCK - 1) / BLOCK - x;
            let h = (r.y + r.h + BLOCK - 1) / BLOCK - y;
            let ok = region == NULLREGION
                || (region != 0
                    && SetStretchBltMode(self.dc, COLORONCOLOR) != 0
                    && StretchBlt(
                        self.dc,
                        x * BLOCK,
                        y * BLOCK,
                        w * BLOCK,
                        h * BLOCK,
                        grid.dc,
                        x,
                        y,
                        w,
                        h,
                        SRCCOPY,
                    ) != 0);
            RestoreDC(self.dc, saved);
            ok
        }
    }

    fn stamp(&self, Point(x, y): Point, number: usize, style: Style) {
        let radius = style.stamp_radius(number);
        unsafe {
            let brush = SelectObject(self.dc, GetStockObject(DC_BRUSH));
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            SetDCBrushColor(self.dc, style.color);
            Ellipse(
                self.dc,
                x - radius,
                y - radius,
                x + radius + 1,
                y + radius + 1,
            );
            SelectObject(self.dc, pen);
            SelectObject(self.dc, brush);
        }
        let digits = number.to_string();
        let mut px = 18 + style.width;
        loop {
            let font = Font::new(px);
            let Point(w, h) = self.measure(&font, &digits);
            if w <= 2 * radius - 8 || px <= 10 {
                self.label(
                    Point(x - w / 2, y - h / 2),
                    &font,
                    stamp_ink(style.color),
                    &digits,
                );
                break;
            }
            px -= 2;
        }
    }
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
