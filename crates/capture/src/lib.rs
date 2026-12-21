// SPDX-License-Identifier: Apache-2.0

use kakitashi_doc::Rect;
use std::ptr::null_mut;
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub struct Frame {
    pub bounds: Rect,
    /// Top-down physical pixels, BGRA, always opaque.
    pub pixels: Vec<u8>,
}
pub trait CaptureBackend {
    fn capture(&self) -> Option<Frame>;
}
pub struct Gdi;
impl CaptureBackend for Gdi {
    fn capture(&self) -> Option<Frame> {
        unsafe {
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if w <= 0 || h <= 0 {
                return None;
            }
            let mut pixels = Vec::new();
            let len = w as usize * h as usize * 4;
            pixels.try_reserve_exact(len).ok()?;
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(screen);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            let mut data = null_mut();
            let bmp = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
            if !dc.is_null() && !bmp.is_null() && !data.is_null() {
                let old = SelectObject(dc, bmp);
                if !old.is_null()
                    && BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT) != 0
                    && GdiFlush() != 0
                {
                    pixels.extend_from_slice(std::slice::from_raw_parts(data.cast::<u8>(), len));
                }
                SelectObject(dc, old);
            }
            DeleteDC(dc);
            DeleteObject(bmp);
            ReleaseDC(null_mut(), screen);
            if pixels.is_empty() {
                return None;
            }
            for p in pixels.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
            Some(Frame {
                bounds: Rect { x, y, w, h },
                pixels,
            })
        }
    }
}
