// SPDX-License-Identifier: Apache-2.0
use super::*;
mod window;
use kakitashi_store::history::Vault;
use std::{
    io,
    sync::{Arc, Mutex},
    thread::JoinHandle,
};
use windows_sys::Win32::UI::Controls::*;
pub(super) const SAVED: u32 = WM_APP + 47;
#[derive(Default)]
pub(super) struct History {
    pub(super) window: Option<window::Window>,
    vault: Option<Vault>,
    gate: Arc<Mutex<()>>,
    jobs: Vec<JoinHandle<()>>,
}
impl History {
    pub(crate) fn wait(&mut self) {
        for job in self.jobs.drain(..) {
            let _ = job.join();
        }
    }
    pub fn schedule(
        &mut self,
        owner: HWND,
        data: Option<(Vec<u8>, crate::stack::manage::Receipt)>,
    ) -> bool {
        let Some(vault) = self.vault.clone() else {
            return false;
        };
        let gate = self.gate.clone();
        let window = owner as usize;
        self.jobs.retain(|j| !j.is_finished());
        let job = std::thread::Builder::new()
            .name("history-save".into())
            .spawn(move || {
                let saved = data.is_some();
                let result = {
                    let _lock = gate.lock().unwrap();
                    if let Some((png, receipt)) = data {
                        vault.save_entry(&png).map(|file| {
                            let _ = receipt.set(file);
                        })
                    } else {
                        vault.clean()
                    }
                };
                unsafe {
                    PostMessageW(
                        window as HWND,
                        SAVED,
                        saved as usize,
                        result.is_ok() as isize,
                    );
                }
            });
        if let Ok(job) = job {
            self.jobs.push(job);
            true
        } else {
            false
        }
    }
}
impl Drop for History {
    fn drop(&mut self) {
        self.wait();
    }
}
fn confirm(owner: HWND, title: &str, body: &str, yes: &str, no: &str) -> bool {
    let (app, title, body, yes, no) = (
        wide("Kakitashi"),
        wide(title),
        wide(body),
        wide(yes),
        wide(no),
    );
    let buttons = [
        TASKDIALOG_BUTTON {
            nButtonID: 101,
            pszButtonText: yes.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: 102,
            pszButtonText: no.as_ptr(),
        },
    ];
    let cfg = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as _,
        hwndParent: owner,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: app.as_ptr(),
        pszMainInstruction: title.as_ptr(),
        pszContent: body.as_ptr(),
        cButtons: 2,
        pButtons: buttons.as_ptr(),
        nDefaultButton: 102,
        ..Default::default()
    };
    let mut result = 0;
    unsafe { TaskDialogIndirect(&cfg, &mut result, null_mut(), null_mut()) >= 0 && result == 101 }
}
impl App {
    pub(super) fn history_load(&mut self, input: &str) {
        self.history.vault = Vault::configured(self.path.as_deref(), input).ok();
        self.host.saving = self.history.vault.as_ref().is_some_and(|v| v.state().0);
        self.host.tray(NIM_MODIFY);
    }
    pub(super) fn toggle_history(&mut self, owner: HWND) -> io::Result<()> {
        self.history.wait();
        let v = self.history.vault.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let on = !self.host.saving;
        if on && !v.state().1 {
            let mut msg = String::from(
                "コピーした画像を、この PC に 30 日間（最大 100 件）残します。暗号化はしません。\n画面に写ったものがそのまま残ります。",
            );
            if Vault::portable(self.path.as_deref()) {
                msg.push_str("\nポータブル版では画像も一緒に持ち出されます。");
            }
            if !confirm(owner, "撮影を履歴に残しますか", &msg, "残す", "やめる") {
                return Ok(());
            }
        }
        v.enable(on)?;
        self.host.saving = on;
        self.host.tray(NIM_MODIFY);
        if !on {
            let entries = v.list()?;
            if !entries.is_empty()
                && confirm(
                    owner,
                    &format!("これまでの {} 件", entries.len()),
                    "すべて削除すると元に戻せません。",
                    "すべて削除",
                    "残しておく",
                )
            {
                for e in entries {
                    e.remove()?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn history_report(&mut self, saved: bool, ok: bool) {
        if !ok {
            self.host.flash(if saved {
                "コピーしました。履歴には残せませんでした。"
            } else {
                "履歴を整理できませんでした。保存先を確認してください。"
            });
        }
        if ok {
            self.refresh_history();
        }
        if saved || !ok {
            resident::log(if ok { "HistorySaved" } else { "HistoryError" });
        }
    }
}
