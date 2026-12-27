// SPDX-License-Identifier: Apache-2.0
//! One channel per panel. An old notification can only poll the current
//! receiver, never deliver data to a newer capture or a second search.
mod panel;
mod pp;
mod probe;
mod text;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Qr,
    Inspect,
    Ocr,
}
enum Output {
    Qr(Results),
    Text(String),
}

mod slot;
#[cfg(test)]
mod tests;
pub(super) mod worker;
use super::*;
use crate::loupe::intersection;
use kakitashi_doc::Rect;
use kakitashi_features::qr::{self as decode, Payload, Plane, Results, web_host};
use kakitashi_platform::clipboard::{Attempt, Clipboard};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::Foundation::RECT;

pub(super) const READY: u32 = WM_APP + 23;
pub(super) const TIMER: usize = 7;
const LIMIT: Duration = Duration::from_secs(3);
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Status {
    Found,
    Empty,
    Language,
    Unreadable,
    Pack,
    TooLarge,
    Timeout,
    Error,
    Busy,
    Cancelled,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Button {
    Reread,
    Stop,
    Switch,
    Close,
    Whole,
    Copy(usize),
    All,
    Open(usize),
    Next,
    Prev,
}

struct Worker;
impl Drop for Worker {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}
struct Job {
    rx: Receiver<Result<Output, Status>>,
    slot: Arc<slot::Slot>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.slot.cancel();
    }
}
fn monitors(bounds: Rect) -> Option<Vec<Rect>> {
    unsafe extern "system" fn collect(_: HMONITOR, _: HDC, r: *mut RECT, data: isize) -> i32 {
        // SAFETY: EnumDisplayMonitors invokes synchronously with the supplied vector.
        unsafe {
            let r = *r;
            (*(data as *mut Vec<Rect>)).push(Rect {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
            });
        }
        1
    }
    let mut rects: Vec<Rect> = vec![];
    if unsafe {
        EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(collect),
            (&raw mut rects) as isize,
        )
    } == 0
    {
        return None;
    }
    let mut local = vec![];
    for rect in rects {
        if let Some(r) = intersection(rect, bounds) {
            let plane = Rect {
                x: r.x - bounds.x,
                y: r.y - bounds.y,
                ..r
            };
            if !local.contains(&plane) {
                local.push(plane);
            }
        }
    }
    (!local.is_empty()).then_some(local)
}
fn planes(s: &Session, region: Option<Rect>) -> Option<Vec<Plane>> {
    let areas = match region {
        Some(r) => vec![intersection(
            crate::selection::expand(r, 32),
            Rect {
                x: 0,
                y: 0,
                ..s.bounds
            },
        )?],
        None => monitors(s.bounds)?,
    };
    areas
        .into_iter()
        .map(|bounds| {
            Some(Plane {
                bounds,
                pixels: s.source.luma(bounds)?,
            })
        })
        .collect()
}
impl Job {
    fn launch(s: &Session, panel: &mut Panel, owner: HWND) -> Result<Self, Status> {
        if BUSY.swap(true, Ordering::AcqRel) {
            return Err(Status::Busy);
        }
        let worker = Worker;
        let region = if panel.whole { None } else { s.region };
        let kind = panel.kind;
        let planes = match kind {
            Kind::Inspect => return Err(Status::Error),
            Kind::Qr => planes(s, region).ok_or(Status::Error)?,
            Kind::Ocr => {
                let p = text::plane(s, panel.whole).ok_or(Status::Error)?;
                panel.tiles = ocr::tiles(p.bounds.h as usize);
                panel.limit = ocr::limit(p.bounds.h as usize);
                vec![p]
            }
        };
        let progress = panel.pp.running.then(|| panel.pp.progress.clone());
        let (tx, rx) = mpsc::sync_channel(1);
        let slot = Arc::new(slot::Slot::default());
        let process = slot.clone();
        let window = owner as usize;
        std::thread::Builder::new()
            .name("reader".into())
            .spawn(move || {
                let result = match kind {
                    Kind::Inspect => Err(Status::Error),
                    Kind::Qr => process
                        .run(&planes, region)
                        .map(Output::Qr)
                        .map_err(|_| Status::Error),
                    Kind::Ocr => match progress {
                        Some(p) => process.pp(&planes[0], &p),
                        None => process.recognize(&planes[0]),
                    }
                    .map(Output::Text),
                };
                process.cancel();
                drop(worker);
                if tx.send(result).is_ok() {
                    unsafe {
                        PostMessageW(window as HWND, READY, 0, 0);
                    }
                }
            })
            .map_err(|_| Status::Error)?;
        Ok(Self { rx, slot })
    }
}
pub struct Panel {
    kind: Kind,
    limit: Duration,
    tiles: usize,
    pp: pp::State,
    recognized: Option<String>,
    sample: Option<probe::Sample>,
    whole: bool,
    started: Instant,
    job: Option<Job>,
    results: Option<Results>,
    message: &'static str,
    buttons: Vec<(Rect, Button)>,
    pressed: Option<Button>,
    copy: Option<(Clipboard, u8)>,
    first: usize,
}
impl Panel {
    fn new(kind: Kind, whole: bool) -> Self {
        Self {
            kind,
            limit: LIMIT,
            tiles: 0,
            pp: pp::State::default(),
            recognized: None,
            whole,
            sample: None,
            started: Instant::now(),
            job: None,
            results: None,
            message: "",
            buttons: vec![],
            pressed: None,
            copy: None,
            first: 0,
        }
    }
    fn hit(&self, p: Point) -> Option<Button> {
        self.buttons
            .iter()
            .find(|(r, _)| r.contains(p))
            .map(|(_, b)| *b)
    }
    // A release left over from the toolbar click must never trigger an
    // action on the newly drawn panel. Require a matching press and release.
    fn input(&mut self, msg: &MSG, p: Point) -> Option<Button> {
        match msg.message {
            WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize && msg.lParam & (1 << 30) == 0 => {
                Some(if self.pp.running {
                    Button::Stop
                } else {
                    Button::Close
                })
            }
            WM_LBUTTONDOWN => {
                self.pressed = self.hit(p);
                None
            }
            WM_LBUTTONUP => self.pressed.take().filter(|&b| self.hit(p) == Some(b)),
            _ => None,
        }
    }
    fn switch_result(&mut self) {
        self.pp.active = !self.pp.active;
        self.message = if self.pp.active {
            ""
        } else {
            self.pp.original_message
        };
        self.buttons.clear();
        self.pressed = None;
    }
    fn text(&self, index: usize) -> Option<&str> {
        if let Some(s) = &self.sample {
            return s.values.get(index).map(String::as_str);
        }
        if self.kind == Kind::Ocr {
            return (if self.pp.active {
                &self.pp.result
            } else {
                &self.recognized
            })
            .as_deref()
            .filter(|s| index == 0 && !s.is_empty());
        }
        match &self.results.as_ref()?.codes.get(index)?.data {
            Payload::Text(s) => Some(s),
            _ => None,
        }
    }
    fn joined(&self) -> Option<String> {
        let items = (0..self.results.as_ref()?.codes.len())
            .filter_map(|i| self.text(i))
            .collect::<Vec<_>>();
        (!items.is_empty()).then(|| items.join("\n"))
    }
    fn finish(&mut self, outcome: Result<Output, Status>) -> Event {
        self.job = None;
        self.pressed = None;
        if self.pp.running {
            self.pp.running = false;
            self.buttons.clear();
            self.pp.active = false;
            let status = match outcome {
                Ok(Output::Text(text)) if !text.trim().is_empty() => {
                    self.pp.result = Some(text);
                    self.pp.active = true;
                    Status::Found
                }
                Ok(_) => Status::Empty,
                Err(e) => e,
            };
            self.pp.disabled = matches!(status, Status::Empty | Status::Pack | Status::TooLarge);
            self.message = match status {
                Status::Empty => "コード・文章向けの読み取りでは、文字が見つかりませんでした。",
                Status::Pack => {
                    "必要なファイルがないか壊れています。Kakitashi を入れ直してください。"
                }
                Status::TooLarge => "範囲が大きすぎます。狭めて試してください。",
                Status::Timeout => {
                    "時間がかかりすぎたため中断しました。範囲を狭めて試してください。"
                }
                Status::Cancelled => self.pp.original_message,
                Status::Found => "",
                Status::Busy => "前の読み取りを終了中です。少し待ってからお試しください。",
                _ => "コード・文章向けの読み取りに失敗しました。",
            };
            return Event::PpFinished {
                elapsed_ms: self.started.elapsed().as_millis(),
                status,
                phase: self.pp.progress.phase(),
            };
        }
        self.buttons.clear();
        self.pp.disabled = matches!(&outcome, Err(Status::Busy));
        let status = match outcome {
            Ok(Output::Text(text)) => {
                let empty = text.is_empty();
                self.recognized = Some(text);
                if empty { Status::Empty } else { Status::Found }
            }
            Ok(Output::Qr(r)) => {
                let state = if !r.codes.is_empty() {
                    Status::Found
                } else if r.unreadable {
                    Status::Unreadable
                } else {
                    Status::Empty
                };
                self.results = Some(r);
                state
            }
            Err(reason) => reason,
        };
        self.message = match status {
            Status::Found => "",
            Status::Empty if self.kind == Kind::Ocr && self.whole => {
                "この画面に文字が見つかりません。"
            }
            Status::Empty if self.kind == Kind::Ocr => "文字が見つかりません。",
            Status::Language => {
                "この PC に文字認識の言語がありません。Windows の設定で、日本語の言語機能を追加してください。"
            }
            Status::Error if self.kind == Kind::Ocr => {
                "文字を読み取れませんでした。もう一度お試しください。"
            }
            Status::Empty if self.whole => "画面全体にも QR コードが見つかりません。",
            Status::Empty => {
                "QR コードが見つかりません。コード全体と周りの余白が入るように選び直してください。"
            }
            Status::Unreadable => "QR コードを読み取れません。表示を拡大して撮り直してください。",
            Status::Busy => "前の読み取りを終了中です。少し待ってからお試しください。",
            _ => "読み取りを中断しました。範囲を狭めて試してください。",
        };
        if self.kind == Kind::Ocr {
            return Event::OcrFinished {
                elapsed_ms: self.started.elapsed().as_millis(),
                status,
            };
        }
        Event::QrFinished {
            count: self.results.as_ref().map_or(0, |r| r.codes.len()),
            elapsed_ms: self.started.elapsed().as_millis(),
            status,
        }
    }
    fn poll(&mut self) -> Option<Event> {
        let job = self.job.as_ref()?;
        let result = if (self.pp.running && self.pp.progress.expired(self.started))
            || (!self.pp.running && self.started.elapsed() >= self.limit)
        {
            Err(Status::Timeout)
        } else {
            match job.rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return None,
                _ => Err(Status::Error),
            }
        };
        Some(self.finish(result))
    }
}
impl App {
    pub(super) fn drop_reader(&mut self) {
        unsafe {
            KillTimer(self.host.owner, TIMER);
        }
        if let Some(mut panel) = self.session.as_mut().and_then(|s| s.reader.take()) {
            if panel.job.is_some() {
                self.record(panel.finish(Err(Status::Cancelled)), None);
            }
            self.record(
                if panel.kind == Kind::Inspect {
                    Event::InspectClosed
                } else if panel.kind == Kind::Ocr {
                    Event::OcrClosed
                } else {
                    Event::QrClosed
                },
                None,
            );
        }
    }
    pub(super) fn start_reader(&mut self, kind: Kind, whole: bool) {
        self.host.hide_notice();
        let s = self.session.as_mut().unwrap();
        s.hide_bar = false;
        let mut panel = Panel::new(kind, whole);
        let launch = if unsafe { SetTimer(self.host.owner, TIMER, 30, None) } == 0 {
            Err(Status::Error)
        } else {
            Job::launch(s, &mut panel, self.host.owner)
        };
        let mut error = None;
        match launch {
            Ok(j) => panel.job = Some(j),
            Err(reason) => {
                unsafe {
                    KillTimer(self.host.owner, TIMER);
                }
                error = Some(panel.finish(Err(reason)));
            }
        }
        let tiles = panel.tiles;
        s.reader = Some(panel);
        self.record(
            match kind {
                Kind::Inspect => return,
                Kind::Qr => Event::QrStart { whole },
                Kind::Ocr => Event::OcrStart { whole, tiles },
            },
            None,
        );
        if let Some(e) = error {
            self.record(e, None);
        }
        self.action(Action::Refresh);
    }
    fn start_pp(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let Some(mut panel) = s.reader.take() else {
            return;
        };
        if panel.kind != Kind::Ocr
            || panel.job.is_some()
            || panel.copy.is_some()
            || panel.pp.disabled
            || panel.pp.result.is_some()
        {
            s.reader = Some(panel);
            return;
        }
        panel.pp = pp::State {
            running: true,
            original_message: panel.message,
            ..Default::default()
        };
        panel.started = Instant::now();
        panel.buttons.clear();
        panel.pressed = None;
        panel.message = "";
        let launch = if unsafe { SetTimer(self.host.owner, TIMER, 30, None) } == 0 {
            Err(Status::Error)
        } else {
            Job::launch(s, &mut panel, self.host.owner)
        };
        let mut event = None;
        match launch {
            Ok(job) => panel.job = Some(job),
            Err(e) => {
                unsafe {
                    KillTimer(self.host.owner, TIMER);
                }
                event = Some(panel.finish(Err(e)));
            }
        }
        s.reader = Some(panel);
        self.record(Event::PpStart, None);
        if let Some(e) = event {
            self.record(e, None);
        }
        self.action(Action::Refresh);
    }
    pub(super) fn poll_reader(&mut self) {
        let Some(panel) = self.session.as_mut().and_then(|s| s.reader.as_mut()) else {
            unsafe {
                KillTimer(self.host.owner, TIMER);
            }
            return;
        };
        if !self.host.foreground() {
            self.activation(false);
            return;
        }
        if let Some((clip, left)) = panel.copy.take() {
            self.write_reader(clip, left);
        } else if let Some(event) = panel.poll() {
            unsafe {
                KillTimer(self.host.owner, TIMER);
            }
            self.record(event, None);
            self.action(Action::Refresh);
        } else if panel.pp.running && panel.pp.shown != panel.pp.progress.get() {
            panel.pp.shown = panel.pp.progress.get();
            self.action(Action::Refresh);
        }
    }
    fn reader_error(&mut self, open: bool) {
        unsafe {
            KillTimer(self.host.owner, TIMER);
        }
        let panel = self.session.as_mut().unwrap().reader.as_mut().unwrap();
        panel.message = if open {
            "ブラウザーを開けませんでした。"
        } else {
            "文字をコピーできませんでした。もう一度お試しください。"
        };
        panel.pressed = None;
        if panel.kind == Kind::Inspect {
            self.record(Event::InspectCopyFailed, None);
            self.action(Action::Refresh);
            return;
        }
        let ocr = panel.kind == Kind::Ocr;
        self.record(
            if ocr && open {
                Event::OcrOpenFailed
            } else if ocr {
                Event::OcrCopyFailed
            } else if open {
                Event::QrOpenFailed
            } else {
                Event::QrCopyFailed
            },
            None,
        );
        self.action(Action::Refresh);
    }
    fn write_reader(&mut self, clip: Clipboard, left: u8) {
        let owner = self.host.owner;
        match unsafe { clip.publish(owner) } {
            Attempt::Busy(clip) if left > 0 && unsafe { SetTimer(owner, TIMER, 30, None) } != 0 => {
                self.session.as_mut().unwrap().reader.as_mut().unwrap().copy =
                    Some((clip, left - 1));
                if left == 34 {
                    self.action(Action::Refresh);
                }
            }
            Attempt::Done => self.reader_done(false),
            _ => self.reader_error(false),
        }
    }
    fn reader_done(&mut self, open: bool) {
        let kind = self.session.as_ref().unwrap().reader.as_ref().unwrap().kind;
        let ocr = kind == Kind::Ocr;
        self.drop_reader();
        let s = self.session.as_mut().unwrap();
        if !s.has_history() {
            self.cancel(if kind == Kind::Inspect {
                End::InspectCopied
            } else {
                match (ocr, open) {
                    (true, true) => End::OcrOpened,
                    (true, false) => End::OcrCopied,
                    (false, true) => End::QrOpened,
                    (false, false) => End::QrCopied,
                }
            });
        } else if open {
            s.suspend();
            self.action(Action::Refresh);
            self.keep_draft(
                PauseReason::QrOpened,
                if ocr {
                    Event::OcrOpened
                } else {
                    Event::QrOpened
                },
            );
        } else {
            self.record(
                if kind == Kind::Inspect {
                    Event::InspectCopied
                } else if ocr {
                    Event::OcrCopied
                } else {
                    Event::QrCopied
                },
                None,
            );
            self.host.flash("文字をコピーしました");
            self.action(Action::Refresh);
        }
    }
    fn click_reader(&mut self, button: Button) {
        let panel = self.session.as_mut().unwrap().reader.as_mut().unwrap();
        if panel.pp.running {
            let copy = button == Button::Copy(0) && panel.text(0).is_some();
            if !copy && !matches!(button, Button::Stop | Button::Close) {
                return;
            }
            unsafe {
                KillTimer(self.host.owner, TIMER);
            }
            let event = panel.finish(Err(Status::Cancelled));
            self.record(event, None);
            self.action(Action::Refresh);
            if copy {
                self.click_reader(Button::Copy(0));
            }
            return;
        }
        match button {
            Button::Reread => self.start_pp(),
            Button::Stop => (),
            Button::Switch => {
                if panel.pp.result.is_some() {
                    panel.switch_result();
                    self.action(Action::Refresh);
                }
            }
            Button::Close => {
                self.drop_reader();
                self.action(Action::Refresh);
            }
            Button::Whole => {
                let kind = panel.kind;
                self.start_reader(kind, true)
            }
            Button::Prev | Button::Next => {
                if button == Button::Prev {
                    panel.first = panel.first.saturating_sub(1);
                } else {
                    panel.first += 1;
                }
                self.action(Action::Refresh);
            }
            Button::Open(i) => {
                let Some(url) = panel.text(i).filter(|s| web_host(s).is_some()) else {
                    return;
                };
                let opened = unsafe {
                    ShellExecuteW(
                        null_mut(),
                        wide("open").as_ptr(),
                        wide(url).as_ptr(),
                        null_mut(),
                        null_mut(),
                        SW_SHOWNORMAL,
                    ) as isize
                        > 32
                };
                if opened {
                    self.reader_done(true);
                } else {
                    self.reader_error(true);
                }
            }
            Button::Copy(_) | Button::All => {
                let clip = match button {
                    Button::Copy(i) => panel.text(i).and_then(Clipboard::text),
                    _ => panel.joined().as_deref().and_then(Clipboard::text),
                };
                if let Some(c) = clip {
                    self.write_reader(c, 34);
                } else {
                    self.reader_error(false);
                }
            }
        }
    }
    pub(super) fn reader_input(&mut self, msg: &MSG) -> bool {
        let s = self.session.as_mut().unwrap();
        let panel = s.reader.as_mut().unwrap();
        let p = Point(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
        if msg.message == WM_LBUTTONDOWN && panel.restart_line(p) {
            s.reader = None;
            s.ruling = true;
            s.origin = Some(p);
            s.aiming = Some(p);
            self.action(Action::Grab);
            return true;
        }
        if panel.adjust(msg, p, &s.source) {
            self.action(Action::Refresh);
            return true;
        }
        if let Some(button) = panel.input(msg, p) {
            if self.host.foreground() {
                self.click_reader(button);
            }
            return true;
        }
        match msg.message {
            WM_MOUSEMOVE => unsafe {
                SetCursor(LoadCursorW(
                    null_mut(),
                    if panel.hit(p).is_some() {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    },
                ));
            },
            WM_MOUSEFIRST..=WM_MOUSELAST | WM_KEYDOWN | WM_KEYUP | WM_CHAR => {}
            _ => return false,
        }
        true
    }
}
