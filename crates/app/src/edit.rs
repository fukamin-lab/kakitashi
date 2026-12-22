// SPDX-License-Identifier: Apache-2.0

use kakitashi_doc::{Point, Rect, Style};
use kakitashi_platform::{
    gfx::{Font, Surface},
    wide,
};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::*,
        Input::{Ime::*, KeyboardAndMouse::*},
        WindowsAndMessaging::*,
    },
};

pub struct Edit {
    pub hwnd: HWND,
    pub font: Font,
    pub origin: Point,
    pub index: Option<usize>,
    pub style: Style,
    area: Rect,
}
impl Edit {
    pub fn start(
        parent: HWND,
        area: Rect,
        index: Option<usize>,
        origin: Point,
        style: Style,
        body: &str,
        surface: &Surface,
    ) -> Option<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                null(),
                WS_CHILD | (ES_MULTILINE | ES_WANTRETURN | ES_AUTOHSCROLL | ES_AUTOVSCROLL) as u32,
                0,
                0,
                1,
                1,
                parent,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let font = Font::new(style.font_px());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, style.color as isize);
            SendMessageW(hwnd, WM_SETFONT, font.handle() as usize, 0);
            SendMessageW(
                hwnd,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as _,
                0,
            );
            SendMessageW(hwnd, EM_SETLIMITTEXT, 8192, 0);
            ImmAssociateContextEx(hwnd, null_mut(), IACE_DEFAULT);
            SetWindowTextW(hwnd, wide(&body.replace('\n', "\r\n")).as_ptr());
            let edit = Self {
                hwnd,
                font,
                origin,
                index,
                style,
                area,
            };
            edit.resize(surface);
            ShowWindow(hwnd, SW_SHOW);
            if IsWindowVisible(parent) != 0 {
                SetFocus(hwnd);
            }
            SendMessageW(hwnd, EM_SETSEL, 0, -1);
            Some(edit)
        }
    }
    pub fn resize(&self, s: &Surface) {
        let Point(w, h) = s.measure(&self.font, &self.body());
        let a = self.area;
        // Origins are fixed on the virtual canvas, even for partially cropped text.
        let Point(x, y) = a.clamp(self.origin);
        let width = (w + 32).max(160).min(a.x + a.w - x);
        let height = (h + 6).max(32).min(a.y + a.h - y);
        unsafe {
            MoveWindow(self.hwnd, x, y, width, height, 1);
        }
    }
    pub fn body(&self) -> String {
        unsafe {
            let mut data = vec![0; GetWindowTextLengthW(self.hwnd) as usize + 1];
            let n = GetWindowTextW(self.hwnd, data.as_mut_ptr(), data.len() as i32);
            String::from_utf16_lossy(&data[..n as usize]).replace("\r\n", "\n")
        }
    }
    pub fn composing(&self) -> bool {
        unsafe {
            let ctx = ImmGetContext(self.hwnd);
            if ctx.is_null() {
                return false;
            }
            let active = ImmGetCompositionStringW(ctx, GCS_COMPSTR, null_mut(), 0) > 0;
            ImmReleaseContext(self.hwnd, ctx);
            active
        }
    }
}
impl Drop for Edit {
    fn drop(&mut self) {
        unsafe {
            let parent = GetParent(self.hwnd);
            DestroyWindow(self.hwnd);
            if IsWindowVisible(parent) != 0 {
                SetFocus(parent);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_multiline_roundtrip_in_hidden_parent() {
        unsafe {
            let parent = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                600,
                200,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!parent.is_null());
            let surface = Surface::new(600, 200).unwrap();
            let body = "日本語の再編集\nsecond line";
            let e = Edit::start(
                parent,
                Rect {
                    x: 0,
                    y: 0,
                    w: 600,
                    h: 200,
                },
                Some(0),
                Point(4, 5),
                Style {
                    color: 0x3349f4,
                    width: 2,
                },
                body,
                &surface,
            )
            .unwrap();
            assert_eq!(IsWindowVisible(e.hwnd), 0);
            assert_eq!(e.body(), body);
            assert_eq!(SendMessageW(e.hwnd, EM_GETLINECOUNT, 0, 0), 2);
            SetWindowTextW(e.hwnd, wide("変更").as_ptr());
            e.resize(&surface);
            assert_eq!(e.body(), "変更");
            let child = e.hwnd;
            drop(e);
            assert_eq!(IsWindow(child), 0);
            DestroyWindow(parent);
        }
    }
}
