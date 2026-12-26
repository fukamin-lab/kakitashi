// SPDX-License-Identifier: Apache-2.0
use super::{Job, Worker, wide};
use crate::App;
use kakitashi_platform::{
    clipboard::{Attempt, Clipboard},
    host::TRAY_EVENT,
};
use std::{
    ffi::c_void,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
const TIMER: usize = 26;
const COPY: i32 = 7;
const PLAY: i32 = 8;
const FOLDER: i32 = 9;
const RECYCLE: i32 = 10;
unsafe extern "C" {
    fn result_create(owner: HWND, text: *const u16, path: *const u16) -> *mut c_void;
    fn result_poll(ui: *mut c_void) -> i32;
    fn result_error(ui: *mut c_void, text: *const u16);
    fn result_action(owner: HWND, path: *const u16, action: i32) -> i32;
    fn controls_close(panel: *mut c_void);
}
struct ResultPanel {
    ui: *mut c_void,
    file: PathBuf,
    path: Vec<u16>,
}
impl Drop for ResultPanel {
    fn drop(&mut self) {
        unsafe { controls_close(self.ui) }
    }
}
impl ResultPanel {
    fn closed(&mut self, owner: HWND) -> bool {
        let action = unsafe { result_poll(self.ui) };
        let error = match action {
            0 => return false,
            COPY if self.file.is_file() => {
                if let Some(clip) = Clipboard::file(&self.file)
                    && matches!(unsafe { clip.publish(owner) }, Attempt::Done)
                {
                    return true;
                }
                "ファイルをコピーできませんでした。もう一度お試しください。"
            }
            PLAY | FOLDER | RECYCLE if self.file.is_file() => {
                if unsafe { result_action(owner, self.path.as_ptr(), action) } != 0 {
                    return action == RECYCLE;
                }
                if action == RECYCLE {
                    "ごみ箱への移動を完了できませんでした。"
                } else {
                    "開けませんでした。保存先を確認してください。"
                }
            }
            COPY..=RECYCLE => "保存先にファイルが見つかりません。",
            _ => return true,
        };
        unsafe { result_error(self.ui, crate::wide(error).as_ptr()) };
        false
    }
}
#[derive(Default)]
pub(crate) struct Results {
    panel: Option<ResultPanel>,
    pending: Vec<Job>,
    recovery: Option<Worker>,
    retry: Option<Instant>,
}
impl Results {
    pub fn discover(&mut self, owner: HWND) {
        self.pending = Job::pending();
        if !self.pending.is_empty() {
            unsafe {
                SetTimer(owner, TIMER, 150, None);
            }
        }
    }
    pub fn busy(&self) -> bool {
        self.recovery.is_some() || self.panel.is_some()
    }
}
fn title(code: i32, previous: bool) -> &'static str {
    match code {
        2 => "空き容量が少ないため、ここまでを保存しました",
        3 => "大きさの上限に達したため保存しました",
        4 => "時間の上限に達したため保存しました",
        5 => "画面構成の変更または中断までを保存しました",
        9 => "断片のまま保存しました。一部のソフトでは開けません",
        _ if previous => "前回の録画を保存しました",
        0 => "録画を保存しました",
        _ => "録画を続けられなかったため、ここまでを保存しました",
    }
}
impl App {
    pub(crate) fn record_result(&mut self, job: Job, code: i32, ms: u32, previous: bool) {
        if code == 1 {
            job.cleanup();
            return;
        }
        let Some(file) = job.saved() else {
            self.host.flash(match code{
                2=>"空き容量を確認してください。録画の開始には 2 GB が必要です。",
                8=>"録画を準備できません。範囲を狭めるか、Windows の Media Feature Pack を確認してください。",
                _=>"録画を保存できませんでした。一時ファイルが残っていれば次回起動時に復旧を試みます。",
            });
            if !job.part().is_file() && !job.receipt().exists() {
                job.cleanup();
            }
            return;
        };
        let seconds = fs::read_to_string(job.dir.join("duration"))
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(ms)
            / 1000;
        let bytes = file.metadata().map_or(0, |m| m.len());
        let text = format!(
            "{}　{}:{:02}　{:.1} MB",
            title(code, previous),
            seconds / 60,
            seconds % 60,
            bytes as f64 / 1e6
        );
        let path = wide(&file);
        let owner = self.host.owner;
        let ui = unsafe { result_create(owner, crate::wide(&text).as_ptr(), path.as_ptr()) };
        if ui.is_null() || unsafe { SetTimer(owner, TIMER, 100, None) } == 0 {
            if !ui.is_null() {
                unsafe { controls_close(ui) }
            }
            self.host
                .flash(&format!("保存しました　{}", file.display()));
            return;
        }
        self.results.panel = Some(ResultPanel { ui, file, path });
        if job.part().is_file() {
            // Retain the original if verification was not possible. Do not
            // offer it again or resurrect a file the user sent to the bin.
            let _ = fs::write(job.dir.join("seen"), []);
        } else {
            job.cleanup();
        }
    }
    fn recover_next(&mut self) {
        let result = &mut self.results;
        if let Some(worker) = &mut result.recovery {
            let Some(code) = worker.pump() else { return };
            let job = result.recovery.take().unwrap().job;
            if code == 11 {
                result.pending.insert(0, job);
                result.retry = Some(Instant::now() + Duration::from_secs(2));
            } else {
                self.record_result(job, code, 0, true);
            }
        } else if result.retry.is_none_or(|t| Instant::now() >= t)
            && let Some(job) = result.pending.pop()
        {
            if job.receipt().exists() {
                self.record_result(job, 0, 0, true);
            } else if let Ok(worker) = Worker::launch(job, None) {
                result.recovery = Some(worker);
            } else {
                self.host
                    .flash("前回の録画を復旧できません。次回起動時に再試行します。");
            }
        }
    }
    pub(crate) fn result_message(&mut self, msg: &MSG) -> bool {
        if msg.hwnd != self.host.owner {
            return false;
        }
        if (msg.message == WM_HOTKEY && msg.wParam == crate::CAPTURE as usize)
            || (msg.message == TRAY_EVENT
                && matches!(msg.lParam as u32, WM_LBUTTONUP | WM_RBUTTONUP))
        {
            self.results.panel = None;
            return false;
        }
        if msg.message != WM_TIMER || msg.wParam != TIMER {
            return false;
        }
        if let Some(panel) = &mut self.results.panel {
            if panel.closed(self.host.owner) {
                self.results.panel = None;
            }
        } else if self.results.pending.is_empty() && self.results.recovery.is_none() {
            unsafe {
                KillTimer(self.host.owner, TIMER);
            }
        } else if self.session.is_none() && self.recording.is_none() {
            self.recover_next();
        }
        true
    }
}
#[test]
fn incomplete_files_and_recovery_have_distinct_notices() {
    assert_ne!(title(9, true), title(0, true));
    assert_ne!(title(6, false), title(0, false));
}
