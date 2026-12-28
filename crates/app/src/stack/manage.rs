// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{
    io::Write,
    path::Path,
    sync::{Arc, OnceLock},
};
use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Controls::*};

pub(crate) type Receipt = Arc<OnceLock<kakitashi_store::history::Entry>>;

pub(super) struct Deleted {
    pub index: usize,
    pub(super) shot: Shot,
    pub(super) removed: Option<Instant>,
}
impl Deleted {
    pub(super) fn expired(&self, now: Instant) -> bool {
        [self.removed, self.shot.sent]
            .into_iter()
            .flatten()
            .any(|t| now.saturating_duration_since(t) >= FADE)
    }
}
impl Stack {
    fn outstanding(&self) -> impl Iterator<Item = &Shot> {
        self.previous
            .iter()
            .chain(&self.items)
            .chain(self.undo.iter().map(|d| &d.shot))
            .filter(|s| s.sent.is_none())
    }
    pub(crate) fn blocks_swap(&self) -> bool {
        self.exposed && self.outstanding().next().is_some()
    }
    pub(super) fn shift(&mut self, by: isize, move_shot: bool) {
        if self.items.is_empty() {
            return;
        }
        let j = self
            .selected
            .saturating_add_signed(by)
            .min(self.items.len() - 1);
        if move_shot {
            self.items.swap(j, self.selected);
        }
        self.selected = j;
    }
    pub(super) fn remove_selected(&mut self) {
        if self.selected >= self.items.len() {
            return;
        }
        let shot = self.items.remove(self.selected);
        self.undo = Some(Deleted {
            index: self.selected,
            shot,
            removed: (!self.manage).then(Instant::now),
        });
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
    }
    pub(super) fn restore(&mut self) {
        if let Some(d) = self.undo.take() {
            self.selected = d.index.min(self.items.len());
            self.items.insert(self.selected, d.shot);
        }
    }
    pub(super) fn toggle_order(&mut self) {
        let Some(selected) = self.items.get(self.selected).map(|s| s.id) else {
            return;
        };
        self.newest_first = !self.newest_first;
        self.items.sort_by_key(|s| s.id);
        if self.newest_first {
            self.items.reverse();
        }
        self.selected = self.items.iter().position(|s| s.id == selected).unwrap();
    }
    pub(super) fn close_organizer(&mut self) {
        self.undo = None;
        if self.count() == 0 {
            self.exposed = false;
        }
        self.manage = false;
        self.confirm = false;
        self.focus = None;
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
impl Stack {
    pub(super) fn drop_card(&mut self, id: u64, rows: &[u64], zone: band::DropZone) {
        let Some(from) = self
            .items
            .iter()
            .position(|s| s.id == id && s.sent.is_none())
        else {
            return;
        };
        match zone {
            band::DropZone::Delete => {
                self.selected = from;
                self.remove_selected();
                if self.manage {
                    self.focus = Some(band::Button::Undo);
                }
            }
            band::DropZone::Insert { slot, .. } if slot <= rows.len() => {
                // Empty slots and the undo button are not images.
                let before = &rows[..slot];
                let dest = before
                    .iter()
                    .filter(|&&v| v != id && self.items.iter().any(|s| s.id == v))
                    .count();
                if dest != from {
                    let moved = self.items.remove(from);
                    self.items.insert(dest, moved);
                    self.newest_first = false;
                }
                self.selected = dest;
                if !self.manage
                    && let Some(d) = &mut self.undo
                    && let Some(hole) = rows.iter().position(|&v| v == d.shot.id)
                {
                    d.index = rows[..hole]
                        .iter()
                        .filter(|&&v| v != id && self.items.iter().any(|s| s.id == v))
                        .count()
                        + usize::from(slot <= hole);
                }
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod drop_tests {
    use super::*;
    use band::DropZone::*;
    #[test]
    fn reorder_around_gaps_and_undo_one_deletion() {
        let mut q = Stack::default();
        let t = Instant::now();
        for i in 1..=5 {
            q.add(vec![i], t);
        }
        let ids = |q: &Stack| q.items.iter().map(|s| s.id).collect::<Vec<_>>();
        q.advance(1, t);
        q.drop_card(2, &ids(&q), Delete);
        assert_eq!(q.count(), 5);
        q.drop_card(4, &ids(&q), Insert { slot: 0, line: 0 });
        assert_eq!(ids(&q), [4, 1, 2, 3, 5]);
        assert_eq!(q.next(), Some(0));
        q.drop_card(1, &ids(&q), Delete);
        q.drop_card(4, &[4, 1, 2, 77, 3, 5], Insert { slot: 6, line: 0 });
        q.restore();
        assert_eq!(ids(&q), [1, 2, 3, 5, 4]);
        assert_eq!(q.items[1].sent, Some(t));
        q.drop_card(1, &ids(&q), Delete);
        q.drop_card(3, &ids(&q), Delete);
        q.restore();
        assert_eq!(ids(&q), [2, 3, 5, 4]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_preserves_payload_and_age_but_next_follows_order() {
        let mut s = Stack::default();
        let t = Instant::now();
        for i in 1..=4 {
            s.add(vec![i], t);
        }
        s.manage = true;
        s.items[0].sent = Some(Instant::now());

        s.selected = 2;
        s.remove_selected();
        assert_eq!(s.outstanding().count(), 3);
        s.toggle_order();
        s.restore();
        assert_eq!(s.next(), Some(0));
        assert_eq!(s.items[2].id, 3);
        assert_eq!(*s.items[2].png, [3]);
        s.toggle_order();
        assert_eq!(
            s.items.iter().map(|s| s.id).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        s.selected = 0;
        s.remove_selected();
        s.restore();
        assert!(s.items[0].sent.is_some());
        s.remove_selected();
        s.remove_selected();
        s.restore();
        assert_eq!(s.items[0].id, 2);
        assert_eq!(s.items.len(), 3);
    }
    #[test]
    fn last_deletion_is_restorable_and_blocks_swap_until_closed() {
        let t = Instant::now();
        let mut s = Stack::default();
        s.add(vec![1], t);
        s.add(vec![2], t);
        s.manage = true;
        s.remove_selected();
        s.remove_selected();
        s.expire(t + GAP);
        assert!(s.items.is_empty() && s.visible(t) && s.blocks_swap());
        assert_eq!(s.outstanding().count(), 1);
        s.restore();
        assert_eq!(*s.items[0].png, [2]);
        s.remove_selected();
        s.close_organizer();
        assert!(!s.visible(t) && !s.blocks_swap() && s.undo.is_none());
    }
    #[test]
    fn management_undo_and_strip_undo_have_distinct_lifetimes() {
        let t = Instant::now();
        let mut s = Stack::default();
        s.add(vec![1], t);
        s.add(vec![2], t);
        s.remove_selected();
        s.advance(0, t);
        assert!(s.blocks_swap());
        s.expire(Instant::now() + FADE);
        assert!(!s.blocks_swap() && !s.visible(t));
    }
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
        assert_eq!(*s.items[0].png, [2]);
        s.remove_selected();
        assert_eq!(*s.items[1].png, [3]);
        s.items
            .iter_mut()
            .for_each(|s| s.sent = Some(Instant::now()));
        assert!(s.blocks_swap());
        s.close_organizer();
        assert!(!s.blocks_swap());
        s.blur = true;
        s.clear();
        assert_eq!(s.size(), 0);
        assert!(s.blur);
    }
}
#[test]
#[ignore = "release benchmark: synthetic FHD only, sample process private bytes externally"]
fn stack_release_memory() {
    use kakitashi_platform::{clipboard::Clipboard, gfx::Surface};
    let checkpoint = |name: &str| {
        println!("idle {name}");
        std::thread::sleep(Duration::from_millis(400));
    };
    fn fill(q: &mut Stack, n: usize) {
        let surface = Surface::new(1920, 1080).unwrap();
        for i in 0..n {
            let mut pixels = vec![0u8; 1920 * 1080 * 4];
            let mut seed = 91836611u32 + i as u32;
            for (j, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let c = if j % 1920 < 630 {
                    seed.to_le_bytes()
                } else {
                    [48, 30, 75, 255]
                };
                p.copy_from_slice(&c);
                p[3] = 255;
            }
            surface.load(&pixels);
            drop(pixels);
            let (clip, bytes) = Clipboard::image(&surface).unwrap();
            drop(clip);
            assert!(q.add(bytes, Instant::now()));
            assert!(q.items.last().unwrap().thumbnail().is_some());
        }
    }
    let mut q = Stack::default();
    fill(&mut q, 1);
    q.clear();
    checkpoint("before");
    fill(&mut q, 5);
    println!("bytes={}", q.size());
    checkpoint("five");
    let mut times = vec![];
    for shot in &q.items {
        let t = Instant::now();
        let clip = Clipboard::sequential(&shot.png).unwrap();
        times.push(t.elapsed());
        drop(clip);
    }
    println!("preparation={times:?}");
    fill(&mut q, 15);
    assert_eq!(q.count(), 20);
    println!("bytes={}", q.size());
    checkpoint("twenty");
    let t = Instant::now();
    q.clear();
    checkpoint("cleared");
    std::thread::sleep(Duration::from_secs(3));
    println!("elapsed={:?}", t.elapsed());
    checkpoint("settled");
}
