// SPDX-License-Identifier: Apache-2.0
//! No child controls: even a click leaves the destination's keyboard focus alone.
use super::*;
use crate::loupe::px;
use kakitashi_doc::Rect;
use kakitashi_platform::gfx::{Font, Surface};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> i32;
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as _,
            WM_ERASEBKGND => 1,
            WM_CLOSE => 0,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Surface;
                if let Some(v) = ptr.as_ref() {
                    let (w, h) = v.size();
                    v.blit(dc, Point(0, 0), Rect { x: 0, y: 0, w, h });
                }
                EndPaint(h, &ps);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    Pick(usize),
    All,
    Restart,
    Join,
    Expand,
}
pub(crate) struct Band {
    hwnd: HWND,
    view: Option<Box<Surface>>,
    hits: Vec<(Rect, Button)>,
    pressed: Option<Button>,
    hover: Option<Button>,
    active: Instant,
    small: bool,
    area: Rect,
    dpi: i32,
}
impl Drop for Band {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
fn range(len: usize, next: usize, slots: usize) -> std::ops::Range<usize> {
    let n = slots.max(1).min(len);
    let first = next.saturating_sub(n / 2).min(len - n);
    first..first + n
}
fn work_area(anchor: Point) -> Option<(Rect, i32)> {
    unsafe {
        let mon = MonitorFromPoint(
            POINT {
                x: anchor.0,
                y: anchor.1,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        let mut dpi = 96;
        let mut y = 96;
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
        let area = Rect {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        };
        let mut dpi = (dpi as i32).clamp(48, 480);
        while dpi > 24 && (px(360, dpi) > area.h || px(320, dpi) > area.w) {
            dpi -= 4;
        }
        Some((area, dpi))
    }
}
impl Band {
    fn new() -> Option<Self> {
        unsafe {
            let name = wide("Kakitashi.Stack");
            let module = GetModuleHandleW(null_mut());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: name.as_ptr(),
                ..Default::default()
            });
            let h = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                name.as_ptr(),
                name.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null_mut(),
            );
            if h.is_null() {
                return None;
            }
            if SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) == 0 {
                DestroyWindow(h);
                return None;
            }
            Some(Self {
                hwnd: h,
                view: None,
                hits: vec![],
                pressed: None,
                hover: None,
                small: false,
                active: Instant::now(),
                area: Rect::default(),
                dpi: 0,
            })
        }
    }
    pub(crate) fn hide(&mut self) -> bool {
        self.pressed = None;
        self.hover = None;
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 {
                return true;
            }
            ShowWindow(self.hwnd, SW_HIDE);
            IsWindowVisible(self.hwnd) == 0 && DwmFlush() >= 0
        }
    }
    fn hit(&self, p: Point) -> Option<Button> {
        self.hits
            .iter()
            .find(|(r, _)| r.contains(p))
            .map(|(_, b)| *b)
    }
    pub(super) fn update(&mut self, q: &Stack, now: Instant, wake: bool) {
        let Some((area, dpi)) = work_area(q.anchor) else {
            return;
        };
        let mut pt = POINT::default();
        let over = unsafe {
            GetCursorPos(&mut pt) != 0
                && WindowFromPoint(pt) == self.hwnd
                && ScreenToClient(self.hwnd, &mut pt) != 0
        };
        let hover = if over {
            self.hit(Point(pt.x, pt.y))
        } else {
            None
        };
        if wake || over {
            self.active = now;
        }
        let small = now.duration_since(self.active) >= Duration::from_secs(5);
        if !wake
            && (self.area, self.dpi, self.hover, self.small) == (area, dpi, hover, small)
            && unsafe { IsWindowVisible(self.hwnd) != 0 }
        {
            return;
        }
        self.area = area;
        self.dpi = dpi;
        self.hover = hover;
        self.small = small;
        self.paint(q);
    }
    fn paint(&mut self, q: &Stack) {
        let d = |n| px(n, self.dpi);
        let n = q.items.len();
        let next = q.next().unwrap_or(n - 1);
        let slots = ((self.area.h - d(206)) / d(69)).max(1) as usize;
        let visible = range(n, next, slots);
        let more = n - visible.len();
        let peek = match self.hover {
            Some(Button::Pick(i)) if !self.small => Some(i),
            _ => None,
        };
        let tip = self.hover == Some(Button::All) && !self.small;
        let left = if tip || peek.is_some() { d(202) } else { 0 };
        let w = left + d(if self.small { 44 } else { 104 });
        let h = if self.small {
            d(64)
        } else {
            (d(194) + visible.len() as i32 * d(69)).min(self.area.h)
        };
        let Some(v) = Surface::new(w, h).map(Box::new) else {
            return;
        };
        v.fill(Rect { x: 0, y: 0, w, h }, 0x30241b);
        let font = Font::new(d(13));
        let label = |x, y, t: &str| v.label(Point(x, y), &font, 0xffffff, t);
        let hits = std::cell::RefCell::new(vec![]);
        let button = |y, cmd, caption: &str| {
            let r = Rect {
                x: left + d(4),
                y,
                w: d(96),
                h: d(31),
            };
            v.fill(
                r,
                if Some(cmd) == self.hover {
                    0x90552b
                } else {
                    0x514133
                },
            );
            label(r.x + d(3), y + d(6), caption);
            hits.borrow_mut().push((r, cmd));
        };
        let image = |i: usize, r: Rect| {
            if let Some(img) = q.items[i].thumbnail() {
                let fitted = img.fit(r.w, r.h);
                if let Some(s) = Surface::new(fitted.w, fitted.h) {
                    s.load(&fitted.pixels);
                    v.copy(
                        &s,
                        Point(r.x + (r.w - fitted.w) / 2, r.y + (r.h - fitted.h) / 2),
                        Rect {
                            x: 0,
                            y: 0,
                            w: fitted.w,
                            h: fitted.h,
                        },
                    );
                }
            }
        };
        if self.small {
            label(d(6), d(8), &n.to_string());
            label(d(6), d(34), if q.remaining() == 0 { "✓" } else { "枚" });
            hits.borrow_mut()
                .push((Rect { x: 0, y: 0, w, h }, Button::Expand));
        } else {
            let caption = if let Some(done) = q.progress {
                format!("貼付中 {done}/{n}")
            } else if q.waiting > 0 {
                format!("離すと {} 枚", q.waiting)
            } else if q.remaining() == 0 {
                format!("{n} 枚 貼り終わり")
            } else if q.remaining() != n || next != 0 {
                format!("次 {} / {n}", next + 1)
            } else {
                format!("{n} 枚")
            };
            label(left + d(7), d(8), &caption);
            let mut y = d(34);
            for i in visible {
                let r = Rect {
                    x: left + d(5),
                    y,
                    w: d(94),
                    h: d(65),
                };
                v.fill(
                    r,
                    if q.next() == Some(i) {
                        0xffb568
                    } else {
                        0x796550
                    },
                );
                v.fill(
                    crate::selection::expand(r, -d(if q.next() == Some(i) { 3 } else { 1 })),
                    0x402f20,
                );
                let suffix = if q.items[i].sent {
                    " ✓"
                } else if i == next {
                    " 次"
                } else {
                    ""
                };
                label(r.x + d(6), y + d(3), &format!("{}{suffix}", i + 1));
                image(
                    i,
                    Rect {
                        x: r.x + d(5),
                        y: y + d(19),
                        w: r.w - d(10),
                        h: d(42),
                    },
                );
                hits.borrow_mut().push((r, Button::Pick(i)));
                y += d(69);
            }
            if more > 0 {
                label(left + d(8), y, &format!("ほか {more} 枚"));
            }
            y += d(20);
            if !q.previous.is_empty() {
                button(y, Button::Join, &format!("前の {} 枚", q.previous.len()));
            }
            y += d(35);
            if q.remaining() == 0 {
                button(y, Button::Restart, "最初から貼る");
            } else if q.progress.is_some() {
                label(left + d(7), y, "Esc で停止");
            } else {
                button(y, Button::All, "残りを全部貼る");
            }
            if tip {
                let mut buf = [0u16; 256];
                let n = unsafe { GetWindowTextW(GetForegroundWindow(), buf.as_mut_ptr(), 256) }
                    as usize;
                let title = String::from_utf16_lossy(&buf[..n]);
                label(d(6), d(12), "貼り付け先");
                for (j, line) in title
                    .chars()
                    .take(91)
                    .collect::<Vec<_>>()
                    .chunks(13)
                    .enumerate()
                {
                    label(
                        d(6),
                        d(40 + j as i32 * 18),
                        &line.iter().collect::<String>(),
                    );
                }
            }
            if let Some(i) = peek.filter(|&i| i < n) {
                image(
                    i,
                    Rect {
                        x: d(4),
                        y: d(6),
                        w: left - d(8),
                        h: h - d(12),
                    },
                );
            }
        }
        self.hits = hits.into_inner();
        unsafe {
            SetWindowLongPtrW(
                self.hwnd,
                GWLP_USERDATA,
                v.as_ref() as *const Surface as isize,
            );
            self.view = Some(v);
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.area.x + self.area.w - w,
                self.area.y + (self.area.h - h) / 2,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.hwnd, null_mut(), 0);
        }
    }
}
const BAND_TIMER: usize = 71;
impl App {
    pub(crate) fn sync_band(&mut self) {
        if self.session.is_some() || self.recording.is_some() {
            if let Some(b) = &mut self.band {
                b.hide();
            }
            return;
        }
        if !self.stack.visible(Instant::now()) {
            if self.band.take().is_some() {
                unsafe {
                    KillTimer(self.host.owner, BAND_TIMER);
                }
            }
            return;
        }
        if self.band.is_none() {
            self.band = Band::new();
            if self.band.is_some() {
                unsafe {
                    SetTimer(self.host.owner, BAND_TIMER, 120, None);
                }
            }
        }
        if let Some(b) = &mut self.band
            && unsafe { IsWindowVisible(b.hwnd) == 0 }
        {
            b.update(&self.stack, Instant::now(), true);
        }
    }
    pub(crate) fn band_message(&mut self, msg: &MSG) -> bool {
        let Some(b) = &mut self.band else {
            return false;
        };
        if msg.hwnd == self.host.owner && msg.message == WM_TIMER && msg.wParam == BAND_TIMER {
            if self.session.is_none() && self.recording.is_none() {
                b.update(&self.stack, Instant::now(), false);
            }
            return true;
        }
        if msg.hwnd != b.hwnd || !matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
            return false;
        }
        if unsafe { IsWindowVisible(b.hwnd) == 0 } {
            return true;
        }
        if self.sender.pending > 0 {
            b.pressed = None;
            return true;
        }
        let hit = b.hit(Point(
            msg.lParam as i16 as i32,
            (msg.lParam >> 16) as i16 as i32,
        ));
        if msg.message == WM_LBUTTONDOWN {
            b.pressed = hit;
            return true;
        }
        if let Some(action) = b.pressed.take().filter(|a| Some(*a) == hit) {
            match action {
                Button::Pick(i) => self.stack.pick(i),
                Button::Join => self.stack.join(),
                Button::All => {
                    self.request_paste(true);
                    return true;
                }
                Button::Restart => {
                    self.stack.chosen = None;
                    for shot in &mut self.stack.items {
                        shot.sent = false;
                    }
                }
                Button::Expand => {}
            }
            b.update(&self.stack, Instant::now(), true);
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_slots_always_include_next() {
        for i in 0..20 {
            for slots in 1..21 {
                let r = range(20, i, slots);
                assert!(r.contains(&i));
                assert_eq!(r.len(), slots);
            }
        }
    }
    #[test]
    fn second_shot_exposes_band_and_previous_requires_click() {
        let t = Instant::now();
        let mut q = Stack::default();
        q.add(vec![1], t);
        assert!(!q.visible(t));
        q.add(vec![2], t + GAP);
        assert!(!q.visible(t + GAP));
        q.add(vec![3], t + GAP);
        assert!(q.visible(t + GAP));
        q.join();
        assert_eq!(q.items[0].png, [1]);
        assert_eq!(q.next(), Some(0));
        q.pick(2);
        assert_eq!(q.next(), Some(2));
    }
}

#[test]
#[ignore = "interactive: show synthetic non-activating band above the test surface"]
fn live_stack_band() {
    unsafe {
        let start = GetForegroundWindow();
        let t = Instant::now();
        let mut q = Stack::default();
        for _ in 0..2 {
            let v = Surface::new(160, 90).unwrap();
            v.fill(
                Rect {
                    x: 0,
                    y: 0,
                    w: 160,
                    h: 90,
                },
                0x509032,
            );
            q.add(
                kakitashi_platform::clipboard::Clipboard::image(&v)
                    .unwrap()
                    .1,
                t,
            );
        }
        let mut b = Band::new().unwrap();
        b.update(&q, t, true);
        UpdateWindow(b.hwnd);
        assert_ne!(IsWindowVisible(b.hwnd), 0);
        assert_eq!(
            SendMessageW(b.hwnd, WM_MOUSEACTIVATE, 0, 0),
            MA_NOACTIVATE as isize
        );
        let mut attr = 0;
        assert_ne!(GetWindowDisplayAffinity(b.hwnd, &mut attr), 0);
        assert_eq!(attr, WDA_EXCLUDEFROMCAPTURE);
        while t.elapsed() < Duration::from_secs(2) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            assert_eq!(start, GetForegroundWindow());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(b.hide());
        assert_eq!(IsWindowVisible(b.hwnd), 0);
    }
}
