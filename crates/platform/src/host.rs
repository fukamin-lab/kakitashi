// SPDX-License-Identifier: Apache-2.0

use crate::{
    gfx::{Font, Surface},
    wide,
};
use kakitashi_doc::{Point, Rect};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{
        HiDpi::*,
        Input::{Ime::*, KeyboardAndMouse::*},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

pub const TRAY: u32 = WM_APP + 1;
pub const CANCEL: u32 = WM_APP + 2;
pub const TRAY_EVENT: u32 = TRAY + 20;
pub const RESTART: u32 = WM_APP + 4;
pub const RESIZE_EDIT: u32 = WM_APP + 5;
pub const ACTIVATION: u32 = WM_APP + 6;
pub const INTERRUPT: u32 = WM_APP + 7;
pub const PAUSED_ESCAPE: i32 = 3;
pub const HIDE_NOTICE: usize = 4;
pub const RESUME_DRAFT: i32 = 5;
pub const RESIDENT_BUILD: &str = "Kakitashi.Resident.Build";

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Surface;
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                if !p.is_null() {
                    let r = ps.rcPaint;
                    (*p).blit(
                        dc,
                        Point(r.left, r.top),
                        Rect {
                            x: r.left,
                            y: r.top,
                            w: r.right - r.left,
                            h: r.bottom - r.top,
                        },
                    );
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            // The overlay selects a cursor per handle on WM_MOUSEMOVE. Prevent
            // DefWindowProc from restoring the class crosshair before each move.
            WM_SETCURSOR
                if w == hwnd as usize
                    && l as u16 == HTCLIENT as u16
                    && GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 =>
            {
                return 1;
            }
            WM_CTLCOLOREDIT => {
                let dc = w as HDC;
                let color = GetWindowLongPtrW(l as HWND, GWLP_USERDATA) as u32;
                let brightness = 3 * (color & 255) + 6 * ((color >> 8) & 255) + (color >> 16);
                let bg = if brightness > 1200 {
                    0x221a14
                } else {
                    0xffffff
                };
                SetTextColor(dc, color);
                SetBkColor(dc, bg);
                SetDCBrushColor(dc, bg);
                return GetStockObject(DC_BRUSH) as isize;
            }
            WM_CLOSE => {
                PostMessageW(hwnd, CANCEL, WM_CLOSE as _, 0);
                return 0;
            }
            WM_ACTIVATEAPP if IsWindowVisible(hwnd) != 0 => {
                PostMessageW(hwnd, ACTIVATION, w, 0);
            }
            WM_MOUSEACTIVATE if GetForegroundWindow() != hwnd => {
                // Synchronous, before activation. Remember the cause even if
                // GetMessage next returns a timer instead of ACTIVATION.
                SetWindowLongPtrW(hwnd, 0, 1);
                // The activating click must not start a selection or a stroke.
                return MA_ACTIVATEANDEAT as _;
            }
            WM_CANCELMODE | WM_CAPTURECHANGED => {
                PostMessageW(hwnd, INTERRUPT, 0, 0);
            }
            WM_DISPLAYCHANGE => {
                PostMessageW(hwnd, CANCEL, WM_DISPLAYCHANGE as _, 0);
            }
            WM_COMMAND if w >> 16 == EN_CHANGE as usize => {
                PostMessageW(hwnd, RESIZE_EDIT, 0, l);
            }
            TRAY => {
                PostMessageW(hwnd, TRAY_EVENT, w, l);
                return 0;
            }
            _ if msg >= 0xc000
                && msg == RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) =>
            {
                PostMessageW(hwnd, RESTART, 0, 0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct WindowState {
    pub visible: bool,
    pub minimized: bool,
    pub foreground: bool,
    pub escape_registered: bool,
}
impl WindowState {
    pub fn ready(self) -> bool {
        self.visible && !self.minimized && self.foreground
    }
}

// Foreground handles are short-lived comparisons only, never log their values.
pub struct ShowResult {
    pub before: HWND,
    pub positioned: bool,
    pub before_request: HWND,
    pub requested: bool,
    pub after: HWND,
}

#[derive(Clone, Copy)]
pub enum PauseReason {
    QrOpened,
    LostFocus,
    ReturnFailed,
    CopyFailed,
    MessageFailed,
}

impl PauseReason {
    fn message(self, escape_registered: bool) -> &'static str {
        use PauseReason::*;
        match (self, escape_registered) {
            (LostFocus | QrOpened, true) => {
                "下書きを保持。起動キーかトレイの「下書きを再開」で復帰。Esc で破棄"
            }
            (LostFocus | QrOpened, false) => {
                "下書きを保持。起動キーかトレイで再開。Esc は競合中です"
            }
            (ReturnFailed, true) => "前面に戻れません。下書きは保持中。起動キーかトレイで再試行",
            (ReturnFailed, false) => {
                "復帰できません。下書きは保持中。トレイで再試行。Esc は競合中です"
            }
            (CopyFailed, true) => {
                "コピーに失敗。下書きを保持。起動キーかトレイで再開し、再コピーできます"
            }
            (CopyFailed, false) => {
                "コピー失敗。下書きを保持。起動キーかトレイで再開。Esc は競合中です"
            }
            (MessageFailed, _) => {
                "入力処理が中断しました。下書きを保持。起動キーかトレイで再開してください"
            }
        }
    }
}

// Measure and draw using the same font and GDI metrics, including on mixed-DPI desktops.
pub fn notice_image(text: &str, available: i32, dpi: i32) -> Option<Surface> {
    let d = |n: i32| ((n * dpi + 48) / 96).max(1);
    let pad = d(16);
    let font = Font::new(d(14));
    let metrics = Surface::new(1, 1)?;
    let measure = |s: &str| metrics.measure(&font, s).0;
    let lines = wrap_notice(text, available - 2 * pad, measure);
    let width = lines.iter().map(|s| measure(s)).max()? + 2 * pad;
    let glyph_height = metrics.measure(&font, text).1;
    let step = d(20).max(glyph_height);
    let height = 2 * pad + step * lines.len() as i32;
    let v = Surface::new(width, height)?;
    let edge = d(1);
    v.fill(
        Rect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        },
        0x907c6b,
    );
    v.fill(
        Rect {
            x: edge,
            y: edge,
            w: width - 2 * edge,
            h: height - 2 * edge,
        },
        0x30241b,
    );
    for (i, line) in lines.iter().enumerate() {
        v.label(
            Point(
                (width - measure(line)) / 2,
                pad + i as i32 * step + (step - glyph_height) / 2,
            ),
            &font,
            0xffffff,
            line,
        );
    }
    Some(v)
}

fn wrap_notice(text: &str, limit: i32, measure: impl Fn(&str) -> i32) -> Vec<&str> {
    if measure(text) <= limit {
        return vec![text];
    }
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        if i > start && measure(&text[start..i + ch.len_utf8()]) > limit {
            lines.push(&text[start..i]);
            start = i;
        }
    }
    lines.push(&text[start..]);
    lines
}

#[cfg(test)]
#[test]
fn retention_and_failure_notices_keep_every_character_with_padding() {
    use PauseReason::*;
    for reason in [CopyFailed, LostFocus, ReturnFailed, MessageFailed] {
        for registered in [false, true] {
            let text = reason.message(registered);
            for (available, dpi) in [(1920, 120), (480, 192), (320, 96)] {
                let image = notice_image(text, available, dpi).unwrap();
                let (w, h) = image.size();
                let pad = 16 * dpi / 96;
                let font = Font::new((14 * dpi + 48) / 96);
                let measure = |s: &str| image.measure(&font, s).0;
                let lines = wrap_notice(text, available - 2 * pad, measure);
                assert_eq!(lines.concat(), text);
                assert!(w <= available && lines.iter().all(|s| measure(s) + 2 * pad <= w));
                assert!(h >= 2 * pad + lines.len() as i32 * image.measure(&font, text).1);
                assert_eq!(lines.len() == 1, available == 1920);
            }
        }
    }
}

pub struct Host {
    pub owner: HWND,
    pub overlay: HWND,
    pub saving: bool,
    mutex: HANDLE,
    icon: HICON,
    notice: HWND,
    notice_view: Option<Box<Surface>>,
    escape_registered: bool,
}
impl Host {
    pub fn start(build: usize) -> Result<Option<Self>, &'static str> {
        unsafe {
            let mutex = CreateMutexW(null(), 0, wide("Local\\Kakitashi.Region").as_ptr());
            if mutex.is_null() {
                return Err("二重起動の確認に失敗しました。");
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(mutex);
                return Ok(None);
            }
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = wide("Kakitashi.Region");
            let module = GetModuleHandleW(null());
            // Resource 1 in crates/app/app.rc. The class icon is shared by Windows.
            let resource = std::ptr::without_provenance::<u16>(1);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                cbWndExtra: size_of::<isize>() as i32, // WM_MOUSEACTIVATE marker
                hInstance: module,
                hIcon: LoadIconW(module, resource),
                lpszClassName: class.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                style: CS_DBLCLKS,
                ..Default::default()
            };
            if wc.hIcon.is_null() || RegisterClassW(&wc) == 0 {
                CloseHandle(mutex);
                return Err("ウィンドウを登録できません。");
            }
            let create = |ex| {
                CreateWindowExW(
                    ex,
                    class.as_ptr(),
                    wide("Kakitashi").as_ptr(),
                    WS_POPUP | WS_CLIPCHILDREN,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    module,
                    null(),
                )
            };
            let owner = create(WS_EX_TOOLWINDOW);
            // Publish the build before the pair of windows can be mistaken for
            // a pre-handover release by a simultaneous scheduled/manual start.
            if owner.is_null() {
                CloseHandle(mutex);
                return Err("常駐ウィンドウを作成できません。");
            }
            if SetPropW(
                owner,
                wide(RESIDENT_BUILD).as_ptr(),
                std::ptr::without_provenance_mut(build),
            ) == 0
            {
                DestroyWindow(owner);
                CloseHandle(mutex);
                return Err("常駐版の識別に失敗しました。");
            }
            // Keep a return target in Alt+Tab while another app is in front.
            let overlay = create(WS_EX_APPWINDOW | WS_EX_TOPMOST);
            let notice = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                class.as_ptr(),
                null(),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            let host = Self {
                owner,
                overlay,
                mutex,
                // Load a separate small frame for the tray and window switcher.
                // Without LR_SHARED this handle belongs to Host.
                icon: LoadImageW(
                    module,
                    resource,
                    IMAGE_ICON,
                    GetSystemMetrics(SM_CXSMICON),
                    GetSystemMetrics(SM_CYSMICON),
                    0,
                ),
                notice,
                notice_view: None,
                saving: false,
                escape_registered: false,
            };
            // Explorer may still be starting. Register from the resident loop,
            // where a failed NIM_ADD can be retried without delaying hotkeys.
            if overlay.is_null() {
                return Err("撮影ウィンドウを作成できません。");
            }
            if notice.is_null() {
                return Err("通知ウィンドウを作成できません。");
            }
            if host.icon.is_null() {
                return Err("トレイのアイコンを読み込めません。");
            }
            SendMessageW(overlay, WM_SETICON, ICON_SMALL as _, host.icon as _);
            ImmAssociateContext(overlay, null_mut());
            Ok(Some(host))
        }
    }
    pub fn tray(&self, action: u32) -> bool {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: self.owner,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let tip = wide(if self.saving {
            "Kakitashi  •  履歴に残しています"
        } else {
            "Kakitashi  •  右クリックで設定"
        });
        n.szTip[..tip.len()].copy_from_slice(&tip);
        unsafe { Shell_NotifyIconW(action, &n) != 0 }
    }
    pub fn menu(&self, draft: bool, stack: bool) -> (i32, bool) {
        unsafe {
            let menu = CreatePopupMenu();
            let items: &[(i32, &str)] = if draft {
                &[(RESUME_DRAFT, "下書きを再開")]
            } else {
                &[
                    (1, "範囲を撮影"),
                    (6, "履歴に残す"),
                    (7, "履歴を開く"),
                    (8, "撮影スタックを整理"),
                    (2, "設定フォルダーを開く"),
                    (3, "設定を再読み込み"),
                    (4, "終了"),
                ]
            };
            for &(id, name) in items {
                if id == 8 && !stack {
                    continue;
                }
                AppendMenuW(
                    menu,
                    MF_STRING
                        | if id == 6 && self.saving {
                            MF_CHECKED
                        } else {
                            0
                        },
                    id as usize,
                    wide(name).as_ptr(),
                );
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            let requested = SetForegroundWindow(self.owner) != 0;
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.owner,
                null(),
            );
            PostMessageW(self.owner, WM_NULL, 0, 0);
            DestroyMenu(menu);
            (choice, requested)
        }
    }
    /// The frame must remain alive until detach, even across nested paints.
    /// # Safety
    /// Caller must detach before dropping the boxed surface.
    pub unsafe fn show(&self, b: Rect, frame: &Surface) -> ShowResult {
        unsafe {
            let before = GetForegroundWindow();
            SetWindowLongPtrW(
                self.overlay,
                GWLP_USERDATA,
                frame as *const Surface as isize,
            );
            // Allow activation during placement on every route, including retries.
            let positioned = SetWindowPos(
                self.overlay,
                HWND_TOPMOST,
                b.x,
                b.y,
                b.w,
                b.h,
                SWP_SHOWWINDOW,
            ) != 0;
            let before_request = GetForegroundWindow();
            let requested = SetForegroundWindow(self.overlay) != 0;
            let after = GetForegroundWindow();
            self.focus_overlay();
            ShowResult {
                before,
                positioned,
                before_request,
                requested,
                after,
            }
        }
    }
    pub fn take_activation_click(&self) -> bool {
        unsafe { SetWindowLongPtrW(self.overlay, 0, 0) != 0 }
    }
    pub fn focus_overlay(&self) {
        if self.foreground() {
            unsafe {
                SetFocus(self.overlay);
                SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
            }
        }
    }
    pub fn state(&self) -> WindowState {
        self.state_with_foreground().0
    }
    pub fn state_with_foreground(&self) -> (WindowState, HWND) {
        unsafe {
            let current = GetForegroundWindow();
            let state = WindowState {
                visible: IsWindowVisible(self.overlay) != 0,
                minimized: IsIconic(self.overlay) != 0,
                foreground: current == self.overlay,
                escape_registered: self.escape_registered,
            };
            (state, current)
        }
    }
    pub fn foreground(&self) -> bool {
        self.state().ready()
    }
    pub fn request_return(&self) -> bool {
        unsafe {
            // SW_RESTORE can activate the window itself. Still check the
            // actual foreground after the explicit request in the caller.
            let state = self.state();
            if !state.visible {
                ShowWindow(self.overlay, SW_SHOWNA);
            }
            if state.minimized || IsIconic(self.overlay) != 0 {
                ShowWindow(self.overlay, SW_RESTORE);
            }
            SetForegroundWindow(self.overlay) != 0
        }
    }
    pub fn pause(&mut self, reason: PauseReason) {
        use PauseReason::*;
        unsafe {
            if GetCapture() == self.overlay {
                ReleaseCapture();
            }
            // Unlike focus loss, an output error can occur while still foreground.
            // Minimize the draft so the normal D13 restore path can bring it back.
            if matches!(reason, CopyFailed | MessageFailed | QrOpened)
                && IsIconic(self.overlay) == 0
            {
                ShowWindow(
                    self.overlay,
                    if self.foreground() {
                        SW_MINIMIZE
                    } else {
                        SW_SHOWMINNOACTIVE
                    },
                );
            }
            SetWindowPos(
                self.overlay,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if !self.escape_registered {
                self.escape_registered =
                    RegisterHotKey(self.owner, PAUSED_ESCAPE, MOD_NOREPEAT, VK_ESCAPE as u32) != 0;
            }
            self.flash(reason.message(self.escape_registered));
        }
    }
    fn release_escape(&mut self) {
        if self.escape_registered && unsafe { UnregisterHotKey(self.owner, PAUSED_ESCAPE) } != 0 {
            self.escape_registered = false;
        }
    }
    pub fn resume(&mut self, edit: Option<HWND>) -> bool {
        if !self.foreground() {
            return false;
        }
        unsafe {
            if SetWindowPos(
                self.overlay,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            ) == 0
                || !self.foreground()
            {
                return false;
            }
            SetFocus(edit.unwrap_or(self.overlay));
        }
        if !self.foreground() {
            return false;
        }
        self.release_escape();
        self.flash("下書きを再開しました。続きから描くか、もう一度コピーできます");
        true
    }
    // Separate non-activating window: the notice is never part of the document.
    pub fn flash(&mut self, text: &str) {
        unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            let m = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if GetMonitorInfoW(m, &mut info) == 0 {
                return;
            }
            let r = info.rcWork;
            let (mut dpi, mut dy) = (0, 0);
            if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) != 0 || dpi == 0 {
                dpi = 96;
            }
            let Some(image) = notice_image(text, r.right - r.left, dpi as i32) else {
                return;
            };
            let (width, height) = image.size();
            // WM_PAINT borrows the boxed surface until replacement or DestroyWindow.
            let view = Box::new(image);
            let ptr = view.as_ref() as *const Surface as isize;
            SetWindowLongPtrW(self.notice, GWLP_USERDATA, ptr);
            if GetWindowLongPtrW(self.notice, GWLP_USERDATA) != ptr {
                return;
            }
            self.notice_view = Some(view);
            if SetTimer(self.owner, HIDE_NOTICE, 2400, None) != 0 {
                SetWindowPos(
                    self.notice,
                    HWND_TOPMOST,
                    (r.left + r.right - width) / 2,
                    (r.top + 24 * dpi as i32 / 96)
                        .min(r.bottom - height)
                        .max(r.top),
                    width,
                    height,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
                InvalidateRect(self.notice, null(), 0);
            }
        }
    }
    // Move a short-lived notice instead of shifting a button under the pointer.
    pub fn avoid_notice_overlap(&self, buttons: Option<Rect>) {
        let Some(b) = buttons else { return };
        unsafe {
            if self.notice_view.is_none() || IsWindowVisible(self.notice) == 0 {
                return;
            }
            let mut n = RECT::default();
            if GetWindowRect(self.notice, &mut n) == 0
                || b.x >= n.right
                || b.x + b.w <= n.left
                || b.y >= n.bottom
                || b.y + b.h <= n.top
            {
                return;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(self.notice, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) == 0
            {
                return;
            }
            let r = info.rcWork;
            let gap = (GetDpiForWindow(self.notice) as i32 / 12).max(1);
            let h = n.bottom - n.top;
            let y = if b.y + b.h + gap + h <= r.bottom {
                b.y + b.h + gap
            } else {
                (b.y - gap - h).max(r.top)
            };
            SetWindowPos(
                self.notice,
                HWND_TOPMOST,
                n.left,
                y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE,
            );
        }
    }

    pub fn hide_notice(&self) {
        unsafe {
            KillTimer(self.owner, HIDE_NOTICE);
            ShowWindow(self.notice, SW_HIDE);
        }
    }
    pub fn detach(&mut self) {
        self.release_escape();
        self.hide_notice();
        unsafe {
            SetWindowLongPtrW(self.overlay, GWLP_USERDATA, 0);
            if GetCapture() == self.overlay {
                ReleaseCapture();
            }
            ShowWindow(self.overlay, SW_HIDE);
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.release_escape();
        unsafe {
            self.tray(NIM_DELETE);
            DestroyWindow(self.notice);
            DestroyWindow(self.overlay);
            RemovePropW(self.owner, wide(RESIDENT_BUILD).as_ptr());
            DestroyWindow(self.owner);
            DestroyIcon(self.icon);
            CloseHandle(self.mutex);
        }
    }
}
