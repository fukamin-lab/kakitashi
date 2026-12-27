// SPDX-License-Identifier: Apache-2.0
//! State only. Never pass window titles, pixel data, keys, EDIT text or paths.
use crate::session::{CopyFailure, Session};
use kakitashi_platform::host::WindowState;
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 64 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    CaptureFailed,
    ShowFailed,
    ShowAborted,
    ShowExpired,
    ShowCancelledByHotkey,
    NoDraft,
    DisplayChange,
    WindowClose,
    CancelButton,
    Escape,
    EscapeBackground,
    Copied,
    InspectCopied,
    OcrCopied,
    OcrOpened,
    QrCopied,
    QrOpened,
    Recording,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowBranch {
    History,
    ColdHotkey,
    WarmHotkey,
    TrayLeft,
    TrayMenu,
    HotkeyRetry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foreground {
    None,
    Overlay,
    Original,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowStop {
    Hidden,
    Minimized,
    Switched,
    Limit,
    Deadline,
    Superseded,
    TimerFailed,
    MessageFailed,
    Tray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowTrigger {
    Click,
    Foreground,
}

#[derive(Debug, Clone, Copy)]
pub enum Event {
    HistoryEdit,
    QrStart {
        whole: bool,
    },
    QrFinished {
        count: usize,
        elapsed_ms: u128,
        status: crate::reader::Status,
    },
    OcrStart {
        whole: bool,
        tiles: usize,
    },
    OcrFinished {
        elapsed_ms: u128,
        status: crate::reader::Status,
    },
    InspectClosed,
    InspectCopyFailed,
    PpStart,
    PpFinished {
        elapsed_ms: u128,
        status: crate::reader::Status,
        phase: &'static str,
    },
    OcrClosed,
    OcrCopyFailed,
    OcrOpenFailed,
    QrClosed,
    QrCopyFailed,
    QrOpenFailed,
    InspectCopied,
    OcrCopied,
    OcrOpened,
    QrCopied,
    QrOpened,
    Start,
    Show {
        attempt: u8,
        cold: bool,
        elapsed_ms: u128,
        prepare_ms: u128,
        branch: ShowBranch,
        positioned: bool,
        before: Foreground,
        before_request: Foreground,
        after: Foreground,
    },
    ShowStopped(ShowStop),
    ShowRecovered,
    ShowPending,
    ShowClick,
    ShowActivated(ShowTrigger),
    Loss,
    Gain,
    Interrupted,
    EscapeTextCancel,
    Reselect,
    Kept,
    Resumed,
    Hotkey,
    TrayLeft,
    TrayMenu,
    TrayResume,
    CheckPending,
    ReturnRequest,
    ReturnFailed,
    CopyFailed(CopyFailure),
    MessageFailed,
    End(End),
}

#[derive(Default, Clone, Copy)]
pub struct Draft {
    pub region: bool,
    pub history: bool,
    pub edit: bool,
    pub dragging: bool,
    pub paused: bool,
}
impl From<&Session> for Draft {
    fn from(s: &Session) -> Self {
        Self {
            region: s.region.is_some(),
            history: s.has_history(),
            edit: s.edit.is_some(),
            dragging: s.dragging(),
            paused: s.paused,
        }
    }
}

#[derive(Default)]
pub struct Trace {
    path: Option<PathBuf>,
    id: u128,
    order: u64,
}
impl Trace {
    pub fn start(&mut self, settings: Option<&Path>) {
        if self.path.is_none() {
            self.path = kakitashi_store::diagnostic_path(settings).ok();
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        self.id = now.max(self.id + 1);
        self.order = 0;
    }
    pub fn record(&mut self, event: Event, d: Draft, w: WindowState, sfg: Option<bool>) {
        self.order += 1;
        if let Some(path) = &self.path {
            // Failure to log must never abort or discard the user's work.
            let _ = append(path, &self.line(event, d, w, sfg));
        }
    }
    fn line(&self, event: Event, d: Draft, w: WindowState, sfg: Option<bool>) -> String {
        let fields = match event {
            Event::Show {
                attempt,
                cold,
                elapsed_ms,
                prepare_ms,
                branch,
                positioned,
                before,
                before_request,
                after,
            } => format!(
                "event=Show end=- attempt={attempt} cold={} elapsed_ms={elapsed_ms} prepare_ms={prepare_ms} branch={branch:?} pos={} fg_before={before:?} fg_pre_sfg={before_request:?} fg_after={after:?}",
                cold as u8, positioned as u8
            ),
            Event::ShowStopped(reason) => format!("event=ShowStopped end=- reason={reason:?}"),
            Event::ShowActivated(trigger) => {
                format!("event=ShowActivated end=- trigger={trigger:?}")
            }
            Event::PpFinished {
                elapsed_ms,
                status,
                phase,
            } => format!(
                "event=PpFinished end=- elapsed_ms={elapsed_ms} status={status:?} phase={phase}"
            ),
            Event::OcrStart { whole, tiles } => format!(
                "event=OcrStart end=- whole={} tiles={tiles}",
                u8::from(whole)
            ),
            Event::OcrFinished { elapsed_ms, status } => {
                format!("event=OcrFinished end=- elapsed_ms={elapsed_ms} status={status:?}")
            }
            Event::QrStart { whole } => format!("event=QrStart end=- whole={}", u8::from(whole)),
            Event::QrFinished {
                count,
                elapsed_ms,
                status,
            } => format!(
                "event=QrFinished end=- count={count} elapsed_ms={elapsed_ms} status={status:?}"
            ),
            Event::End(reason) => format!("event=End end={reason:?}"),
            Event::CopyFailed(reason) => format!("event=CopyFailed end=- reason={reason:?}"),
            other => format!("event={other:?} end=-"),
        };
        let result = match sfg {
            Some(true) => "1",
            Some(false) => "0",
            None => "-",
        };
        format!(
            "sid={} seq={} {fields} region={} history={} edit={} drag={} paused={} visible={} minimized={} foreground={} esc={} sfg={}\n",
            self.id,
            self.order,
            d.region as u8,
            d.history as u8,
            d.edit as u8,
            d.dragging as u8,
            d.paused as u8,
            w.visible as u8,
            w.minimized as u8,
            w.foreground as u8,
            w.escape_registered as u8,
            result
        )
    }
}
pub(crate) fn append(path: &Path, line: &str) -> io::Result<()> {
    use std::io::{Seek, SeekFrom};
    // On Windows append-only access cannot reliably shorten an existing file.
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    if file.seek(SeekFrom::End(0))? + line.len() as u64 > LIMIT {
        file.set_len(0)?;
        file.rewind()?;
    }
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_sequence_and_limit() {
        let path = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("kakitashi-d13-test.log");
        std::fs::File::create(&path).unwrap();
        let mut trace = Trace {
            path: Some(path.clone()),
            ..Default::default()
        };
        trace.start(None);
        let id = trace.id;
        trace.record(
            Event::Reselect,
            Draft::default(),
            WindowState::default(),
            None,
        );
        trace.record(Event::Loss, Draft::default(), WindowState::default(), None);
        trace.record(
            Event::End(End::NoDraft),
            Draft::default(),
            WindowState::default(),
            None,
        );
        let lines = std::fs::read_to_string(&path).unwrap();
        assert!(lines.starts_with(&format!("sid={id} seq=1 event=Reselect end=-")));
        assert!(lines.contains(&format!("sid={id} seq=2 event=Loss")));
        assert!(lines.contains(&format!("sid={id} seq=3 event=End end=NoDraft")));
        trace.start(None);
        assert!(trace.id > id);
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(LIMIT)
            .unwrap();
        trace.record(Event::Start, Draft::default(), WindowState::default(), None);
        let lines = std::fs::read_to_string(path).unwrap();
        assert!(lines.starts_with(&format!("sid={} seq=1 event=Start", trace.id)));
        assert_eq!(lines.lines().count(), 1);
    }
    #[test]
    fn escape_log_distinguishes_input_cancel_from_session_end() {
        let trace = Trace::default();
        for (event, expected) in [
            (
                Event::Show {
                    attempt: 2,
                    cold: true,
                    elapsed_ms: 91,
                    prepare_ms: 28,
                    branch: ShowBranch::HotkeyRetry,
                    positioned: true,
                    before: Foreground::Original,
                    before_request: Foreground::Overlay,
                    after: Foreground::Overlay,
                },
                "event=Show end=- attempt=2 cold=1 elapsed_ms=91 prepare_ms=28 branch=HotkeyRetry pos=1 fg_before=Original fg_pre_sfg=Overlay fg_after=Overlay",
            ),
            (
                Event::ShowStopped(ShowStop::Switched),
                "event=ShowStopped end=- reason=Switched",
            ),
            (Event::ShowRecovered, "event=ShowRecovered end=-"),
            (Event::ShowPending, "event=ShowPending end=-"),
            (
                Event::ShowActivated(ShowTrigger::Click),
                "event=ShowActivated end=- trigger=Click",
            ),
            (
                Event::ShowActivated(ShowTrigger::Foreground),
                "event=ShowActivated end=- trigger=Foreground",
            ),
            (
                Event::End(End::ShowCancelledByHotkey),
                "event=End end=ShowCancelledByHotkey",
            ),
            (Event::End(End::ShowExpired), "event=End end=ShowExpired"),
            (Event::End(End::ShowFailed), "event=End end=ShowFailed"),
            (
                Event::CopyFailed(CopyFailure::ImageFailed),
                "event=CopyFailed end=- reason=ImageFailed",
            ),
            (
                Event::CopyFailed(CopyFailure::BusyTimeout),
                "event=CopyFailed end=- reason=BusyTimeout",
            ),
            (Event::EscapeTextCancel, "event=EscapeTextCancel end=-"),
            (Event::End(End::Escape), "event=End end=Escape"),
            (
                Event::End(End::EscapeBackground),
                "event=End end=EscapeBackground",
            ),
        ] {
            let line = trace.line(event, Draft::default(), WindowState::default(), None);
            assert!(line.contains(&format!(" {expected} ")));
        }
    }
    #[test]
    fn log_has_fixed_fields_and_no_payload() {
        let trace = Trace {
            id: 42,
            order: 3,
            ..Default::default()
        };
        let d = Draft {
            region: true,
            edit: true,
            paused: true,
            ..Default::default()
        };
        let w = WindowState {
            visible: true,
            escape_registered: true,
            ..Default::default()
        };
        let line = trace.line(Event::ReturnRequest, d, w, Some(false));
        assert_eq!(
            line,
            "sid=42 seq=3 event=ReturnRequest end=- region=1 history=0 edit=1 drag=0 paused=1 visible=1 minimized=0 foreground=0 esc=1 sfg=0\n"
        );
        assert!(
            trace
                .line(Event::End(End::EscapeBackground), d, w, None)
                .contains("event=End end=EscapeBackground")
        );
    }
}
