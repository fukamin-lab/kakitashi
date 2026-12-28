// SPDX-License-Identifier: Apache-2.0
//! The UI thread owns timers, the target and publication. No background input hook.
use super::*;
use kakitashi_platform::clipboard::{Attempt, Clipboard};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::{
        DataExchange::{GetClipboardOwner, GetClipboardSequenceNumber},
        StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO},
        Threading::GetCurrentThreadId,
        Threading::{
            GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};
const KEY: i32 = 72;
const STOP: i32 = 74;
const STEP: usize = 73;
const SPACING: Duration = Duration::from_millis(500);
const MANUAL: &str = "この窓には自動で貼れません。Ctrl+V で貼ってください";
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    window: HWND,
    focus: HWND,
    pid: u32,
}
impl Target {
    pub(super) fn current() -> Option<Self> {
        unsafe {
            // A locked or secure desktop must not receive any queued input.
            let mut interactive = 0i32;
            let desk = GetThreadDesktop(GetCurrentThreadId());
            if desk.is_null()
                || GetUserObjectInformationW(
                    desk,
                    UOI_IO,
                    (&raw mut interactive).cast(),
                    size_of::<i32>() as _,
                    null_mut(),
                ) == 0
                || interactive == 0
            {
                return None;
            }
            let window = GetForegroundWindow();
            let mut pid = 0;
            if window.is_null()
                || GetWindowThreadProcessId(window, &mut pid) == 0
                || pid == GetCurrentProcessId()
            {
                return None;
            }
            let mut g = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as _,
                ..Default::default()
            };
            if GetGUIThreadInfo(0, &mut g) == 0
                || g.hwndActive != window
                || g.hwndFocus.is_null()
                || g.flags & 0x1e != 0
            {
                return None;
            }
            Some(Self {
                window,
                focus: g.hwndFocus,
                pid,
            })
        }
    }
    fn anchor(self) -> Point {
        unsafe {
            let mut r = windows_sys::Win32::Foundation::RECT::default();
            GetWindowRect(self.window, &mut r);
            Point((r.left + r.right) / 2, (r.top + r.bottom) / 2)
        }
    }
    fn automatic(self) -> bool {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid);
            if process.is_null() {
                return false;
            }
            let mut token = null_mut();
            let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
            CloseHandle(process);
            if opened == 0 {
                return false;
            }
            let mut value = TOKEN_ELEVATION::default();
            let mut n = 0;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                (&raw mut value).cast(),
                size_of::<TOKEN_ELEVATION>() as _,
                &mut n,
            );
            CloseHandle(token);
            ok != 0 && value.TokenIsElevated == 0
        }
    }
}
fn down(k: u16) -> bool {
    unsafe { GetAsyncKeyState(k as _) < 0 }
}
fn held(key: u16) -> bool {
    [VK_LWIN, VK_RWIN, VK_MENU, VK_CONTROL, VK_SHIFT, VK_V, key]
        .into_iter()
        .any(down)
}
fn chord() -> [INPUT; 4] {
    [
        (VK_CONTROL, 0),
        (VK_V, 0),
        (VK_V, KEYEVENTF_KEYUP),
        (VK_CONTROL, KEYEVENTF_KEYUP),
    ]
    .map(|(vk, flags)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    })
}
fn send() -> bool {
    let keys = chord();
    unsafe {
        let n = SendInput(4, keys.as_ptr(), size_of::<INPUT>() as _);
        // Balance only keys whose down event was accepted on a partial write.
        if (1..4).contains(&n) {
            let up = if n == 2 { &keys[2..] } else { &keys[3..] };
            SendInput(up.len() as _, up.as_ptr(), size_of::<INPUT>() as _);
        }
        n == 4
    }
}
#[derive(Default)]
pub(crate) struct Sender {
    key: Option<Hotkey>,
    target: Option<Target>,
    ids: std::collections::VecDeque<u64>,
    total: usize,
    batch: bool,
    sent_at: Option<Instant>,
}
impl Sender {
    pub(crate) fn pending(&self) -> usize {
        self.ids.len()
    }
    fn queue(&mut self, target: Target, stack: &Stack, all: bool, specific: Option<u64>) -> bool {
        if self.target.is_some_and(|old| old != target) {
            return false;
        }
        if self.batch {
            return true;
        }
        self.target = Some(target);
        self.batch = all;
        for shot in &stack.items {
            if specific.map_or(shot.sent.is_some(), |id| id != shot.id)
                || self.ids.contains(&shot.id)
            {
                continue;
            }
            self.ids.push_back(shot.id);
            self.total += 1;
            if !all {
                break;
            }
        }
        !self.ids.is_empty()
    }
    fn progress(&self) -> (usize, usize) {
        (self.total - self.pending(), self.total)
    }
    fn index(&self, stack: &Stack) -> Option<usize> {
        let id = *self.ids.front()?;
        stack.items.iter().position(|shot| shot.id == id)
    }
    fn sent(&mut self, stack: &mut Stack, i: usize, now: Instant) {
        debug_assert_eq!(self.ids.front(), Some(&stack.items[i].id));
        self.ids.pop_front();
        stack.advance(i, now);
        self.sent_at = Some(now);
    }
    fn reset(&mut self) {
        self.target = None;
        self.ids.clear();
        self.total = 0;
        self.batch = false;
    }
    fn due(&self, now: Instant, held: bool) -> bool {
        !self.ids.is_empty()
            && !held
            && self
                .sent_at
                .is_none_or(|t| now.duration_since(t) >= SPACING)
    }
}
enum Outcome {
    Sent,
    Stop(&'static str),
}
impl Target {
    fn deliver(self, owner: HWND, png: &[u8], key: u16, conflict: bool) -> Outcome {
        let Some(clip) = Clipboard::sequential(png) else {
            return Outcome::Stop("画像を準備できません。");
        };
        let automatic = self.automatic() && !conflict;
        if Target::current() != Some(self) || held(key) {
            return Outcome::Stop("入力が変わったため止めました。");
        }
        if !matches!(unsafe { clip.publish(owner) }, Attempt::Done) {
            return Outcome::Stop("クリップボードに書き込めません。もう一度お試しください。");
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        if !automatic {
            return Outcome::Stop(MANUAL);
        }
        if Target::current() != Some(self)
            || held(key)
            || unsafe { GetClipboardOwner() != owner || GetClipboardSequenceNumber() != seq }
            || !send()
        {
            return Outcome::Stop("貼り付けを送れませんでした。貼り付け先を確認してください。");
        }
        Outcome::Sent
    }
}
impl App {
    pub(crate) fn unbind_paste(&mut self) {
        if self.sender.key.take().is_some() {
            unsafe {
                UnregisterHotKey(self.host.owner, KEY);
            }
        }
    }
    pub(crate) fn bind_paste(&mut self, input: &str) {
        let key = kakitashi_store::paste_key(input);
        if let Some(k) = key
            && Some(k) != self.binding
            && unsafe { RegisterHotKey(self.host.owner, KEY, k.modifiers | MOD_NOREPEAT, k.vk) }
                != 0
        {
            self.sender.key = Some(k);
        } else {
            self.host.flash("順に貼るキーを登録できません。帯から貼れます。設定の paste_next を確認してください。");
        }
    }
    fn redraw_stack(&mut self) {
        if let Some(b) = &mut self.band {
            b.update(&self.stack, Instant::now(), true);
        }
    }
    fn interrupted(&mut self) {
        let (done, total) = self.sender.progress();
        self.stop_paste();
        self.host.flash(&format!("{done} / {total} で止めました"));
    }
    pub(crate) fn stop_paste(&mut self) {
        unsafe {
            KillTimer(self.host.owner, STEP);
        }
        if self.sender.batch {
            unsafe {
                UnregisterHotKey(self.host.owner, STOP);
            }
        }
        self.sender.reset();
        self.stack.progress = None;
        self.stack.waiting.clear();
        self.redraw_stack();
    }
    pub(super) fn request_paste(&mut self, all: bool) {
        self.enqueue_paste(all, None);
    }
    pub(super) fn enqueue_paste(&mut self, all: bool, specific: Option<u64>) {
        self.queue_for_target(all, specific, None);
    }
    pub(super) fn queue_for_target(
        &mut self,
        all: bool,
        specific: Option<u64>,
        expected: Option<Target>,
    ) {
        if self.stack.manage || self.stack.confirm {
            self.host.flash("整理を閉じてから貼ってください");
            return;
        }
        if self.sender.batch {
            return;
        }

        if self.session.is_some() || self.recording.is_some() {
            return;
        }
        if specific.is_some_and(|id| !self.stack.items.iter().any(|s| s.id == id)) {
            return;
        }
        if specific.is_none() && self.stack.remaining() == 0 {
            self.host.flash(if self.stack.items.is_empty() {
                "貼る画像がありません。撮影してコピーすると、ここにたまります"
            } else {
                "すべて貼りました"
            });
            return;
        }
        let Some(target) = Target::current() else {
            self.stop_paste();
            self.host.flash("貼り付け先の入力欄を選んでください。");
            return;
        };
        if expected.is_some_and(|t| t != target) {
            self.stop_paste();
            self.host.flash("貼り付け先が変わったため止めました。");
            return;
        }
        if !self.sender.queue(target, &self.stack, all, specific) {
            self.interrupted();
            return;
        }
        if all {
            if unsafe { RegisterHotKey(self.host.owner, STOP, MOD_NOREPEAT, VK_ESCAPE as _) } == 0 {
                self.sender.batch = false;
                self.stop_paste();
                self.host
                    .flash("Esc を使えないため連続貼り付けを開始できません。");
                return;
            }
            self.stack.progress = Some(self.sender.progress());
        }
        self.stack.waiting = self.sender.ids.iter().copied().collect();
        self.stack.anchor = target.anchor();
        if unsafe { SetTimer(self.host.owner, STEP, 25, None) } == 0 {
            self.stop_paste();
            self.host.flash("貼り付けを開始できません。");
            return;
        }
        self.redraw_stack();
    }
    fn step_paste(&mut self) {
        let Some(target) = self.sender.target else {
            return;
        };
        if self.session.is_some() || self.recording.is_some() || Target::current() != Some(target) {
            self.interrupted();
            return;
        }
        let key = self.sender.key.map_or(VK_V, |k| k.vk as u16);
        if !self.sender.due(Instant::now(), held(key)) {
            return;
        }
        let Some(i) = self.sender.index(&self.stack) else {
            self.interrupted();
            return;
        };
        let conflict = self.binding
            == Some(Hotkey {
                modifiers: MOD_CONTROL,
                vk: VK_V as _,
            });
        match target.deliver(self.host.owner, &self.stack.items[i].png, key, conflict) {
            Outcome::Sent => {}
            Outcome::Stop(reason) => {
                self.stop_paste();
                self.host.flash(reason);
                return;
            }
        }
        let now = Instant::now();
        self.sender.sent(&mut self.stack, i, now);
        if self.sender.batch {
            self.stack.progress = Some(self.sender.progress());
        }
        self.stack.waiting = self.sender.ids.iter().copied().collect();
        if self.sender.pending() == 0 {
            let total = self.sender.total;
            self.stop_paste();
            if self.stack.remaining() == 0 && total > 1 {
                self.host.flash(&format!("{total} 枚貼り終わりました"));
            }
        } else {
            self.redraw_stack();
        }
    }
    pub(crate) fn paste_message(&mut self, m: &MSG) -> bool {
        if m.hwnd != self.host.owner {
            return false;
        }
        match m.message {
            WM_HOTKEY if m.wParam == STOP as usize && self.sender.batch => self.interrupted(),
            WM_HOTKEY if m.wParam == KEY as usize && self.sender.key.is_some() => {
                if let Some(b) = &mut self.band {
                    b.cancel_pointer();
                }
                self.request_paste(false)
            }
            WM_TIMER if m.wParam == STEP => self.step_paste(),
            _ => return false,
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_and_spacing_gate_each_send() {
        let t = Instant::now();
        let s = Sender {
            ids: [1, 2, 3].into(),
            sent_at: Some(t),
            ..Default::default()
        };
        assert!(!s.due(t + SPACING, true));
        assert!(!s.due(t + Duration::from_millis(499), false));
        assert!(s.due(t + SPACING, false));
        let keys = chord().map(|x| unsafe { (x.Anonymous.ki.wVk, x.Anonymous.ki.dwFlags) });
        assert_eq!(
            keys,
            [
                (VK_CONTROL, 0),
                (VK_V, 0),
                (VK_V, KEYEVENTF_KEYUP),
                (VK_CONTROL, KEYEVENTF_KEYUP)
            ]
        );
    }
    #[test]
    fn interruption_keeps_next_and_does_not_redirect_queued_pastes() {
        let mut q = Stack::default();
        let t = Instant::now();
        for i in 0..5 {
            q.add(vec![i], t);
        }
        let a = Target {
            window: null_mut(),
            focus: null_mut(),
            pid: 4,
        };
        let b = Target { pid: 5, ..a };
        let mut s = Sender::default();
        assert!(s.queue(a, &q, true, None));
        for i in 0..3 {
            q.advance(i, t);
        }
        assert!(!s.queue(b, &q, true, None));
        s.reset();
        assert_eq!(s.pending(), 0);
        assert_eq!(q.next(), Some(3));
        assert!(s.queue(b, &q, true, None));
        assert_eq!(s.pending(), 2);
        s.reset();
        assert!(s.queue(b, &q, false, None));
        assert_eq!(s.pending(), 1);
    }
    #[test]
    fn explicit_queue_is_fifo_deduplicated_and_restarts_only_on_success() {
        let mut q = Stack::default();
        let t = Instant::now();
        for i in 0..4 {
            q.add(vec![i], t);
        }
        let a = Target {
            window: null_mut(),
            focus: null_mut(),
            pid: 4,
        };
        let mut s = Sender::default();
        for id in [3, 3, 2, 4] {
            assert!(s.queue(a, &q, false, Some(id)));
        }
        assert_eq!(s.ids, [3, 2, 4]);
        assert_eq!(s.progress(), (0, 3));
        for id in [3, 2, 4] {
            let i = s.index(&q).unwrap();
            assert_eq!(q.items[i].id, id);
            s.sent(&mut q, i, t);
        }
        assert_eq!(q.next(), Some(0));
        s.reset();
        assert!(s.queue(a, &q, false, Some(3)));
        assert_eq!(q.items[2].sent, Some(t));
        s.sent(&mut q, 2, t + SPACING);
        q.expire(t + FADE);
        assert_eq!(q.items[1].id, 3);
        assert_eq!(q.next(), Some(0));
    }
    #[test]
    fn batch_progress_survives_expiring_front_rows() {
        let t = Instant::now();
        let mut q = Stack::default();
        for i in 0..20 {
            q.add(vec![i], t);
        }
        let a = Target {
            window: null_mut(),
            focus: null_mut(),
            pid: 4,
        };
        let mut s = Sender::default();
        assert!(s.queue(a, &q, true, None));
        for j in 0..20 {
            let now = t + Duration::from_millis(j * 600);
            q.expire(now);
            let i = s.index(&q).unwrap();
            assert_eq!(q.items[i].id, j + 1);
            s.sent(&mut q, i, now);
            assert_eq!(s.progress(), (j as usize + 1, 20));
        }
        assert!(q.count() < 20);
    }
    #[test]
    fn ten_in_order_then_expire() {
        let mut q = Stack::default();
        let t = Instant::now();
        for i in 0..10 {
            q.add(vec![i], t);
        }
        for i in 0..10 {
            assert_eq!(q.next(), Some(i));
            q.advance(i, t);
        }
        assert_eq!(q.next(), None);
        q.expire(t + FADE);
        assert!(!q.visible(t + FADE));
    }
    #[test]
    fn paste_setting_is_separate_and_cannot_intercept_ordinary_paste() {
        use kakitashi_store::paste_key;
        assert_eq!(
            paste_key(""),
            Some(Hotkey {
                modifiers: 9,
                vk: 86
            })
        );
        assert_eq!(
            paste_key("[hotkeys]\npaste_next='Ctrl+F12'").unwrap().vk,
            123
        );
        assert_eq!(paste_key("[hotkeys]\npaste_next='Ctrl+V'"), None);
    }
}
#[test]
#[ignore = "explicit local fixture only: writes synthetic images and sends Ctrl+V"]
fn paste_into_test_page() {
    use kakitashi_platform::gfx::Surface;
    let token = std::env::var("KAKITASHI_SYNTHETIC_PASTE_TITLE").unwrap();
    assert!(
        token.starts_with("KP")
            && token.len() == 14
            && token[2..].bytes().all(|x| x.is_ascii_hexdigit())
    );
    let target = Target::current().unwrap();
    let mut buf = [0; 128];
    let title = || unsafe {
        let n = GetWindowTextW(target.window, buf.as_mut_ptr(), 128);
        String::from_utf16_lossy(&buf[..n as usize])
    };
    let mut title = title;
    assert_eq!(title(), token);
    let owner = unsafe {
        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null_mut(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert!(!owner.is_null());
    let mut s = Sender {
        ids: (1..=10).collect(),
        ..Default::default()
    };
    let mut q = Stack::default();
    for n in 101..111 {
        let v = Surface::new(256, 128).unwrap();
        v.fill(
            kakitashi_doc::Rect {
                x: 0,
                y: 0,
                w: 256,
                h: 128,
            },
            n | (100 << 8) | (45 << 16),
        );
        assert!(q.add(Clipboard::image(&v).unwrap().1, Instant::now()));
    }
    while let Some(i) = q.next() {
        let start = Instant::now();
        while !s.due(Instant::now(), held(VK_V)) {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(title(), token);
        assert!(matches!(
            target.deliver(owner, &q.items[i].png, VK_V, false),
            Outcome::Sent
        ));
        let now = Instant::now();
        if let Some(last) = s.sent_at {
            println!("interval={:?}", now.duration_since(last));
        }
        s.sent_at = Some(now);
        s.ids.pop_front();
        q.advance(i, now);
    }
    unsafe {
        DestroyWindow(owner);
    }
}
