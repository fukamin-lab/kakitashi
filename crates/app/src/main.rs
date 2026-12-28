// SPDX-License-Identifier: Apache-2.0

#![windows_subsystem = "windows"]
mod diagnostics;
use diagnostics::{End, Event, Foreground, ShowBranch, ShowStop, ShowTrigger, Trace};
mod edit;
mod history;
mod loupe;
mod ocr;
mod reader;
mod record;
mod resident;
mod ruler;
mod selection;
mod session;
mod stack;
mod toolbar;
mod tray;
use kakitashi_capture::{CaptureBackend, Gdi};
use kakitashi_doc::{Point, Tool};
use kakitashi_platform::{host::*, wide};
use kakitashi_store::{Brush, Hotkey, parse, settings};
use session::{Action, Command, Session};
use std::{
    fs,
    path::PathBuf,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const CAPTURE: i32 = 1;
const RETRY: usize = 2;
const CHECK_LOSS: usize = 5;
const SHOW_RETRY: usize = 6;
const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(10);
const SHOW_INTERVAL_MS: u32 = 60;
const SHOW_LIMIT: Duration = Duration::from_millis(300);
const MAX_SHOW_ATTEMPTS: u8 = 4;

fn number_shortcut(key: u16) -> Option<Command> {
    use Command::Select;
    match key {
        VK_0 => Some(Command::ReadQr),
        VK_6 => Some(Command::ReadOcr),
        VK_1 => Some(Select(Tool::Pen)),
        VK_2 => Some(Select(Tool::Arrow)),
        VK_3 => Some(Select(Tool::Box)),
        VK_4 => Some(Select(Tool::Text)),
        VK_5 => Some(Select(Tool::Erase)),
        VK_7 => Some(Command::Width),
        VK_8 => Some(Select(Tool::Mosaic)),
        VK_9 => Some(Select(Tool::Stamp)),
        _ => None,
    }
}

fn notice(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            wide("Kakitashi").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

const CAPS_LOCK: Hotkey = Hotkey {
    modifiers: 0,
    vk: VK_DBE_ALPHANUMERIC as u32,
};
const WIN_ALT_S: Hotkey = Hotkey {
    modifiers: MOD_WIN | MOD_ALT,
    vk: VK_S as u32,
};

fn requested_key(input: &str, current: Option<Hotkey>) -> (Hotkey, bool) {
    match parse(input) {
        Some(key) => (key, true),
        None => (
            current
                .or_else(|| parse(kakitashi_store::DEFAULT))
                .unwrap_or(WIN_ALT_S),
            false,
        ),
    }
}

fn registration_flags(key: Hotkey) -> u32 {
    // With IME off JIS Eisu may have no key-up. MOD_NOREPEAT then
    // swallows subsequent presses until another modifier is pressed.
    if key.vk == u32::from(VK_DBE_ALPHANUMERIC) && key.modifiers == 0 {
        0
    } else {
        key.modifiers | MOD_NOREPEAT
    }
}

// With IME on even repeated Eisu downs can each produce a synthetic
// release. Filter bursts before dispatch, including pending cancellation.
fn eisu_repeat(last: &mut Option<u32>, time: u32, delay: u32) -> bool {
    let quiet_ms = (250 * (delay.min(3) + 1) + 100).max(450);
    last.replace(time)
        .is_some_and(|prev| time.wrapping_sub(prev) < quiet_ms)
}

// Keep the live binding separate from the user's requested TOML value.
fn change(
    current: &mut Option<Hotkey>,
    new: Hotkey,
    mut register: impl FnMut(Option<Hotkey>) -> bool,
) -> Result<(), &'static str> {
    if *current == Some(new) {
        return Ok(());
    }
    let old = *current;
    if old.is_some() && !register(None) {
        return Err("元の起動キーを解除できません。");
    }
    if register(Some(new)) {
        *current = Some(new);
        return Ok(());
    }
    if old.is_some() && register(old) {
        return Err(
            "新しいキーは登録できないため元のキーに戻しました。設定を修正し、再読み込みしてください。",
        );
    }
    if old.is_none() && new == CAPS_LOCK && register(Some(WIN_ALT_S)) {
        *current = Some(WIN_ALT_S);
        return Err("CapsLock を登録できないため Win+Alt+S を使用します。");
    }
    *current = None;
    Err(
        "起動キーを登録できません。トレイの「設定フォルダーを開く」で settings.toml を修正し、再読み込みしてください。",
    )
}

fn needs_return(paused: bool, state: WindowState) -> bool {
    paused || !state.ready()
}

// Opening (including ShowPending cancellation) is handled before dispatch.
// A background press only resumes, even if a crop is already fixed.
fn active_capture(s: &mut Session, source: Event, state: WindowState) -> Action {
    if !matches!(source, Event::Hotkey) || needs_return(s.paused, state) {
        Action::RequestReturn
    } else if s.edit.is_some() || s.pending() || s.reader.is_some() || s.aiming.is_some() {
        Action::Wait
    } else {
        // The corner button's command also rejects missing crops and drags.
        s.command(Command::Copy)
    }
}

fn foreground_kind(current: HWND, original: HWND, overlay: HWND) -> Foreground {
    if current.is_null() {
        Foreground::None
    } else if current == overlay {
        Foreground::Overlay
    } else if current == original {
        Foreground::Original
    } else {
        Foreground::Other
    }
}

// Compare against the window at show time, after the potentially long capture.
// A null foreground is a transition, not evidence of a user switch.
#[derive(Clone, Copy)]
struct PendingShow {
    previous: HWND,
    started: Instant,
    first_attempt: Instant,
    attempts: u8,
}

#[derive(Debug, PartialEq, Eq)]
enum ShowStep {
    Ready,
    Wait,
    Retry,
    Failed(ShowStop),
}

impl PendingShow {
    fn step(
        &mut self,
        state: WindowState,
        current: HWND,
        elapsed: Duration,
        tick: bool,
    ) -> ShowStep {
        if state.ready() {
            return ShowStep::Ready;
        }
        if !state.visible {
            return ShowStep::Failed(ShowStop::Hidden);
        }
        if state.minimized {
            return ShowStep::Failed(ShowStop::Minimized);
        }
        if self.attempts >= MAX_SHOW_ATTEMPTS {
            return ShowStep::Failed(ShowStop::Limit);
        }
        if elapsed >= SHOW_LIMIT {
            return ShowStep::Failed(ShowStop::Deadline);
        }
        if self.previous.is_null() {
            self.previous = current;
        }
        if !current.is_null() && current != self.previous {
            return ShowStep::Failed(ShowStop::Switched);
        }
        // A null foreground can be an in-progress switch. Let it settle.
        if tick && !current.is_null() {
            ShowStep::Retry
        } else {
            ShowStep::Wait
        }
    }

    fn poll(&mut self, host: &Host, tick: bool) -> ShowStep {
        let (state, current) = host.state_with_foreground();
        self.step(state, current, self.first_attempt.elapsed(), tick)
    }
}

enum Opening {
    Retrying(PendingShow),
    Awaiting(Instant),
}

#[derive(Debug, PartialEq, Eq)]
enum ActivationStep {
    Wait,
    Activate(ShowTrigger),
    End(End),
}

// An exhausted foreground request is not a failure to display the frame.
fn stopped_end(reason: ShowStop, state: WindowState) -> Option<End> {
    if !state.visible || state.minimized {
        Some(End::ShowFailed)
    } else if matches!(
        reason,
        ShowStop::Superseded | ShowStop::MessageFailed | ShowStop::Tray
    ) {
        Some(End::ShowAborted)
    } else {
        None
    }
}

fn activation_step(
    state: WindowState,
    elapsed: Duration,
    hotkey: bool,
    click: bool,
) -> ActivationStep {
    if hotkey {
        ActivationStep::End(End::ShowCancelledByHotkey)
    } else if state.ready() {
        ActivationStep::Activate(if click {
            ShowTrigger::Click
        } else {
            ShowTrigger::Foreground
        })
    } else if elapsed >= ACTIVATION_TIMEOUT {
        ActivationStep::End(End::ShowExpired)
    } else if !state.visible || state.minimized {
        ActivationStep::End(End::ShowAborted)
    } else {
        ActivationStep::Wait
    }
}

struct App {
    history: history::History,
    stack: stack::Stack,
    sender: stack::paste::Sender,
    band: Option<stack::band::Band>,
    host: Host,
    path: Option<PathBuf>,
    binding: Option<Hotkey>,
    brush: Brush,
    recording: Option<record::ui::Active>,
    results: record::result::Results,
    session: Option<Session>,
    trace: Trace,
    pending_show: Option<Opening>,
    has_shown: bool,
}
impl App {
    fn record(&mut self, event: Event, sfg: Option<bool>) {
        let draft = self.session.as_ref().map(Into::into).unwrap_or_default();
        self.trace.record(event, draft, self.host.state(), sfg);
    }
    fn request_return(&mut self) {
        // A missed activation event must not turn an existing session into a new capture.
        let Some(s) = self.session.as_mut() else {
            return;
        };
        if !needs_return(s.paused, self.host.state()) {
            return;
        }
        if !s.paused {
            s.suspend();
            unsafe {
                KillTimer(self.host.owner, RETRY);
            }
        }
        unsafe {
            KillTimer(self.host.owner, CHECK_LOSS);
        }
        let result = self.host.request_return();
        self.record(Event::ReturnRequest, Some(result));
        if !self.confirm_return() {
            self.host.pause(PauseReason::ReturnFailed);
            self.record(Event::ReturnFailed, None);
            self.action(Action::Refresh);
        }
    }
    fn confirm_return(&mut self) -> bool {
        let Some(s) = self.session.as_mut() else {
            return false;
        };
        if !s.paused || !self.host.resume(s.edit.as_ref().map(|e| e.hwnd)) {
            return false;
        }
        unsafe {
            KillTimer(self.host.owner, CHECK_LOSS);
        }
        s.resume();
        self.record(Event::Resumed, None);
        self.action(Action::Refresh);
        true
    }
    fn reload(&mut self) {
        if self.path.is_none() {
            match settings() {
                Ok((p, fallback)) => {
                    self.path = Some(p);
                    if fallback {
                        notice("data に書けないため標準の設定フォルダーを使います。")
                    }
                }
                Err(_) => {
                    notice("設定ファイルを開けません。トレイから撮影できます。");
                    return;
                }
            }
        }
        let input = self
            .path
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok())
            .unwrap_or_default();
        self.unbind_paste();
        self.history_load(&input);
        self.brush = Brush::parse(&input);
        let (key, valid) = requested_key(&input, self.binding);
        let owner = self.host.owner;
        if let Err(msg) = change(&mut self.binding, key, |k| unsafe {
            match k {
                None => UnregisterHotKey(owner, CAPTURE) != 0,
                Some(k) => {
                    let registered =
                        RegisterHotKey(owner, CAPTURE, registration_flags(k), k.vk) != 0;
                    if registered && k == CAPS_LOCK {
                        resident::log("CapsLockRegistered");
                    }
                    registered
                }
            }
        }) {
            notice(msg)
        } else if !valid {
            let message = match key {
                CAPS_LOCK => "起動キーの設定が無効なため、既定の CapsLock を使用します。",
                WIN_ALT_S => "設定または配列が未対応のため、Win+Alt+S を使用します。",
                _ => "起動キーの設定が無効なため、前の登録を維持します。",
            };
            notice(&format!(
                "{message}settings.toml の [hotkeys] capture_region を確認してください。"
            ));
        }
        self.bind_paste(&input);
    }
    fn capture(&mut self, backend: &dyn CaptureBackend, source: Event) {
        if let Some(s) = self.session.as_mut() {
            let action = active_capture(s, source, self.host.state());
            self.record(source, None);
            self.action(action);
            return;
        }
        if self.sender.pending() > 0 {
            self.stop_paste();
        }
        self.dismiss_management();
        if let Some(b) = &mut self.band
            && !b.hide()
        {
            self.host.flash("帯を隠せないため撮影を中止しました。");
            return;
        }
        if let Some(win) = &mut self.history.window
            && !win.hide()
        {
            win.restore();
            self.host.flash("履歴を隠せないため撮影を中止しました。");
            return;
        }
        let started = Instant::now();
        let hotkey = matches!(source, Event::Hotkey);
        if !matches!(source, Event::TrayMenu) {
            self.trace.start(self.path.as_deref());
            self.record(source, None);
        }
        self.record(Event::Start, None);
        let Some(s) = backend
            .capture()
            .and_then(|frame| Session::new(frame, self.brush))
        else {
            self.record(Event::End(End::CaptureFailed), None);
            notice("画面を取得できません。");
            return;
        };
        self.present(s, source, hotkey, started);
    }
    fn present(&mut self, mut s: Session, source: Event, hotkey: bool, started: Instant) {
        s.paint();
        self.session = Some(s);
        self.host.take_activation_click(); // discard any click from a previous draft resume
        let mut pending = PendingShow {
            previous: unsafe { GetForegroundWindow() },
            started,
            first_attempt: Instant::now(),
            attempts: 1,
        };
        let branch = match source {
            Event::HistoryEdit => ShowBranch::History,
            Event::TrayLeft => ShowBranch::TrayLeft,
            Event::TrayMenu => ShowBranch::TrayMenu,
            _ if self.has_shown => ShowBranch::WarmHotkey,
            _ => ShowBranch::ColdHotkey,
        };
        self.show_frame(pending, branch);
        match pending.poll(&self.host, false) {
            ShowStep::Ready => self.finish_show(false),
            _ if !hotkey => self.stop_attempts(ShowStop::Tray),
            ShowStep::Failed(reason) => self.stop_attempts(reason),
            _ => {
                if unsafe { SetTimer(self.host.owner, SHOW_RETRY, SHOW_INTERVAL_MS, None) } != 0 {
                    self.pending_show = Some(Opening::Retrying(pending));
                } else {
                    self.stop_attempts(ShowStop::TimerFailed);
                }
            }
        }
    }
    // All attempts use the same window and frozen frame. Branch is diagnostic only.
    fn show_frame(&mut self, pending: PendingShow, branch: ShowBranch) {
        let s = self.session.as_ref().unwrap();
        // The boxed backing store stays at a fixed address until detach().
        let result = unsafe { self.host.show(s.bounds, &s.view) };
        let kind = |hwnd| foreground_kind(hwnd, pending.previous, self.host.overlay);
        self.record(
            Event::Show {
                attempt: pending.attempts,
                cold: !self.has_shown,
                elapsed_ms: pending.started.elapsed().as_millis(),
                prepare_ms: pending
                    .first_attempt
                    .duration_since(pending.started)
                    .as_millis(),
                branch,
                positioned: result.positioned,
                before: kind(result.before),
                before_request: kind(result.before_request),
                after: kind(result.after),
            },
            Some(result.requested),
        );
    }
    fn stop_attempts(&mut self, reason: ShowStop) {
        self.record(Event::ShowStopped(reason), None);
        let state = self.host.state();
        if let Some(end) = stopped_end(reason, state) {
            self.cancel(end);
        } else if state.ready() {
            self.finish_show(false);
        } else {
            // Keep the existing timer for observation only. Never leave a
            // non-interactive fullscreen window without a timeout.
            if self.pending_show.is_none()
                && unsafe { SetTimer(self.host.owner, SHOW_RETRY, SHOW_INTERVAL_MS, None) } == 0
            {
                self.cancel(End::ShowAborted);
                return;
            }
            self.host.take_activation_click();
            let s = self.session.as_mut().unwrap();
            let mut p = POINT::default();
            unsafe {
                GetCursorPos(&mut p);
            }
            s.activation_hint(Point(p.x - s.bounds.x, p.y - s.bounds.y));
            self.pending_show = Some(Opening::Awaiting(Instant::now()));
            self.record(Event::ShowPending, None);
            unsafe {
                InvalidateRect(self.host.overlay, null_mut(), 0);
            }
        }
    }
    fn stop_show_timer(&mut self) {
        if self.pending_show.take().is_some() {
            unsafe {
                KillTimer(self.host.owner, SHOW_RETRY);
            }
        }
    }
    fn finish_show(&mut self, clicked: bool) {
        if matches!(self.pending_show, Some(Opening::Retrying(_))) {
            self.record(Event::ShowRecovered, None);
        }
        self.stop_show_timer();
        self.has_shown = true;
        let s = self.session.as_mut().unwrap();
        let mut p = POINT::default();
        unsafe {
            GetCursorPos(&mut p);
        }
        let cursor = Point(p.x - s.bounds.x, p.y - s.bounds.y);
        let guard = (self.host.take_activation_click() || clicked).then(|| {
            Instant::now() + Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
        });
        if s.region.is_none() {
            s.begin_selection(cursor, guard);
        }
        s.hide_bar = unsafe { GetKeyState(VK_SPACE as _) < 0 };
        s.paint();
        self.host.avoid_notice_overlap(s.action_bounds());
        unsafe {
            SetCursor(LoadCursorW(null_mut(), s.cursor(cursor)));
            InvalidateRect(self.host.overlay, null_mut(), 0);
        }
    }

    fn await_activation(&mut self, msg: &MSG, since: Instant) -> bool {
        let owner = msg.hwnd == self.host.owner;
        let overlay = msg.hwnd == self.host.overlay;
        let hotkey = owner && msg.message == WM_HOTKEY && msg.wParam == CAPTURE as usize;
        let tray = owner
            && msg.message == TRAY_EVENT
            && matches!(msg.lParam as u32, WM_LBUTTONUP | WM_RBUTTONUP);
        let down = overlay
            && matches!(
                msg.message,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK
            );
        let click = self.host.take_activation_click() || down;
        let mut state = self.host.state();
        if click
            && !hotkey
            && !tray
            && since.elapsed() < ACTIVATION_TIMEOUT
            && state.visible
            && !state.minimized
            && !state.foreground
        {
            // Normally MA_ACTIVATEANDEAT already activated us. A direct
            // click is the only reason to request focus again while waiting.
            let requested = unsafe { SetForegroundWindow(self.host.overlay) != 0 };
            self.record(Event::ShowClick, Some(requested));
            state = self.host.state();
        }
        match activation_step(state, since.elapsed(), hotkey, click) {
            ActivationStep::End(reason) => {
                self.cancel(reason);
                hotkey
            }
            ActivationStep::Activate(trigger) => {
                self.host.focus_overlay();
                self.record(Event::ShowActivated(trigger), None);
                self.finish_show(trigger == ShowTrigger::Click);
                down || (overlay && msg.message == ACTIVATION)
            }
            ActivationStep::Wait if tray => {
                self.cancel(End::ShowAborted);
                false // dispatch the explicit tray request normally
            }
            ActivationStep::Wait => {
                overlay
                    && ((WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg.message)
                        || matches!(msg.message, WM_KEYDOWN | WM_CHAR | ACTIVATION))
            }
        }
    }

    // Run before dispatch so a late activation can succeed without another
    // foreground request. Never deliver drawing input to an unconfirmed view.
    fn opening(&mut self, msg: &MSG) -> bool {
        let pending = match self.pending_show.as_mut() {
            None => return false,
            Some(Opening::Awaiting(since)) => {
                let since = *since;
                return self.await_activation(msg, since);
            }
            Some(Opening::Retrying(pending)) => pending,
        };
        let tick =
            msg.hwnd == self.host.owner && msg.message == WM_TIMER && msg.wParam == SHOW_RETRY;
        let step = pending.poll(&self.host, tick);
        if step == ShowStep::Ready {
            self.finish_show(false);
            return false;
        }
        let owner = msg.hwnd == self.host.owner;
        let overlay = msg.hwnd == self.host.overlay;
        if overlay
            && (msg.message == CANCEL
                || (msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize))
        {
            return false;
        }
        let new_request = owner
            && ((msg.message == WM_HOTKEY && msg.wParam == CAPTURE as usize)
                || (msg.message == TRAY_EVENT
                    && matches!(msg.lParam as u32, WM_LBUTTONUP | WM_RBUTTONUP)));
        if new_request {
            self.stop_attempts(ShowStop::Superseded);
            return false;
        }
        if let ShowStep::Failed(reason) = step {
            self.stop_attempts(reason);
            // The message that exhausted the retry window may itself be a
            // queued loss or mouse action. Do not route it to an editor yet.
            if let Some(Opening::Awaiting(since)) = self.pending_show {
                return self.await_activation(msg, since);
            }
            return false;
        }
        // WM_ACTIVATEAPP can lag behind the foreground state. Only the live
        // comparison above can establish that a different window took over.
        if step == ShowStep::Retry {
            pending.attempts += 1;
            let mut attempt = *pending;
            self.show_frame(attempt, ShowBranch::HotkeyRetry);
            match attempt.poll(&self.host, false) {
                ShowStep::Ready => self.finish_show(false),
                ShowStep::Failed(reason) => self.stop_attempts(reason),
                _ => {}
            }
            return true;
        }
        overlay
            && ((WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg.message)
                || matches!(msg.message, WM_KEYDOWN | WM_CHAR | ACTIVATION))
    }
    fn cancel(&mut self, reason: End) {
        self.drop_reader();
        self.stop_show_timer();
        if self.session.is_some() {
            self.record(Event::End(reason), None);
        }
        unsafe {
            KillTimer(self.host.owner, CHECK_LOSS);
            KillTimer(self.host.owner, RETRY);
        }
        self.host.detach();
        self.session = None;
    }
    fn activation(&mut self, active: bool) {
        self.record(if active { Event::Gain } else { Event::Loss }, None);
        if active {
            self.confirm_return();
            return;
        }
        self.drop_reader();
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let action = s.pause();
        if matches!(action, Action::Refresh) {
            unsafe {
                KillTimer(self.host.owner, RETRY);
            }
            // A loss notification can precede the actual switch. Recheck
            // once after the queued activation messages have settled.
            if self.host.foreground()
                && unsafe { SetTimer(self.host.owner, CHECK_LOSS, 120, None) } != 0
            {
                self.record(Event::CheckPending, None);
            } else {
                self.settle_loss();
            }
        }
        self.action(action);
    }
    fn settle_loss(&mut self) {
        if self.session.as_ref().is_some_and(|s| s.paused) && !self.confirm_return() {
            self.host.pause(PauseReason::LostFocus);
            self.record(Event::Kept, None);
        }
    }
    fn keep_draft(&mut self, reason: PauseReason, event: Event) {
        unsafe {
            KillTimer(self.host.owner, RETRY);
            KillTimer(self.host.owner, CHECK_LOSS);
        }
        self.host.pause(reason);
        self.record(event, None);
        self.record(Event::Kept, None);
    }
    fn action(&mut self, a: Action) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        match a {
            Action::Record(area) => self.prepare_recording(area),
            Action::Scroll { region, drive } => {
                // Entry point for the live capture controller (S2–S4). Never
                // silently interpret a scroll request as a still-image crop.
                let method = match drive {
                    toolbar::mode::Drive::Auto => "自動",
                    toolbar::mode::Drive::Manual => "手動",
                };
                self.host.flash(&format!(
                    "スクロール撮影（{method}、{} × {} px）はこの版では使えません。範囲に戻りました。",
                    region.w, region.h
                ));
                self.action(Action::Refresh);
            }
            Action::ReadQr => self.start_reader(reader::Kind::Qr, false),
            Action::ReadOcr => self.start_reader(reader::Kind::Ocr, false),
            Action::Cancel(reason) => self.cancel(reason),
            Action::RequestReturn => self.request_return(),
            Action::Wait => {}
            Action::Copy | Action::RetryCopy => {
                let owner = self.host.owner;
                s.save_image = true;
                let next = s.copy_step(
                    matches!(a, Action::RetryCopy),
                    |clip| unsafe { clip.publish(owner) },
                    || unsafe { SetTimer(owner, RETRY, 30, None) != 0 },
                );
                self.action(next);
            }
            Action::Copied => {
                if let Some(r) = s.region {
                    self.stack.anchor =
                        Point(s.bounds.x + r.x + r.w / 2, s.bounds.y + r.y + r.h / 2);
                }
                let data = s.baked.take();
                self.cancel(End::Copied);
                if let Some(png) = data {
                    let saved = stack::manage::Receipt::default();
                    if self.host.saving
                        && !self
                            .history
                            .schedule(self.host.owner, Some((png.clone(), saved.clone())))
                    {
                        self.history_report(true, false);
                    }
                    if !self.stack.add_copy(png, saved) {
                        self.host
                            .flash("撮影スタックがいっぱいです。今回の画像はコピーだけしました。");
                    }
                }
            }
            Action::CopyFailed(reason) => {
                self.keep_draft(PauseReason::CopyFailed, Event::CopyFailed(reason))
            }
            Action::MaskFailed => {
                self.host
                    .flash("モザイクを準備できません。ツールは変更していません。");
                self.host.avoid_notice_overlap(s.action_bounds());
            }
            Action::Reselect => {
                if s.has_history() {
                    self.host
                        .flash("注釈の履歴を保持しました。新しい範囲をドラッグしてください。");
                }
                self.record(Event::Reselect, None);
                self.action(Action::Refresh);
            }
            Action::Refresh | Action::Grab | Action::EscapeTextCancel => {
                if s.brush != self.brush {
                    self.brush = s.brush;
                    if !self
                        .path
                        .as_ref()
                        .is_some_and(|p| self.brush.save(p).is_ok())
                    {
                        self.host
                            .flash("色と太さを保存できません。終了まで保持します。");
                    }
                }
                let damage = s.paint();
                self.host.avoid_notice_overlap(s.action_bounds());
                unsafe {
                    if s.region.is_none() && !s.dragging() && !s.paused {
                        // Space and Tab can change the target under a stationary cursor.
                        let mut cursor = POINT::default();
                        if GetCursorPos(&mut cursor) != 0 {
                            let p = Point(cursor.x - s.bounds.x, cursor.y - s.bounds.y);
                            SetCursor(LoadCursorW(null_mut(), s.cursor(p)));
                        }
                    }
                    if matches!(a, Action::Grab) {
                        if s.region.is_none() {
                            self.host.hide_notice();
                        }
                        SetCapture(self.host.overlay);
                    }
                    for r in damage {
                        let rect = windows_sys::Win32::Foundation::RECT {
                            left: r.x,
                            top: r.y,
                            right: r.x + r.w,
                            bottom: r.y + r.h,
                        };
                        InvalidateRect(self.host.overlay, &rect, 0);
                    }
                }
                if matches!(a, Action::EscapeTextCancel) {
                    self.record(Event::EscapeTextCancel, None);
                }
            }
        }
    }
    fn tray(&mut self, event: u32) -> bool {
        if self.sender.pending() > 0 && matches!(event, WM_LBUTTONUP | WM_RBUTTONUP) {
            self.stop_paste();
        }
        if self.session.is_some() {
            match event {
                WM_LBUTTONUP => self.capture(&Gdi, Event::TrayLeft),
                WM_RBUTTONUP => {
                    let (choice, requested) = self.host.menu(true, false);
                    self.record(Event::TrayMenu, Some(requested));
                    if choice == RESUME_DRAFT {
                        self.record(Event::TrayResume, None);
                        self.request_return();
                    }
                }
                _ => {}
            }
            return true;
        }
        let cmd = match event {
            WM_RBUTTONUP => {
                let (choice, requested) = self.host.menu(false, self.stack.visible(Instant::now()));
                self.trace.start(self.path.as_deref());
                self.record(Event::TrayMenu, Some(requested));
                choice
            }
            WM_LBUTTONUP => 1,
            _ => 0,
        };
        match cmd {
            1 => self.capture(
                &Gdi,
                if event == WM_LBUTTONUP {
                    Event::TrayLeft
                } else {
                    Event::TrayMenu
                },
            ),
            2 => {
                if self.path.is_none() {
                    self.reload()
                }
                if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
                    use std::os::windows::ffi::OsStrExt;
                    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
                    unsafe {
                        ShellExecuteW(
                            null_mut(),
                            wide("open").as_ptr(),
                            path.as_ptr(),
                            null_mut(),
                            null_mut(),
                            SW_SHOWNORMAL,
                        );
                    }
                }
            }
            6 => {
                if self.toggle_history(self.host.owner).is_err() {
                    self.host.flash("履歴の設定または整理に失敗しました。");
                }
                self.refresh_history();
            }
            7 => {
                if self.show_history().is_err() {
                    self.host.flash("履歴を開けませんでした。");
                }
            }
            3 => {
                self.reload();
                self.refresh_history();
            }
            8 => self.manage_stack(),
            4 => {
                if !self.allow_exit() {
                    return true;
                }
                if resident::remember_quit().is_err() {
                    notice("終了状態を保存できません。定期起動で再開する可能性があります。");
                }
                return false;
            }
            _ => {}
        }
        true
    }
    fn input(&mut self, msg: &MSG) -> bool {
        let Some(s) = self.session.as_mut() else {
            return false;
        };
        let h = self.host.overlay;
        let key = msg.wParam as u16;
        let ctrl = unsafe { GetKeyState(VK_CONTROL as _) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT as _) < 0 };
        if msg.hwnd == h && msg.message == CANCEL {
            self.cancel(if msg.wParam == WM_DISPLAYCHANGE as usize {
                End::DisplayChange
            } else {
                End::WindowClose
            });
            return true;
        }
        if msg.hwnd == h && msg.message == ACTIVATION {
            self.activation(msg.wParam != 0);
            return true;
        }
        if msg.hwnd == h && s.reader.is_some() {
            return self.reader_input(msg);
        }
        if msg.message == WM_KEYDOWN
            && key == VK_ESCAPE
            && (msg.hwnd == h || s.edit.as_ref().is_some_and(|e| e.hwnd == msg.hwnd))
        {
            // Activation messages can lag behind the actual foreground change.
            let background = s.paused && !self.host.foreground();
            if s.edit.as_ref().is_some_and(|e| e.composing()) {
                return background; // Otherwise dispatch to the IME as usual.
            }
            if s.origin.is_some() {
                unsafe {
                    ReleaseCapture();
                }
            }
            let action = s.escape(background, msg.lParam & (1 << 30) != 0);
            self.action(action);
            return true;
        }
        if s.paused {
            // Continue dispatching paint/activation messages, but never edit
            // the paused document in response to stale input.
            return (msg.hwnd == h || s.edit.as_ref().is_some_and(|e| e.hwnd == msg.hwnd))
                && ((WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg.message)
                    || matches!(msg.message, WM_KEYDOWN | WM_CHAR));
        }
        if msg.hwnd == h && msg.message == INTERRUPT {
            if s.dragging() && unsafe { GetCapture() } != h {
                s.interrupt_drag();
                self.record(Event::Interrupted, None);
                self.action(Action::Refresh);
            }
            return true;
        }
        if let Some(e) = s.edit.as_ref() {
            if msg.message == RESIZE_EDIT && msg.lParam == e.hwnd as isize {
                e.resize(&s.view);
                return true;
            }
            if msg.hwnd == e.hwnd
                && msg.message == WM_KEYDOWN
                && key == VK_RETURN
                && !shift
                && !e.composing()
            {
                s.finish_edit();
                self.action(Action::Refresh);
                return true;
            }
        }
        if msg.hwnd != h {
            return false;
        }
        if s.pending() {
            return false;
        }
        let p = Point(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
        if s.aiming.is_some() && msg.message == WM_KEYDOWN && matches!(key, VK_RETURN | VK_C) {
            return true;
        }
        let a = match msg.message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => s.down(h, p, msg.message == WM_LBUTTONDBLCLK),
            WM_MOUSEMOVE => {
                unsafe {
                    SetCursor(LoadCursorW(null_mut(), s.cursor(p)));
                }
                if s.aiming.is_some() {
                    s.aim(p, shift);
                    self.action(Action::Refresh);
                    return true;
                }
                if !s.dragging() {
                    return true;
                }
                s.motion(p);
                Action::Refresh
            }
            WM_LBUTTONUP if s.origin.is_some() => {
                unsafe {
                    ReleaseCapture();
                }
                s.measured(p, shift)
            }
            WM_LBUTTONUP if s.dragging() => {
                unsafe {
                    ReleaseCapture();
                }
                s.up(p)
            }
            WM_KEYDOWN
                if matches!(key, VK_I | VK_M) && !ctrl && !shift && msg.lParam & (1 << 30) == 0 =>
            {
                s.command(if key == VK_I {
                    Command::Pick
                } else {
                    Command::Ruler
                })
            }
            WM_KEYDOWN
                if !ctrl && s.region.is_none() && matches!(key, VK_TAB | VK_LEFT | VK_RIGHT) =>
            {
                s.mode_key(key, shift)
            }
            WM_KEYDOWN if key == VK_SPACE && s.edit.is_none() && !s.dragging() => {
                s.hide_bar = true;
                Action::Refresh
            }
            WM_KEYDOWN if s.region.is_some() && !s.dragging() && s.edit.is_none() => match key {
                VK_RETURN if msg.lParam & (1 << 30) != 0 => Action::Wait,
                VK_RETURN => Action::Copy,
                VK_C if ctrl => Action::Copy,
                VK_Z if ctrl && !shift => s.command(Command::Undo),
                VK_Y | VK_Z if ctrl => s.command(Command::Redo),
                _ if !ctrl => match number_shortcut(key) {
                    Some(command) => s.command(command),
                    None => return false,
                },
                _ => return false,
            },
            WM_KEYUP if key == VK_SPACE => {
                s.hide_bar = false;
                Action::Refresh
            }
            _ => return false,
        };
        self.action(a);
        true
    }
    fn run(&mut self) {
        let mut tray = tray::Registration::default();
        tray.start(self, "Startup");
        self.reload();
        self.results.discover(self.host.owner);
        self.history.schedule(self.host.owner, None);
        let mut last_eisu = None;
        let mut msg = MSG::default();
        unsafe {
            loop {
                if self.session.is_none()
                    && self.recording.is_none()
                    && let Some(win) = &mut self.history.window
                {
                    win.restore();
                }
                self.sync_band();
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    0 => break, // WM_QUIT
                    -1 => {
                        // A failed read is not a request to terminate the resident.
                        if self.pending_show.is_some() {
                            self.stop_attempts(ShowStop::MessageFailed);
                        } else if let Some(s) = self.session.as_mut()
                            && !s.paused
                        {
                            s.suspend();
                            self.keep_draft(PauseReason::MessageFailed, Event::MessageFailed);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        continue;
                    }
                    _ => {}
                }
                if msg.hwnd == self.host.owner
                    && msg.message == WM_HOTKEY
                    && msg.wParam == CAPTURE as usize
                    && self
                        .binding
                        .is_some_and(|k| k.vk == u32::from(VK_DBE_ALPHANUMERIC))
                {
                    let mut delay = 3u32;
                    SystemParametersInfoW(SPI_GETKEYBOARDDELAY, 0, (&raw mut delay).cast(), 0);
                    if eisu_repeat(&mut last_eisu, msg.time, delay) {
                        continue;
                    }
                }
                if msg.hwnd == self.host.owner && tray.handle(self, &msg) {
                    continue;
                }
                if self.paste_message(&msg)
                    || self.band_message(&msg)
                    || self.history_event(&msg)
                    || self.result_message(&msg)
                    || self.recording_message(&msg)
                    || self.opening(&msg)
                {
                    continue;
                }
                if msg.hwnd == self.host.owner {
                    match msg.message {
                        history::SAVED => {
                            self.history_report(msg.wParam != 0, msg.lParam != 0);
                            continue;
                        }
                        resident::HANDOVER => {
                            if resident::accept(
                                msg.wParam,
                                msg.lParam,
                                self.session.is_some()
                                    || self.recording.is_some()
                                    || self.results.busy()
                                    || self.stack.blocks_swap()
                                    || self.sender.pending() > 0,
                            ) {
                                break;
                            }
                            continue;
                        }
                        WM_TIMER if msg.wParam == SHOW_RETRY => continue, // stale after KillTimer
                        reader::READY => {
                            self.poll_reader();
                            continue;
                        }
                        WM_TIMER if msg.wParam == reader::TIMER => {
                            self.poll_reader();
                            continue;
                        }
                        TRAY_EVENT => {
                            if !self.tray(msg.lParam as u32) {
                                break;
                            }
                            continue;
                        }
                        WM_HOTKEY if msg.wParam == CAPTURE as usize => {
                            self.capture(&Gdi, Event::Hotkey);
                            continue;
                        }
                        WM_HOTKEY if msg.wParam == PAUSED_ESCAPE as usize => {
                            if self.session.as_ref().is_some_and(|s| s.paused) {
                                self.cancel(End::EscapeBackground);
                            }
                            continue;
                        }
                        WM_TIMER if msg.wParam == CHECK_LOSS => {
                            KillTimer(self.host.owner, CHECK_LOSS);
                            self.settle_loss();
                            continue;
                        }
                        WM_TIMER if msg.wParam == HIDE_NOTICE => {
                            self.host.hide_notice();
                            continue;
                        }
                        WM_TIMER if msg.wParam == RETRY => {
                            KillTimer(self.host.owner, RETRY);
                            self.action(Action::RetryCopy);
                            continue;
                        }
                        _ => {}
                    }
                }
                if !self.input(&msg) {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if self.sender.pending() > 0 {
                self.stop_paste();
            }
            self.unbind_paste();
            self.cancel(End::Exit);
            if self.binding.is_some() {
                UnregisterHotKey(self.host.owner, CAPTURE);
            }
        }
    }
}
fn main() {
    if std::env::args_os().nth(1).is_some_and(|a| a == ocr::ARG) {
        ocr::main();
        return;
    }
    if std::env::args_os().nth(1).is_some_and(|a| a == record::ARG) {
        std::process::exit(record::worker());
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == reader::worker::ARG)
    {
        reader::worker::main();
        return;
    }
    match resident::start() {
        Ok(Some(host)) => App {
            history: Default::default(),
            stack: Default::default(),
            sender: Default::default(),
            band: None,
            host,
            path: None,
            binding: None,
            brush: Brush::default(),
            recording: None,
            results: Default::default(),
            session: None,
            trace: Trace::default(),
            pending_show: None,
            has_shown: false,
        }
        .run(),
        Ok(None) => {}
        Err(e) => notice(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening_fixture() -> (PendingShow, WindowState) {
        let now = Instant::now();
        (
            PendingShow {
                previous: std::ptr::dangling_mut(),
                started: now,
                first_attempt: now,
                attempts: 1,
            },
            WindowState {
                visible: true,
                ..Default::default()
            },
        )
    }

    #[test]
    fn exhausted_show_keeps_a_visible_hotkey_frame_but_never_waits_for_tray() {
        let (mut p, w) = opening_fixture();
        p.attempts = MAX_SHOW_ATTEMPTS;
        let ShowStep::Failed(reason) = p.step(w, p.previous, Duration::ZERO, false) else {
            panic!("expected retry limit")
        };
        assert_eq!(reason, ShowStop::Limit);
        for stop in [reason, ShowStop::Deadline, ShowStop::Switched] {
            assert_eq!(stopped_end(stop, w), None);
        }
        assert_eq!(stopped_end(ShowStop::Tray, w), Some(End::ShowAborted));
        assert_eq!(
            stopped_end(ShowStop::Hidden, WindowState::default()),
            Some(End::ShowFailed)
        );
        assert_eq!(
            stopped_end(
                ShowStop::Minimized,
                WindowState {
                    minimized: true,
                    ..w
                }
            ),
            Some(End::ShowFailed)
        );
    }

    #[test]
    fn pending_activation_requires_foreground_and_keeps_the_trigger() {
        let (_, mut w) = opening_fixture();
        for click in [false, true] {
            assert_eq!(
                activation_step(w, Duration::from_secs(2), false, click),
                ActivationStep::Wait
            );
        }
        w.foreground = true;
        assert_eq!(
            activation_step(w, Duration::ZERO, false, true),
            ActivationStep::Activate(ShowTrigger::Click)
        );
        assert_eq!(
            activation_step(w, Duration::ZERO, false, false),
            ActivationStep::Activate(ShowTrigger::Foreground)
        );
    }

    #[test]
    fn pending_hotkey_cancels_and_timeout_is_quiet() {
        let (_, w) = opening_fixture();
        assert_eq!(
            activation_step(w, Duration::from_millis(9999), false, false),
            ActivationStep::Wait
        );
        assert_eq!(
            activation_step(w, Duration::from_secs(10), false, false),
            ActivationStep::End(End::ShowExpired)
        );
        for foreground in [false, true] {
            assert_eq!(
                activation_step(WindowState { foreground, ..w }, Duration::ZERO, true, false),
                ActivationStep::End(End::ShowCancelledByHotkey)
            );
        }
        assert_eq!(
            activation_step(WindowState::default(), Duration::ZERO, false, false),
            ActivationStep::End(End::ShowAborted)
        );
    }

    #[test]
    fn show_foreground_log_uses_relative_states_only() {
        let original = std::ptr::without_provenance_mut(1);
        let overlay = std::ptr::without_provenance_mut(2);
        let other = std::ptr::without_provenance_mut(3);
        let kind = |hwnd| foreground_kind(hwnd, original, overlay);
        assert_eq!(kind(null_mut()), Foreground::None);
        assert_eq!(kind(original), Foreground::Original);
        assert_eq!(kind(overlay), Foreground::Overlay);
        assert_eq!(kind(other), Foreground::Other);
    }

    #[test]
    fn show_waits_for_a_baseline_before_treating_foreground_as_a_switch() {
        let (mut p, w) = opening_fixture();
        p.previous = null_mut();
        let original = std::ptr::without_provenance_mut(1);
        let next = std::ptr::without_provenance_mut(2);
        let elapsed = Duration::from_millis(60);
        assert_eq!(p.step(w, null_mut(), elapsed, true), ShowStep::Wait);
        assert_eq!(p.step(w, original, elapsed, false), ShowStep::Wait);
        assert_eq!(p.step(w, original, elapsed, true), ShowStep::Retry);
        assert_eq!(p.step(w, null_mut(), elapsed, true), ShowStep::Wait);
        assert_eq!(
            p.step(w, next, elapsed, true),
            ShowStep::Failed(ShowStop::Switched)
        );
    }

    #[test]
    fn show_accepts_immediate_or_delayed_foreground_and_retries_only_on_ticks() {
        let (mut p, mut w) = opening_fixture();
        let elapsed = Duration::from_millis(60);
        let check = |p: &mut PendingShow, w, tick| p.step(w, p.previous, elapsed, tick);
        w.foreground = true;
        assert_eq!(p.step(w, null_mut(), elapsed, false), ShowStep::Ready);
        w.foreground = false;
        assert_eq!(check(&mut p, w, false), ShowStep::Wait);
        assert_eq!(p.step(w, null_mut(), elapsed, true), ShowStep::Wait);
        assert_eq!(check(&mut p, w, true), ShowStep::Retry);
        p.attempts += 1;
        w.foreground = true;
        assert_eq!(check(&mut p, w, false), ShowStep::Ready);
        assert_eq!(check(&mut p, w, true), ShowStep::Ready);
    }

    #[test]
    fn show_stops_on_user_switch_hidden_window_deadline_or_attempt_limit() {
        let (mut p, w) = opening_fixture();
        let other = std::ptr::without_provenance_mut(2);
        assert_eq!(
            p.step(w, other, Duration::ZERO, true),
            ShowStep::Failed(ShowStop::Switched)
        );
        assert_eq!(
            p.step(w, p.previous, SHOW_LIMIT, true),
            ShowStep::Failed(ShowStop::Deadline)
        );
        for invalid in [
            WindowState::default(),
            WindowState {
                minimized: true,
                ..w
            },
        ] {
            assert_eq!(
                p.step(invalid, p.previous, Duration::ZERO, true),
                ShowStep::Failed(if invalid.visible {
                    ShowStop::Minimized
                } else {
                    ShowStop::Hidden
                })
            );
        }
        for i in 1..4 {
            assert_eq!(
                p.step(w, p.previous, Duration::from_millis(i * 60), true),
                ShowStep::Retry
            );
            p.attempts += 1;
        }
        assert_eq!(
            p.step(w, p.previous, Duration::from_millis(240), true),
            ShowStep::Failed(ShowStop::Limit)
        );
        assert_eq!(
            p.step(
                WindowState {
                    foreground: true,
                    ..w
                },
                p.previous,
                SHOW_LIMIT,
                true
            ),
            ShowStep::Ready
        );
    }

    #[test]
    fn six_recognizes_text_and_neighboring_shortcuts_keep_their_keys() {
        use Command::Select;
        assert!(matches!(number_shortcut(VK_6), Some(Command::ReadOcr)));
        let expected = [
            Select(Tool::Pen),
            Select(Tool::Arrow),
            Select(Tool::Box),
            Select(Tool::Text),
            Select(Tool::Erase),
            Command::Width,
            Select(Tool::Mosaic),
            Select(Tool::Stamp),
        ];
        for (key, command) in (VK_1..=VK_5).chain(VK_7..=VK_9).zip(expected) {
            assert!(number_shortcut(key) == Some(command), "key {key}");
        }
    }

    #[test]
    fn retry_depends_on_real_window_state_not_only_pause_flag() {
        for mask in 0..16 {
            let state = WindowState {
                visible: mask & 1 != 0,
                minimized: mask & 2 != 0,
                foreground: mask & 4 != 0,
                escape_registered: false,
            };
            let paused = mask & 8 != 0;
            assert_eq!(needs_return(paused, state), mask != 5);
        }
    }
    #[test]
    fn invalid_hotkey_keeps_live_key_or_uses_default_on_start() {
        let default = parse(kakitashi_store::DEFAULT);
        let custom = Hotkey {
            modifiers: 2,
            vk: 54,
        };
        for input in [
            "",
            "invalid",
            "[hotkeys]",
            "[hotkeys]\ncapture_region='CapsLokk'",
        ] {
            assert_eq!(
                requested_key(input, None),
                (
                    if default.is_some() {
                        CAPS_LOCK
                    } else {
                        WIN_ALT_S
                    },
                    false
                )
            );
        }
        assert_eq!(
            requested_key("[hotkeys]\ncapture_region='CapsLokk'", Some(custom)),
            (custom, false)
        );
        assert_eq!(
            requested_key(kakitashi_store::DEFAULT, Some(custom)),
            if default.is_some() {
                (CAPS_LOCK, true)
            } else {
                (custom, false)
            }
        );
        assert_eq!(
            requested_key("[hotkeys]\ncapture_region='Win+Alt+S'", Some(CAPS_LOCK)),
            (WIN_ALT_S, true)
        );
    }

    #[test]
    fn startup_caps_conflict_tries_win_alt_s_and_warns() {
        let mut current = None;
        let mut calls = Vec::new();
        let warning = change(&mut current, CAPS_LOCK, |key| {
            calls.push(key);
            key == Some(WIN_ALT_S)
        })
        .unwrap_err();
        assert_eq!(calls, [Some(CAPS_LOCK), Some(WIN_ALT_S)]);
        assert_eq!(current, Some(WIN_ALT_S));
        assert!(warning.contains("Win+Alt+S"));
        let mut failed = None;
        assert!(change(&mut failed, CAPS_LOCK, |_| false).is_err());
        assert_eq!(failed, None);
    }

    #[test]
    fn only_plain_eisu_needs_native_repeat_suppression_disabled() {
        for (modifiers, vk, flags) in [
            (0, 0xf0, 0),
            (2, 0xf0, 2 | MOD_NOREPEAT),
            (4, 0x14, 4 | MOD_NOREPEAT),
            (0, 44, MOD_NOREPEAT),
            (9, 83, 9 | MOD_NOREPEAT),
        ] {
            assert_eq!(registration_flags(Hotkey { modifiers, vk }), flags);
        }
    }

    #[test]
    fn eisu_hold_does_not_cancel_pending_but_a_new_press_can() {
        let mut last = None;
        assert!(!eisu_repeat(&mut last, u32::MAX - 499, 1));
        for time in [0, 33, 66, 99, 132, 165, 198, 231] {
            assert!(eisu_repeat(&mut last, time, 1));
        }
        assert!(!eisu_repeat(&mut last, 831, 1));
        assert!(eisu_repeat(&mut last, 1831, 3));
        assert!(eisu_repeat(&mut last, 2231, 0));
    }

    #[test]
    fn rollback_and_race() {
        let old = Some(WIN_ALT_S);
        let new = Hotkey {
            modifiers: 2,
            vk: 54,
        };
        let mut current = old;
        let mut calls = vec![];
        assert!(
            change(&mut current, new, |k| {
                calls.push(k);
                k != Some(new)
            })
            .is_err()
        );
        assert_eq!(calls, [None, Some(new), old]);
        assert_eq!(current, old);
        assert!(change(&mut current, new, |k| k.is_none()).is_err());
        assert_eq!(current, None);
        change(&mut current, new, |k| k == Some(new)).unwrap();
        assert_eq!(current, Some(new));
    }
}
