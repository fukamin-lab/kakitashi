// SPDX-License-Identifier: Apache-2.0

use crate::{
    diagnostics::End,
    edit::Edit,
    loupe::{Loupe, intersection, monitor_at},
    selection::{self, Handle, Resize},
};
use kakitashi_capture::Frame;
use kakitashi_doc::{AnnotDoc, Mark, Point, Rect, Shape, Style, Tool, path};
use kakitashi_platform::{
    clipboard::{Attempt, Clipboard, WriteFailure},
    gfx::{Font, Surface},
};
use kakitashi_store::Brush;
use windows_sys::Win32::Foundation::HWND;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Select(Tool),
    Color,
    Width,
    Undo,
    Redo,
    Copy,
    Cancel,
}
use Command::Select;

// Keep the original seven keys stable even when tools are grouped differently.
pub const SHORTCUTS: [Command; 9] = [
    Select(Tool::Pen),
    Select(Tool::Arrow),
    Select(Tool::Box),
    Select(Tool::Text),
    Select(Tool::Erase),
    Command::Color,
    Command::Width,
    Select(Tool::Mosaic),
    Select(Tool::Stamp),
];
const BUTTONS: [Command; 13] = [
    Select(Tool::Pen),
    Select(Tool::Arrow),
    Select(Tool::Box),
    Select(Tool::Mosaic),
    Select(Tool::Text),
    Select(Tool::Stamp),
    Select(Tool::Erase),
    Command::Color,
    Command::Width,
    Command::Undo,
    Command::Redo,
    Command::Copy,
    Command::Cancel,
];
const CELL: i32 = 64;
const HEIGHT: i32 = 46;
const BAR: i32 = CELL * BUTTONS.len() as i32;

pub struct Session {
    pub bounds: Rect,
    pub view: Box<Surface>,
    source: Surface,
    dim: Surface,
    mosaic: Option<Surface>,
    pub region: Option<Rect>,
    resize: Option<(Resize, Point)>,
    loupe: Option<Loupe>,
    painted: Option<Rect>,
    floating: Option<Rect>,
    doc: AnnotDoc,
    tool: Tool,
    pub brush: Brush,
    drag: Vec<Point>,
    pub edit: Option<Edit>,
    bar: Rect,
    pub hide_bar: bool,
    retry: Option<(Clipboard, u8)>,
    // Once the user asked for output, even a bare selection is worth retrying.
    copy_started: bool,
    pub paused: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyFailure {
    ImageFailed,
    PrepareFailed,
    BusyTimeout,
    RetryTimerFailed,
    Clipboard(WriteFailure),
}

pub enum Action {
    Refresh,
    EscapeTextCancel,
    MaskFailed,
    Copy,
    RetryCopy,
    Copied,
    CopyFailed(CopyFailure),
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
        if !view.copy(&dim, Point(0, 0), Rect { x: 0, y: 0, w, h }) {
            return None;
        }
        Some(Self {
            bounds,
            source,
            dim,
            mosaic: None,
            view,
            resize: None,
            loupe: None,
            painted: None,
            floating: None,
            region: None,
            doc: AnnotDoc::default(),
            tool: Tool::Pen,
            brush,
            drag: vec![],
            edit: None,
            bar: Rect::default(),
            hide_bar: false,
            retry: None,
            copy_started: false,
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
        selection::initial(*self.drag.first()?, *self.drag.last()?, self.bounds)
    }
    fn preview(&self) -> Option<Mark> {
        let first = *self.drag.first()?;
        let style = self.style();
        let shape = match self.tool {
            Tool::Mosaic => {
                let mut r = Rect::between(first, *self.drag.last()?);
                if r.w == 0 || r.h == 0 {
                    return None;
                }
                // Cover both sampled endpoints, including the last canvas pixel.
                r.w += 1;
                r.h += 1;
                Shape::Mosaic(r)
            }
            Tool::Pen | Tool::Arrow | Tool::Box => {
                Shape::Path(path(self.tool, &self.drag, style.width))
            }
            _ => return None,
        };
        Some(Mark { style, shape })
    }
    fn render(&self, r: Rect, preview: Option<&Mark>) -> Option<Surface> {
        let layer = Surface::new(r.w, r.h)?;
        if !layer.copy(&self.source, Point(0, 0), r) {
            return None;
        }
        let clip = Rect { x: 0, y: 0, ..r };
        layer
            .draw_region(clip, Point(r.x, r.y), || {
                kakitashi_render::draw(&layer, &self.doc, None, preview, self.mosaic.as_ref())
            })
            .then_some(layer)
    }
    fn output(&self) -> Result<Clipboard, CopyFailure> {
        if self.paused || self.edit.is_some() || self.dragging() {
            return Err(CopyFailure::ImageFailed);
        }
        let image = self
            .region
            .and_then(|r| self.render(r, None))
            .ok_or(CopyFailure::ImageFailed)?;
        Clipboard::prepare(&image).ok_or(CopyFailure::PrepareFailed)
    }

    pub fn pending(&self) -> bool {
        self.retry.is_some()
    }

    pub fn copy_step(
        &mut self,
        retry: bool,
        publish: impl FnOnce(Clipboard) -> Attempt,
        schedule: impl FnOnce() -> bool,
    ) -> Action {
        if self.paused
            || self.pending() != retry
            || self.region.is_none()
            || self.dragging()
            || self.edit.is_some()
        {
            return Action::Wait;
        }
        self.copy_started = true;
        let (clip, left) = match self.retry.take() {
            Some((clip, left)) => (Ok(clip), left),
            None => (self.output(), 34),
        };
        let reason = match clip.map(publish) {
            Err(reason) => reason,
            Ok(Attempt::Done) => return Action::Copied,
            Ok(Attempt::Failed(e)) => CopyFailure::Clipboard(e),
            Ok(Attempt::Busy(_)) if left == 0 => CopyFailure::BusyTimeout,
            Ok(Attempt::Busy(c)) => {
                if schedule() {
                    self.retry = Some((c, left - 1));
                    return if retry { Action::Wait } else { Action::Refresh };
                }
                CopyFailure::RetryTimerFailed
            }
        };
        self.suspend();
        Action::CopyFailed(reason)
    }
    fn handle(&self, p: Point) -> Option<Handle> {
        if self.edit.is_some() || !self.drag.is_empty() || (!self.hide_bar && self.bar.contains(p))
        {
            return None;
        }
        Handle::hit(self.region?, p)
    }
    pub fn cursor(&self, p: Point) -> *const u16 {
        self.resize
            .map(|(d, _)| d.handle)
            .or_else(|| self.handle(p))
            .map_or(
                windows_sys::Win32::UI::WindowsAndMessaging::IDC_CROSS,
                Handle::cursor,
            )
    }
    fn sizing_cursor(&self) -> Option<Point> {
        if let Some((_, p)) = self.resize {
            Some(p)
        } else if self.region.is_none() {
            self.drag.last().copied()
        } else {
            None
        }
    }
    pub fn paint(&mut self) -> Vec<Rect> {
        let v = self.view.as_ref();
        let current = self.region.or_else(|| self.selection());
        let old = std::mem::replace(&mut self.painted, current);
        let mut damage = Vec::new();
        // The view starts dimmed. Only restore abandoned pixels and floating UI.
        if let Some(r) = old {
            damage.extend(selection::strips(
                selection::expand(r, selection::MARGIN),
                current,
            ));
        }
        let floating = self.floating.take();
        damage.extend(floating);
        for &rect in &damage {
            v.copy(&self.dim, Point(rect.x, rect.y), rect);
        }
        let cursor = self.sizing_cursor().map(|p| self.full().clamp(p));
        if let Some(r) = current {
            // Repaint the previous floating UI where it covered the otherwise
            // reusable interior, including marks and privacy masks beneath it.
            let keep = cursor
                .and(old)
                .map(|prev| selection::expand(prev, -selection::MARGIN));
            let covered = keep
                .and_then(|k| intersection(k, floating?))
                .and_then(|part| intersection(part, r));
            let preview = self.region.and_then(|_| self.preview());
            for clip in selection::strips(r, keep).into_iter().chain(covered) {
                v.copy(&self.source, Point(clip.x, clip.y), clip);
                if (!self.doc.marks().is_empty() || preview.is_some())
                    && !v.draw_region(clip, Point(0, 0), || {
                        kakitashi_render::draw(
                            v,
                            &self.doc,
                            self.edit.as_ref().and_then(|e| e.index),
                            preview.as_ref(),
                            self.mosaic.as_ref(),
                        )
                    })
                {
                    // Never present an unmasked area as a successful preview.
                    v.fill(clip, 0);
                }
                damage.push(clip);
            }
            selection::frame(v, r, self.region.is_some() && self.edit.is_none());
            damage.extend(selection::strips(
                selection::expand(r, selection::MARGIN),
                Some(selection::expand(r, -selection::MARGIN)),
            ));
        }
        if let Some(p) = cursor {
            if !self.loupe.as_ref().is_some_and(|lens| lens.on_monitor(p)) {
                self.loupe = monitor_at(self.bounds, p).map(|(rect, dpi)| Loupe::new(rect, dpi));
            }
            self.floating = self
                .loupe
                .as_ref()
                .and_then(|lens| lens.paint(v, &self.source, p, current));
        } else if self.region.is_some() && self.edit.is_none() && !self.hide_bar {
            self.toolbar();
            self.floating = Some(self.bar);
        }
        damage.extend(self.floating);
        damage
    }
    fn toolbar(&self) {
        let v = &self.view;
        let Point(x, y) = Point(self.bar.x, self.bar.y);
        v.fill(self.bar, 0x302318);
        let f = Font::new(15);
        let thick = format!("{} px", self.brush.width());
        for (i, button) in BUTTONS.into_iter().enumerate() {
            let label = match button {
                Select(Tool::Pen) => "ペン",
                Select(Tool::Arrow) => "矢印",
                Select(Tool::Box) => "四角",
                Select(Tool::Mosaic) => "モザイク",
                Select(Tool::Text) => "文字",
                Select(Tool::Stamp) => "番号",
                Select(Tool::Erase) => "消す",
                Command::Color => "色",
                Command::Width => &thick,
                Command::Undo => "戻す",
                Command::Redo => "やり直す",
                Command::Copy if self.pending() => "待機中",
                Command::Copy => "コピー",
                Command::Cancel => "取消",
            };
            let left = x + i as i32 * CELL;
            let active = button == Select(self.tool);
            let item = Rect {
                x: left + 2,
                y: y + 4,
                w: CELL - 4,
                h: HEIGHT - 8,
            };
            if active || button == Command::Copy {
                v.fill(
                    item,
                    if button == Command::Copy {
                        0x865a02
                    } else {
                        0xdb6621
                    },
                )
            }
            if button == Command::Color {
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
                    left + (CELL - size.0) / 2 + if button == Command::Color { 9 } else { 0 },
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
        if self.dragging() {
            return Action::Wait;
        }
        let Some(r) = self.region else {
            self.drag = vec![self.full().clamp(p)];
            return Action::Grab;
        };
        if !self.hide_bar && self.bar.contains(p) {
            return self.command(BUTTONS[((p.0 - self.bar.x) / CELL) as usize]);
        }
        if let Some(handle) = self.handle(p) {
            self.resize = Some((
                Resize {
                    handle,
                    start: p,
                    original: r,
                },
                p,
            ));
            return Action::Grab;
        }
        if !r.contains(p) {
            return Action::Wait;
        }
        if self.tool == Tool::Stamp {
            self.doc.put(
                None,
                Mark {
                    style: self.style(),
                    shape: Shape::Stamp {
                        center: p,
                        number: self.doc.next_stamp(),
                    },
                },
            );
            return Action::Refresh;
        }
        if self.tool == Tool::Text {
            let text = self.doc.top(p).and_then(|i| {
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
            let (index, origin, style, body) = text.unwrap_or((None, p, self.style(), ""));
            self.edit = Edit::start(h, r, index, origin, style, body, &self.view);
            return Action::Refresh;
        }
        if self.tool == Tool::Erase {
            self.doc.erase(p);
        }
        self.drag = vec![p];
        Action::Grab
    }
    pub fn command(&mut self, command: Command) -> Action {
        if self.region.is_none() || self.dragging() {
            return Action::Wait;
        }
        match command {
            Select(tool) => {
                if tool == Tool::Mosaic && self.mosaic.is_none() {
                    self.mosaic = self.source.mosaic_source();
                    if self.mosaic.is_none() {
                        return Action::MaskFailed;
                    }
                }
                self.tool = tool;
            }
            Command::Color => self.brush.next_color(),
            Command::Width => self.brush.next_width(),
            Command::Undo => self.doc.undo(),
            Command::Redo => self.doc.redo(),
            Command::Copy => return Action::Copy,
            Command::Cancel => return Action::Cancel(End::CancelButton),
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
        self.resize.is_some() || !self.drag.is_empty()
    }
    // Losing mouse capture is not a mouse-up at the next cursor position.
    // End the current stroke at the last real sample; leave the EDIT intact.
    pub fn interrupt_drag(&mut self) {
        if let Some((_, p)) = self.resize.take() {
            self.bar = bar_at(self.bounds, self.region.unwrap(), p);
        }
        if self.region.is_some()
            && let Some(mark) = self.preview()
        {
            self.doc.put(None, mark);
        }
        self.drag.clear();
        self.hide_bar = false;
    }
    pub fn suspend(&mut self) {
        self.interrupt_drag();
        self.hold();
    }
    fn hold(&mut self) {
        self.retry = None;
        self.paused = true;
    }
    pub fn pause(&mut self) -> Action {
        if self.paused {
            return Action::Wait;
        }
        self.interrupt_drag();
        if self.region.is_none()
            || !(self.copy_started || self.doc.has_history() || self.edit.is_some())
        {
            return Action::Cancel(End::NoDraft);
        }
        self.hold();
        Action::Refresh
    }
    pub fn resume(&mut self) -> bool {
        std::mem::take(&mut self.paused)
    }
    pub fn motion(&mut self, p: Point) {
        if let Some((drag, cursor)) = &mut self.resize {
            *cursor = p;
            self.region = Some(drag.at(p, self.bounds));
            return;
        }
        let Some(&prev) = self.drag.last() else {
            return;
        };
        let q = if self.region.is_some() {
            // Keep the real stroke beyond the crop; expanding can reveal it again.
            self.full().clamp(p)
        } else {
            Point(p.0.clamp(0, self.bounds.w), p.1.clamp(0, self.bounds.h))
        };
        if prev == q {
            return;
        }
        if self.tool == Tool::Erase && self.region.is_some_and(|r| r.contains(q)) {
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
        if self.resize.take().is_some() {
            self.bar = bar_at(self.bounds, self.region.unwrap(), p);
        } else if self.region.is_some() {
            if let Some(mark) = self.preview() {
                self.doc.put(None, mark);
            }
        } else if let Some(r) = self.selection() {
            self.region = Some(r);
            self.bar = bar_at(self.bounds, r, p);
        }
        self.drag.clear();
        Action::Refresh
    }
}

fn bar_at(bounds: Rect, r: Rect, p: Point) -> Rect {
    let screen = monitor_at(bounds, p).map(|(rect, _)| rect).unwrap_or(Rect {
        x: 0,
        y: 0,
        ..bounds
    });
    let bottom = screen.y + screen.h;
    let y = if r.y + r.h + 10 + HEIGHT <= bottom {
        r.y + r.h + 10
    } else if r.y - HEIGHT - 10 >= screen.y {
        r.y - HEIGHT - 10
    } else {
        // When the crop fills this monitor, leave its top handles reachable.
        r.y.max(screen.y) + 10
    };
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
    fn pixel(s: &Surface, x: usize, y: usize) -> [u8; 4] {
        let pos = 4 * (y * s.size().0 as usize + x);
        s.pixels()[pos..pos + 4].try_into().unwrap()
    }

    #[test]
    fn mosaic_preview_matches_output_even_after_resizing_and_undo() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        s.down(h, Point(10, 5), false);
        s.up(Point(150, 95));
        s.hide_bar = true;
        let r = s.region.unwrap();
        let original = s.render(r, None).unwrap().pixels();
        assert!(s.mosaic.is_none());
        s.command(SHORTCUTS[7]);
        assert_eq!(s.tool, Tool::Mosaic);
        s.down(h, Point(123, 84), false);
        s.motion(Point(30, 22));
        s.paint();
        let preview = s.view.pixels();
        assert_eq!(pixel(&s.view, 60, 55), [59, 59, 22, 255]);
        assert_eq!(pixel(&s.view, 29, 55), [29, 55, 22, 255]);
        s.up(Point(30, 22));
        let masked = s.render(r, None).unwrap().pixels();
        for y in 22..=84 {
            for x in 30..=123 {
                let src = 4 * (y * 160 + x);
                let dst = 4 * ((y - 5) * 140 + x - 10);
                assert_eq!(&preview[src..src + 4], &masked[dst..dst + 4]);
            }
        }
        s.command(Command::Undo);
        assert_eq!(s.render(r, None).unwrap().pixels(), original);
        s.command(Command::Redo);
        s.down(h, Point(10, 5), false);
        s.up(Point(63, 29));
        let crop = s.region.unwrap();
        let cut = s.render(crop, None).unwrap();
        assert_eq!(pixel(&cut, 0, 0), [59, 35, 22, 255]);
        assert_eq!(pixel(&cut, 61, 26), [124, 55, 22, 255]);
        s.command(Select(Tool::Erase));
        s.down(h, Point(80, 40), false);
        s.up(Point(80, 40));
        assert_eq!(
            pixel(&s.render(crop, None).unwrap(), 0, 0),
            [63, 29, 22, 255]
        );
        s.command(Command::Undo);
        assert_eq!(s.render(crop, None).unwrap().pixels(), cut.pixels());
        // If a mask cannot be composited, don't prepare the original for copying.
        let grid = s.mosaic.take();
        assert!(matches!(
            s.copy_step(false, |_| panic!("unmasked copy"), || panic!()),
            Action::CopyFailed(CopyFailure::ImageFailed)
        ));
        assert!(s.paused && !s.pending() && s.has_history());
        assert_eq!(s.region, Some(crop));
        assert!(s.resume());
        s.mosaic = grid;
        assert_eq!(s.render(crop, None).unwrap().pixels(), cut.pixels());
        assert!(matches!(
            s.copy_step(false, |_| Attempt::Done, || panic!()),
            Action::Copied
        ));
    }

    #[test]
    fn clipboard_failure_keeps_marks_and_history_until_retry_succeeds() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let r = s.full();
        s.region = Some(r);
        s.command(Select(Tool::Stamp));
        s.down(std::ptr::null_mut(), Point(40, 40), false);
        s.down(std::ptr::null_mut(), Point(95, 40), false);
        s.command(Command::Undo);
        let expected = s.render(r, None).unwrap().pixels();
        for error in [
            WriteFailure::InvalidOwner,
            WriteFailure::EmptyFailed,
            WriteFailure::WriteCleared,
            WriteFailure::WritePartial,
            WriteFailure::CloseFailed,
        ] {
            let action = s.copy_step(false, |_| Attempt::Failed(error), || panic!());
            assert!(matches!(action,Action::CopyFailed(CopyFailure::Clipboard(e)) if e==error));
            assert!(s.paused && !s.pending());
            assert_eq!(s.region, Some(r));
            assert!(matches!(
                s.copy_step(true, |_| panic!(), || panic!()),
                Action::Wait
            ));
            assert!(s.resume());
            assert_eq!(s.render(r, None).unwrap().pixels(), expected);
            assert_eq!(s.doc.next_stamp(), 2);
        }
        s.command(Command::Redo);
        assert_eq!(s.doc.marks().len(), 2);
        assert!(matches!(
            s.copy_step(false, |_| Attempt::Done, || panic!()),
            Action::Copied
        ));
    }

    #[test]
    fn bare_crop_survives_busy_timeout_timer_failure_and_interrupted_retry() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let r = s.full();
        s.region = Some(r);
        assert!(matches!(
            s.copy_step(false, Attempt::Busy, || true),
            Action::Refresh
        ));
        assert!(s.pending());
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(!s.pending() && s.resume());
        assert!(matches!(
            s.copy_step(true, |_| panic!(), || panic!()),
            Action::Wait
        ));
        assert!(matches!(
            s.copy_step(false, Attempt::Busy, || false),
            Action::CopyFailed(CopyFailure::RetryTimerFailed)
        ));
        assert!(s.paused && !s.pending() && s.resume());
        assert!(matches!(
            s.copy_step(false, Attempt::Busy, || true),
            Action::Refresh
        ));
        for _ in 1..34 {
            assert!(matches!(
                s.copy_step(true, Attempt::Busy, || true),
                Action::Wait
            ));
        }
        assert!(matches!(
            s.copy_step(true, Attempt::Busy, || panic!()),
            Action::CopyFailed(CopyFailure::BusyTimeout)
        ));
        assert!(s.paused && !s.pending());
        assert_eq!(s.region, Some(r));
        assert!(matches!(
            s.escape(true, false),
            Action::Cancel(End::EscapeBackground)
        ));
        assert!(s.resume());
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(s.resume());
        assert!(matches!(
            s.copy_step(false, |_| Attempt::Done, || panic!()),
            Action::Copied
        ));
    }

    #[test]
    fn stamps_and_masks_follow_stacking_order_and_clip_to_the_crop() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let r = s.full();
        s.region = Some(r);
        s.hide_bar = true;
        s.command(Select(Tool::Stamp));
        s.down(h, Point(70, 50), false);
        s.command(Select(Tool::Mosaic));
        s.down(h, Point(30, 20), false);
        s.up(Point(130, 80));
        assert_eq!(
            pixel(&s.render(r, None).unwrap(), 59, 50),
            [59, 59, 22, 255]
        );
        s.command(Select(Tool::Stamp));
        s.down(h, Point(70, 50), false);
        let full = s.render(r, None).unwrap();
        assert_eq!(pixel(&full, 59, 50), [0x33, 0x49, 0xf4, 255]);
        let right = Rect {
            x: 70,
            y: 30,
            w: 40,
            h: 40,
        };
        let cropped = s.render(right, None).unwrap().pixels();
        let expected: Vec<_> = full.pixels().as_chunks::<{ 160 * 4 }>().0[30..70]
            .iter()
            .flat_map(|row| row[70 * 4..110 * 4].iter().copied())
            .collect();
        assert_eq!(cropped, expected);
        assert!(
            s.render(
                Rect {
                    x: 135,
                    y: 10,
                    w: 20,
                    h: 45
                },
                None
            )
            .is_some()
        );
    }

    #[test]
    fn stamp_clicks_share_toolbar_shortcuts_and_restart_at_one() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        s.region = Some(s.full());
        s.bar = Rect {
            x: 0,
            y: 0,
            w: BAR,
            h: HEIGHT,
        };
        s.down(h, Point(CELL * 5 + 10, 10), false);
        assert_eq!(s.tool, Tool::Stamp);
        assert!(SHORTCUTS[8] == Select(Tool::Stamp));
        s.hide_bar = true;
        s.down(h, Point(40, 40), false);
        s.up(Point(60, 60));
        assert!(!s.dragging());
        assert_eq!(s.doc.next_stamp(), 2);
        let rendered = s.render(s.full(), None).unwrap();
        assert_eq!(pixel(&rendered, 29, 40), [0x33, 0x49, 0xf4, 255]);
        assert!(
            rendered
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[..3] == [0, 0, 0])
        );
        s.command(SHORTCUTS[5]);
        s.command(SHORTCUTS[6]);
        s.down(h, Point(100, 50), false);
        s.command(Command::Undo);
        assert_eq!(s.doc.next_stamp(), 2);
        s.down(h, Point(115, 50), false);
        let stamp = &s.doc.marks()[1];
        assert!(matches!(
            stamp.shape,
            Shape::Stamp {
                number: 2,
                center: Point(115, 50)
            }
        ));
        assert_eq!(
            stamp.style,
            Style {
                color: 0x0066e5,
                width: 5
            }
        );
        let fresh = Session::new(Pattern.capture().unwrap(), s.brush).unwrap();
        assert_eq!(fresh.doc.next_stamp(), 1);
    }

    #[test]
    fn loupe_is_drag_only_and_restores_underlying_content() {
        let h = std::ptr::null_mut();
        let bounds = Rect {
            x: -800,
            y: 0,
            w: 800,
            h: 600,
        };
        let frame = Frame {
            bounds,
            pixels: [21, 80, 135, 255].repeat(800 * 600),
        };
        let mut s = Session::new(frame, Brush::default()).unwrap();
        // Supply a synthetic monitor so these assertions are independent of the host.
        s.loupe = Some(Loupe::new(s.full(), 96));
        s.paint();
        assert!(s.floating.is_none());
        s.down(h, Point(730, 560), false);
        s.motion(Point(50, 560));
        s.paint();
        assert!(s.region.is_none() && s.floating.is_some());
        s.motion(Point(50, 30));
        s.paint();
        let panel = s.floating.unwrap();
        assert_eq!(
            pixel(&s.view, panel.x as usize, panel.y as usize),
            [0, 0, 0, 255]
        );
        s.up(Point(50, 30));
        s.hide_bar = true;
        s.paint();
        assert!(s.floating.is_none());
        let r = s.region.unwrap();
        assert_eq!(
            s.render(r, None).unwrap().pixels(),
            [21, 80, 135, 255].repeat((r.w * r.h) as usize)
        );
        s.down(h, Point(430, 140), false);
        s.motion(Point(520, 140));
        s.paint();
        assert!(s.floating.is_none());
        s.up(Point(520, 140));
        s.paint();
        let ink = pixel(&s.view, 450, 140);
        assert_eq!(ink, [51, 73, 244, 255]);
        s.down(h, Point(390, 30), false);
        s.paint();
        assert!(s.floating.unwrap().contains(Point(450, 140)));
        assert_ne!(pixel(&s.view, 450, 140), ink);
        s.motion(Point(65, 35));
        let damage = s.paint();
        assert!(!damage.iter().any(|r| r.contains(Point(640, 400))));
        assert_eq!(pixel(&s.view, 450, 140), ink);
        s.up(Point(65, 35));
        s.paint();
        assert!(s.floating.is_none());
        assert_eq!(pixel(&s.view, 85, 55), [21, 80, 135, 255]);
        let output = s.render(s.region.unwrap(), None).unwrap();
        assert_eq!(pixel(&output, 400, 105), ink);
        assert_eq!(pixel(&output, 35, 20), [21, 80, 135, 255]);
    }

    #[test]
    fn selection_and_resize_only_dim_the_exterior() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let h = std::ptr::null_mut();
        s.down(h, Point(20, 10), false);
        s.motion(Point(140, 90));
        s.paint();
        assert_eq!(pixel(&s.view, 60, 50), [60, 50, 22, 255]);
        assert_eq!(pixel(&s.view, 6, 50), [11, 33, 19, 255]);
        assert_eq!(pixel(&s.view, 18, 50), [0, 0, 0, 255]);
        assert_eq!(pixel(&s.view, 19, 50), [255, 255, 255, 255]);
        s.up(Point(140, 90));
        s.hide_bar = true;
        s.paint();
        assert_eq!(pixel(&s.view, 60, 50), [60, 50, 22, 255]);
        assert_eq!(pixel(&s.view, 20, 50), [255, 255, 255, 255]);
        assert!(matches!(s.down(h, Point(20, 50), false), Action::Grab));
        s.paint();
        s.motion(Point(80, 35));
        let damage = s.paint();
        assert!(!damage.iter().any(|r| r.contains(Point(110, 50))));
        assert_eq!(pixel(&s.view, 60, 50), [38, 33, 19, 255]);
        assert_eq!(pixel(&s.view, 110, 50), [110, 50, 22, 255]);
        assert_eq!(pixel(&s.view, 20, 50), [18, 33, 19, 255]);
        assert!(s.output().is_err());
        s.motion(Point(0, 10));
        s.paint();
        assert_eq!(pixel(&s.view, 60, 50), [60, 50, 22, 255]);
        assert_eq!(pixel(&s.view, 80, 50), [80, 50, 22, 255]);
        s.up(Point(0, 10));
        assert_eq!(
            s.region.unwrap(),
            Rect {
                x: 0,
                y: 10,
                w: 140,
                h: 80
            }
        );
    }

    #[test]
    fn expanding_reveals_stroke_beyond_crop_and_text_keeps_its_origin() {
        use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let parent = hidden_parent();
        s.down(parent, Point(10, 5), false);
        s.up(Point(90, 95));
        s.hide_bar = true;
        s.down(parent, Point(45, 70), false);
        s.up(Point(130, 70));
        s.paint();
        assert_eq!(pixel(&s.view, 110, 70), [63, 43, 19, 255]);
        s.down(parent, Point(90, 50), false);
        s.motion(Point(145, 50));
        s.paint();
        assert_eq!(pixel(&s.view, 110, 70), [0x33, 0x49, 0xf4, 255]);
        s.up(Point(145, 50));
        let r = s.region.unwrap();
        let origin = Point(30, 22);
        s.edit = Edit::start(parent, r, None, origin, s.style(), "Text", &s.view);
        s.finish_edit();
        let before = s.render(r, None).unwrap().pixels();
        s.hide_bar = true;
        s.down(parent, Point(10, 50), false);
        s.up(Point(36, 50));
        s.command(Command::Select(Tool::Text));
        s.down(parent, Point(45, 27), true);
        assert_eq!(s.edit.as_ref().unwrap().origin, origin);
        s.finish_edit();
        s.hide_bar = true;
        s.down(parent, Point(36, 50), false);
        s.up(Point(10, 50));
        assert_eq!(s.region, Some(r));
        assert_eq!(s.render(r, None).unwrap().pixels(), before);
        unsafe {
            DestroyWindow(parent);
        }
    }

    #[test]
    fn resize_crops_fixed_marks_and_leaves_undo_redo_intact() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let h = std::ptr::null_mut();
        s.down(h, Point(10, 5), false);
        s.up(Point(150, 95));
        s.hide_bar = true;
        let original = s.region.unwrap();
        s.down(h, Point(25, 35), false);
        s.up(Point(125, 35));
        let line = s.render(original, None).unwrap().pixels();
        s.command(Command::Select(Tool::Box));
        s.down(h, Point(30, 50), false);
        s.up(Point(55, 75));
        let both = s.render(original, None).unwrap().pixels();
        assert_ne!(line, both);
        s.command(Command::Undo);
        s.down(h, Point(10, 5), false);
        s.up(Point(70, 20));
        let crop = s.region.unwrap();
        assert_eq!(
            crop,
            Rect {
                x: 70,
                y: 20,
                w: 80,
                h: 75
            }
        );
        s.command(Command::Redo);
        let cut = s.render(crop, None).unwrap();
        assert_eq!(cut.size(), (80, 75));
        let expected: Vec<_> = line
            .as_chunks::<{ 140 * 4 }>()
            .0
            .iter()
            .skip(15)
            .flat_map(|row| row[60 * 4..].iter().copied())
            .collect();
        assert_eq!(cut.pixels(), expected);
        s.paint();
        assert_eq!(pixel(&s.view, 95, 35), pixel(&cut, 25, 15));
        assert_eq!(pixel(&cut, 25, 15), [0x33, 0x49, 0xf4, 255]);
        s.down(h, Point(70, 20), false);
        s.motion(Point(10, 5));
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(s.resume() && !s.dragging());
        assert_eq!(s.region, Some(original));
        assert_eq!(s.render(original, None).unwrap().pixels(), both);
        s.hide_bar = true;
        s.command(Command::Select(Tool::Erase));
        s.down(h, Point(30, 50), false);
        s.up(Point(30, 50));
        assert_eq!(s.render(original, None).unwrap().pixels(), line);
        s.command(Command::Undo);
        assert_eq!(s.render(original, None).unwrap().pixels(), both);
        assert!(s.output().is_ok());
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
        s.command(Command::Select(Tool::Arrow));
        assert_eq!(s.tool, Tool::Arrow);
        s.command(Command::Color);
        s.command(Command::Width);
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
        for &command in &SHORTCUTS[..3] {
            s.command(command);
            s.hide_bar = true;
            s.down(h, Point(30, 35), false);
            s.motion(Point(70, 62));
            let r = s.region.unwrap();
            let expected = s.render(r, s.preview().as_ref()).unwrap().pixels();
            assert!(matches!(s.pause(), Action::Refresh));
            assert!(!s.dragging() && !s.hide_bar && s.output().is_err());
            assert!(matches!(s.pause(), Action::Wait));
            assert!(s.resume());
            assert!(!s.resume());
            s.motion(Point(99, 77));
            assert_eq!(s.render(r, None).unwrap().pixels(), expected);
            assert_eq!(s.doc.marks().len(), 1);
            s.command(Command::Undo);
            assert!(s.doc.marks().is_empty());
            assert!(matches!(s.pause(), Action::Refresh));
            assert!(s.resume());
            s.command(Command::Redo);
            assert_eq!(s.render(r, None).unwrap().pixels(), expected);
            s.command(Command::Undo);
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
        assert!(s.output().is_err());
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
        for &command in &SHORTCUTS[..3] {
            s.command(command);
            s.down(h, Point(33, 24), false);
            s.motion(Point(50, 50));
            s.up(Point(117, 65));
            let changed = s.render(r, None).unwrap().pixels();
            assert_ne!(changed, original);
            s.command(Command::Undo);
            assert_eq!(s.render(r, None).unwrap().pixels(), original);
            s.command(Command::Redo);
            assert_eq!(s.render(r, None).unwrap().pixels(), changed);
            s.command(Command::Select(Tool::Erase));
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
                    origin: Point(24, 14),
                    body,
                    size,
                },
            },
        );
        assert_ne!(s.render(r, None).unwrap().pixels(), original);
        s.doc.undo();
        assert_eq!(s.render(r, None).unwrap().pixels(), original);
        assert!(s.output().is_ok()); // allocate but never open the system clipboard
    }
}
