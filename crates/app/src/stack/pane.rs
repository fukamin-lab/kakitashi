// SPDX-License-Identifier: Apache-2.0
//! A second non-activating popup. It never expands the hit area of the strip.
use super::*;
use std::thread::JoinHandle;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Paste(u64),
    Keep(u64),
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Selection {
    id: u64,
    center: i32,
    clicked: Instant,
}
impl Selection {
    fn ready(self, now: Instant) -> bool {
        now.saturating_duration_since(self.clicked) >= Duration::from_millis(250)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Tip,
    Hover(u64),
    Detail(u64),
}
#[derive(PartialEq, Eq)]
struct Key {
    target: Option<paste::Target>,
    content: Content,
    pos: Rect,
    dpi: i32,
    title: String,
    sent: bool,
    blur: bool,
    ready: bool,
    number: usize,
}
#[derive(Default)]
pub(super) struct Pane {
    hwnd: HWND,
    view: Option<Box<Surface>>,
    hits: Vec<(Rect, Action)>,
    pressed: Option<Action>,
    key: Option<Key>,
    selection: Option<Selection>,
    worker: Option<(u64, JoinHandle<Option<Image>>)>,
    full: Option<(u64, Option<Image>)>,
}
impl Drop for Pane {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
fn bounds(area: Rect, dpi: i32, center: i32, content: Content, aspect: (i32, i32)) -> Rect {
    let d = |v| px(v, dpi);
    let (mw, mh, extra) = match content {
        Content::Detail(_) => (416, 300, 112),
        Content::Hover(_) => (202, 105, 16),
        Content::Tip => (202, 0, 174),
    };
    let w = d(mw).min(area.w - d(104)).max(1);
    let edge = d(8);
    let inner = (w - 2 * edge).max(1);
    let height = (inner * aspect.1 / aspect.0.max(1)).min(d(mh));
    let h = (height + d(extra)).min(area.h - 2 * edge).max(1);
    Rect {
        x: area.x + area.w - d(104) - w,
        y: (center - h / 2).clamp(
            area.y + edge,
            (area.y + area.h - edge - h).max(area.y + edge),
        ),
        w,
        h,
    }
}
fn title() -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(GetForegroundWindow(), buf.as_mut_ptr(), 256) } as usize;
    if n == 0 {
        return "貼り付け先を確認してください".into();
    }
    String::from_utf16_lossy(&buf[..n]).replace(['\r', '\n'], " ")
}
fn shortened(v: &Surface, font: &Font, body: &str, w: i32) -> String {
    if v.measure(font, body).0 <= w {
        return body.into();
    }
    let mut out = String::new();
    for ch in body.chars() {
        if v.measure(font, &format!("{out}{ch}…")).0 > w {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}
type PaneFrame = (Box<Surface>, Vec<(Rect, Action)>);
fn render(k: &Key, img: Option<&Image>) -> Option<PaneFrame> {
    let d = |v| px(v, k.dpi);
    let Rect { w, h, .. } = k.pos;
    let v = Box::new(Surface::new(w, h)?);
    v.fill(Rect { x: 0, y: 0, w, h }, BASE);
    let body = Font::new(d(13));
    let head = Font::semibold(d(14));
    let mut hits = vec![];
    if k.content == Content::Tip {
        v.label(Point(d(8), d(10)), &head, INK, "貼り付け先");
        let mut rest = k.title.as_str();
        for line in 0..7 {
            let part = shortened(&v, &body, rest, w - d(16));
            let text = if line < 6 && part != rest {
                part.trim_end_matches('…')
            } else {
                &part
            };
            v.label(Point(d(8), d(36 + line * 18)), &body, INK, text);
            if part == rest || text.is_empty() {
                break;
            }
            rest = &rest[text.len()..];
        }
    } else {
        let detail = matches!(k.content, Content::Detail(_));
        let slot = Rect {
            x: d(8),
            y: if detail { d(32) } else { d(8) },
            w: w - 2 * d(8),
            h: (h - d(if detail { 112 } else { 16 })).max(1),
        };
        if let Some(img) = img {
            draw_image(&v, img, slot, k.blur, None);
        }
        if let Content::Detail(id) = k.content {
            let label = if k.sent {
                "✓ 貼った".to_owned()
            } else {
                format!("{} 枚目", k.number)
            };
            v.label(Point(d(8), d(8)), &head, INK, &label);
            let destination = shortened(&v, &body, &format!("貼り付け先　{}", k.title), w - d(16));
            v.label(Point(d(8), h - d(72)), &body, MUTED, &destination);
            let actions: &[(&str, Action)] = if k.sent {
                &[
                    ("もう一度貼る", Action::Paste(id)),
                    ("残す", Action::Keep(id)),
                    ("閉じる", Action::Close),
                ]
            } else {
                &[("貼る", Action::Paste(id)), ("閉じる", Action::Close)]
            };
            let unit = (w - d(12)) / actions.len() as i32;
            for (j, &(text, act)) in actions.iter().enumerate() {
                let r = Rect {
                    x: d(8) + unit * j as i32,
                    y: h - d(40),
                    w: unit - d(4),
                    h: d(32),
                };
                frame(&v, r, d(1), BORDER);
                let text = shortened(&v, &body, text, r.w - d(4));
                let Point(tw, th) = v.measure(&body, &text);
                v.label(
                    Point(r.x + (r.w - tw) / 2, r.y + (r.h - th) / 2),
                    &body,
                    INK,
                    &text,
                );
                hits.push((r, act));
            }
        }
    }
    frame(&v, Rect { x: 0, y: 0, w, h }, d(1), BORDER);
    Some((v, hits))
}
impl Pane {
    #[cfg(test)]
    pub(super) fn check_window(&self) {
        unsafe {
            let mut attr = 0;
            assert_ne!(GetWindowDisplayAffinity(self.hwnd, &mut attr), 0);
            assert_eq!(attr, WDA_EXCLUDEFROMCAPTURE);
            assert_eq!(
                SendMessageW(self.hwnd, WM_MOUSEACTIVATE, 0, 0),
                MA_NOACTIVATE as isize
            );
        }
    }
    pub(super) fn visible(&self) -> bool {
        !self.hwnd.is_null() && unsafe { IsWindowVisible(self.hwnd) != 0 }
    }
    pub(super) fn owns(&self, h: HWND) -> bool {
        !h.is_null() && h == self.hwnd
    }
    pub(super) fn over(&self) -> bool {
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt) != 0 && self.owns(WindowFromPoint(pt)) }
    }
    pub(super) fn selected(&self) -> Option<u64> {
        self.selection.map(|s| s.id)
    }
    // Pair detection is complete before this single-click action arrives.
    pub(super) fn select(&mut self, id: u64, center: i32, now: Instant) {
        let toggle = self.selected() == Some(id);
        self.close();
        if toggle {
            return;
        }
        self.selection = Some(Selection {
            id,
            center,
            clicked: now,
        });
    }
    fn conceal(&mut self) -> bool {
        self.key = None;
        self.hits.clear();
        self.pressed = None;
        unsafe {
            if self.hwnd.is_null() || IsWindowVisible(self.hwnd) == 0 {
                return true;
            }
            ShowWindow(self.hwnd, SW_HIDE);
            IsWindowVisible(self.hwnd) == 0
        }
    }
    pub(super) fn close(&mut self) -> bool {
        if self
            .worker
            .as_ref()
            .is_some_and(|(_, thread)| thread.is_finished())
        {
            self.worker = None;
        }
        self.selection = None;
        self.full = None;
        let ok = self.conceal();
        if ok && !self.hwnd.is_null() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            self.view = None;
        }
        ok
    }
    pub(super) fn click(&mut self, m: &MSG) -> Option<Action> {
        let pt = Point(m.lParam as i16 as i32, (m.lParam >> 16) as i16 as i32);
        let hit = self
            .hits
            .iter()
            .find(|(r, _)| r.contains(pt))
            .map(|(_, a)| *a);
        if m.message == WM_LBUTTONDOWN {
            self.pressed = hit;
            None
        } else {
            self.pressed.take().filter(|a| Some(*a) == hit)
        }
    }
}

impl Band {
    pub(super) fn row_center(&self, b: Button) -> i32 {
        let h = self.view.as_ref().map_or(0, |v| v.size().1);
        self.area.y
            + (self.area.h - h) / 2
            + self
                .hits
                .iter()
                .find(|(_, a)| *a == b)
                .map_or(h / 2, |(r, _)| r.y + r.h / 2)
    }
    pub(super) fn update_pane(&mut self, q: &Stack, now: Instant) {
        if self.small || q.manage || q.confirm || !q.waiting.is_empty() || q.progress.is_some() {
            self.pane.close();
            return;
        }
        let (content, center) = if self.hover == Some(Button::All) {
            (Content::Tip, self.row_center(Button::All))
        } else if let Some(sel) = self.pane.selection {
            if !sel.ready(now) {
                return;
            }
            (Content::Detail(sel.id), sel.center)
        } else if let Some(id) = self.peek {
            (Content::Hover(id), self.row_center(Button::Pick(id)))
        } else {
            self.pane.close();
            return;
        };
        let p = &mut self.pane;
        let mut aspect = (1, 1);
        let mut sent = false;
        let mut number = 0;
        let mut img = None;
        if let Content::Hover(id) | Content::Detail(id) = content {
            let Some((index, shot)) = q.items.iter().enumerate().find(|(_, s)| s.id == id) else {
                p.close();
                return;
            };
            sent = shot.sent.is_some();
            number = q.items[..=index]
                .iter()
                .filter(|s| s.sent.is_none())
                .count();
            img = shot.thumbnail();
            if let Some(thumb) = img {
                aspect = (thumb.w, thumb.h);
            }
            if matches!(content, Content::Detail(_)) && !q.blur {
                p.inspect(shot, self.dpi);
                if let Some((_, Some(full))) = &p.full {
                    img = Some(full);
                }
            }
        }
        let pos = bounds(self.area, self.dpi, center, content, aspect);
        let target = if matches!(content, Content::Hover(_)) {
            None
        } else {
            paste::Target::current()
        };
        let title = if matches!(content, Content::Hover(_)) {
            String::new()
        } else {
            title()
        };
        let key = Key {
            content,
            pos,
            dpi: self.dpi,
            title,
            sent,
            blur: q.blur,
            ready: p.full.is_some(),
            number,
            target,
        };
        if p.key.as_ref() == Some(&key) {
            return;
        }
        if p.hwnd.is_null() {
            let Some(h) = popup() else {
                p.close();
                return;
            };
            p.hwnd = h;
        }
        let Some((v, hits)) = render(&key, img) else {
            p.close();
            return;
        };
        // Finishing the high-quality decode must not swallow a button release.
        if !p.key.as_ref().is_some_and(|old| {
            old.target == key.target
                && old.content == key.content
                && old.pos == key.pos
                && old.sent == key.sent
        }) {
            p.pressed = None;
        }
        p.key = Some(key);
        p.hits = hits;
        present_popup(p.hwnd, &mut p.view, v, Point(pos.x, pos.y));
    }
}
impl Pane {
    fn inspect(&mut self, shot: &Shot, dpi: i32) {
        // One decoder at a time. Stale results are never shown for another shot.
        if self
            .worker
            .as_ref()
            .is_some_and(|(_, thread)| thread.is_finished())
            && let Some((id, thread)) = self.worker.take()
        {
            let decoded = thread.join().ok().flatten();
            if id == shot.id {
                self.full = Some((id, decoded));
            }
        }
        if self.full.is_none() && self.worker.is_none() {
            let png = shot.png.clone();
            let task = std::thread::Builder::new()
                .name("stack-preview".into())
                .spawn(move || Some(Image::decode(&png)?.fit_average(px(400, dpi), px(300, dpi))));
            match task {
                Ok(task) => self.worker = Some((shot.id, task)),
                Err(_) => self.full = Some((shot.id, None)),
            }
        }
    }
    pub(super) fn same_target(&self) -> bool {
        self.key
            .as_ref()
            .is_some_and(|k| k.target == paste::Target::current())
    }
}
impl Pane {
    pub(super) fn tag(
        &mut self,
        shot: &Shot,
        blur: bool,
        drag: &pointer::Drag,
        dpi: i32,
        redraw: bool,
    ) -> bool {
        use pointer::DropZone::*;
        let d = |v| px(v, dpi);
        let (label, border) = match drag.hint.zone {
            Delete => ("離すと削除", DANGER),
            Outside => ("離すと元のまま", BORDER),
            _ => ("", BORDER),
        };
        let (w, h) = (d(104), d(if label.is_empty() { 66 } else { 88 }));
        let at = drag.point;
        let Some((area, _)) = work_area(at, false) else {
            return false;
        };
        let x = (at.0 - d(118)).clamp(area.x, (area.x + area.w - w).max(area.x));
        let y = (at.1 + d(12)).clamp(area.y, (area.y + area.h - h).max(area.y));
        if self.hwnd.is_null() {
            let Some(hwnd) = popup() else {
                return false;
            };
            self.hwnd = hwnd;
        }
        if redraw || self.view.is_none() {
            let Some(v) = Surface::new(w, h) else {
                return false;
            };
            v.fill(Rect { x: 0, y: 0, w, h }, BASE);
            if let Some(img) = shot.thumbnail() {
                draw_image(
                    &v,
                    img,
                    Rect {
                        x: d(8),
                        y: d(8),
                        w: d(88),
                        h: d(50),
                    },
                    blur,
                    None,
                );
            }
            if !label.is_empty() {
                let font = Font::new(d(12));
                let tw = v.measure(&font, label).0;
                v.label(
                    Point((w - tw) / 2, d(64)),
                    &font,
                    if border == DANGER { DANGER } else { INK },
                    label,
                );
            }
            frame(&v, Rect { x: 0, y: 0, w, h }, d(2), border);
            present_popup(self.hwnd, &mut self.view, Box::new(v), Point(x, y));
            self.visible()
        } else {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                ) != 0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement_and_actions_at_all_scales() {
        for dpi in [96, 120, 144, 168, 192] {
            for x in [-1920, 0] {
                let area = Rect {
                    x,
                    y: -60,
                    w: 1920,
                    h: 1040,
                };
                for center in [-60, 460, 980] {
                    for content in [Content::Hover(1), Content::Detail(1), Content::Tip] {
                        let pos = bounds(area, dpi, center, content, (4, 3));
                        assert_eq!(pos.x + pos.w + px(104, dpi), area.x + area.w);
                        assert!(pos.x >= x && pos.y >= area.y + px(8, dpi));
                        assert!(pos.y + pos.h <= area.y + area.h - px(8, dpi));
                        assert!(pos.h <= px(412, dpi));
                        for sent in [false, true] {
                            let key = Key {
                                content,
                                pos,
                                dpi,
                                title: "合成".repeat(48),
                                sent,
                                blur: false,
                                ready: false,
                                number: 20,
                                target: None,
                            };
                            let (_, hits) = render(&key, None).unwrap();
                            if matches!(content, Content::Detail(_)) {
                                assert_eq!(hits.len(), if sent { 3 } else { 2 });
                                assert_eq!(hits[0].1, Action::Paste(1));
                                assert_eq!(hits.iter().any(|(_, a)| *a == Action::Keep(1)), sent);
                                for (r, _) in hits {
                                    assert!(
                                        r.x >= 0
                                            && r.y >= 0
                                            && r.x + r.w <= pos.w
                                            && r.y + r.h <= pos.h
                                    );
                                }
                            } else {
                                assert!(hits.is_empty());
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn selection_does_not_reorder_or_reset_sent_and_respects_delay() {
        let mut stack = Stack::default();
        let mut pane = Pane::default();
        let t = Instant::now();
        for i in 0..3 {
            stack.add(vec![i], t);
        }
        stack.advance(2, t);
        let guard = Duration::from_millis(500);
        pane.select(stack.items[2].id, 100, t);
        let sel = pane.selection.unwrap();
        assert!(!sel.ready(t + Duration::from_millis(249)));
        assert!(sel.ready(t + Duration::from_millis(250)));
        assert_eq!(pane.selected(), Some(3));
        assert_eq!(stack.next(), Some(0));
        assert_eq!(stack.items[2].sent, Some(t));
        pane.select(3, 110, t + guard + Duration::from_millis(1));
        assert!(pane.selected().is_none());
    }
}

#[cfg(test)]
#[test]
#[ignore = "synthetic PNG decode and inspection benchmark; no desktop interaction"]
fn inspection_cost() {
    use kakitashi_platform::clipboard::Clipboard;
    // PROCESS_MEMORY_COUNTERS_EX, private commit at the measured checkpoints.
    #[repr(C)]
    struct Counters {
        size: u32,
        faults: u32,
        values: [usize; 9],
    }
    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(h: *mut std::ffi::c_void, c: *mut Counters, n: u32) -> i32;
    }
    fn private() -> usize {
        let n = size_of::<Counters>() as u32;
        let mut c = Counters {
            size: n,
            faults: 0,
            values: [0; 9],
        };
        unsafe {
            assert_ne!(
                GetProcessMemoryInfo(
                    windows_sys::Win32::System::Threading::GetCurrentProcess(),
                    &mut c,
                    n
                ),
                0
            );
        }
        c.values[8]
    }
    for (w, h) in [(3840, 2160), (1080, 8192)] {
        let png = {
            let v = Surface::new(w, h).unwrap();
            for y in (0..h).step_by(16) {
                v.fill(
                    Rect { x: 0, y, w, h: 16 },
                    if y % 32 == 0 { 0x777777 } else { 0xabcdef },
                );
            }
            Clipboard::image(&v).unwrap().1
        };
        let before = private();
        let t = Instant::now();
        let full = Image::decode(&png).unwrap();
        let avg = full.fit_average(400, 300);
        let elapsed = t.elapsed();
        let both = private();
        drop(full);
        println!(
            "{w}x{h}: decode+average={elapsed:?}, private before={before} decoded+scaled={both} after={} preview={}x{} bytes={}",
            private(),
            avg.w,
            avg.h,
            avg.pixels.len()
        );
    }
}
