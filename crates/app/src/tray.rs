// SPDX-License-Identifier: Apache-2.0
//! The shell can start later than the logon task. Keep pumping messages while
//! waiting, including during capture and recording.
use crate::{App, notice, resident};
use kakitashi_platform::host::RESTART;
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};

const TIMER: usize = 8;
// Immediate attempt, then at 1, 3, 7, 15, 25, ... 75 seconds.
const DELAYS: [u32; 10] = [1, 2, 4, 8, 10, 10, 10, 10, 10, 10];

#[derive(Default)]
pub(super) struct Registration {
    source: &'static str,
    attempts: usize,
    waiting: bool,
}

impl Registration {
    pub(super) fn start(&mut self, app: &App, source: &'static str) {
        if self.waiting {
            unsafe { KillTimer(app.host.owner, TIMER) };
        }
        self.source = source;
        self.attempts = 0;
        self.attempt(app);
    }

    pub(super) fn handle(&mut self, app: &App, msg: &MSG) -> bool {
        match msg.message {
            RESTART => self.start(app, "TaskbarCreated"),
            WM_TIMER if msg.wParam == TIMER => {
                if self.waiting {
                    unsafe { KillTimer(app.host.owner, TIMER) };
                    self.attempt(app);
                }
            }
            _ => return false,
        }
        true
    }

    fn attempt(&mut self, app: &App) {
        // TaskbarCreated may arrive after a successful add. An existing icon
        // with the same owner and ID can be confirmed and refreshed by MODIFY.
        let add = app.host.tray(NIM_ADD);
        let modify = !add && app.host.tray(NIM_MODIFY);
        let ready = add || modify;
        let delay = self.advance(ready);
        resident::log(&format!(
            "TrayAttempt source={} attempt={} NIM_ADD={} NIM_MODIFY={}",
            self.source,
            self.attempts,
            u8::from(add),
            if add {
                "-"
            } else if modify {
                "1"
            } else {
                "0"
            }
        ));
        if ready {
            resident::log("TrayReady");
            if let Some(active) = &app.recording {
                active.restore_tray();
            }
            return;
        }
        if let Some(seconds) = delay {
            if unsafe { SetTimer(app.host.owner, TIMER, seconds * 1000, None) } != 0 {
                return;
            }
            self.waiting = false;
            resident::log("TrayTimerFailed");
        } else {
            resident::log("TrayExhausted");
        }
        // Keep any live draft or recording. A later shell restart can recover.
        notice("トレイにアイコンを表示できませんでした。Kakitashi は常駐を続けます。");
    }

    fn advance(&mut self, ready: bool) -> Option<u32> {
        let delay = DELAYS.get(self.attempts).copied().filter(|_| !ready);
        self.attempts += 1;
        self.waiting = delay.is_some();
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_shell_has_a_bounded_retry_window() {
        let mut r = Registration::default();
        let mut elapsed = 0;
        while let Some(delay) = r.advance(false) {
            assert!(r.waiting);
            elapsed += delay;
        }
        assert_eq!((elapsed, r.attempts, r.waiting), (75, 11, false));
    }

    #[test]
    fn success_stops_retries_on_any_attempt() {
        for failures in 0..=DELAYS.len() {
            let mut r = Registration::default();
            for _ in 0..failures {
                assert!(r.advance(false).is_some());
            }
            assert_eq!(r.advance(true), None);
            assert!(!r.waiting);
        }
    }
}
