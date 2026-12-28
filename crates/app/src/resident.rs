// SPDX-License-Identifier: Apache-2.0
//! Sign-in scoped intentional exit and cooperative replacement of idle residents.
use crate::diagnostics;
use kakitashi_platform::{
    host::{Host, RESIDENT_BUILD},
    wide,
};
use std::{
    fs, io,
    path::PathBuf,
    ptr::null_mut,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{RemoteDesktop::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

pub const HANDOVER: u32 = WM_APP + 22;
const WAIT_MS: u32 = 2500;

fn build() -> usize {
    env!("KAKITASHI_BUILD").parse().unwrap()
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn local_file(name: &str) -> io::Result<PathBuf> {
    Ok(kakitashi_store::diagnostic_path(None)?.with_file_name(name))
}

pub(super) fn log(event: &str) {
    if let Ok(path) = local_file("resident.log") {
        let _ = diagnostics::append(
            &path,
            &format!("ms={} build={} event={event}\n", now_ms(), build()),
        );
    }
}

struct SignIn {
    path: PathBuf,
    logon: i64,
}

impl SignIn {
    fn current() -> io::Result<Self> {
        unsafe {
            let mut data = null_mut();
            let mut bytes = 0;
            if WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfo,
                &mut data,
                &mut bytes,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let info = if !data.is_null() && bytes as usize >= size_of::<WTSINFOW>() {
                let session = &*data.cast::<WTSINFOW>();
                Some((session.SessionId, session.LogonTime))
            } else {
                None
            };
            WTSFreeMemory(data.cast());
            let (id, logon) = info
                .filter(|&(_, time)| time > 0)
                .ok_or(io::ErrorKind::InvalidData)?;
            Ok(Self {
                path: local_file(&format!("quit-{id}.txt"))?,
                logon,
            })
        }
    }

    fn suppressed(&self, scheduled: bool) -> io::Result<bool> {
        let value = match fs::read_to_string(&self.path) {
            Ok(value) => value,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        if scheduled && value.parse() == Ok(self.logon) {
            return Ok(true);
        }
        // Manual launch or a later logon re-enables recovery.
        fs::remove_file(&self.path)?;
        Ok(false)
    }
}

pub fn remember_quit() -> io::Result<()> {
    let sign_in = SignIn::current()?;
    fs::write(sign_in.path, sign_in.logon.to_string())?;
    log("TrayQuit");
    Ok(())
}

fn newer(candidate: usize, running: usize, busy: bool) -> bool {
    candidate > running && !busy
}

pub fn accept(candidate: usize, posted: isize, busy: bool) -> bool {
    // A queued message must not evict a resident after the sender timed out.
    let fresh = now_ms().saturating_sub(posted as u128) < 1500;
    let exit = fresh && newer(candidate, build(), busy);
    log(if exit {
        "HandoverAccepted"
    } else {
        "HandoverDeclined"
    });
    exit
}

// Match the hidden owner, excluding the overlay and the no-activate notice.
fn find_window(style: u32, process: Option<u32>) -> Option<HWND> {
    unsafe {
        let class = wide("Kakitashi.Region");
        let mut hwnd = null_mut();
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, class.as_ptr(), wide("Kakitashi").as_ptr());
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let flags = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if process.is_none_or(|p| p == pid)
                && flags & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_APPWINDOW) == style
            {
                return Some(hwnd);
            }
        }
    }
}

fn handover() -> bool {
    let Some(owner) = find_window(WS_EX_TOOLWINDOW, None) else {
        log("OwnerUnavailable");
        return false;
    };
    unsafe {
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(owner, &mut pid);
        let Some(overlay) = find_window(WS_EX_APPWINDOW, Some(pid)) else {
            log("OverlayUnavailable");
            return false;
        };
        let old = GetPropW(owner, wide(RESIDENT_BUILD).as_ptr()) as usize;
        if !newer(build(), old, false) {
            log(if old == build() {
                "Duplicate"
            } else {
                "NewerResident"
            });
            return false;
        }
        if IsWindowVisible(overlay) != 0 || GetWindowLongPtrW(overlay, GWLP_USERDATA) != 0 {
            log("HandoverBusy");
            return false;
        }
        let process = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if process.is_null() {
            log("HandoverUnavailable");
            return false;
        }
        let sent = if old != 0 {
            PostMessageW(owner, HANDOVER, build(), now_ms() as isize) != 0
        } else {
            // Pre-protocol releases already clean up on WM_QUIT. Require
            // their paired idle windows and the expected GUI executable.
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) != 0
                && String::from_utf16_lossy(&buf[..len as usize])
                    .to_ascii_lowercase()
                    .ends_with("\\kakitashi.exe")
                && IsHungAppWindow(owner) == 0
                && PostThreadMessageW(thread, WM_QUIT, 0, 0) != 0
        };
        let exited = sent && WaitForSingleObject(process, WAIT_MS) == WAIT_OBJECT_0;
        CloseHandle(process);
        log(if exited {
            "HandoverComplete"
        } else if sent {
            "HandoverTimeout"
        } else {
            "HandoverNotSent"
        });
        exited
    }
}

pub fn start() -> Result<Option<Host>, &'static str> {
    let scheduled = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--scheduled");
    match SignIn::current().and_then(|s| s.suppressed(scheduled)) {
        Ok(true) => {
            log("ScheduledSuppressed");
            return Ok(None);
        }
        Err(_) => log("MarkerUnavailable"),
        Ok(false) => {}
    }
    let start_host = || {
        Host::start(build()).inspect_err(|reason| {
            log(&format!("HostStartFailed reason={reason}"));
        })
    };
    let host = match start_host()? {
        Some(host) => host,
        None if handover() => {
            // A tray quit can race the handover request.
            if scheduled
                && SignIn::current()
                    .and_then(|s| s.suppressed(true))
                    .unwrap_or(false)
            {
                log("ScheduledSuppressed");
                return Ok(None);
            }
            let Some(host) = start_host()? else {
                log("HandoverLostRace");
                return Ok(None);
            };
            host
        }
        None => return Ok(None),
    };
    log(if scheduled {
        "ScheduledStart"
    } else {
        "ManualStart"
    });
    Ok(Some(host))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quit_is_for_one_sign_in_and_manual_launch_resets_it() {
        let path = std::env::current_exe()
            .unwrap()
            .with_file_name(format!("quit-test-{}.txt", std::process::id()));
        let mut s = SignIn { path, logon: 123 };
        assert!(!s.suppressed(true).unwrap());
        fs::write(&s.path, "123").unwrap();
        assert!(s.suppressed(true).unwrap());
        assert!(s.suppressed(true).unwrap());
        assert!(!s.suppressed(false).unwrap());
        assert!(!s.path.exists());
        fs::write(&s.path, "123").unwrap();
        s.logon += 1;
        assert!(!s.suppressed(true).unwrap());
        assert!(!s.path.exists());
    }
    #[test]
    fn only_a_newer_build_can_replace_an_idle_resident() {
        assert!(newer(102, 101, false));
        assert!(!newer(101, 101, false));
        assert!(!newer(100, 101, false));
        assert!(!newer(102, 101, true));
    }
}
