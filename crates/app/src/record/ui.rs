// SPDX-License-Identifier: Apache-2.0
use super::{Job, Worker};
use crate::{Action, App, End, diagnostics, resident, wide};
use kakitashi_doc::Rect;
use kakitashi_platform::host::{RESTART, TRAY_EVENT};
use kakitashi_store::Recording;
use std::{
    ffi::c_void,
    fs,
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{Input::KeyboardAndMouse::*, Shell::NIM_MODIFY, WindowsAndMessaging::*},
};

unsafe extern "C" {
    fn controls_create(owner: HWND, r: RECT) -> *mut c_void;
    fn controls_update(panel: *mut c_void, status: *const u32, mask: i32, note: *const u16) -> i32;
    fn controls_close(panel: *mut c_void);
    fn controls_tray(owner: HWND);
}
const TIMER: usize = 24;
const ESC: i32 = 25;
const READY: u32 = 1;
const RUNNING: u32 = 2;
const PAUSED: u32 = 3;
const SAVING: u32 = 4;
const BEGIN: i32 = 1;
const PC: i32 = 2;
const MIC: i32 = 3;
const PAUSE: i32 = 4;
const END: i32 = 5;
const CHANGE: i32 = 6;
struct Controls {
    handle: *mut c_void,
    owner: HWND,
    esc: bool,
}
impl Controls {
    fn release(&mut self) {
        if self.esc {
            unsafe {
                UnregisterHotKey(self.owner, ESC);
            }
            self.esc = false;
        }
    }
}
impl Drop for Controls {
    fn drop(&mut self) {
        self.release();
        unsafe {
            controls_close(self.handle);
            KillTimer(self.owner, TIMER);
        }
    }
}
pub(crate) struct Active {
    controls: Controls,
    worker: Worker,
    mask: u8,
    started: Option<Instant>,
    stopping: bool,
    fallback: bool,
}
fn hotkey(phase: u32, age: Option<Duration>) -> i32 {
    match phase {
        READY if age.is_none() => BEGIN,
        RUNNING | PAUSED if age.is_some_and(|t| t >= Duration::from_secs(1)) => END,
        _ => 0,
    }
}
fn message(p: [u32; 10], mask: u8) -> &'static str {
    if p[2] >= 3000 {
        return "3.5 GB で停止して保存します";
    }
    if p[1] >= 6_900_000 {
        return "録画が2時間に達すると停止して保存します";
    }
    if p[8] != 0 {
        return "画面の読み取りが遅れています";
    }
    for (i, pc) in [(5, true), (6, false)] {
        match p[i] {
            2 if pc => return "音の出力装置がありません。PC の音は入りません",
            2 => return "マイクが見つかりません",
            3 if !pc => return "Windows の設定でマイクが許可されていません",
            4 => return "ほかのアプリが音の装置を使用中です",
            5 => return "音の装置が変わりました",
            3 | 6 => return "音の装置を利用できません。再接続を待っています",
            _ => {}
        }
    }
    if mask == 0 {
        "音は入りません"
    } else if p[0] <= READY {
        "PC の音には、通知や通話の相手の声も入ります"
    } else {
        ""
    }
}
impl Active {
    fn command(&mut self, id: i32) {
        let phase = self.worker.status[0];
        if self.stopping || phase == SAVING {
            return;
        }
        let cmd = match id {
            END | CHANGE => {
                self.stopping = true;
                self.controls.release();
                if phase == 0 {
                    self.worker.disconnect();
                    return;
                }
                if id == CHANGE { b'D' } else { b'S' }
            }
            BEGIN if phase == READY && self.started.is_none() => {
                self.controls.release();
                self.started = Some(Instant::now());
                unsafe { controls_tray(self.controls.owner) };
                resident::log("RecordingStart");
                if self.worker.send(4 + self.mask).is_err() {
                    self.worker.disconnect();
                    return;
                }
                b'B'
            }
            PC | MIC => {
                self.mask ^= if id == PC { 1 } else { 2 };
                if self.started.is_none() {
                    return;
                }
                4 + self.mask
            }
            PAUSE if matches!(phase, RUNNING | PAUSED) => b'P',
            _ => return,
        };
        if self.worker.send(cmd).is_err() {
            self.worker.disconnect();
        }
    }
    fn tick(&mut self) -> Option<i32> {
        if let Some(code) = self.worker.pump() {
            return Some(code);
        }
        let mut p = self.worker.status;
        if self.stopping {
            p[0] = SAVING;
        }
        if p[0] == SAVING {
            self.controls.release();
        }
        let hint = if p[0] <= READY && self.fallback {
            "指定先に保存できないため、ビデオを使います。PC の音には通知や通話も入ります"
        } else if p[0] <= READY && !self.controls.esc {
            "Esc は使用中です。取消ボタンを使ってください。PC の音には通知や通話も入ります"
        } else {
            message(p, self.mask)
        };
        let action = unsafe {
            controls_update(
                self.controls.handle,
                p.as_ptr(),
                self.mask.into(),
                wide(hint).as_ptr(),
            )
        };
        self.command(action);
        None
    }
    fn tray(&mut self) {
        unsafe {
            let menu = CreatePopupMenu();
            let phase = self.worker.status[0];
            let add = |id: i32, text: &str| {
                AppendMenuW(menu, MF_STRING, id as usize, wide(text).as_ptr());
            };
            match phase {
                RUNNING | PAUSED => {
                    add(END, "録画を停止");
                    add(
                        PAUSE,
                        if phase == PAUSED {
                            "録画を再開"
                        } else {
                            "一時停止"
                        },
                    );
                }
                SAVING => {
                    DestroyMenu(menu);
                    return;
                }
                _ => {
                    if phase == READY {
                        add(BEGIN, "録画を開始");
                    }
                    add(END, "録画を取り消す");
                }
            }
            for (id, bit, label) in [(PC, 1, "PC の音"), (MIC, 2, "マイク")] {
                add(
                    id,
                    &format!(
                        "{label} {}",
                        if self.mask & bit == 0 { "OFF" } else { "ON" }
                    ),
                );
            }
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            let owner = self.controls.owner;
            SetForegroundWindow(owner);
            let selection = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                owner,
                null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            DestroyMenu(menu);
            self.command(selection);
        }
    }
}
impl App {
    pub(crate) fn prepare_recording(&mut self, mut r: Rect) {
        r.w &= !1;
        r.h &= !1;
        if !(160..=4096).contains(&r.w) || !(160..=2304).contains(&r.h) {
            self.action(Action::Refresh);
            self.host
                .flash("録画範囲を 160 × 160 ～ 4096 × 2304 px で選び直してください。");
            return;
        }
        let config = Recording::parse(
            &self
                .path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .unwrap_or_default(),
        );
        let custom = config
            .folder
            .as_ref()
            .filter(|p| p.is_absolute())
            .and_then(|p| Job::new(p.clone()).ok());
        let fallback = config.folder.is_some() && custom.is_none();
        let Some(job) = custom.or_else(|| Recording::default_dir().and_then(Job::new).ok()) else {
            self.action(Action::Refresh);
            self.host.flash("保存先と一時フォルダーの書き込み権限、空き容量（各 2 GB 以上）を確認してください。");
            return;
        };
        self.cancel(End::Recording);
        let owner = self.host.owner;
        let area = RECT {
            left: r.x,
            top: r.y,
            right: r.x + r.w,
            bottom: r.y + r.h,
        };
        let handle = unsafe { controls_create(owner, area) };
        let mut controls = Controls {
            handle,
            owner,
            esc: false,
        };
        if handle.is_null() || unsafe { SetTimer(owner, TIMER, 75, None) } == 0 {
            job.cleanup();
            self.host.flash("録画の操作窓を開けませんでした。");
            return;
        }
        let Ok(worker) = Worker::launch(job.clone(), Some(r)) else {
            job.cleanup();
            self.host.flash("録画の準備ができませんでした。");
            return;
        };
        controls.esc =
            unsafe { RegisterHotKey(owner, ESC, MOD_NOREPEAT, u32::from(VK_ESCAPE)) != 0 };
        self.recording = Some(Active {
            controls,
            worker,
            mask: u8::from(config.audio_system) + 2 * u8::from(config.audio_mic),
            started: None,
            stopping: false,
            fallback,
        });
    }
    pub(crate) fn recording_message(&mut self, msg: &MSG) -> bool {
        if msg.hwnd != self.host.owner {
            return false;
        }
        let Some(active) = self.recording.as_mut() else {
            return false;
        };
        match msg.message {
            WM_TIMER if msg.wParam == TIMER => {
                if let Some(code) = active.tick() {
                    let p = active.worker.status;
                    if let Ok(path) = kakitashi_store::diagnostic_path(None) {
                        let _ = diagnostics::append(
                            &path,
                            &format!(
                                "RecordingEnd reason={code} ms={} MB={} filled={} hw_requested={}\n",
                                p[1], p[2], p[7], p[9]
                            ),
                        );
                    }
                    let job = active.worker.job.clone();
                    self.recording = None;
                    self.host.tray(NIM_MODIFY);
                    if code != 1 {
                        self.host.flash(if job.saved().is_some() {
                            "録画を保存しました。"
                        } else {
                            "録画できませんでした。保存先と Media Feature Pack を確認してください。"
                        });
                    }
                    job.cleanup();
                }
            }
            WM_HOTKEY if msg.wParam == crate::CAPTURE as usize => active.command(hotkey(
                active.worker.status[0],
                active.started.map(|s| s.elapsed()),
            )),
            WM_HOTKEY if msg.wParam == ESC as usize => {
                if active.controls.esc {
                    active.command(END);
                }
            }
            TRAY_EVENT => {
                if matches!(msg.lParam as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                    active.tray();
                }
            }
            RESTART => {
                self.host.tray(windows_sys::Win32::UI::Shell::NIM_ADD);
                if active.started.is_some() {
                    unsafe { controls_tray(self.host.owner) }
                }
            }
            _ => return false,
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_cannot_start_twice_or_interrupt_saving() {
        assert_eq!(hotkey(READY, None), BEGIN);
        assert_eq!(hotkey(READY, Some(Duration::ZERO)), 0);
        for phase in [RUNNING, PAUSED] {
            assert_eq!(hotkey(phase, Some(Duration::from_millis(999))), 0);
            assert_eq!(hotkey(phase, Some(Duration::from_secs(1))), END);
        }
        assert_eq!(hotkey(SAVING, Some(Duration::from_secs(10))), 0);
    }
    #[test]
    fn limits_warn_before_automatic_stop() {
        let mut status = [0; 10];
        status[0] = RUNNING;
        assert!(message(status, 1).is_empty());
        status[1] = 6_900_000;
        assert!(!message(status, 1).is_empty());
        status[1] = 0;
        status[2] = 3000;
        assert!(!message(status, 1).is_empty());
    }
}
