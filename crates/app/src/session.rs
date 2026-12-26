// SPDX-License-Identifier: Apache-2.0

use crate::{
    diagnostics::End,
    edit::Edit,
    loupe::{Loupe, intersection, monitor_at},
    selection::{self, Handle, Resize},
    toolbar::Toolbar,
    toolbar::mode::{Drive, Mode, ModeBar},
};
use kakitashi_capture::Frame;
use kakitashi_doc::{AnnotDoc, Mark, Point, Rect, Shape, Style, Tool, path};
use kakitashi_platform::{
    clipboard::{Attempt, Clipboard, WriteFailure},
    gfx::Surface,
};
use kakitashi_store::Brush;
use std::time::Instant;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT, VK_TAB};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Capture(Mode),
    ScrollBy(Drive),
    Pick,
    Ruler,
    ReadQr,
    ReadOcr,
    Select(Tool),
    Swatch(u32),
    Width,
    Undo,
    Redo,
    Copy,
    Reselect,
    Cancel,
}
use Command::Select;

pub struct Session {
    pub bounds: Rect,
    pub view: Box<Surface>,
    pub(crate) source: Surface,
    pub reader: Option<crate::reader::Panel>,
    reader_damage: Vec<Rect>,
    dim: Surface,
    mosaic: Option<Surface>,
    pub region: Option<Rect>,
    picture: Option<Rect>,
    resize: Option<(Resize, Point)>,
    loupe: Option<Loupe>,
    pub(crate) aiming: Option<Point>,
    pub(crate) ruling: bool,
    pub(crate) origin: Option<Point>,
    painted: Option<Rect>,
    floating: Option<Rect>,
    doc: AnnotDoc,
    tool: Tool,
    pub brush: Brush,
    drag: Vec<Point>,
    pub edit: Option<Edit>,
    bar: Toolbar,
    // Installed once, only after foreground confirmation. Never recreated by reselect.
    modes: Option<ModeBar>,
    actions: Toolbar,
    action_damage: Option<Rect>,
    pub hide_bar: bool,
    retry: Option<(Clipboard, u8)>,
    // Once the user asked for output, even a bare selection is worth retrying.
    copy_started: bool,
    pub save_image: bool,
    pub baked: Option<Vec<u8>>,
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
    Record(Rect),
    Scroll { region: Rect, drive: Drive },
    ReadQr,
    ReadOcr,
    Refresh,
    RequestReturn,
    EscapeTextCancel,
    Reselect,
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
            reader: None,
            reader_damage: Vec::new(),
            dim,
            mosaic: None,
            view,
            resize: None,
            loupe: None,
            aiming: None,
            ruling: false,
            origin: None,
            painted: None,
            floating: None,
            region: None,
            picture: None,
            doc: AnnotDoc::default(),
            tool: Tool::Pen,
            brush,
            drag: vec![],
            edit: None,
            bar: Toolbar::default(),
            modes: None,
            actions: Toolbar::default(),
            action_damage: None,
            hide_bar: false,
            retry: None,
            copy_started: false,
            save_image: false,
            baked: None,
            paused: false,
        })
    }
    pub fn from_image(
        bounds: Rect,
        image: kakitashi_platform::image::Image,
        brush: Brush,
    ) -> Option<Self> {
        let (w, h) = (image.w, image.h);
        if w <= 0
            || h <= 0
            || w > bounds.w
            || h > bounds.h
            || image.pixels.len() != (w * h * 4) as usize
        {
            return None;
        }
        let r = Rect {
            x: (bounds.w - w) / 2,
            y: (bounds.h - h) / 2,
            w,
            h,
        };
        let len = (bounds.w as usize)
            .checked_mul(bounds.h as usize)?
            .checked_mul(4)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).ok()?;
        pixels.resize(len, 32);
        for (j, row) in image.pixels.chunks_exact((w * 4) as usize).enumerate() {
            let i = (((j + r.y as usize) * bounds.w as usize) + r.x as usize) * 4;
            pixels[i..i + row.len()].copy_from_slice(row);
        }
        let mut s = Self::new(Frame { bounds, pixels }, brush)?;
        s.picture = Some(r);
        s.region = Some(r);
        s.layout_controls(r);
        Some(s)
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
        let a = *self.drag.first()?;
        let b = *self.drag.last()?;
        let screen = self.drag_bounds();
        let r = selection::initial(screen.local(a), screen.local(b), screen)?;
        Some(Rect {
            x: screen.x + r.x,
            y: screen.y + r.y,
            ..r
        })
    }

    fn drag_bounds(&self) -> Rect {
        self.modes
            .as_ref()
            .filter(|m| m.mode != Mode::Region)
            .map_or_else(
                || self.picture.unwrap_or_else(|| self.full()),
                |m| m.drag_screen,
            )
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
    fn output(&mut self) -> Result<Clipboard, CopyFailure> {
        if self.paused || self.reader.is_some() || self.edit.is_some() || self.dragging() {
            return Err(CopyFailure::ImageFailed);
        }
        let image = self
            .region
            .and_then(|r| self.render(r, None))
            .ok_or(CopyFailure::ImageFailed)?;
        let (clip, png) = Clipboard::image(&image).ok_or(CopyFailure::PrepareFailed)?;
        self.baked = self.save_image.then_some(png);
        Ok(clip)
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
            || self.reader.is_some()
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
    fn layout_controls(&mut self, region: Rect) {
        self.actions.anchor(&self.view, self.bounds, region);
        self.bar = Toolbar::at(&self.view, self.bounds, region, self.actions.bounds);
    }

    fn panel_at(&self, p: Point) -> Option<&Toolbar> {
        [&self.actions, &self.bar]
            .into_iter()
            .find(|bar| !self.hide_bar && bar.bounds.contains(p))
    }

    pub fn action_bounds(&self) -> Option<Rect> {
        let area = if self.mode_bar().is_some() {
            self.floating
        } else {
            self.action_damage
        };
        area.map(|r| Rect {
            x: self.bounds.x + r.x,
            y: self.bounds.y + r.y,
            ..r
        })
    }

    fn handle(&self, p: Point) -> Option<Handle> {
        if self.edit.is_some() || !self.drag.is_empty() || self.panel_at(p).is_some() {
            return None;
        }
        Handle::hit(self.region?, p)
    }
    pub(crate) fn over_controls(&self, p: Point) -> bool {
        if self.region.is_some() {
            self.panel_at(p).is_some()
        } else {
            self.mode_bar().and_then(|m| m.panel_at(p)).is_some()
        }
    }
    pub fn cursor(&self, p: Point) -> *const u16 {
        if self.mode_bar().and_then(|bar| bar.panel_at(p)).is_some() {
            return windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW;
        }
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
    // Draw only into the transient preview. paint() restores this rectangle
    // from the dimmed frame before editing, just like the loupe.
    pub fn activation_hint(&mut self, cursor: Point) {
        let (screen, dpi) = monitor_at(self.bounds, cursor).unwrap_or((self.full(), 96));
        self.draw_hint(screen, dpi);
    }
    fn draw_hint(&mut self, screen: Rect, dpi: i32) {
        let Some(hint) = kakitashi_platform::host::notice_image(
            "クリックで範囲選択を開始。起動キーで取消（10 秒で閉じます）",
            screen.w,
            dpi,
        ) else {
            return;
        };
        let (w, h) = hint.size();
        let x = screen.x + (screen.w - w) / 2;
        let y = screen.y + crate::loupe::px(24, dpi).min((screen.h - h).max(0));
        if self
            .view
            .copy(&hint, Point(x, y), Rect { x: 0, y: 0, w, h })
        {
            self.floating = Some(Rect { x, y, w, h });
        }
    }
    pub fn begin_selection(&mut self, cursor: Point, guard: Option<Instant>) {
        let (screen, dpi) = monitor_at(self.bounds, cursor).unwrap_or((self.full(), 96));
        let mut bar = ModeBar::new(&self.view, screen, dpi);
        bar.ignore_until = guard;
        self.modes = Some(bar);
    }

    fn mode_bar(&self) -> Option<&ModeBar> {
        self.modes
            .as_ref()
            .filter(|_| !self.paused && !self.hide_bar && !self.dragging())
    }

    pub fn mode_key(&mut self, key: u16, shift: bool) -> Action {
        if self.hide_bar || self.dragging() || self.paused {
            return Action::Wait;
        }
        let Some(bar) = &mut self.modes else {
            return Action::Wait;
        };
        match key {
            VK_TAB => bar.cycle(shift),
            VK_LEFT if bar.mode == Mode::Scroll => bar.drive = Drive::Auto,
            VK_RIGHT if bar.mode == Mode::Scroll => bar.drive = Drive::Manual,
            _ => return Action::Wait,
        }
        Action::Refresh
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
        let floating = [self.floating.take(), self.action_damage.take()];
        let prior = std::mem::take(&mut self.reader_damage);
        damage.extend_from_slice(&prior);
        damage.extend(floating.into_iter().flatten());
        for &rect in &damage {
            v.copy(&self.dim, Point(rect.x, rect.y), rect);
        }
        let cursor = self.sizing_cursor().map(|p| self.drag_bounds().clamp(p));
        if let Some(r) = current {
            // Repaint the previous floating UI where it covered the otherwise
            // reusable interior, including marks and privacy masks beneath it.
            let keep = cursor
                .or(self.aiming)
                .and(old)
                .map(|prev| selection::expand(prev, -selection::MARGIN));
            let covered = floating
                .into_iter()
                .flatten()
                .chain(prior)
                .filter_map(|panel| intersection(intersection(keep?, panel)?, r));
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
        if let Some(panel) = &mut self.reader
            && let Some(rects) = panel.inspect(v, &self.source, self.bounds)
        {
            self.reader_damage = rects;
            damage.extend_from_slice(&self.reader_damage);
            return damage;
        }
        if let (Some(panel), Some(region)) = (&mut self.reader, self.region) {
            self.reader_damage = panel.paint(v, self.bounds, region);
            damage.extend_from_slice(&self.reader_damage);
            return damage;
        }
        if let Some(p) = cursor {
            if !self.loupe.as_ref().is_some_and(|lens| lens.on_monitor(p)) {
                self.loupe = monitor_at(self.bounds, p).map(|(rect, dpi)| Loupe::new(rect, dpi));
            }
            self.floating = self.loupe.as_ref().and_then(|lens| {
                lens.paint(
                    v,
                    &self.source,
                    p,
                    current,
                    current.and_then(|r| {
                        crate::loupe::scale(
                            self.bounds,
                            Point(r.x, r.y),
                            Point(r.x + r.w - 1, r.y + r.h - 1),
                        )
                    }),
                )
            });
        } else if let Some(modes) = self.mode_bar() {
            self.floating = Some(modes.paint(v));
        } else if self.region.is_some() && self.edit.is_none() && !self.hide_bar {
            self.bar.paint(
                v,
                self.tool,
                self.brush,
                self.pending(),
                self.aiming.map(|_| {
                    if self.ruling {
                        Command::Ruler
                    } else {
                        Command::Pick
                    }
                }),
            );
            self.floating = Some(self.bar.bounds);
        }
        if let Some(r) = self.region
            && self.edit.is_none()
            && !self.hide_bar
            && !self.paused
        {
            if self.resize.is_some() {
                self.actions.anchor(v, self.bounds, r);
            }
            let rect = self.actions.bounds;
            if rect.w > 0
                && !self
                    .floating
                    .is_some_and(|other| intersection(rect, other).is_some())
                && !cursor.is_some_and(|p| selection::expand(rect, 6).contains(p))
            {
                self.actions
                    .paint(v, self.tool, self.brush, self.pending(), None);
                self.action_damage = Some(rect);
            }
        }
        if let Some(p) = self.aiming
            && self.ruling
            && (self.origin.is_some() || !self.over_controls(p))
        {
            let m = crate::ruler::Measure::new(self.origin.unwrap_or(p), p, false);
            if self.origin.is_some()
                && let Some(r) = m.paint(v)
            {
                self.reader_damage.push(r);
                damage.push(r);
            }
            if let Some(r) = crate::loupe::measure(v, &self.source, self.bounds, m) {
                self.reader_damage.push(r);
                damage.push(r);
            }
        } else if let Some(p) = self.aiming
            && !self.over_controls(p)
            && let Some(area) = crate::loupe::hover(v, &self.source, self.bounds, p)
        {
            self.reader_damage.push(area);
            damage.push(area);
        }
        damage.extend(self.floating);
        damage.extend(self.action_damage);
        damage
    }
    pub fn measured(&mut self, p: Point, shift: bool) -> Action {
        self.aim(p, shift);
        if let (Some(a), Some(b)) = (self.origin.take(), self.aiming.take()) {
            self.reader = Some(crate::reader::Panel::measured(crate::ruler::Measure::new(
                a, b, false,
            )));
        }
        self.ruling = false;
        Action::Refresh
    }
    pub fn aim(&mut self, p: Point, shift: bool) {
        let p = self.full().clamp(p);
        self.aiming = Some(
            self.origin
                .map_or(p, |a| crate::ruler::Measure::new(a, p, shift).end),
        );
    }
    pub fn down(&mut self, h: HWND, p: Point, double: bool) -> Action {
        if self.edit.is_some() {
            self.finish_edit();
            return Action::Refresh;
        }
        if self.dragging() {
            return Action::Wait;
        }
        if self.ruling && self.aiming.is_some() && !self.over_controls(p) {
            self.origin = Some(self.full().clamp(p));
            self.aim(p, false);
            return Action::Grab;
        }
        self.ruling = false;
        if self.aiming.take().is_some() && !self.over_controls(p) {
            self.reader = crate::reader::Panel::picked(&self.source, p);
            return Action::Refresh;
        }
        let Some(r) = self.region else {
            if let Some(bar) = self.mode_bar()
                && let Some(panel) = bar.panel_at(p)
            {
                if bar.ignore_until.is_some_and(|until| Instant::now() < until) {
                    return Action::Wait;
                }
                return match panel.hit(p) {
                    Some(Command::Cancel) => Action::Cancel(End::CancelButton),
                    Some(Command::Capture(mode)) => {
                        self.modes.as_mut().unwrap().mode = mode;
                        Action::Refresh
                    }
                    Some(Command::ScrollBy(drive)) => {
                        self.modes.as_mut().unwrap().drive = drive;
                        Action::Refresh
                    }
                    _ => Action::Wait,
                };
            }
            let full = self.picture.unwrap_or_else(|| self.full());
            if self.picture.is_some() && !full.contains(p) {
                return Action::Wait;
            }
            let start = full.clamp(p);
            if let Some(bar) = &mut self.modes
                && bar.mode != Mode::Region
            {
                // Anchor the bar once, but constrain each live drag to its own monitor.
                bar.drag_screen = monitor_at(self.bounds, start)
                    .and_then(|(screen, _)| intersection(screen, full))
                    .filter(|screen| screen.contains(start))
                    .unwrap_or(full);
            }
            self.drag = vec![start];
            return Action::Grab;
        };
        if let Some(panel) = self.panel_at(p) {
            return match panel.hit(p) {
                Some(command) => self.command(command),
                None => Action::Wait,
            };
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
        if matches!(command, Command::Pick | Command::Ruler) {
            if self.edit.is_some()
                || self.paused
                || self.reader.is_some()
                || self.pending()
                || self.dragging()
                || self.modes.as_ref().is_some_and(|m| m.mode != Mode::Region)
            {
                return Action::Wait;
            }
            let mut p = windows_sys::Win32::Foundation::POINT::default();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
            }
            self.ruling = command == Command::Ruler;
            self.aiming = Some(
                self.full()
                    .clamp(Point(p.x - self.bounds.x, p.y - self.bounds.y)),
            );
            return Action::Refresh;
        }
        if self.region.is_none() || self.dragging() || self.reader.is_some() {
            return Action::Wait;
        }
        self.ruling = false;
        self.aiming = None;
        match command {
            Command::Ruler | Command::Pick | Command::Capture(_) | Command::ScrollBy(_) => {
                return Action::Wait;
            }
            Command::ReadQr | Command::ReadOcr
                if self.edit.is_some() || self.pending() || self.paused =>
            {
                return Action::Wait;
            }
            Command::ReadQr => return Action::ReadQr,
            Command::ReadOcr => return Action::ReadOcr,
            Select(tool) => {
                if tool == Tool::Mosaic && self.mosaic.is_none() {
                    self.mosaic = self.source.mosaic_source();
                    if self.mosaic.is_none() {
                        return Action::MaskFailed;
                    }
                }
                self.tool = tool;
            }
            Command::Swatch(rgb) => self.brush.select_color(rgb),
            Command::Width => self.brush.next_width(),
            Command::Undo => self.doc.undo(),
            Command::Redo => self.doc.redo(),
            Command::Copy => return Action::Copy,
            Command::Reselect => {
                if self.edit.is_some() || self.pending() || self.paused {
                    return Action::Wait;
                }
                // Only the crop changes. Keep the old damage rectangles until
                // paint() restores the dimmed frame under both panels.
                self.region = None;
                self.bar = Toolbar::default();
                self.actions = Toolbar::default();
                self.hide_bar = false;
                return Action::Reselect;
            }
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
        if self.aiming.take().is_some() {
            self.origin = None;
            self.ruling = false;
            return Action::Refresh;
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
    pub(crate) fn masks(&self) -> impl Iterator<Item = Rect> + '_ {
        self.doc.marks().iter().filter_map(|m| match &m.shape {
            Shape::Mosaic(r) => Some(*r),
            _ => None,
        })
    }
    pub fn has_history(&self) -> bool {
        self.doc.has_history()
    }
    pub fn dragging(&self) -> bool {
        self.origin.is_some() || self.resize.is_some() || !self.drag.is_empty()
    }
    // Losing mouse capture is not a mouse-up at the next cursor position.
    // End the current stroke at the last real sample; leave the EDIT intact.
    pub fn interrupt_drag(&mut self) {
        self.origin = None;
        if self.resize.take().is_some() {
            self.layout_controls(self.region.unwrap());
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
        self.modes = None;
        self.ruling = false;
        self.aiming = None;
        self.reader = None;
        self.baked = None;
        self.retry = None;
        self.paused = true;
    }
    pub fn pause(&mut self) -> Action {
        if self.paused {
            return Action::Wait;
        }
        self.interrupt_drag();
        // Between crops a draft may have no region, even with redo-only history.
        if !(self.copy_started || self.doc.has_history() || self.edit.is_some()) {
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
            self.region = Some(if let Some(bounds) = self.picture {
                let mut local = *drag;
                local.original.x -= bounds.x;
                local.original.y -= bounds.y;
                let r = local.at(p, bounds);
                Rect {
                    x: r.x + bounds.x,
                    y: r.y + bounds.y,
                    ..r
                }
            } else {
                drag.at(p, self.bounds)
            });
            return;
        }
        let Some(&prev) = self.drag.last() else {
            return;
        };
        let q = if self.region.is_some() {
            // Keep the real stroke beyond the crop; expanding can reveal it again.
            self.full().clamp(p)
        } else {
            let r = self.drag_bounds();
            Point(p.0.clamp(r.x, r.x + r.w), p.1.clamp(r.y, r.y + r.h))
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
            self.layout_controls(self.region.unwrap());
        } else if self.region.is_some() {
            if let Some(mark) = self.preview() {
                self.doc.put(None, mark);
            }
        } else if let Some(r) = self.selection() {
            if let Some(bar) = &mut self.modes
                && bar.mode != Mode::Region
            {
                self.drag.clear();
                let mode = std::mem::replace(&mut bar.mode, Mode::Region);
                if mode == Mode::Record {
                    return Action::Record(Rect {
                        x: r.x + self.bounds.x,
                        y: r.y + self.bounds.y,
                        ..r
                    });
                }
                return Action::Scroll {
                    region: Rect {
                        x: r.x + self.bounds.x,
                        y: r.y + self.bounds.y,
                        ..r
                    },
                    drive: bar.drive,
                };
            }
            self.modes = None;
            self.region = Some(r);
            self.layout_controls(r);
        }
        self.drag.clear();
        Action::Refresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kakitashi_capture::CaptureBackend;
    use kakitashi_platform::gfx::Font;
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
    fn launch(s: &mut Session) -> Action {
        crate::active_capture(
            s,
            crate::Event::Hotkey,
            crate::WindowState {
                visible: true,
                foreground: true,
                ..Default::default()
            },
        )
    }

    fn pixel(s: &Surface, x: usize, y: usize) -> [u8; 4] {
        let pos = 4 * (y * s.size().0 as usize + x);
        s.pixels()[pos..pos + 4].try_into().unwrap()
    }

    #[test]
    fn activation_replaces_hint_and_guards_only_panel_presses() {
        let mut s = mode_fixture();
        let h = std::ptr::null_mut();
        s.modes = None;
        s.paint();
        s.draw_hint(s.full(), 96);
        let hint = s.floating.unwrap();
        assert!(s.action_bounds().is_none());
        let mut bar = ModeBar::new(&s.view, s.full(), 96);
        bar.ignore_until = Some(Instant::now() + std::time::Duration::from_secs(5));
        s.modes = Some(bar);
        let damage = s.paint();
        assert!(damage.contains(&hint));
        let bar = s.floating.unwrap();
        assert_eq!(
            s.action_bounds(),
            Some(Rect {
                x: bar.x - 800,
                ..bar
            })
        );
        assert_eq!(
            pixel(&s.view, hint.x as usize, hint.y as usize),
            pixel(&s.dim, hint.x as usize, hint.y as usize)
        );
        let scroll = s
            .mode_bar()
            .unwrap()
            .panel_at(Point(400, 40))
            .unwrap()
            .center(Command::Capture(Mode::Scroll));
        assert!(matches!(s.down(h, scroll, true), Action::Wait));
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Region);
        assert!(matches!(s.down(h, Point(40, 40), false), Action::Grab));
        s.interrupt_drag();
        s.modes.as_mut().unwrap().ignore_until = Some(Instant::now());
        assert!(matches!(s.down(h, scroll, false), Action::Refresh));
        s.paint();
        assert!(s.action_bounds().unwrap().h > bar.h);
        assert!(matches!(s.pause(), Action::Cancel(End::NoDraft)));
    }

    #[test]
    fn recording_returns_live_coordinates_and_never_enters_the_still_editor() {
        let mut s = mode_fixture();
        let h = std::ptr::null_mut();
        let record = s
            .mode_bar()
            .unwrap()
            .panel_at(Point(400, 40))
            .unwrap()
            .center(Command::Capture(Mode::Record));
        assert!(matches!(s.down(h, record, false), Action::Refresh));
        let start = Point(450, 300);
        assert!(matches!(s.down(h, start, false), Action::Grab));
        s.modes.as_mut().unwrap().drag_screen = Rect {
            x: 400,
            y: 120,
            w: 400,
            h: 360,
        };
        let Action::Record(r) = s.up(Point(0, 20)) else {
            panic!()
        };
        assert_eq!(
            r,
            Rect {
                x: -400,
                y: 120,
                w: 50,
                h: 180
            }
        );
        assert!(s.region.is_none() && !s.dragging());
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Region);
    }
    #[test]
    fn scroll_clamps_to_drag_monitor_and_exports_desktop_coordinates() {
        let mut s = mode_fixture();
        let h = std::ptr::null_mut();
        let start = Point(450, 300);
        let end = Point(0, 20);
        s.mode_key(VK_TAB, false);
        s.down(h, start, false);
        // Simulate a second monitor offset from both virtual desktop edges.
        s.modes.as_mut().unwrap().drag_screen = Rect {
            x: 400,
            y: 120,
            w: 400,
            h: 360,
        };
        s.motion(end);
        let preview = s.selection().unwrap();
        assert_eq!(
            preview,
            Rect {
                x: 400,
                y: 120,
                w: 50,
                h: 180
            }
        );
        let Action::Scroll {
            region,
            drive: Drive::Auto,
        } = s.up(end)
        else {
            panic!()
        };
        assert_eq!(region, Rect { x: -400, ..preview });
        s.down(h, start, false);
        s.up(end);
        assert_eq!(s.region, Some(Rect::between(start, end)));
    }

    #[test]
    fn mode_inputs_do_not_start_a_drag_or_dismiss_the_session() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_ARROW, IDC_CROSS};
        let mut s = mode_fixture();
        let h = std::ptr::null_mut();
        let r = s.floating.unwrap();
        let pad = Point(r.x + 1, r.y + 1);
        assert_eq!(s.cursor(pad), IDC_ARROW);
        assert!(matches!(s.down(h, pad, false), Action::Wait));
        assert!(!s.dragging());
        let main = s.mode_bar().unwrap().panel_at(pad).unwrap();
        let cancel = main.center(Command::Cancel);
        let scroll = main.center(Command::Capture(Mode::Scroll));
        assert!(matches!(
            s.down(h, cancel, false),
            Action::Cancel(End::CancelButton)
        ));
        assert!(matches!(s.mode_key(VK_TAB, true), Action::Refresh));
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Record);
        s.mode_key(VK_TAB, true);
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Scroll);
        assert!(matches!(s.mode_key(VK_RIGHT, false), Action::Refresh));
        assert_eq!(s.mode_bar().unwrap().drive, Drive::Manual);
        s.mode_key(VK_LEFT, false);
        assert_eq!(s.mode_bar().unwrap().drive, Drive::Auto);
        s.mode_key(VK_TAB, false);
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Record);
        s.mode_key(VK_TAB, false);
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Region);
        assert!(matches!(s.down(h, scroll, false), Action::Refresh));
        assert!(matches!(
            s.escape(false, false),
            Action::Cancel(End::Escape)
        ));
        s.paint();
        let opts = s
            .mode_bar()
            .unwrap()
            .panel_at(Point(400, r.y + r.h + 12))
            .unwrap();
        let manual = opts.center(Command::ScrollBy(Drive::Manual));
        assert!(matches!(s.down(h, manual, false), Action::Refresh));
        s.hide_bar = true;
        s.paint();
        assert!(s.floating.is_none());
        assert_eq!(s.cursor(pad), IDC_CROSS);
        assert!(matches!(s.down(h, pad, false), Action::Grab));
        s.hide_bar = false;
        assert!(s.mode_bar().is_none());
        assert!(matches!(s.mode_key(VK_TAB, false), Action::Wait));
        assert!(matches!(
            s.up(pad.offset(80, 80)),
            Action::Scroll {
                drive: Drive::Manual,
                ..
            }
        ));
        assert!(s.region.is_none() && !s.dragging());
        assert_eq!(s.mode_bar().unwrap().mode, Mode::Region);
    }

    fn mode_fixture() -> Session {
        let bounds = Rect {
            x: -800,
            y: 0,
            w: 800,
            h: 480,
        };
        let frame = Frame {
            bounds,
            pixels: vec![180; 800 * 480 * 4],
        };
        let mut s = Session::new(frame, Brush::default()).unwrap();
        assert!(s.mode_bar().is_none());
        s.modes = Some(ModeBar::new(&s.view, s.full(), 96));
        s.paint();
        s
    }

    #[test]
    fn untouched_region_drag_hides_then_retires_modes_and_copies_only_source() {
        let mut s = mode_fixture();
        let h = std::ptr::null_mut();
        let p = Point(60, 10);
        let start = s.floating.unwrap();
        for interrupted in [true, false] {
            assert!(matches!(s.down(h, p, false), Action::Grab));
            assert!(s.mode_bar().is_none());
            if interrupted {
                s.interrupt_drag();
            } else {
                s.up(p);
            }
            s.paint();
            assert_eq!(s.floating, Some(start));
        }
        assert!(matches!(s.down(h, p, false), Action::Grab));
        s.paint();
        assert!(matches!(s.up(Point(720, 350)), Action::Refresh));
        s.paint();
        assert!(s.mode_bar().is_none());
        assert!(matches!(launch(&mut s), Action::Copy));
        let out = s.render(s.region.unwrap(), None).unwrap();
        assert_eq!(&pixel(&out, 340, 30)[..3], &[180; 3]);
        assert!(matches!(s.command(Command::Reselect), Action::Reselect));
        s.paint();
        assert!(s.mode_bar().is_none() && s.floating.is_none());
        s.suspend();
        s.resume();
        assert!(s.mode_bar().is_none());
    }

    #[test]
    fn activation_hint_is_transient_and_preserves_the_frozen_capture() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let view = s.view.pixels();
        let source = s.source.pixels();
        s.draw_hint(s.full(), 96);
        assert_ne!(s.view.pixels(), view);
        assert_eq!(s.source.pixels(), source);
        assert!(s.region.is_none() && !s.dragging());
        s.paint();
        assert_eq!(s.view.pixels(), view);
        assert!(s.floating.is_none());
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
        s.command(Select(Tool::Mosaic));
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
    fn launch_key_requires_a_fixed_crop_and_a_finished_drag() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        assert!(matches!(launch(&mut s), Action::Wait));
        s.down(h, Point(10, 5), false);
        s.motion(Point(150, 95));
        assert!(matches!(launch(&mut s), Action::Wait));
        s.up(Point(150, 95));
        assert!(matches!(launch(&mut s), Action::Copy));
        s.hide_bar = true;
        for (from, to) in [
            (Point(25, 35), Point(125, 35)),
            (Point(10, 5), Point(20, 10)),
        ] {
            s.down(h, from, false);
            s.motion(to);
            assert!(matches!(launch(&mut s), Action::Wait));
            assert!(s.dragging());
            s.up(to);
            assert!(matches!(launch(&mut s), Action::Copy));
        }
        assert!(matches!(s.command(Command::Reselect), Action::Reselect));
        assert!(matches!(launch(&mut s), Action::Wait));
        s.down(h, Point(0, 0), false);
        assert!(matches!(launch(&mut s), Action::Wait));
        s.up(Point(160, 100));
        assert!(matches!(launch(&mut s), Action::Copy));
        assert_eq!(s.doc.marks().len(), 1);
    }

    #[test]
    fn only_a_fresh_foreground_hotkey_requests_copy() {
        use crate::{Event, WindowState, active_capture, eisu_repeat};
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        s.region = Some(s.full());
        let ready = WindowState {
            visible: true,
            foreground: true,
            ..Default::default()
        };
        assert!(matches!(
            active_capture(&mut s, Event::TrayLeft, ready),
            Action::RequestReturn
        ));
        let background = WindowState {
            foreground: false,
            ..ready
        };
        assert!(matches!(
            active_capture(&mut s, Event::Hotkey, background),
            Action::RequestReturn
        ));
        let mut last = Some(1000);
        let mut press = |time| (!eisu_repeat(&mut last, time, 1)).then(|| launch(&mut s));
        assert!(press(1599).is_none());
        assert!(press(1600).is_none());
        assert!(matches!(press(2200), Some(Action::Copy)));
        assert!(matches!(
            s.copy_step(false, Attempt::Busy, || true),
            Action::Refresh
        ));
        assert!(matches!(launch(&mut s), Action::Wait));
        assert!(matches!(
            s.copy_step(true, |_| Attempt::Done, || panic!()),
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
            assert!(matches!(launch(&mut s), Action::Copy));
            let action = s.copy_step(false, |_| Attempt::Failed(error), || panic!());
            assert!(matches!(action,Action::CopyFailed(CopyFailure::Clipboard(e)) if e==error));
            assert!(s.paused && !s.pending());
            assert!(matches!(launch(&mut s), Action::RequestReturn));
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
    fn swatches_set_the_brush_directly_without_drawing() {
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        s.region = Some(s.full());
        s.bar = Toolbar::layout(&s.view, s.full(), s.full(), 96);
        let h = std::ptr::null_mut();
        for rgb in [0xffffff, 0x1c67ed, 0x000000, 0xf44933] {
            let p = s.bar.center(Command::Swatch(rgb));
            assert!(matches!(s.down(h, p, false), Action::Refresh));
            assert_eq!(s.brush.rgb(), rgb);
        }
        let gap = Point(s.bar.bounds.x, s.bar.bounds.y);
        assert!(matches!(s.down(h, gap, false), Action::Wait));
        assert!(!s.dragging() && !s.has_history());
    }

    #[test]
    fn stamp_clicks_use_toolbar_settings_and_restart_at_one() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        s.region = Some(s.full());
        s.bar = Toolbar::layout(&s.view, s.full(), s.full(), 96);
        let stamp = s.bar.center(Select(Tool::Stamp));
        s.down(h, stamp, false);
        assert_eq!(s.tool, Tool::Stamp);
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
        s.command(Command::Swatch(0x1c67ed));
        s.command(Command::Width);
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
                color: 0xed671c,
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
    fn corner_buttons_dispatch_only_in_editing_and_never_enter_output() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(
            Frame {
                bounds: Rect {
                    x: 0,
                    y: 0,
                    w: 1024,
                    h: 768,
                },
                pixels: [12, 40, 90, 255].repeat(1024 * 768),
            },
            Brush::default(),
        )
        .unwrap();
        s.down(h, Point(0, 0), false);
        s.motion(Point(1024, 768));
        s.paint();
        assert!(s.action_bounds().is_none());
        s.up(Point(1024, 768));
        s.paint();
        let r = s.region.unwrap();
        let buttons = s.action_bounds().unwrap();
        assert_eq!(intersection(r, buttons), Some(buttons));
        assert_eq!(s.render(r, None).unwrap().pixels(), s.source.pixels());
        let copy = s.actions.center(Command::Copy);
        let cancel = s.actions.center(Command::Cancel);
        assert!(matches!(s.down(h, copy, false), Action::Copy));
        assert!(matches!(launch(&mut s), Action::Copy));
        assert!(matches!(
            s.down(h, cancel, false),
            Action::Cancel(End::CancelButton)
        ));
        assert!(!s.has_history());
        s.hide_bar = true;
        s.paint();
        assert!(s.action_bounds().is_none() && s.panel_at(copy).is_none());
        s.hide_bar = false;
        s.paint();
        assert!(matches!(s.down(h, Point(1023, 767), false), Action::Grab));
        s.motion(Point(420, 360));
        s.paint();
        assert_ne!(s.actions.bounds, buttons);
        assert_eq!(
            pixel(&s.view, copy.0 as usize, copy.1 as usize),
            [14, 28, 53, 255]
        );
        if let (Some(lens), Some(panel)) = (s.floating, s.action_damage) {
            assert_eq!(intersection(lens, panel), None);
        }
        let tracked = s.actions.bounds;
        s.up(Point(420, 360));
        s.paint();
        assert_eq!(s.action_damage, Some(tracked));
        assert_eq!(intersection(tracked, s.bar.bounds), None);
    }

    fn reselect(s: &mut Session) {
        let button = s.actions.center(Command::Reselect);
        assert!(matches!(
            s.down(std::ptr::null_mut(), button, false),
            Action::Reselect
        ));
        s.paint();
        assert!(s.region.is_none() && !s.dragging());
        assert!(s.floating.is_none() && s.action_bounds().is_none());
        assert_eq!(s.view.pixels(), s.dim.pixels());
        assert!(s.output().is_err());
    }

    #[test]
    fn empty_reselection_accepts_a_new_drag_or_escape() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        s.down(h, Point(0, 0), false);
        s.up(Point(160, 100));
        s.paint();
        reselect(&mut s);
        assert!(!s.has_history());
        assert!(matches!(s.down(h, Point(110, 70), false), Action::Grab));
        s.up(Point(40, 20));
        assert_eq!(
            s.region,
            Some(Rect {
                x: 40,
                y: 20,
                w: 70,
                h: 50
            })
        );
        s.paint();
        reselect(&mut s);
        assert!(matches!(
            s.escape(false, false),
            Action::Cancel(End::Escape)
        ));
    }

    #[test]
    fn reselect_keeps_coordinates_and_history_across_focus_loss_and_multiple_crops() {
        let h = std::ptr::null_mut();
        let mut s = Session::new(Pattern.capture().unwrap(), Brush::default()).unwrap();
        let start = Point(10, 5);
        let end = Point(150, 95);
        s.down(h, start, false);
        s.up(end);
        let original = s.region.unwrap();
        let blank = s.render(original, None).unwrap().pixels();
        s.hide_bar = true;
        s.down(h, Point(25, 30), false);
        s.up(Point(60, 30));
        let ink = s.render(original, None).unwrap().pixels();
        assert_ne!(ink, blank);
        s.hide_bar = false;
        s.paint();
        reselect(&mut s);
        s.down(h, start, false);
        s.up(end);
        assert_eq!(s.render(s.region.unwrap(), None).unwrap().pixels(), ink);
        s.command(Command::Undo);
        assert_eq!(s.render(original, None).unwrap().pixels(), blank);
        s.paint();
        reselect(&mut s);
        // Losing foreground with just a redo stack must still keep the draft.
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(s.resume());
        s.down(h, Point(90, 45), false);
        s.up(end);
        let disjoint = s.region.unwrap();
        let before_redo = s.render(disjoint, None).unwrap().pixels();
        s.command(Command::Redo);
        assert_eq!(s.render(disjoint, None).unwrap().pixels(), before_redo);
        assert_eq!(s.doc.marks().len(), 1);
        s.paint();
        reselect(&mut s);
        s.down(h, start, false);
        s.motion(Point(80, 60));
        assert!(matches!(s.pause(), Action::Refresh));
        assert!(s.resume() && !s.dragging() && s.region.is_none());
        s.down(h, start, false);
        s.up(end);
        assert_eq!(s.render(s.region.unwrap(), None).unwrap().pixels(), ink);
        assert_eq!(s.doc.marks().len(), 1);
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
        s.command(Command::Swatch(0x1c67ed));
        s.command(Command::Width);
        let next = Session::new(Pattern.capture().unwrap(), s.brush).unwrap();
        assert_eq!(next.tool, Tool::Pen);
        assert_eq!(
            next.style(),
            Style {
                color: 0xed671c,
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
        for command in [Select(Tool::Pen), Select(Tool::Arrow), Select(Tool::Box)] {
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
            assert!(matches!(launch(&mut s), Action::Wait));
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
        for command in [Select(Tool::Pen), Select(Tool::Arrow), Select(Tool::Box)] {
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

#[test]
fn history_picture_stays_at_native_size_and_constrains_selection() {
    let image = || kakitashi_platform::image::Image {
        w: 320,
        h: 240,
        pixels: [27, 36, 48, 255].repeat(320 * 240),
    };
    let bounds = Rect {
        x: -1000,
        y: 70,
        w: 900,
        h: 640,
    };
    let mut s = Session::from_image(bounds, image(), Brush::default()).unwrap();
    let r = Rect {
        x: 290,
        y: 200,
        w: 320,
        h: 240,
    };
    assert_eq!(s.region, Some(r));
    assert_eq!(s.render(r, None).unwrap().pixels(), image().pixels);
    s.down(std::ptr::null_mut(), Point(r.x, r.y), false);
    s.up(Point(0, 0));
    assert_eq!(s.region, Some(r));
    assert!(matches!(s.command(Command::Reselect), Action::Reselect));
    assert!(matches!(
        s.down(std::ptr::null_mut(), Point(0, 0), false),
        Action::Wait
    ));
    s.down(std::ptr::null_mut(), Point(330, 260), false);
    s.up(Point(818, 545));
    assert_eq!(
        s.region,
        Some(Rect {
            x: 330,
            y: 260,
            w: 280,
            h: 180
        })
    );
    assert!(Session::from_image(Rect { w: 319, ..bounds }, image(), Brush::default()).is_none());
}
