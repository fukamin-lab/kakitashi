// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{
    io::Write,
    path::Path,
    sync::{Arc, OnceLock},
};
use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Controls::*};

pub(crate) type Receipt = Arc<OnceLock<kakitashi_store::history::Entry>>;

impl Stack {
    fn outstanding(&self) -> impl Iterator<Item = &Shot> {
        self.previous.iter().chain(&self.items).filter(|s| !s.sent)
    }
    pub(crate) fn blocks_swap(&self) -> bool {
        self.items.len() >= 2 && self.outstanding().next().is_some()
    }
    pub(super) fn shift(&mut self, by: isize, move_shot: bool) {
        let j = self
            .selected
            .saturating_add_signed(by)
            .min(self.items.len() - 1);
        if move_shot {
            self.items.swap(j, self.selected);
            self.chosen = None;
        }
        self.selected = j;
    }
    pub(super) fn remove_selected(&mut self) {
        self.items.remove(self.selected);
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
    }
    pub(super) fn clear(&mut self) {
        let blur = self.blur;
        *self = Self {
            blur,
            ..Self::default()
        };
    }
    fn export(&self, folder: &Path) -> std::io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        for (i, s) in self.outstanding().enumerate() {
            let dest = folder.join(format!("Kakitashi-{stamp}-{:02}.png", i + 1));
            let mut f = fs::File::create_new(dest)?;
            f.write_all(&s.png)?;
            f.sync_all()?;
        }
        Ok(())
    }
}
fn folder(owner: HWND) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let title = wide("未貼りの画像を保存するフォルダー");
    unsafe {
        let id = SHBrowseForFolderW(&BROWSEINFOW {
            hwndOwner: owner,
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS,
            ..Default::default()
        });
        if id.is_null() {
            return None;
        }
        let mut buf = [0; 260];
        let ok = SHGetPathFromIDListW(id, buf.as_mut_ptr());
        CoTaskMemFree(id.cast());
        if ok == 0 {
            return None;
        }
        Some(std::ffi::OsString::from_wide(&buf[..buf.iter().position(|&c| c == 0)?]).into())
    }
}
fn exit_choice(owner: HWND, n: usize) -> i32 {
    let app = wide("Kakitashi");
    let title = wide(&format!("まだ貼っていない画像が {n} 枚あります"));
    let body = wide("終了すると撮影スタックは消えます。履歴に保存した画像は残ります。");
    let labels = ["フォルダーに保存して終了", "保存せず終了", "やめる"].map(wide);
    let buttons = [0usize, 1, 2].map(|i| TASKDIALOG_BUTTON {
        nButtonID: 101 + i as i32,
        pszButtonText: labels[i].as_ptr(),
    });
    let cfg = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as _,
        hwndParent: owner,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_USE_COMMAND_LINKS,
        pszWindowTitle: app.as_ptr(),
        pszMainInstruction: title.as_ptr(),
        pszContent: body.as_ptr(),
        cButtons: 3,
        pButtons: buttons.as_ptr(),
        nDefaultButton: 103,
        ..Default::default()
    };
    let mut answer = 0;
    unsafe {
        TaskDialogIndirect(&cfg, &mut answer, null_mut(), null_mut());
    }
    answer
}
impl App {
    pub(crate) fn allow_exit(&mut self) -> bool {
        if !self.stack.blocks_swap() {
            return true;
        }
        self.history.wait();
        if self.host.saving
            && self
                .stack
                .outstanding()
                .all(|s| s.saved.get().and_then(|e| e.path().ok()).is_some())
        {
            return true;
        }
        match exit_choice(self.host.owner, self.stack.outstanding().count()) {
            101 => {
                let Some(dir) = folder(self.host.owner) else {
                    return false;
                };
                if self.stack.export(&dir).is_err() {
                    self.host
                        .flash("すべて保存できなかったため終了を中止しました。");
                    return false;
                }
                true
            }
            102 => true,
            _ => false,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_preserves_payloads_and_distinguishes_exit_from_clear() {
        let mut s = Stack::default();
        let t = Instant::now();
        s.add(vec![1], t);
        assert!(!s.blocks_swap());
        s.add(vec![2], t);
        s.add(vec![3], t);
        assert!(s.blocks_swap());
        s.shift(1, true);
        assert_eq!(s.items[0].png, [2]);
        s.remove_selected();
        assert_eq!(s.items[1].png, [3]);
        s.items.iter_mut().for_each(|s| s.sent = true);
        assert!(!s.blocks_swap());
        s.blur = true;
        s.clear();
        assert_eq!(s.size(), 0);
        assert!(s.blur);
    }
}
