// SPDX-License-Identifier: Apache-2.0
//! No child controls: even a click leaves the destination's keyboard focus alone.
use super::*;
#[path = "pane.rs"]
mod pane;
#[path = "pointer.rs"]
mod pointer;
use crate::loupe::px;
use kakitashi_doc::Rect;
use kakitashi_platform::gfx::{Font, Surface};
pub(super) use pointer::DropZone;
use pointer::{Pointer, Release};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, RECT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};

const PASTE_ALL_LABEL: &str = "全て貼る";
const BASE: u32 = 0x30241b;
const INK: u32 = 0xffffff;
const MUTED: u32 = 0xcec3b9;
const HOVER: u32 = 0x433428;
const ACCENT: u32 = 0xd66f2f;
const ACCENT_HOVER: u32 = 0xbf6228;
const NEXT: u32 = 0xffb568;
const BORDER: u32 = 0x907c6b;
const CARD: u32 = 0x402f20;
const SEPARATOR: u32 = 0x57473a;
const DANGER: u32 = 0x949cff;
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> i32;
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0 => {
                MA_NOACTIVATE as _
            }
            WM_CAPTURECHANGED => {
                PostMessageW(h, LOST_POINTER, 0, 0);
                0
            }
            WM_CANCELMODE | WM_DISPLAYCHANGE => {
                PostMessageW(h, CANCEL_POINTER, 0, 0);
                DefWindowProcW(h, m, w, l)
            }
            WM_ERASEBKGND => 1,
            WM_CLOSE => {
                PostMessageW(h, CLOSE_TOOLS, 0, 0);
                0
            }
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
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Button {
    Pick(u64),
    All,
    Fold,
    Manage,
    Close,
    Move(isize),
    Remove,
    SetNext,
    Undo,
    Newest,
    Blur,
    Clear,
    Yes,
    No,
    Join,
    Page(bool),
    Expand,
}
struct Timing {
    active: Instant,
    opened: Option<u32>,
}
impl Timing {
    fn new(now: Instant) -> Self {
        Self {
            active: now,
            opened: None,
        }
    }
    fn expand(&mut self, now: Instant, event: u32) {
        self.active = now;
        self.opened = Some(event);
    }
    fn compact(&mut self, now: Instant, was_small: bool, over: bool, q: &Stack) -> bool {
        if q.manage || q.confirm {
            self.active = now;
            return false;
        }
        if q.progress.is_some() || was_small {
            return true;
        }
        if over {
            self.active = now;
        }
        now.saturating_duration_since(self.active) >= Duration::from_secs(5)
    }
    fn accepts_down(&mut self, event: u32, guard: u32) -> bool {
        if self.opened.is_some_and(|at| event.wrapping_sub(at) < guard) {
            return false;
        }
        self.opened = None;
        true
    }
}

pub(crate) struct Band {
    hwnd: HWND,
    pane: pane::Pane,
    view: Option<Box<Surface>>,
    hits: Vec<(Rect, Button)>,
    pointer: Pointer<paste::Target>,
    drag: Option<pointer::Drag>,
    pressed: Option<Button>,
    hover: Option<Button>,
    hovered_since: Instant,
    peek: Option<u64>,
    first: Option<usize>,
    anchor: (usize, Option<usize>, Option<usize>),
    rows: Vec<u64>,
    ages: Vec<Option<u8>>,
    monitor: Follow,

    wheel: i32,
    timing: Timing,
    small: bool,
    area: Rect,
    dpi: i32,
}
impl Drop for Band {
    fn drop(&mut self) {
        self.cancel_pointer();
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
fn page(q: &Stack, n: usize, first: Option<usize>, area: Rect, dpi: i32) -> layout::Layout {
    layout::arrange(
        n,
        Some(0),
        q.manage.then_some(q.selected),
        first,
        !q.previous.is_empty(),
        area.h * 96 / dpi,
    )
}
// The dwell delay opens the preview. Switching its contents must not collapse it.
fn preview_index(
    hover: Option<Button>,
    elapsed: Duration,
    allowed: bool,
    open: bool,
) -> Option<u64> {
    match hover {
        Some(Button::Pick(i)) if allowed && (open || elapsed >= Duration::from_millis(300)) => {
            Some(i)
        }
        _ => None,
    }
}
// Keep the last image across the narrow gaps between cards, for hover only.
fn gap_hover(hits: &[(Rect, Button)], p: Point, peek: Option<u64>) -> Option<Button> {
    let i = peek?;
    let mut cards = hits.iter().filter(|(_, b)| matches!(b, Button::Pick(_)));
    let first = cards.next()?.0;
    let last = cards.next_back()?.0;
    Rect {
        h: last.y + last.h - first.y,
        ..first
    }
    .contains(p)
    .then_some(Button::Pick(i))
}
#[derive(Default)]
struct Follow {
    candidate: Option<Point>,
    current: Option<Point>,
}
impl Follow {
    fn sample(&mut self, next: Option<Point>) -> bool {
        let moved = next.is_some() && self.candidate == next && self.current != next;
        if moved {
            self.current = next;
        }
        self.candidate = next;
        moved
    }
}
fn foreground_monitor() -> Option<Point> {
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0;
        if h.is_null()
            || h == GetShellWindow()
            || h == GetDesktopWindow()
            || GetWindowThreadProcessId(h, &mut pid) == 0
            || pid == std::process::id()
        {
            return None;
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(h, buf.as_mut_ptr(), 64);
        if matches!(
            String::from_utf16_lossy(&buf[..len as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return None;
        }
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some(Point((r.left + r.right) / 2, (r.top + r.bottom) / 2))
    }
}
fn position(area: Rect, w: i32, h: i32) -> Point {
    Point(area.x + area.w - w, area.y + (area.h - h) / 2)
}
fn rows_for(q: &Stack, old: &[u64], hold: bool) -> Vec<u64> {
    // Keep only IDs in empty slots; expired PNGs and thumbnails are dropped.
    let mut ids: Vec<_> = q.items.iter().map(|s| s.id).collect();
    if !q.manage
        && let Some(d) = &q.undo
    {
        ids.insert(d.index.min(ids.len()), d.shot.id);
    }
    if hold
        && old.len() > ids.len()
        && old
            .iter()
            .filter(|id| ids.contains(id))
            .copied()
            .eq(ids.iter().copied())
    {
        old.to_vec()
    } else {
        ids
    }
}
fn age(sent: Option<Instant>, now: Instant) -> Option<u8> {
    sent.map(|t| now.saturating_duration_since(t).as_secs().min(9) as u8)
}
fn work_area(anchor: Point, organizing: bool) -> Option<(Rect, i32)> {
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
        while dpi > 24
            && (px(if organizing { 486 } else { 360 }, dpi) > area.h || px(320, dpi) > area.w)
        {
            dpi -= 4;
        }
        Some((area, dpi))
    }
}
fn popup() -> Option<HWND> {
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
        Some(h)
    }
}
impl Band {
    fn new() -> Option<Self> {
        let h = popup()?;
        Some(Self {
            hwnd: h,
            pane: Default::default(),
            view: None,
            hits: vec![],
            pointer: Pointer::default(),
            drag: None,
            pressed: None,
            hover: None,
            small: true,
            rows: vec![],
            ages: vec![],
            monitor: Follow::default(),
            hovered_since: Instant::now(),
            peek: None,
            first: None,
            anchor: (0, None, None),
            wheel: 0,
            timing: Timing::new(Instant::now()),
            area: Rect::default(),
            dpi: 0,
        })
    }
    pub(crate) fn hide(&mut self) -> bool {
        let was_visible = unsafe { IsWindowVisible(self.hwnd) != 0 } || self.pane.visible();
        self.cancel_pointer();
        let pane_hidden = self.pane.close();
        self.small = true;
        self.rows.clear();
        self.pointer.reset();
        self.pressed = None;
        self.hover = None;
        self.peek = None;
        self.first = None;
        unsafe {
            if IsWindowVisible(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            pane_hidden && IsWindowVisible(self.hwnd) == 0 && (!was_visible || DwmFlush() >= 0)
        }
    }
    fn hit(&self, p: Point) -> Option<Button> {
        self.hits
            .iter()
            .find(|(r, _)| r.contains(p))
            .map(|(_, b)| *b)
    }
    pub(super) fn update(&mut self, q: &Stack, now: Instant, wake: bool) {
        if wake && !self.pointer.active() {
            self.pressed = None;
        }
        let mut pt = POINT::default();
        let over = unsafe {
            GetCursorPos(&mut pt) != 0
                && WindowFromPoint(pt) == self.hwnd
                && ScreenToClient(self.hwnd, &mut pt) != 0
        };
        let hover = if over {
            let p = Point(pt.x, pt.y);
            self.hit(p).or_else(|| gap_hover(&self.hits, p, self.peek))
        } else {
            None
        };
        let over = over || self.pane.over();
        let locked = over
            || self.pressed.is_some()
            || !q.waiting.is_empty()
            || q.manage
            || q.confirm
            || q.progress.is_some();
        if locked {
            self.monitor.sample(None);
        }
        if !wake && !locked {
            self.monitor.sample(foreground_monitor());
        }
        let Some((area, dpi)) = work_area(
            self.monitor.current.unwrap_or(q.anchor),
            q.manage || q.confirm,
        ) else {
            return;
        };
        if area != self.area || dpi != self.dpi {
            self.pane.close();
            self.peek = None;
            self.first = None;
        }
        let small = self
            .timing
            .compact(now, self.small, over || self.pointer.active(), q);
        if small || q.manage || q.confirm || q.progress.is_some() {
            self.pointer.reset();
        }
        let rows = rows_for(q, &self.rows, !small && over && !q.manage && !q.confirm);
        let ages: Vec<_> = q.items.iter().map(|s| age(s.sent, now)).collect();
        let anchor = (q.items.len(), q.next(), q.manage.then_some(q.selected));
        let first = if small || (q.manage && self.anchor != anchor) {
            None
        } else {
            self.first
        };
        if wake || self.hover != hover || self.anchor != anchor {
            self.hovered_since = now;
        }
        if small
            || q.manage
            || q.confirm
            || !q.waiting.is_empty()
            || self
                .pane
                .selected()
                .is_some_and(|id| !q.items.iter().any(|s| s.id == id))
        {
            self.pane.close();
        }
        let peek = preview_index(
            hover,
            now.saturating_duration_since(self.hovered_since),
            !small
                && !q.manage
                && !q.confirm
                && q.progress.is_none()
                && q.waiting.is_empty()
                && self.pressed.is_none()
                && self.pane.selected().is_none(),
            self.peek.is_some(),
        );
        if !wake
            && self.rows == rows
            && self.ages == ages
            && self.anchor == anchor
            && self.peek == peek
            && self.first == first
            && (self.area, self.dpi, self.hover, self.small) == (area, dpi, hover, small)
            && unsafe { IsWindowVisible(self.hwnd) != 0 }
        {
            self.update_pane(q, now);
            return;
        }
        self.rows = rows;
        self.ages = ages;
        self.anchor = anchor;
        self.first = first;
        self.peek = peek;
        self.area = area;
        self.dpi = dpi;
        self.hover = hover;
        self.small = small;
        self.paint(q);
        self.update_pane(q, now);
    }
    fn paint(&mut self, q: &Stack) {
        let canvas = Canvas {
            drag: self.drag.as_ref().map(|d| d.hint),
            first: self.first,
            rows: self.rows.clone(),
            now: Instant::now(),
            selected: self.pane.selected(),
            dpi: self.dpi,
            area: self.area,
            hover: self.hover,
            small: self.small,
        };
        let Some(Frame { view: v, hits }) = canvas.render(q) else {
            return;
        };
        self.hits = hits;
        let (w, h) = v.size();
        present_popup(self.hwnd, &mut self.view, v, position(self.area, w, h));
    }
}
fn present_popup(hwnd: HWND, view: &mut Option<Box<Surface>>, v: Box<Surface>, Point(x, y): Point) {
    let (w, h) = v.size();
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, v.as_ref() as *const Surface as isize);
        *view = Some(v);

        let visible = IsWindowVisible(hwnd) != 0;
        let mut r = RECT::default();
        if !visible
            || GetWindowRect(hwnd, &mut r) == 0
            || (r.left, r.top, r.right, r.bottom) != (x, y, x + w, y + h)
        {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE
                    | if visible {
                        SWP_NOZORDER
                    } else {
                        SWP_SHOWWINDOW
                    },
            );
        }
        InvalidateRect(hwnd, null_mut(), 0);
    }
}
fn draw_image(v: &Surface, img: &Image, r: Rect, blur: bool, fade: Option<u8>) {
    if blur {
        let mut tiny = img.fit(7, 5);
        dim(&mut tiny, fade);
        let zoom = (r.w / tiny.w).min(r.h / tiny.h).max(1);
        if let Some(s) = Surface::new(tiny.w, tiny.h) {
            s.load(&tiny.pixels);
            v.magnify(
                &s,
                Point(
                    r.x + (r.w - zoom * tiny.w) / 2,
                    r.y + (r.h - zoom * tiny.h) / 2,
                ),
                Rect {
                    x: 0,
                    y: 0,
                    w: tiny.w,
                    h: tiny.h,
                },
                zoom,
            );
        }
        return;
    }
    let mut fitted = img.fit(r.w, r.h);
    dim(&mut fitted, fade);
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
fn dim(img: &mut Image, age: Option<u8>) {
    if let Some(seconds) = age {
        let opacity = 65 - 5 * u16::from(seconds);
        for pixel in img.pixels.as_chunks_mut::<4>().0 {
            for (c, bg) in pixel[..3].iter_mut().zip([48u16, 36, 27]) {
                *c = ((u16::from(*c) * opacity + bg * (100 - opacity)) / 100) as u8;
            }
        }
    }
}
fn frame(v: &Surface, r: Rect, t: i32, color: u32) {
    for x in [r.x, r.x + r.w - t] {
        v.fill(Rect { x, w: t, ..r }, color);
    }
    for y in [r.y, r.y + r.h - t] {
        v.fill(Rect { y, h: t, ..r }, color);
    }
}
struct Frame {
    view: Box<Surface>,
    hits: Vec<(Rect, Button)>,
}
impl Stack {
    fn controls(&self) -> Vec<Button> {
        use Button::*;
        if self.confirm {
            return vec![No, Yes];
        }
        let mut cmds = vec![];
        if !self.items.is_empty() {
            cmds.extend([SetNext, Move(-1), Move(1), Remove]);
        }
        if self.undo.is_some() {
            cmds.push(Undo);
        }
        cmds.extend([Newest, Blur, Clear, Close]);
        cmds
    }
    fn focused(&self) -> Button {
        self.focus
            .filter(|b| self.controls().contains(b))
            .unwrap_or(if self.confirm {
                Button::No
            } else if self.items.is_empty() {
                Button::Close
            } else {
                Button::SetNext
            })
    }
    fn organizer_key(&mut self, key: u16, ctrl: bool, shift: bool, repeat: bool) -> Option<Button> {
        use Button::*;
        if repeat && !matches!(key, VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_TAB) {
            return None;
        }
        Some(match key {
            VK_ESCAPE => {
                if self.confirm {
                    No
                } else {
                    Close
                }
            }
            VK_TAB => {
                let buttons = self.controls();
                let index = buttons
                    .iter()
                    .position(|&b| b == self.focused())
                    .unwrap_or(0);
                let offset = if shift { buttons.len() - 1 } else { 1 };
                self.focus = Some(buttons[(index + offset) % buttons.len()]);
                Expand
            }
            VK_RETURN | VK_SPACE => self.focused(),
            _ if self.confirm => return None,
            VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT => {
                let delta = match key {
                    VK_UP => -1,
                    VK_DOWN => 1,
                    VK_HOME => -(LIMIT as isize),
                    VK_END => LIMIT as isize,
                    VK_PRIOR => -4,
                    _ => 4,
                };
                self.shift(delta, ctrl && matches!(key, VK_UP | VK_DOWN));
                Expand
            }
            VK_DELETE if !self.items.is_empty() => Remove,
            VK_Z if ctrl && self.undo.is_some() => Undo,
            VK_N => Newest,
            VK_B => Blur,
            VK_C if !ctrl => Clear,
            _ => return None,
        })
    }
    fn confirm_clear(&mut self) {
        self.confirm = true;
        self.focus = Some(Button::No);
    }
}
struct Canvas {
    drag: Option<pointer::Hint>,
    rows: Vec<u64>,
    now: Instant,
    first: Option<usize>,
    selected: Option<u64>,
    dpi: i32,
    area: Rect,
    hover: Option<Button>,
    small: bool,
}
impl Canvas {
    fn render(&self, q: &Stack) -> Option<Frame> {
        let d = |n| px(n, self.dpi);
        let n = q.items.len();
        if q.count() == 0 {
            return None;
        }
        let next = q.next();
        let rows = rows_for(q, &self.rows, true);
        let list = page(q, rows.len(), self.first, self.area, self.dpi);
        let left = if q.manage || q.confirm { d(202) } else { 0 };
        let w = left + d(104);
        let h = if self.small {
            d(if q.progress.is_some() {
                119
            } else if next.is_some() {
                99
            } else {
                64
            })
        } else if list.above > 0 || list.below > 0 {
            // Different pages fit different numbers of cards. Keep the band anchored.
            d(640).min(self.area.h)
        } else {
            d(list.height.max(if q.confirm {
                180
            } else if q.manage {
                if q.undo.is_some() { 486 } else { 434 }
            } else {
                0
            }))
        };
        let v = Box::new(Surface::new(w, h)?);
        v.fill(Rect { x: 0, y: 0, w, h }, BASE);

        let head = Font::semibold(d(14));
        let body = Font::new(d(14));
        let small = Font::new(d(12));
        let center = |r: Rect, f: &Font, color, t: &str| {
            let Point(tw, th) = v.measure(f, t);
            v.label(
                Point(r.x + (r.w - tw) / 2, r.y + (r.h - th) / 2),
                f,
                color,
                t,
            );
        };
        let strip = |y, height| Rect {
            x: left,
            y: d(y),
            w: w - left,
            h: d(y + height) - d(y),
        };
        let card = |y, height| Rect {
            x: left + d(8),
            w: w - left - 2 * d(8),
            ..strip(y, height)
        };
        let hits = std::cell::RefCell::new(vec![]);
        let button = |y, cmd, caption: &str| {
            let more = matches!(cmd, Button::Page(_));
            let height = if more { 24 } else { 32 };
            let r = strip(y, height);
            let over = Some(cmd) == self.hover;
            let primary = cmd == Button::All;
            if primary {
                v.fill(card(y, height), if over { ACCENT_HOVER } else { ACCENT });
            } else if over {
                v.fill(r, HOVER);
            }
            center(
                r,
                if primary {
                    &head
                } else if more {
                    &small
                } else {
                    &body
                },
                if more {
                    MUTED
                } else if cmd == Button::Clear {
                    DANGER
                } else {
                    INK
                },
                caption,
            );
            hits.borrow_mut().push((r, cmd));
        };
        let image = |i: usize, r: Rect, fade: Option<u8>| {
            if let Some(img) = q.items[i].thumbnail() {
                draw_image(&v, img, r, q.blur, fade);
            }
        };
        if self.small && self.hover == Some(Button::Expand) {
            v.fill(Rect { x: 0, y: 0, w, h }, HOVER);
        }
        let caption = if let Some((done, total)) = q.progress {
            let bar = card(32, 4);
            v.fill(bar, SEPARATOR);
            v.fill(
                Rect {
                    w: bar.w * done as i32 / total.max(1) as i32,
                    ..bar
                },
                NEXT,
            );
            format!("貼付中 {done}/{total}")
        } else if next.is_some() {
            format!("あと {} 枚", q.remaining())
        } else if q.undo.is_some() {
            "元に戻せます".into()
        } else if !q.previous.is_empty() {
            "前の束あり".into()
        } else {
            "貼り終わり".into()
        };
        center(strip(8, 20), &head, INK, &caption);
        if self.small {
            if let Some(i) = next {
                let slot = card(40, 51);
                v.fill(slot, CARD);
                image(i, slot, None);
                frame(&v, slot, d(2), NEXT);
            } else {
                center(strip(40, 16), &small, MUTED, "押すと開く");
            }
            if q.progress.is_some() {
                center(strip(96, 18), &small, INK, "Esc で停止");
            } else {
                hits.borrow_mut()
                    .push((Rect { x: 0, y: 0, w, h }, Button::Expand));
            }
        } else {
            if !q.manage && !q.confirm {
                hits.borrow_mut().push((strip(2, 32), Button::Fold));
            }
            v.fill(card(37, 1), SEPARATOR);
            if !q.previous.is_empty() {
                button(44, Button::Join, &format!("前の {} 枚", q.previous.len()));
            }
            if list.above > 0 {
                button(
                    list.rows[0].y - 28,
                    Button::Page(false),
                    &format!("▲ 上に {} 枚", list.above),
                );
            }
            for row in &list.rows {
                let id = rows[row.index];
                let y = row.y;
                let r = card(y, row.height);
                let hit = strip(y, row.height);
                if !q.manage && q.undo.as_ref().is_some_and(|d| d.shot.id == id) {
                    v.fill(
                        r,
                        if self.hover == Some(Button::Undo) {
                            HOVER
                        } else {
                            CARD
                        },
                    );
                    center(r, &body, INK, "元に戻す");
                    hits.borrow_mut().push((hit, Button::Undo));
                    continue;
                }
                let Some(i) = q.items.iter().position(|s| s.id == id) else {
                    continue;
                };
                if let Some(hint) = self.drag
                    && hint.id == id
                {
                    let delete = hint.zone == DropZone::Delete;
                    let color = if delete { DANGER } else { MUTED };
                    for x in (r.x..r.x + r.w).step_by(d(6).max(1) as usize) {
                        for y in [r.y, r.y + r.h - d(1)] {
                            v.fill(
                                Rect {
                                    x,
                                    y,
                                    w: d(3),
                                    h: d(1),
                                },
                                color,
                            );
                        }
                    }
                    for y in (r.y..r.y + r.h).step_by(d(6).max(1) as usize) {
                        for x in [r.x, r.x + r.w - d(1)] {
                            v.fill(
                                Rect {
                                    x,
                                    y,
                                    w: d(1),
                                    h: d(3),
                                },
                                color,
                            );
                        }
                    }
                    center(r, &small, color, if delete { "削除" } else { "元の場所" });
                    continue;
                }
                let cmd = Button::Pick(id);
                if self.hover == Some(cmd) {
                    v.fill(hit, HOVER);
                }
                v.fill(r, CARD);
                let sent = age(q.items[i].sent, self.now);
                image(i, r, sent);
                let (width, text) = if q.waiting.contains(&id) {
                    (40, "待ち".into())
                } else if sent.is_some() {
                    (62, "✓ 貼った".into())
                } else {
                    (
                        24,
                        q.items[..=i]
                            .iter()
                            .filter(|s| s.sent.is_none())
                            .count()
                            .to_string(),
                    )
                };
                let chip = Rect {
                    w: d(width),
                    h: d(18),
                    ..r
                };
                v.fill(chip, BASE);
                center(chip, &small, INK, &text);
                if next == Some(i) {
                    frame(&v, r, d(2), NEXT);
                }
                if (q.manage && i == q.selected) || self.selected == Some(id) {
                    frame(&v, crate::selection::expand(r, d(2)), d(2), INK);
                }
                hits.borrow_mut().push((hit, cmd));
            }
            if list.below > 0 {
                button(
                    list.footer - 28,
                    Button::Page(true),
                    &format!("▼ 下に {} 枚", list.below),
                );
            }
            if let Some(pointer::Hint {
                zone: DropZone::Insert { line, .. },
                ..
            }) = self.drag
            {
                v.fill(
                    Rect {
                        x: left + d(2),
                        y: line,
                        w: d(100),
                        h: d(4),
                    },
                    INK,
                );
            }
            let y = list.footer;
            if q.confirm || q.manage {
                let pane = |y, height| Rect {
                    x: d(8),
                    y: d(y),
                    w: left - d(17),
                    h: d(y + height) - d(y),
                };
                v.fill(
                    Rect {
                        x: left - d(1),
                        y: 0,
                        w: d(1),
                        h,
                    },
                    SEPARATOR,
                );
                let option = |r: Rect, cmd: Button, text: &str, key: &str| {
                    let enabled = cmd != Button::Remove || n > 0;
                    let primary = cmd == Button::SetNext;
                    let danger = matches!(cmd, Button::Yes | Button::Clear);
                    let over = enabled && self.hover == Some(cmd);
                    if primary {
                        v.fill(r, if over { ACCENT_HOVER } else { ACCENT });
                    } else if over {
                        v.fill(r, HOVER);
                    }
                    if enabled {
                        hits.borrow_mut().push((r, cmd));
                        if q.focused() == cmd {
                            frame(&v, r, d(2), INK);
                        }
                    }
                    let color = if danger {
                        DANGER
                    } else if enabled {
                        INK
                    } else {
                        BORDER
                    };
                    if key.is_empty() {
                        center(r, &body, color, text);
                    } else {
                        let size = v.measure(&body, text);
                        v.label(
                            Point(r.x + d(8), r.y + (r.h - size.1) / 2),
                            &body,
                            color,
                            text,
                        );
                        let size = v.measure(&small, key);
                        v.label(
                            Point(r.x + r.w - d(8) - size.0, r.y + (r.h - size.1) / 2),
                            &small,
                            if primary { INK } else { MUTED },
                            key,
                        );
                    }
                };
                if q.confirm {
                    hits.borrow_mut().clear();
                    center(
                        pane(8, 24),
                        &head,
                        INK,
                        &format!("{} 枚を片づけますか", q.count()),
                    );
                    center(pane(36, 18), &small, MUTED, "スタックから消えます。");
                    center(
                        pane(54, 18),
                        &small,
                        MUTED,
                        "履歴に保存した画像は残ります。",
                    );
                    option(pane(84, 32), Button::No, "やめる", "");
                    option(
                        pane(120, 32),
                        Button::Yes,
                        &format!("{} 枚を消す", q.count()),
                        "",
                    );
                } else {
                    if n > 0 {
                        let i = q.selected;
                        let suffix = if q.items[i].sent.is_some() {
                            "（貼り済み）"
                        } else if next == Some(i) {
                            "（次）"
                        } else {
                            ""
                        };
                        center(
                            pane(8, 20),
                            &head,
                            INK,
                            &format!("{} / {n} を選択{suffix}", i + 1),
                        );
                        let slot = pane(32, 104);
                        v.fill(slot, CARD);
                        image(i, slot, None);
                        option(pane(144, 32), Button::SetNext, "次にする", "Enter");
                        let row = pane(180, 32);
                        let half = (row.w - d(4)) / 2;
                        option(Rect { w: half, ..row }, Button::Move(-1), "↑ 前へ", "");
                        option(
                            Rect {
                                x: row.x + row.w - half,
                                w: half,
                                ..row
                            },
                            Button::Move(1),
                            "↓ 後へ",
                            "",
                        );
                        option(pane(212, 32), Button::Remove, "1 枚を削除", "Del");
                    }
                    let y = if let Some(deleted) = &q.undo {
                        center(
                            pane(244, 20),
                            &small,
                            MUTED,
                            &format!("{} 枚目を削除しました", deleted.index + 1),
                        );
                        option(pane(264, 32), Button::Undo, "元に戻す", "Ctrl+Z");
                        308
                    } else {
                        256
                    };
                    v.fill(pane(y - 6, 1), SEPARATOR);
                    option(
                        pane(y, 32),
                        Button::Newest,
                        if q.newest_first {
                            "撮った順にする"
                        } else {
                            "新しい順にする"
                        },
                        "N",
                    );
                    option(
                        pane(y + 32, 32),
                        Button::Blur,
                        if q.blur {
                            "ぼかしを解除"
                        } else {
                            "ぼかす"
                        },
                        "B",
                    );
                    v.fill(pane(y + 70, 1), SEPARATOR);
                    option(pane(y + 76, 32), Button::Clear, "すべて片づける…", "C");
                    option(pane(y + 108, 32), Button::Close, "閉じる", "Esc");
                    if q.remaining() < n {
                        center(pane(y + 146, 20), &small, MUTED, "✓ は貼る操作を送った印");
                    }
                }
            } else {
                if next.is_some() {
                    button(y, Button::All, PASTE_ALL_LABEL);
                }
                button(y + 40, Button::Manage, "整理…");
            }
        }

        {
            frame(&v, Rect { x: 0, y: 0, w, h }, d(1), BORDER);
        }
        Some(Frame {
            view: v,
            hits: hits.into_inner(),
        })
    }
}
const BAND_TIMER: usize = 71;
impl App {
    pub(crate) fn sync_band(&mut self) {
        if self.band.as_ref().is_none_or(|b| b.drag.is_none()) {
            self.stack.expire(Instant::now());
        }
        if self.session.is_some() || self.recording.is_some() {
            if let Some(b) = &mut self.band {
                b.hide();
            }
            return;
        }
        if !self.stack.visible(Instant::now()) {
            if self.stack.manage || self.stack.confirm {
                self.stack.close_organizer();
            }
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
                b.tick(&self.stack, Instant::now());
            }
            return true;
        }
        if b.pane.owns(msg.hwnd) {
            // A release routed to the tag instead of the capturing strip cannot
            // confirm a drop, even if WM_CAPTURECHANGED is still queued.
            if b.pointer.active()
                && matches!(
                    msg.message,
                    WM_LBUTTONUP | WM_LBUTTONDOWN | WM_RBUTTONDOWN | CLOSE_TOOLS
                )
            {
                b.cancel_pointer();
                b.update(&self.stack, Instant::now(), true);
                return true;
            }
            if msg.message == CLOSE_TOOLS {
                b.pane.close();
                b.update(&self.stack, Instant::now(), true);
                return true;
            }
            if !matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
                return false;
            }
            b.pointer.reset();
            if let Some(action) = b.pane.click(msg) {
                let same = b.pane.same_target();
                b.pane.close();
                match action {
                    pane::Action::Paste(id) => {
                        b.update(&self.stack, Instant::now(), true);
                        if same {
                            self.enqueue_paste(false, Some(id));
                        } else {
                            self.host.flash("貼り付け先が変わったため止めました。");
                        }
                        return true;
                    }
                    pane::Action::Keep(id) => {
                        if let Some(shot) = self.stack.items.iter_mut().find(|s| s.id == id) {
                            shot.sent = None;
                        }
                    }
                    pane::Action::Close => {}
                }
                b.update(&self.stack, Instant::now(), true);
            }
            return true;
        }
        if msg.hwnd != b.hwnd {
            return false;
        }
        if msg.message == LOST_POINTER {
            if (b.pointer.active() || b.drag.is_some()) && unsafe { GetCapture() != b.hwnd } {
                b.cancel_pointer();
                b.update(&self.stack, Instant::now(), true);
            }
            return true;
        }
        if msg.message == CANCEL_POINTER
            || (msg.message == WM_HOTKEY && msg.wParam == DRAG_ESCAPE as usize)
            || (b.pointer.active()
                && (matches!(msg.message, WM_RBUTTONDOWN | WM_RBUTTONUP)
                    || (msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize)))
        {
            b.cancel_pointer();
            if unsafe { IsWindowVisible(b.hwnd) != 0 } {
                b.update(&self.stack, Instant::now(), true);
            }
            return true;
        }
        if b.pointer.active() && matches!(msg.message, WM_MOUSEWHEEL | WM_KEYDOWN) {
            return true;
        }
        if msg.message == CLOSE_TOOLS {
            self.dismiss_management();
            return true;
        }
        if unsafe { IsWindowVisible(b.hwnd) == 0 } {
            return true;
        }
        if msg.message == WM_KEYDOWN && (self.stack.manage || self.stack.confirm) {
            let ctrl = unsafe { GetKeyState(VK_CONTROL as _) < 0 };
            let shift = unsafe { GetKeyState(VK_SHIFT as _) < 0 };
            if let Some(action) = self.stack.organizer_key(
                msg.wParam as u16,
                ctrl,
                shift,
                msg.lParam & (1 << 30) != 0,
            ) {
                self.stack_action(action);
            }
            return true;
        }
        if msg.message == WM_MOUSEWHEEL {
            b.pointer.reset();
            b.pressed = None;
        }
        if msg.message == WM_MOUSEWHEEL
            && !b.small
            && self.sender.pending() == 0
            && !self.stack.confirm
        {
            b.wheel += (msg.wParam >> 16) as i16 as i32;
            let ticks = b.wheel / 120;
            b.wheel %= 120;
            for _ in 0..ticks.unsigned_abs() {
                self.stack_action(Button::Page(ticks < 0));
            }
            return true;
        }
        let screen = Point(msg.pt.x, msg.pt.y);
        let limit = unsafe {
            use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
            let threshold = |axis| px(8, b.dpi).max(GetSystemMetricsForDpi(axis, b.dpi as u32));
            Point(threshold(SM_CXDRAG), threshold(SM_CYDRAG))
        };
        if b.pointer.active() && unsafe { GetCapture() != b.hwnd } {
            b.cancel_pointer();
            b.update(&self.stack, Instant::now(), true);
            return true;
        }
        if msg.message == WM_MOUSEMOVE && b.pointer.active() {
            b.pointer.motion(screen, limit);
            if !b.track(&self.stack, screen, Instant::now()) {
                b.cancel_pointer();
                b.update(&self.stack, Instant::now(), true);
            }
            return true;
        }
        if !matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
            return false;
        }
        let hit = b.hit(Point(
            msg.lParam as i16 as i32,
            (msg.lParam >> 16) as i16 as i32,
        ));
        let card = match hit {
            Some(Button::Pick(id)) if !self.stack.confirm && !b.small => Some(id),
            _ => None,
        };
        let guard = unsafe { GetDoubleClickTime() };
        if msg.message == WM_LBUTTONDOWN {
            if b.pointer.active() {
                b.cancel_pointer();
                b.update(&self.stack, Instant::now(), true);
                return true;
            }
            b.pressed = None;
            if !b.timing.accepts_down(msg.time, guard)
                || (self.sender.pending() > 0 && (card.is_none() || self.stack.progress.is_some()))
            {
                b.pointer.reset();
                return true;
            }
            if let Some(id) = card {
                if self.stack.manage {
                    b.pointer.reset();
                }
                b.pointer
                    .press(id, msg.time, screen, paste::Target::current(), guard);
                if b.pointer.pairing() {
                    b.pane.close();
                    b.update(&self.stack, Instant::now(), true);
                }
                if b.pointer.active() {
                    unsafe {
                        SetCapture(b.hwnd);
                    }
                    if unsafe { GetCapture() != b.hwnd } {
                        b.cancel_pointer();
                        return true;
                    }
                    b.pressed = hit;
                }
                return true;
            }
            b.pointer.reset();
            if hit.is_none() && b.pane.selected().is_some() {
                b.pane.close();
                b.update(&self.stack, Instant::now(), true);
            }
            b.pressed = hit;
            return true;
        }
        if b.pointer.active() {
            b.pressed = None;
            b.pointer.motion(screen, limit);
            if let Some(before) = &b.drag {
                // Missing move events (for example across a privilege boundary) must
                // not turn a release into a deletion that was never signalled.
                let preview = before.hint.zone;
                if b.track(&self.stack, screen, Instant::now())
                    && let Some(drag) = &b.drag
                    && drag.hint.zone.confirmed_by(preview)
                {
                    self.stack.drop_card(drag.hint.id, &b.rows, drag.hint.zone);
                }
                b.cancel_pointer();
                b.update(&self.stack, Instant::now(), true);
                return true;
            }
            let action = b.pointer.release(card, msg.time, paste::Target::current());
            b.release_capture();
            match action {
                Release::Select(id) => self.stack_action(Button::Pick(id)),
                Release::Paste(id, target) => self.queue_for_target(false, Some(id), Some(target)),
                Release::Changed => self.host.flash("貼り付け先が変わったため止めました。"),
                Release::NoTarget => self.host.flash("貼り付け先の入力欄を選んでください。"),
                Release::Ignore => {}
            }
        } else if let Some(action) = b.pressed.take().filter(|a| Some(*a) == hit) {
            self.stack_action(action);
        }
        true
    }
    fn stack_action(&mut self, action: Button) {
        match action {
            Button::Pick(id) => {
                let Some(i) = self.stack.items.iter().position(|s| s.id == id) else {
                    return;
                };
                if self.stack.manage {
                    self.stack.selected = i;
                } else if let Some(b) = &mut self.band {
                    let center = b.row_center(Button::Pick(id));
                    b.pane.select(id, center, Instant::now());
                }
            }
            Button::Manage => {
                self.manage_stack();
                return;
            }
            Button::Close => {
                self.dismiss_management();
                return;
            }
            Button::Move(delta) => self.stack.shift(delta, true),
            Button::SetNext => {
                self.stack.move_to_top(self.stack.selected);
                self.dismiss_management();
                return;
            }
            Button::Remove => {
                self.stack.remove_selected();
                self.stack.focus = Some(Button::Undo);
            }
            Button::Undo => {
                if !self.stack.manage
                    && let Some(b) = &mut self.band
                {
                    b.timing
                        .expand(Instant::now(), unsafe { GetMessageTime() } as u32);
                }
                self.stack.restore();
                self.stack.focus = None;
            }
            Button::Newest => self.stack.toggle_order(),
            Button::Blur => self.stack.blur = !self.stack.blur,
            Button::Clear => {
                if !self.stack.manage {
                    self.open_tools(true);
                    return;
                }
                self.stack.confirm_clear();
            }
            Button::No => {
                if !self.stack.manage {
                    self.dismiss_management();
                    return;
                }
                self.stack.confirm = false;
                self.stack.focus = None;
            }
            Button::Yes => {
                self.stack.clear();
                self.sync_band();
                return;
            }

            Button::Join => self.stack.join(),
            Button::All => {
                self.request_paste(true);
                return;
            }
            Button::Fold => {
                if let Some(b) = &mut self.band {
                    b.small = true;
                }
            }
            Button::Page(down) => {
                if let Some(b) = &mut self.band {
                    b.first =
                        Some(page(&self.stack, b.rows.len(), b.first, b.area, b.dpi).scroll(down));
                }
            }
            Button::Expand => {
                if let Some(b) = &mut self.band
                    && b.small
                {
                    b.small = false;
                    b.timing
                        .expand(Instant::now(), unsafe { GetMessageTime() } as u32);
                }
            }
        }
        if !self.stack.visible(Instant::now()) {
            self.stack.manage = false;
            self.sync_band();
            return;
        }
        if let Some(b) = &mut self.band {
            b.update(&self.stack, Instant::now(), true);
        }
    }
    pub(crate) fn manage_stack(&mut self) {
        self.open_tools(false);
    }
    fn open_tools(&mut self, confirm: bool) {
        if let Some(b) = &mut self.band {
            b.cancel_pointer();
            self.stack.manage = !confirm;
            self.stack.confirm = confirm;
            self.stack.focus = None;
            if let Some(d) = &mut self.stack.undo {
                d.removed = None;
            }
            self.stack.selected = b
                .pane
                .selected()
                .and_then(|id| self.stack.items.iter().position(|s| s.id == id))
                .or_else(|| self.stack.next())
                .unwrap_or(0);
            unsafe {
                SetWindowLongW(
                    b.hwnd,
                    GWL_EXSTYLE,
                    (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as i32,
                );
                b.update(&self.stack, Instant::now(), true);
                SetForegroundWindow(b.hwnd);
                if GetForegroundWindow() != b.hwnd {
                    self.dismiss_management();
                    self.host
                        .flash("前面にできませんでした。トレイから整理を開いてください。");
                    return;
                }
                SetFocus(b.hwnd);
            }
        }
    }
    pub(crate) fn dismiss_management(&mut self) {
        if !self.stack.manage && !self.stack.confirm {
            return;
        }
        self.stack.close_organizer();
        if let Some(b) = &mut self.band {
            unsafe {
                SetWindowLongW(
                    b.hwnd,
                    GWL_EXSTYLE,
                    (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as i32,
                );
            }
            b.small = true;
            b.hide();
        }
    }
}
const CLOSE_TOOLS: u32 = WM_APP + 81;
const CANCEL_POINTER: u32 = WM_APP + 82;
const LOST_POINTER: u32 = WM_APP + 83;
const DRAG_ESCAPE: i32 = 75;

impl Band {
    fn release_capture(&self) {
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
        }
    }
    pub(super) fn cancel_pointer(&mut self) {
        self.pointer.reset();
        self.pressed = None;
        self.release_capture();
        if let Some(drag) = self.drag.take() {
            if drag.esc {
                unsafe {
                    UnregisterHotKey(self.hwnd, DRAG_ESCAPE);
                }
            }
            self.pane.close();
            self.hover = None;
            self.timing.active = Instant::now();
            self.ages.clear();
        }
    }
    fn track(&mut self, q: &Stack, point: Point, now: Instant) -> bool {
        use pointer::Drag;
        let Some(id) = self.pointer.moved_id() else {
            return true;
        };
        let Some(shot) = q.items.iter().find(|s| s.id == id) else {
            return false;
        };
        if shot.sent.is_some() || q.confirm || self.small || !q.waiting.is_empty() {
            return false;
        }
        let start = self.drag.is_none();
        if start {
            let Some(view) = &self.view else {
                return false;
            };
            let (w, h) = view.size();
            let Point(x, y) = position(self.area, w, h);
            self.pane.close();
            self.peek = None;
            self.hover = None;
            let esc = unsafe {
                RegisterHotKey(self.hwnd, DRAG_ESCAPE, MOD_NOREPEAT, VK_ESCAPE as _) != 0
            };
            self.drag = Some(Drag::new(id, Rect { x, y, w, h }, point, esc));
        }
        let drag = self.drag.as_mut().unwrap();
        let Some(from) = self.rows.iter().position(|v| *v == id) else {
            return false;
        };
        let mut list = page(q, self.rows.len(), self.first, self.area, self.dpi);
        let (mut zone, scroll) = pointer::landing(drag.bounds, point, self.dpi, &list, from);
        let paged = drag.scroll_due(scroll, now);
        if paged && let Some(down) = scroll {
            self.first = Some(list.scroll(down));
            list = page(q, self.rows.len(), self.first, self.area, self.dpi);
            zone = pointer::landing(drag.bounds, point, self.dpi, &list, from).0;
        }
        let old = drag.hint.zone;
        drag.hint.zone = zone;
        let moved = point != drag.point;
        drag.point = point;
        let redraw = start || std::mem::discriminant(&zone) != std::mem::discriminant(&old);
        if (moved || redraw) && !self.pane.tag(shot, q.blur, drag, self.dpi, redraw) {
            return false;
        }
        if start || paged || old != zone {
            self.paint(q);
        }
        true
    }
    fn tick(&mut self, q: &Stack, now: Instant) {
        if self.drag.is_some() && !self.pointer.active() {
            self.cancel_pointer();
        }
        if self.pointer.active() {
            // Losing capture or missing the real up message is never a drop.
            let held = unsafe {
                let button = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
                    VK_LBUTTON
                } else {
                    VK_RBUTTON
                };
                GetCapture() == self.hwnd && GetAsyncKeyState(button as i32) < 0
            };
            if held {
                if let Some(drag) = &self.drag {
                    let pt = drag.point;
                    if self.track(q, pt, now) {
                        return;
                    }
                } else {
                    return;
                }
            }
            self.cancel_pointer();
        }
        self.update(q, now, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(*q.items[0].png, [1]);
        assert_eq!(q.next(), Some(0));
        q.selected = 2;
        assert_eq!(q.next(), Some(0));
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
        b.small = false;
        b.timing.expand(Instant::now(), 0);
        b.update(&q, Instant::now(), true);
        b.hover = None;
        b.pane.select(1, b.row_center(Button::Pick(1)), t);
        b.update_pane(&q, t + Duration::from_millis(250));
        assert!(b.pane.visible());
        b.pane.check_window();
        while t.elapsed() < Duration::from_secs(2) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            assert_eq!(start, GetForegroundWindow());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(b.hide());
        assert!(!b.pane.visible());
        assert_eq!(IsWindowVisible(b.hwnd), 0);
    }
}

#[cfg(test)]
mod preview {
    use super::*;
    use kakitashi_platform::clipboard::Clipboard;

    fn canvas(dpi: i32) -> Canvas {
        Canvas {
            drag: None,
            rows: vec![],
            now: Instant::now(),
            first: None,
            selected: None,
            dpi,
            area: Rect {
                x: 0,
                y: 0,
                w: px(1280, dpi),
                h: px(720, dpi),
            },
            hover: None,
            small: false,
        }
    }
    fn shots(n: usize) -> Stack {
        let mut q = Stack::default();
        for i in 0..n {
            let v = Surface::new(320, 180).unwrap();
            v.fill(
                Rect {
                    x: 0,
                    y: 0,
                    w: 320,
                    h: 180,
                },
                0x996633 + i as u32 * 0x040301,
            );
            v.fill(
                Rect {
                    x: 0,
                    y: 0,
                    w: 100,
                    h: 180,
                },
                NEXT,
            );
            v.label(
                Point(115, 42),
                &Font::semibold(68),
                INK,
                &(i + 1).to_string(),
            );
            q.add(Clipboard::image(&v).unwrap().1, Instant::now());
        }
        q
    }
    #[test]
    fn strip_actions_cover_right_edge_and_follow_state() {
        let mut q = shots(12);
        let mut c = canvas(120);
        for stage in 0..5 {
            q.manage = stage == 2;
            q.selected = 4;
            q.confirm = stage == 3;
            if stage == 1 {
                c.first = Some(2);
            } else {
                c.first = None;
            }
            if stage == 4 {
                q.items
                    .iter_mut()
                    .for_each(|s| s.sent = Some(Instant::now()));
            }
            let f = c.render(&q).unwrap();
            let (w, h) = f.view.size();
            assert!(h <= px(640, c.dpi));
            for (r, b) in &f.hits {
                assert!(r.y + r.h <= h && r.h >= px(24, c.dpi));
                if matches!(
                    b,
                    Button::Pick(_) | Button::Page(_) | Button::All | Button::Manage
                ) {
                    assert!(r.contains(Point(w - 1, r.y)));
                }
            }
            let has = |b| f.hits.iter().any(|(_, a)| *a == b);
            assert_eq!(has(Button::Clear), stage == 2);
            assert_eq!(has(Button::All), stage < 2);
            assert_eq!(has(Button::Fold), !q.manage && !q.confirm);
            assert_eq!(has(Button::Page(false)), stage == 1);
            if q.manage {
                assert_eq!(q.next(), Some(0));
                for (r, b) in &f.hits {
                    if let Button::Pick(_) = *b {
                        assert!((r.h - px(51, c.dpi)).abs() <= 1);
                    }
                }
            }
        }
    }
    #[test]
    fn switching_cards_keeps_the_open_preview_in_place() {
        let mut q = shots(5);
        let mut c = canvas(96);
        c.selected = Some(1);
        let initial = c.render(&q).unwrap();
        let size = initial.view.size();
        assert_eq!(size.0, 104);
        for i in [2, 4, 1] {
            c.hover = Some(Button::Pick(i));
            for click in [false, true] {
                if click {
                    q.selected = i as usize - 1;
                }
                // Both moving to another card and clicking reset the hover clock.
                c.selected = Some(i);
                assert_eq!(c.render(&q).unwrap().view.size(), size);
                assert_eq!(c.selected, Some(i));
            }
        }
    }
    #[test]
    fn gaps_keep_only_an_existing_preview_and_are_not_click_targets() {
        let mut c = canvas(120);
        c.selected = Some(1);
        let f = c.render(&shots(5)).unwrap();
        let r = f
            .hits
            .iter()
            .find(|(_, b)| *b == Button::Pick(1))
            .unwrap()
            .0;
        let gap = Point(r.x, r.y + r.h + 1);
        assert!(!f.hits.iter().any(|(rect, _)| rect.contains(gap)));
        assert_eq!(gap_hover(&f.hits, gap, c.selected), Some(Button::Pick(1)));
        assert_eq!(gap_hover(&f.hits, gap, None), None);
        assert_eq!(gap_hover(&f.hits, Point(r.x, r.y - 1), c.selected), None);
        assert_eq!(gap_hover(&f.hits, Point(r.x - 1, gap.1), c.selected), None);
    }
    #[test]
    fn paged_strip_and_organizer_keep_their_bounds_when_picking() {
        let mut q = shots(12);
        let mut c = canvas(120);
        for manage in [false, true] {
            q.manage = manage;
            c.selected = (!manage).then_some(1);
            let size = c.render(&q).unwrap().view.size();
            for i in [5, 8, 11, 0] {
                if manage {
                    q.selected = i;
                } else {
                    q.selected = i;
                    c.selected = Some(q.items[i].id);
                }
                assert_eq!(c.render(&q).unwrap().view.size(), size);
            }
        }
    }
    #[test]
    fn preview_delay_and_batch_suppression() {
        let item = Some(Button::Pick(1));
        assert_eq!(
            preview_index(item, Duration::from_millis(299), true, false),
            None
        );
        assert_eq!(
            preview_index(item, Duration::from_millis(300), true, false),
            Some(1)
        );
        assert_eq!(
            preview_index(item, Duration::from_secs(4), false, true),
            None
        );
        assert_eq!(preview_index(None, Duration::ZERO, true, true), None);
    }
    #[test]
    fn compact_timing_and_double_click_guard() {
        let t = Instant::now();
        let mut timer = Timing::new(t);
        let mut q = shots(2);
        assert!(timer.compact(t, true, true, &q));
        q.advance(0, t);
        assert!(timer.compact(t, true, false, &q));
        timer.expand(t, 100);
        assert!(!timer.accepts_down(599, 500));
        assert!(timer.accepts_down(600, 500));
        assert!(!timer.compact(t + Duration::from_secs(6), false, true, &q));
        assert!(!timer.compact(t + Duration::from_secs(10), false, false, &q));
        assert!(timer.compact(t + Duration::from_secs(11), false, false, &q));
        q.progress = Some((1, 2));
        assert!(timer.compact(t, false, true, &q));
    }
    #[test]
    fn opening_click_guard_never_arms_a_hidden_card() {
        let t = Instant::now();
        let mut timer = Timing::new(t);
        timer.expand(t, 100);
        let mut p = Pointer::default();
        for at in [220, 390, 610] {
            if timer.accepts_down(at, 500) {
                p.press(2, at, Point(0, 0), Some(1), 500);
            }
            assert_eq!(
                p.release(Some(2), at + 1, Some(1)),
                if at == 610 {
                    Release::Select(2)
                } else {
                    Release::Ignore
                }
            );
        }
    }
    #[test]
    fn monitor_follow_and_work_area_edges() {
        let mut follow = Follow::default();
        for x in [-1920, 0] {
            let point = Some(Point(x + 960, 540));
            assert!(!follow.sample(point));
            assert!(!follow.sample(None));
            assert!(!follow.sample(point));
            assert!(follow.sample(point));
            assert!(!follow.sample(point));
            for dpi in [96, 120, 144, 168, 192] {
                let area = Rect {
                    x,
                    y: -80,
                    w: 1920,
                    h: 1040,
                };
                let w = px(104, dpi);
                for logical in [64, 99, 119] {
                    let h = px(logical, dpi);
                    let Point(left, top) = position(area, w, h);
                    assert_eq!(left + w, x + 1920);
                    assert!((top * 2 + h - 880).abs() <= 1);
                }
            }
        }
    }
    #[test]
    fn sending_and_expiring_hold_card_locations_until_pointer_leaves() {
        let mut q = shots(5);
        let t = Instant::now();
        for dpi in [96, 120, 144, 168, 192] {
            let mut c = canvas(dpi);
            c.rows = rows_for(&q, &[], false);
            let bounds = |c: &Canvas, q: &Stack| {
                c.render(q)
                    .unwrap()
                    .hits
                    .into_iter()
                    .filter(|(_, b)| matches!(b, Button::Pick(_)))
                    .collect::<Vec<_>>()
            };
            let old = bounds(&c, &q);
            q.advance(1, t);
            assert_eq!(old, bounds(&c, &q));
            assert_eq!(age(q.items[1].sent, t + Duration::from_secs(3)), Some(3));
            q.expire(t + FADE);
            let left = bounds(&c, &q);
            assert_eq!(left[1..], old[2..]);
            assert_eq!(left.len(), 4);
            c.rows = rows_for(&q, &c.rows, false);
            assert_eq!(bounds(&c, &q)[1].0, old[1].0);
            q = shots(5);
        }
    }
    #[test]
    fn compact_shows_next_or_done_with_only_expand_action() {
        let mut c = canvas(96);
        c.small = true;
        let mut q = shots(5);
        q.items[0].sent = Some(Instant::now());
        q.selected = 3;
        let render = |q: &Stack| c.render(q).unwrap();
        let f = render(&q);
        assert_eq!(f.view.size(), (104, 99));
        assert!(matches!(f.hits.as_slice(), [(_, Button::Expand)]));
        let mut timing = Timing::new(Instant::now());
        let now = Instant::now();
        timing.expand(now, 0);
        if timing.accepts_down(100, 500) {
            q.move_to_top(0);
        }
        assert!(q.items[0].sent.is_some());
        assert_eq!(q.next(), Some(1));
        q.progress = Some((1, 4));
        assert_eq!(render(&q).view.size(), (104, 119));
        q.progress = None;
        q.blur = true;
        assert_ne!(f.view.pixels(), render(&q).view.pixels());
        q.items
            .iter_mut()
            .for_each(|s| s.sent = Some(Instant::now()));
        assert_eq!(render(&q).view.size(), (104, 64));
    }
    #[test]
    fn ordinary_deletion_keeps_a_clickable_hole_even_for_last_card() {
        let mut q = shots(2);
        let c = canvas(96);
        let before = c.render(&q).unwrap();
        let pos = |f: &Frame, b| f.hits.iter().find(|(_, cmd)| *cmd == b).unwrap().0;
        q.drop_card(1, &[1, 2], DropZone::Delete);
        let after = c.render(&q).unwrap();
        assert_eq!(pos(&before, Button::Pick(1)), pos(&after, Button::Undo));
        assert_eq!(pos(&before, Button::Pick(2)), pos(&after, Button::Pick(2)));
        q.drop_card(2, &[1, 2], DropZone::Delete);
        assert!(q.items.is_empty() && q.blocks_swap());
        assert!(
            c.render(&q)
                .unwrap()
                .hits
                .iter()
                .any(|(_, cmd)| *cmd == Button::Undo)
        );
        q.restore();
        assert_eq!(q.items[0].id, 2);
        q.drop_card(2, &[2], DropZone::Delete);
        let t = q.undo.as_ref().unwrap().removed.unwrap();
        q.expire(t + FADE - Duration::from_millis(1));
        assert!(q.blocks_swap());
        q.expire(t + FADE);
        assert!(!q.visible(t + FADE));
    }
    #[test]
    fn organizer_navigation_cancellation_and_undo() {
        let mut q = shots(12);
        q.manage = true;
        let key = |s: &mut Stack, k| s.organizer_key(k, false, false, false);
        assert!(matches!(key(&mut q, VK_RETURN), Some(Button::SetNext)));
        key(&mut q, VK_END);
        assert_eq!(q.selected, 11);
        key(&mut q, VK_PRIOR);
        assert_eq!(q.selected, 7);
        key(&mut q, VK_HOME);
        key(&mut q, VK_NEXT);
        assert_eq!(q.selected, 4);
        key(&mut q, VK_TAB);
        assert!(matches!(key(&mut q, VK_SPACE), Some(Button::Move(-1))));
        q.organizer_key(VK_TAB, false, true, false);
        assert!(matches!(key(&mut q, VK_C), Some(Button::Clear)));
        q.confirm_clear();
        assert!(matches!(key(&mut q, VK_RETURN), Some(Button::No)));
        assert_eq!(q.items.len(), 12);
        key(&mut q, VK_TAB);
        assert!(matches!(key(&mut q, VK_SPACE), Some(Button::Yes)));
        q.confirm = false;
        assert!(matches!(key(&mut q, VK_DELETE), Some(Button::Remove)));
        q.remove_selected();
        assert!(q.organizer_key(VK_DELETE, false, false, true).is_none());
        assert_eq!(q.items.len(), 11);
        assert!(matches!(
            q.organizer_key(VK_Z, true, false, false),
            Some(Button::Undo)
        ));
    }
    #[test]
    fn last_card_keeps_undo_reachable_at_every_scale() {
        let mut q = shots(2);
        q.manage = true;
        q.remove_selected();
        let last = canvas(96).render(&q).unwrap();
        assert!(last.hits.iter().any(|(_, b)| *b == Button::Remove));
        q.remove_selected();
        for dpi in [96, 120, 144, 168, 192, 216] {
            let c = canvas(dpi);
            let f = c.render(&q).unwrap();
            assert!(f.hits.iter().any(|(_, a)| *a == Button::Undo));
            assert!(!f.hits.iter().any(|(_, a)| *a == Button::Remove));
            for (r, _) in f.hits {
                assert!(r.y + r.h <= f.view.size().1 && r.x + r.w <= f.view.size().0);
            }
        }
    }
    #[test]
    fn labels_fit_at_each_scale() {
        let v = Surface::new(400, 200).unwrap();
        for dpi in [96, 120, 144, 168, 192] {
            let d = |n| px(n, dpi);
            let head = Font::semibold(d(14));
            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                let old = SelectObject(dc, head.handle());
                let mut face = [0u16; 64];
                let len = GetTextFaceW(dc, 64, face.as_mut_ptr());
                let mut tm = TEXTMETRICW::default();
                GetTextMetricsW(dc, &mut tm);
                SelectObject(dc, old);
                DeleteDC(dc);
                assert!(len > 0);
                println!(
                    "dpi={dpi} face={} weight={}",
                    String::from_utf16_lossy(&face[..len as usize]).trim_end_matches(char::from(0)),
                    tm.tmWeight
                );
                assert!(tm.tmWeight <= 600);
            }
            for (font, width, labels) in [
                (
                    head,
                    88,
                    &[
                        "貼付中 20/20",
                        "あと 20 枚",
                        "前の束あり",
                        PASTE_ALL_LABEL,
                        "貼り終わり",
                    ][..],
                ),
                (
                    Font::new(d(12)),
                    88,
                    &[
                        "▼ 下に 18 枚",
                        "▲ 上に 18 枚",
                        "押すと開く",
                        "Esc で停止",
                        "✓ 貼った",
                    ],
                ),
                (
                    Font::new(d(14)),
                    168,
                    &[
                        "次にする",
                        "1 枚を削除",
                        "元に戻す",
                        "撮った順にする",
                        "新しい順にする",
                        "ぼかしを解除",
                        "ぼかす",
                        "すべて片づける…",
                        "閉じる",
                        "やめる",
                        "20 枚を消す",
                    ],
                ),
                (
                    Font::new(d(14)),
                    82,
                    &["↑ 前へ", "↓ 後へ", "片づける", "最初から", "整理…"],
                ),
            ] {
                for label in labels {
                    let size = v.measure(&font, label);
                    assert!(
                        size.0 <= d(width) && size.1 <= d(24),
                        "{label} dpi={dpi} actual={size:?} limit={}",
                        d(width)
                    );
                }
            }
        }
    }
    #[test]
    #[ignore = "render synthetic PNGs without creating a window or writing to the clipboard"]
    fn stack_previews() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/stack-previews");
        std::fs::create_dir_all(&dir).unwrap();
        for dpi in [96, 120, 144, 168, 192] {
            for state in [
                "two",
                "five",
                "twelve",
                "twenty",
                "join",
                "partial",
                "waiting",
                "batch",
                "done",
                "manage",
                "undo",
                "confirm",
                "small",
                "blur",
                "small-done",
                "peek",
                "target",
            ] {
                let mut c = canvas(dpi);
                let mut q = shots(match state {
                    "two" => 2,
                    "twelve" => 12,
                    "twenty" | "batch" | "waiting" => 20,
                    _ => 5,
                });
                if !matches!(state, "two" | "five" | "join" | "waiting") {
                    q.items[0].sent = Some(Instant::now());
                }
                match state {
                    "join" => q.previous.push(q.items.pop().unwrap()),
                    "waiting" => q.waiting = (1..=20).collect(),
                    "batch" => {
                        q.progress = Some((1, 5));
                        c.small = true;
                    }
                    "undo" => {
                        q.manage = true;
                        q.selected = 2;
                        q.remove_selected();
                        q.focus = Some(Button::Undo);
                    }
                    "manage" => {
                        q.manage = true;
                        q.selected = 2
                    }
                    "confirm" => q.confirm = true,
                    "small" | "blur" => {
                        c.small = true;
                        q.blur = state == "blur"
                    }
                    "done" | "small-done" => {
                        c.small = state == "small-done";
                        q.items
                            .iter_mut()
                            .for_each(|s| s.sent = Some(Instant::now()))
                    }
                    "peek" => c.selected = Some(1),
                    "target" => c.hover = Some(Button::All),
                    _ => {}
                }
                let f = c.render(&q).unwrap();
                std::fs::write(
                    dir.join(format!("{state}-{dpi}.png")),
                    Clipboard::image(&f.view).unwrap().1,
                )
                .unwrap();
            }
        }
    }
}
