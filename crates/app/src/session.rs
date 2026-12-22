// SPDX-License-Identifier: Apache-2.0

use crate::{diagnostics::End, edit::Edit};
use kakitashi_capture::Frame;
use kakitashi_doc::{AnnotDoc, Mark, Point, Rect, Shape, Style, Tool, path};
use kakitashi_platform::{
    clipboard::Clipboard,
    gfx::{Font, Surface},
};
use kakitashi_store::Brush;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::*,
};

const TOOLS: [Tool; 5] = [Tool::Pen, Tool::Arrow, Tool::Box, Tool::Text, Tool::Erase];
const CELL: i32 = 64;
const HEIGHT: i32 = 46;
const BUTTONS: i32 = 11;
const BAR: i32 = CELL * BUTTONS;

pub struct Session {
    pub bounds: Rect,
    pub view: Box<Surface>,
    source: Surface,
    dim: Surface,
    pub region: Option<Rect>,
    layer: Option<Surface>,
    doc: AnnotDoc,
    tool: Tool,
    pub brush: Brush,
    drag: Vec<Point>,
    pub edit: Option<Edit>,
    bar: Rect,
    pub hide_bar: bool,
    pub pending: bool,
    pub paused: bool,
}
pub enum Action {
    Refresh,
    EscapeTextCancel,
    Copy,
    Cancel(End),
    Grab,
    Wait,
}
impl Session {
    pub fn new(mut frame: Frame, brush: Brush) -> Option<Self> {
        let bounds = frame.bounds;
        let (w, h) = (bounds.w, bounds.h);
        let source = Surface::new(w, h)?;
        source.load(&frame.pixels);
        for px in frame.pixels.as_chunks_mut::<4>().0 {
            for c in &mut px[..3] {
                *c = (*c / 2) + 8;
            }
        }
        let dim = Surface::new(w, h)?;
        dim.load(&frame.pixels);
        let view = Box::new(Surface::new(w, h)?);
        Some(Self {
            bounds,
            source,
            dim,
            view,
            layer: None,
            region: None,
            doc: AnnotDoc::default(),
            tool: Tool::Pen,
            brush,
            drag: vec![],
            edit: None,
            bar: Rect::default(),
            hide_bar: false,
            pending: false,
            paused: false,
        })
    }
    fn full(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            ..self.bounds
        }
    }
    fn style(&self) -> Style {
        Style {
            // Win32 COLORREF is 0x00BBGGRR.
            color: self.brush.rgb().swap_bytes() >> 8,
            width: self.brush.width(),
        }
    }
    fn selection(&self) -> Option<Rect> {
        let r = Rect::between(*self.drag.first()?, *self.drag.last()?);
        (r.w > 0 && r.h > 0).then_some(r)
    }
    fn preview(&self) -> Option<Mark> {
        if self.drag.is_empty() || self.tool == Tool::Erase {
            return None;
        }
        let style = self.style();
        Some(Mark {
            style,
            shape: Shape::Path(path(self.tool, &self.drag, style.width)),
        })
    }
    fn render(&self, r: Rect, preview: Option<&Mark>) -> Option<&Surface> {
        let layer = self.layer.as_ref()?;
        if !layer.copy(&self.source, Point(0, 0), r) {
            return None;
        }
        kakitashi_render::draw(
            layer,
            &self.doc,
            self.edit.as_ref().and_then(|e| e.index),
            preview,
        );
        Some(layer)
    }
    pub fn output(&self) -> Option<Clipboard> {
        if self.paused || self.edit.is_some() || !self.drag.is_empty() {
            return None;
        }
        Clipboard::prepare(self.render(self.region?, None)?)
    }
    pub fn paint(&self) {
        let v = &self.view;
        v.copy(&self.dim, Point(0, 0), self.full());
        if let Some(r) = self.region.or_else(|| self.selection()) {
            let at = Point(r.x, r.y);
            v.fill(
                Rect {
                    x: r.x - 2,
                    y: r.y - 2,
                    w: r.w + 4,
                    h: r.h + 4,
                },
                0xffb84a,
            );
            if self.region.is_none() {
                v.copy(&self.source, at, r);
                let p = Point(r.x.min(self.bounds.w - 158), (r.y - 37).max(0));
                v.fill(
                    Rect {
                        x: p.0,
                        y: p.1,
                        w: 156,
                        h: 32,
                    },
                    0x332417,
                );
                v.label(
                    p.offset(10, 4),
                    &Font::new(16),
                    0xffffff,
                    &format!("{} × {} px", r.w, r.h),
                );
            } else if let Some(layer) = self.render(r, self.preview().as_ref()) {
                v.copy(layer, at, Rect { x: 0, y: 0, ..r });
                if self.edit.is_none() && !self.hide_bar {
                    self.toolbar()
                }
            }
        }
    }
    fn toolbar(&self) {
        let v = &self.view;
        let Point(x, y) = Point(self.bar.x, self.bar.y);
        v.fill(self.bar, 0x302318);
        let f = Font::new(15);
        let thick = format!("{} px", self.brush.width());
        let labels = [
            "ペン",
            "矢印",
            "四角",
            "文字",
            "消す",
            "色",
            &thick,
            "戻す",
            "やり直す",
            if self.pending {
                "待機中"
            } else {
                "コピー"
            },
            "取消",
        ];
        for (i, label) in labels.iter().enumerate() {
            let left = x + i as i32 * CELL;
            let active = TOOLS.get(i) == Some(&self.tool);
            let item = Rect {
                x: left + 2,
                y: y + 4,
                w: CELL - 4,
                h: HEIGHT - 8,
            };
            if active || i == 9 {
                v.fill(item, if i == 9 { 0x865a02 } else { 0xdb6621 })
            }
            if i == 5 {
                v.fill(
                    Rect {
                        x: left + 7,
                        y: y + 14,
                        w: 18,
                        h: 18,
                    },
                    0xffffff,
                );
                v.fill(
                    Rect {
                        x: left + 8,
                        y: y + 15,
                        w: 16,
                        h: 16,
                    },
                    self.style().color,
                );
            }
            let size = v.measure(&f, label);
            v.label(
                Point(
                    left + (CELL - size.0) / 2 + if i == 5 { 9 } else { 0 },
                    y + (HEIGHT - size.1) / 2,
                ),
                &f,
                0xffffff,
                label,
            );
        }
    }
    pub fn down(&mut self, h: HWND, p: Point, double: bool) -> Action {
        if self.edit.is_some() {
            self.finish_edit();
            return Action::Refresh;
        }
        let Some(r) = self.region else {
            self.drag = vec![p];
            return Action::Grab;
        };
        if !self.hide_bar && self.bar.contains(p) {
            return self.command(((p.0 - self.bar.x) / CELL) as usize);
        }
        if !r.contains(p) {
            return Action::Wait;
        }
        let q = r.local(p);
        if self.tool == Tool::Text {
            let text = self.doc.top(q).and_then(|i| {
                let m = &self.doc.marks()[i];
                if let Shape::Text { origin, body, .. } = &m.shape {
                    Some((Some(i), *origin, m.style, body.as_str()))
                } else {
                    None
                }
            });
            if text.is_some() && !double {
                return Action::Wait;
            }
            let (index, origin, style, body) = text.unwrap_or((None, q, self.style(), ""));
            self.edit = Edit::start(h, r, index, origin, style, body, &self.view);
            return Action::Refresh;
        }
        if self.tool == Tool::Erase {
            self.doc.erase(q);
        }
        self.drag = vec![q];
        Action::Grab
    }
    pub fn command(&mut self, i: usize) -> Action {
        if self.region.is_none() || !self.drag.is_empty() {
            return Action::Wait;
        }
        match i {
            0..=4 => self.tool = TOOLS[i],
            5 => self.brush.next_color(),
            6 => self.brush.next_width(),
            7 => self.doc.undo(),
            8 => self.doc.redo(),
            9 => return Action::Copy,
            10 => return Action::Cancel(End::CancelButton),
            _ => return Action::Wait,
        }
        Action::Refresh
    }
    pub fn escape(&mut self, background: bool, repeated: bool) -> Action {
        if background {
            return Action::Cancel(End::EscapeBackground);
        }
        // Holding Esc must not cancel the EDIT and then discard the draft.
        if repeated {
            return Action::Wait;
        }
        // EDIT is the only transient editor. The original mark stays in the
        // document until finish_edit commits a replacement.
        if self.edit.take().is_some() {
            self.hide_bar = false;
            return Action::EscapeTextCancel;
        }
        Action::Cancel(End::Escape)
    }
    pub fn finish_edit(&mut self) {
        self.hide_bar = false;
        if let Some(e) = self.edit.take() {
            let body = e.body();
            if !body.trim().is_empty() {
                let size = self.view.measure(&e.font, &body);
                self.doc.put(
                    e.index,
                    Mark {
                        style: e.style,
                        shape: Shape::Text {
                            body,
                            origin: e.origin,
                            size,
                        },
                    },
                );
            }
        }
    }
    pub fn has_history(&self) -> bool {
        self.doc.has_history()
    }
    pub fn dragging(&self) -> bool {
        !self.drag.is_empty()
    }
    // Losing mouse capture is not a mouse-up at the next cursor position.
    // End the current stroke at the last real sample; leave the EDIT intact.
    pub fn interrupt_drag(&mut self) {
        if self.region.is_some()
            && let Some(mark) = self.preview()
        {
            self.doc.put(None, mark);
        }
        self.drag.clear();
        self.hide_bar = false;
    }
    pub fn pause(&mut self) -> Action {
        if self.paused {
            return Action::Wait;
        }
        self.interrupt_drag();
        if self.region.is_none() || !(self.doc.has_history() || self.edit.is_some()) {
            return Action::Cancel(End::NoDraft);
        }
        self.pending = false;
        self.paused = true;
        Action::Refresh
    }
    pub fn resume(&mut self) -> bool {
        std::mem::take(&mut self.paused)
    }
    pub fn motion(&mut self, p: Point) {
        let Some(&prev) = self.drag.last() else {
            return;
        };
        let q = if let Some(r) = self.region {
            r.local(r.clamp(p))
        } else {
            Point(p.0.clamp(0, self.bounds.w), p.1.clamp(0, self.bounds.h))
        };
        if prev == q {
            return;
        }
        if self.region.is_some() && self.tool == Tool::Erase {
            self.doc.erase(q);
        }
        if self.drag.len() > 1 && (self.region.is_none() || self.tool != Tool::Pen) {
            self.drag.pop();
        }
        self.drag.push(q);
    }
    pub fn up(&mut self, p: Point) -> Action {
        if !self.dragging() {
            return Action::Wait;
        }
        self.motion(p);
        if self.region.is_some() {
            if let Some(mark) = self.preview() {
                self.doc.put(None, mark);
            }
        } else if let Some(r) = self.selection() {
            self.layer = Surface::new(r.w, r.h);
            if self.layer.is_none() {
                return Action::Cancel(End::LayerFailed);
            }
            self.region = Some(r);
            self.bar = bar_at(self.bounds, r, p);
        }
        self.drag.clear();
        Action::Refresh
    }
}

fn bar_at(bounds: Rect, r: Rect, p: Point) -> Rect {
    let mut screen = Rect {
        x: 0,
        y: 0,
        ..bounds
    };
    unsafe {
        let m = MonitorFromPoint(
            POINT {
                x: p.0 + bounds.x,
                y: p.1 + bounds.y,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(m, &mut info) != 0 {
            let b = info.rcMonitor;
            screen = Rect {
                x: b.left - bounds.x,
                y: b.top - bounds.y,
                w: b.right - b.left,
                h: b.bottom - b.top,
            };
        }
    }
    let mut y = r.y + r.h + 10;
    if y + HEIGHT > screen.y + screen.h {
        y = r.y - HEIGHT - 10
    }
    Rect {
        x: (r.x + (r.w - BAR) / 2).clamp(screen.x, screen.x + (screen.w - BAR).max(0)),
        y: y.clamp(screen.y, screen.y + (screen.h - HEIGHT).max(0)),
        w: BAR,
        h: HEIGHT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kakitashi_capture::CaptureBackend;
    struct Pattern;
    impl CaptureBackend for Pattern {
        fn capture(&self) -> Option<Frame> {
            let bounds = Rect {
                x: -80,
                y: -20,
                w: 160,
                h: 100,
            };
            let pixels = (0..100)
                .flat_map(|y| (0..160).flat_map(move |x| [x, y, 22, 255]))
                .collect();
            Some(Frame { bounds, pixels })
        }
    }
    #[test]
    fn next_capture_keeps_brush_but_starts_with_pen() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        assert_eq!(
            s.style(),
            Style {
                color: 0x3349f4,
                width: 2
            }
        );
        s.down(std::ptr::null_mut(), Point(10, 5), false);
        s.up(Point(150, 95));
        s.command(1);
        assert_eq!(s.tool, Tool::Arrow);
        s.command(5);
        s.command(6);
        let next = Session::new(Pattern.capture().unwrap(), s.brush).unwrap();
        assert_eq!(next.tool, Tool::Pen);
        assert_eq!(
            next.style(),
            Style {
                color: 0x0066e5,
                width: 5
            }
        );
    }
    #[test]
    fn focus_loss_preserves_partial_stroke_and_history_without_copying() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        assert!(matches!(s.pause(), Action::Cancel(End::NoDraft)));
        let h = std::ptr::null_mut();
        s.down(h, Point(10, 5), false);
        s.up(Point(150, 95));
        assert!(matches!(s.pause(), Action::Cancel(End::NoDraft)));
        for tool in 0..3 {
            s.command(tool);
            s.hide_bar = true;
            s.down(h, Point(30, 35), false);
            s.motion(Point(70, 62));
            let r = s.region.unwrap();
            let expected = s.render(r, s.preview().as_ref()).unwrap().pixels();
            assert!(matches!(s.pause(), Action::Refresh));
            assert!(!s.dragging() && !s.hide_bar && s.output().is_none());
            assert!(matches!(s.pause(), Action::Wait));
            assert!(s.resume());
            assert!(!s.resume());
            s.motion(Point(99, 77));
            assert_eq!(s.render(r, None).unwrap().pixels(), expected);
            assert_eq!(s.doc.marks().len(), 1);
            s.command(7);
            assert!(s.doc.marks().is_empty());
            assert!(matches!(s.pause(), Action::Refresh));
            assert!(s.resume());
            s.command(8);
            assert_eq!(s.render(r, None).unwrap().pixels(), expected);
            s.command(7);
        }
    }
    fn hidden_parent() -> HWND {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let parent = unsafe {
            CreateWindowExW(
                0,
                kakitashi_platform::wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                160,
                100,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!parent.is_null());
        parent
    }
    #[test]
    fn escape_cancels_only_the_edit_then_requires_a_fresh_press() {
        use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        assert!(matches!(
            s.escape(false, false),
            Action::Cancel(End::Escape)
        ));
        let parent = hidden_parent();
        let r = s.full();
        s.region = Some(r);
        for body in ["元の文字", "やり直し"] {
            s.edit = Edit::start(parent, r, None, Point(1, 1), s.style(), body, &s.view);
            s.finish_edit();
        }
        s.doc.undo();
        for index in [None, Some(0)] {
            s.edit = Edit::start(parent, r, index, Point(1, 1), s.style(), "未確定", &s.view);
            assert!(matches!(s.escape(false, true), Action::Wait));
            assert!(s.edit.is_some());
            assert!(matches!(s.escape(false, false), Action::EscapeTextCancel));
            assert!(s.edit.is_none() && s.region.is_some());
            assert_eq!(s.doc.marks().len(), 1);
            assert!(
                matches!(&s.doc.marks()[0].shape, Shape::Text { body, .. } if body == "元の文字")
            );
            assert!(matches!(s.escape(false, true), Action::Wait));
            assert!(matches!(
                s.escape(false, false),
                Action::Cancel(End::Escape)
            ));
        }
        s.doc.redo();
        assert_eq!(s.doc.marks().len(), 2);
        s.doc.undo();
        s.doc.undo();
        assert!(s.doc.marks().is_empty());
        s.edit = Edit::start(parent, r, None, Point(1, 1), s.style(), "入力中", &s.view);
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(matches!(
            s.escape(true, false),
            Action::Cancel(End::EscapeBackground)
        ));
        drop(s);
        unsafe {
            DestroyWindow(parent);
        }
    }
    #[test]
    fn focus_loss_keeps_live_edit_and_text_selection() {
        use windows_sys::Win32::UI::{
            Controls::{EM_GETSEL, EM_SETSEL},
            WindowsAndMessaging::*,
        };
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let parent = hidden_parent();
        let r = s.full();
        s.region = Some(r);
        s.edit = Edit::start(parent, r, None, Point(1, 1), s.style(), "入力途中", &s.view);
        let hwnd = s.edit.as_ref().unwrap().hwnd;
        unsafe {
            SendMessageW(hwnd, EM_SETSEL, 1, 3);
        }
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(s.resume());
        let e = s.edit.as_ref().unwrap();
        assert_eq!(e.hwnd, hwnd);
        assert_eq!(e.body(), "入力途中");
        assert_eq!(
            unsafe { SendMessageW(hwnd, EM_GETSEL, 0, 0) },
            (3 << 16) | 1
        );
        s.finish_edit();
        assert_eq!(s.doc.marks().len(), 1);
        unsafe {
            DestroyWindow(parent);
        }
    }
    #[test]
    fn capture_select_draw_undo_and_copy_without_desktop() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let h = std::ptr::null_mut();
        assert!(s.output().is_none());
        s.down(h, Point(20, 10), false);
        s.up(Point(20, 10));
        assert!(s.region.is_none());
        s.down(h, Point(140, 90), false);
        s.up(Point(20, 10));
        let r = s.region.unwrap();
        s.paint();
        let original = s.render(r, None).unwrap().pixels();
        let expected: Vec<u8> = (10..90)
            .flat_map(|y| (20..140).flat_map(move |x| [x, y, 22, 255]))
            .collect();
        assert_eq!(original, expected);
        s.hide_bar = true;
        for tool in 0..3 {
            s.command(tool);
            s.down(h, Point(33, 24), false);
            s.motion(Point(50, 50));
            s.up(Point(117, 65));
            let changed = s.render(r, None).unwrap().pixels();
            assert_ne!(changed, original);
            s.command(7);
            assert_eq!(s.render(r, None).unwrap().pixels(), original);
            s.command(8);
            assert_eq!(s.render(r, None).unwrap().pixels(), changed);
            s.command(4);
            s.down(h, Point(33, 24), false);
            s.up(Point(33, 24));
            assert_eq!(s.render(r, None).unwrap().pixels(), original);
        }
        let style = s.style();
        let body = "注釈\nTest".to_string();
        let size = s.view.measure(&Font::new(style.font_px()), &body);
        s.doc.put(
            None,
            Mark {
                style,
                shape: Shape::Text {
                    origin: Point(4, 4),
                    body,
                    size,
                },
            },
        );
        assert_ne!(s.render(r, None).unwrap().pixels(), original);
        s.doc.undo();
        assert_eq!(s.render(r, None).unwrap().pixels(), original);
        assert!(s.output().is_some()); // allocate but never open the system clipboard
    }
}
