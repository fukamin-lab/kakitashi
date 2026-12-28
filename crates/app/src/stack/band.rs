// SPDX-License-Identifier: Apache-2.0
//! No child controls: even a click leaves the destination's keyboard focus alone.
use super::*;
use crate::loupe::px;
use kakitashi_doc::Rect;
use kakitashi_platform::gfx::{Font, Surface};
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
            WM_ERASEBKGND => 1,
            WM_CLOSE => {
                PostMessageW(h, WM_APP + 81, 0, 0);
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
    Pick(usize),
    All,
    Restart,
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
    ignore_until: Instant,
}
impl Timing {
    fn new(now: Instant) -> Self {
        Self {
            active: now,
            ignore_until: now,
        }
    }
    fn compact(
        &mut self,
        now: Instant,
        was_small: bool,
        over: bool,
        wake: bool,
        busy: bool,
        guard: Duration,
    ) -> bool {
        if wake || busy || (over && !was_small) {
            self.active = now;
        }
        let small = now.saturating_duration_since(self.active) >= Duration::from_secs(5);
        if was_small && !small {
            self.ignore_until = now + guard;
        }
        small
    }
    fn accepts_down(&self, now: Instant) -> bool {
        now >= self.ignore_until
    }
}

pub(crate) struct Band {
    hwnd: HWND,
    view: Option<Box<Surface>>,
    hits: Vec<(Rect, Button)>,
    pressed: Option<Button>,
    hover: Option<Button>,
    hovered_since: Instant,
    peek: Option<usize>,
    first: Option<usize>,
    anchor: (usize, Option<usize>, Option<usize>),
    wheel: i32,
    timing: Timing,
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
fn page(q: &Stack, first: Option<usize>, area: Rect, dpi: i32) -> layout::Layout {
    layout::arrange(
        &q.items.iter().map(|s| s.sent.is_some()).collect::<Vec<_>>(),
        q.next(),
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
) -> Option<usize> {
    match hover {
        Some(Button::Pick(i)) if allowed && (open || elapsed >= Duration::from_millis(300)) => {
            Some(i)
        }
        _ => None,
    }
}
// Keep the last image across the narrow gaps between cards, for hover only.
fn gap_hover(hits: &[(Rect, Button)], p: Point, peek: Option<usize>) -> Option<Button> {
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
    }
    pub(crate) fn hide(&mut self) -> bool {
        self.pressed = None;
        self.hover = None;
        self.peek = None;
        self.first = None;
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
        let Some((area, dpi)) = work_area(q.anchor, q.manage || q.confirm) else {
            return;
        };
        if wake {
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
        let busy = !q.waiting.is_empty() || q.manage || q.confirm || q.progress.is_some();
        let small = self.timing.compact(
            now,
            self.small,
            over,
            wake,
            busy,
            Duration::from_millis(unsafe { GetDoubleClickTime() }.into()),
        );
        let anchor = (q.items.len(), q.next(), q.manage.then_some(q.selected));
        let first = if self.anchor != anchor {
            None
        } else {
            self.first
        };
        if wake || self.hover != hover || self.anchor != anchor {
            self.hovered_since = now;
        }
        let peek = preview_index(
            hover,
            now.saturating_duration_since(self.hovered_since),
            !small && !q.manage && !q.confirm && q.progress.is_none() && q.waiting.is_empty(),
            self.peek.is_some(),
        );
        if !wake
            && self.anchor == anchor
            && self.peek == peek
            && self.first == first
            && hover != Some(Button::All)
            && (self.area, self.dpi, self.hover, self.small) == (area, dpi, hover, small)
            && unsafe { IsWindowVisible(self.hwnd) != 0 }
        {
            return;
        }
        self.anchor = anchor;
        self.first = first;
        self.peek = peek;
        self.area = area;
        self.dpi = dpi;
        self.hover = hover;
        self.small = small;
        self.paint(q);
    }
    fn paint(&mut self, q: &Stack) {
        let mut buf = [0u16; 256];
        let len = if self.hover == Some(Button::All) {
            unsafe { GetWindowTextW(GetForegroundWindow(), buf.as_mut_ptr(), 256) as usize }
        } else {
            0
        };
        let canvas = Canvas {
            first: self.first,
            peek: self.peek,
            dpi: self.dpi,
            area: self.area,
            hover: self.hover,
            small: self.small,
        };
        let Some(Frame { view: v, hits }) =
            canvas.render(q, &String::from_utf16_lossy(&buf[..len]))
        else {
            return;
        };
        let (w, h) = v.size();
        self.hits = hits;
        unsafe {
            SetWindowLongPtrW(
                self.hwnd,
                GWLP_USERDATA,
                v.as_ref() as *const Surface as isize,
            );
            self.view = Some(v);
            let x = self.area.x + self.area.w - w;
            let y = self.area.y + (self.area.h - h) / 2;
            let visible = IsWindowVisible(self.hwnd) != 0;
            let mut r = RECT::default();
            if !visible
                || GetWindowRect(self.hwnd, &mut r) == 0
                || (r.left, r.top, r.right, r.bottom) != (x, y, x + w, y + h)
            {
                SetWindowPos(
                    self.hwnd,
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
            InvalidateRect(self.hwnd, null_mut(), 0);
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
    first: Option<usize>,
    peek: Option<usize>,
    dpi: i32,
    area: Rect,
    hover: Option<Button>,
    small: bool,
}
impl Canvas {
    fn render(&self, q: &Stack, title: &str) -> Option<Frame> {
        let d = |n| px(n, self.dpi);
        let n = q.items.len();
        if q.count() == 0 {
            return None;
        }
        let next = q.next();
        let list = page(q, self.first, self.area, self.dpi);
        let peek = self.peek;
        let tip = self.hover == Some(Button::All) && !self.small && !q.manage && !q.confirm;
        let left = if q.manage || q.confirm || tip || peek.is_some() {
            d(202)
        } else {
            0
        };
        let w = left + d(104);
        let h = if self.small {
            d(if next.is_some() { 99 } else { 64 })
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
        let font = Font::new(d(13));
        let label = |x, y, t: &str| v.label(Point(x, y), &font, INK, t);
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
        let image = |i: usize, r: Rect| {
            if let Some(img) = q.items[i].thumbnail() {
                if q.blur {
                    let tiny = img.fit(7, 5);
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
        if self.small && self.hover == Some(Button::Expand) {
            v.fill(Rect { x: 0, y: 0, w, h }, HOVER);
        }
        let bar = card(32, 4);
        v.fill(bar, SEPARATOR);
        let filled = bar.w * (n - q.remaining()) as i32 / n.max(1) as i32;
        if filled > 0 {
            v.fill(Rect { w: filled, ..bar }, NEXT);
        }
        if self.small {
            if let Some(i) = next {
                center(strip(8, 20), &head, INK, &format!("次 {} / {n}", i + 1));
                let slot = card(44, 47);
                v.fill(slot, CARD);
                image(i, slot);
            } else {
                center(strip(8, 20), &head, INK, "貼り終わり");
                center(strip(40, 16), &small, MUTED, "押すと開く");
            }
            hits.borrow_mut()
                .push((Rect { x: 0, y: 0, w, h }, Button::Expand));
        } else {
            let caption = if let Some((done, total)) = q.progress {
                format!("貼付中 {done}/{total}")
            } else if !q.waiting.is_empty() {
                format!("離すと {} 枚", q.waiting.len())
            } else if let Some(i) = next {
                if i == 0 && q.remaining() == n {
                    format!("{n} 枚")
                } else {
                    format!("次 {} / {n}", i + 1)
                }
            } else {
                "貼り終わり".into()
            };
            center(strip(8, 20), &head, INK, &caption);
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
                let i = row.index;
                let y = row.y;
                let r = card(y, row.height);
                let hit = strip(y, row.height);
                let cmd = Button::Pick(i);
                if self.hover == Some(cmd) {
                    v.fill(hit, HOVER);
                }
                if Some(i) == next {
                    v.fill(r, NEXT);
                    center(card(y + 2, 24), &head, BASE, &format!("{}　次", i + 1));
                    let slot = Rect {
                        x: r.x + d(3),
                        w: r.w - 2 * d(3),
                        ..card(y + 27, 50)
                    };
                    v.fill(slot, CARD);
                    image(i, slot);
                } else if q.items[i].sent.is_some() {
                    center(
                        Rect { w: d(40), ..r },
                        &small,
                        MUTED,
                        &format!("✓ {}", i + 1),
                    );
                    image(
                        i,
                        Rect {
                            x: r.x + d(44),
                            w: d(39),
                            ..card(y + 1, 22)
                        },
                    );
                } else {
                    v.fill(r, CARD);
                    image(i, r);
                    let chip = Rect {
                        w: d(24),
                        h: d(18),
                        ..r
                    };
                    v.fill(chip, BASE);
                    center(chip, &small, INK, &(i + 1).to_string());
                }
                if q.manage && i == q.selected {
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
                        image(i, slot);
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
                if q.progress.is_some() {
                    center(strip(y, 32), &small, INK, "Esc で停止");
                } else if next.is_none() {
                    button(y, Button::Restart, "最初から");
                    button(y + 36, Button::Clear, "片づける");
                    button(y + 72, Button::Manage, "整理…");
                } else {
                    button(y, Button::All, PASTE_ALL_LABEL);
                    v.fill(card(y + 39, 1), SEPARATOR);
                    button(y + 48, Button::Manage, "整理…");
                }
                if tip {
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
        if self.session.is_some() || self.recording.is_some() {
            if let Some(b) = &mut self.band {
                b.hide();
            }
            return;
        }
        self.stack.expire(Instant::now());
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
        if msg.hwnd != b.hwnd {
            return false;
        }
        if msg.message == WM_APP + 81 {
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
        if !matches!(msg.message, WM_LBUTTONDOWN | WM_LBUTTONUP) {
            return false;
        }
        if self.sender.pending() > 0 {
            b.pressed = None;
            return true;
        }
        let hit = b.hit(Point(
            msg.lParam as i16 as i32,
            (msg.lParam >> 16) as i16 as i32,
        ));
        if msg.message == WM_LBUTTONDOWN {
            b.pressed = hit.filter(|_| b.timing.accepts_down(Instant::now()));
            return true;
        }
        if let Some(action) = b.pressed.take().filter(|a| Some(*a) == hit) {
            self.stack_action(action);
        }
        true
    }
    fn stack_action(&mut self, action: Button) {
        match action {
            Button::Pick(i) => self.stack.selected = i,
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
            Button::Restart => {
                for shot in &mut self.stack.items {
                    shot.sent = None;
                }
            }
            Button::Page(down) => {
                if let Some(b) = &mut self.band {
                    b.first = Some(page(&self.stack, b.first, b.area, b.dpi).scroll(down));
                }
            }
            Button::Expand => {}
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
            self.stack.manage = !confirm;
            self.stack.confirm = confirm;
            self.stack.focus = None;
            if let Some(d) = &mut self.stack.undo {
                d.removed = None;
            }
            self.stack.selected = self.stack.next().unwrap_or(0);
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
            b.hide();
        }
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
        assert_eq!(q.items[0].png, [1]);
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

#[cfg(test)]
mod preview {
    use super::*;
    use kakitashi_platform::clipboard::Clipboard;

    fn canvas(dpi: i32) -> Canvas {
        Canvas {
            first: None,
            peek: None,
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
            let f = c.render(&q, "").unwrap();
            let (w, h) = f.view.size();
            assert!(h <= px(640, c.dpi));
            for (r, b) in &f.hits {
                assert!(r.y + r.h <= h && r.h >= px(24, c.dpi));
                if matches!(
                    b,
                    Button::Pick(_)
                        | Button::Page(_)
                        | Button::All
                        | Button::Manage
                        | Button::Restart
                ) {
                    assert!(r.contains(Point(w - 1, r.y)));
                }
            }
            let has = |b| f.hits.iter().any(|(_, a)| *a == b);
            assert_eq!(has(Button::Clear), matches!(stage, 2 | 4));
            assert_eq!(has(Button::All), stage < 2);
            assert_eq!(has(Button::Restart), stage == 4);
            assert_eq!(has(Button::Page(false)), stage == 1);
            if q.manage {
                assert_eq!(q.next(), Some(0));
                for (r, b) in &f.hits {
                    if let Button::Pick(i) = *b {
                        assert_eq!(r.h == px(80, c.dpi), i == 0);
                    }
                }
            }
        }
    }
    #[test]
    fn switching_cards_keeps_the_open_preview_in_place() {
        let mut q = shots(5);
        let mut c = canvas(96);
        c.peek = Some(0);
        let initial = c.render(&q, "").unwrap();
        let size = initial.view.size();
        assert_eq!(size.0, 306);
        for i in [1, 3, 0] {
            c.hover = Some(Button::Pick(i));
            for click in [false, true] {
                if click {
                    q.selected = i;
                }
                // Both moving to another card and clicking reset the hover clock.
                c.peek = preview_index(c.hover, Duration::ZERO, true, c.peek.is_some());
                assert_eq!(c.render(&q, "").unwrap().view.size(), size);
                assert_eq!(c.peek, Some(i));
            }
        }
    }
    #[test]
    fn gaps_keep_only_an_existing_preview_and_are_not_click_targets() {
        let mut c = canvas(120);
        c.peek = Some(0);
        let f = c.render(&shots(5), "").unwrap();
        let r = f
            .hits
            .iter()
            .find(|(_, b)| *b == Button::Pick(0))
            .unwrap()
            .0;
        let gap = Point(r.x, r.y + r.h + 1);
        assert!(!f.hits.iter().any(|(rect, _)| rect.contains(gap)));
        assert_eq!(gap_hover(&f.hits, gap, c.peek), Some(Button::Pick(0)));
        assert_eq!(gap_hover(&f.hits, gap, None), None);
        assert_eq!(gap_hover(&f.hits, Point(r.x, r.y - 1), c.peek), None);
        assert_eq!(gap_hover(&f.hits, Point(r.x - 1, gap.1), c.peek), None);
    }
    #[test]
    fn paged_strip_and_organizer_keep_their_bounds_when_picking() {
        let mut q = shots(12);
        let mut c = canvas(120);
        for manage in [false, true] {
            q.manage = manage;
            c.peek = (!manage).then_some(0);
            let size = c.render(&q, "").unwrap().view.size();
            for i in [5, 8, 11, 0] {
                if manage {
                    q.selected = i;
                } else {
                    q.selected = i;
                    c.peek = Some(i);
                }
                assert_eq!(c.render(&q, "").unwrap().view.size(), size);
            }
        }
    }
    #[test]
    fn preview_delay_and_batch_suppression() {
        let item = Some(Button::Pick(0));
        assert_eq!(
            preview_index(item, Duration::from_millis(299), true, false),
            None
        );
        assert_eq!(
            preview_index(item, Duration::from_millis(300), true, false),
            Some(0)
        );
        assert_eq!(
            preview_index(item, Duration::from_secs(4), false, true),
            None
        );
        assert_eq!(preview_index(None, Duration::ZERO, true, true), None);
    }
    #[test]
    fn compact_timing_and_double_click_guard() {
        let base = Instant::now();
        let at = |ms| base + Duration::from_millis(ms);
        let guard = Duration::from_millis(500);
        let mut t = Timing::new(base);
        assert!(!t.compact(at(4999), false, false, false, false, guard));
        assert!(t.compact(at(5000), false, false, false, false, guard));
        assert!(t.compact(at(7100), true, true, false, false, guard));
        assert_eq!(t.active, base);
        assert!(!t.compact(at(7200), true, true, true, false, guard));
        assert!(!t.accepts_down(at(7699)));
        assert!(t.accepts_down(at(7700)));
        assert!(!t.compact(at(12200), false, true, false, false, guard));
        assert!(t.compact(at(17200), false, false, false, false, guard));
        assert!(!t.compact(at(18000), true, false, true, false, guard));
        assert!(!t.accepts_down(at(18001)));
        assert!(!t.compact(at(25000), false, false, false, true, guard));
    }
    #[test]
    fn compact_shows_next_or_done_with_only_expand_action() {
        let mut c = canvas(96);
        c.small = true;
        let mut q = shots(5);
        q.items[0].sent = Some(Instant::now());
        q.selected = 3;
        let render = |q: &Stack| c.render(q, "").unwrap();
        let f = render(&q);
        assert_eq!(f.view.size(), (104, 99));
        assert!(matches!(f.hits.as_slice(), [(_, Button::Expand)]));
        let mut timing = Timing::new(Instant::now());
        let now = Instant::now();
        timing.compact(now, true, true, true, false, Duration::from_millis(500));
        if timing.accepts_down(now + Duration::from_millis(100)) {
            q.move_to_top(0);
        }
        assert!(q.items[0].sent.is_some());
        assert_eq!(q.next(), Some(1));
        q.blur = true;
        assert_ne!(f.view.pixels(), render(&q).view.pixels());
        q.items
            .iter_mut()
            .for_each(|s| s.sent = Some(Instant::now()));
        assert_eq!(render(&q).view.size(), (104, 64));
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
        let last = canvas(96).render(&q, "").unwrap();
        assert!(last.hits.iter().any(|(_, b)| *b == Button::Remove));
        q.remove_selected();
        for dpi in [96, 120, 144, 168, 192, 216] {
            let c = canvas(dpi);
            let f = c.render(&q, "").unwrap();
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
                        "離すと 20 枚",
                        "次 20 / 20",
                        PASTE_ALL_LABEL,
                        "貼り終わり",
                    ][..],
                ),
                (
                    Font::new(d(12)),
                    88,
                    &["▼ 下に 18 枚", "▲ 上に 18 枚", "押すと開く"],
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
                    "batch" => q.progress = Some((1, 5)),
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
                    "peek" => c.peek = Some(1),
                    "target" => c.hover = Some(Button::All),
                    _ => {}
                }
                let f = c.render(&q, "合成テストの貼り付け先").unwrap();
                std::fs::write(
                    dir.join(format!("{state}-{dpi}.png")),
                    Clipboard::image(&f.view).unwrap().1,
                )
                .unwrap();
            }
        }
    }
}
