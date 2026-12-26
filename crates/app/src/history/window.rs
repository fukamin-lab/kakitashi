// SPDX-License-Identifier: Apache-2.0
//! One normal top-level window, with visible thumbnails decoded off the UI thread.
use super::*;
use crate::{
    loupe::{intersection, px},
    selection::expand,
};
use kakitashi_doc::Rect;
use kakitashi_platform::{
    gfx::{Font, Surface},
    image::Image,
};
use kakitashi_store::history::Entry;
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, RECT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::HiDpi::GetDpiForWindow,
};
const UPDATE: u32 = WM_APP + 52;
const CLOSED: u32 = UPDATE + 1;
const LOADED: u32 = UPDATE + 2;
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> i32;
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let surface = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Surface;
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                if let Some(s) = surface.as_ref() {
                    let (w, h) = s.size();
                    s.blit(dc, Point(0, 0), Rect { x: 0, y: 0, w, h });
                }
                EndPaint(h, &ps);
                0
            }
            WM_CLOSE => {
                PostMessageW(h, CLOSED, 0, 0);
                0
            }
            WM_DPICHANGED => {
                let r = *(l as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                PostMessageW(h, UPDATE, 0, 0);
                0
            }
            WM_MOVE | WM_SIZE => {
                PostMessageW(h, UPDATE, 0, 0);
                0
            }
            WM_GETMINMAXINFO => {
                let m = &mut *(l as *mut MINMAXINFO);
                m.ptMinTrackSize = POINT { x: 620, y: 380 };
                0
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}

struct Preview {
    size: (i32, i32),
    image: Image,
}
fn target() -> Option<Rect> {
    let mut p = POINT::default();
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return None;
    }
    Some(crate::loupe::monitor_at(Rect::default(), Point(p.x, p.y))?.0)
}
fn preview(entry: &Entry) -> Option<Preview> {
    let source = Image::decode(&entry.read().ok()?)?;
    Some(Preview {
        size: (source.w, source.h),
        image: source.fit(240, 135),
    })
}
struct Queue {
    send: Sender<Vec<Entry>>,
    receive: Receiver<(Entry, Option<Preview>)>,
}
impl Queue {
    fn new(h: HWND) -> io::Result<Self> {
        let (send, requests) = mpsc::channel::<Vec<Entry>>();
        let (results, receive) = mpsc::sync_channel(2);
        let hwnd = h as usize;
        std::thread::Builder::new()
            .name("history-preview".into())
            .spawn(move || {
                while let Ok(mut batch) = requests.recv() {
                    loop {
                        while let Ok(new) = requests.try_recv() {
                            batch = new;
                        }
                        let Some(item) = batch.pop() else { break };
                        let thumb = preview(&item);
                        if results.send((item, thumb)).is_err() {
                            return;
                        }
                        unsafe {
                            PostMessageW(hwnd as HWND, LOADED, 0, 0);
                        }
                    }
                }
            })?;
        Ok(Self { send, receive })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Edit,
    Copy,
    Folder,
    Delete(bool),
    Clear,
    Toggle,
    Close,
    Select(usize),
}
struct Grid {
    cells: Vec<Rect>,
    headings: Vec<(Point, String)>,
    columns: usize,
    height: i32,
}
fn grid(days: &[String], width: i32, dpi: i32) -> Grid {
    let d = |n| px(n, dpi);
    let columns = ((width - d(12)) / d(218)).max(1) as usize;
    let cell = (width - d(12)) / columns as i32;
    let mut y = 0;
    let mut cells = vec![];
    let mut headings = vec![];
    let mut col = 0;
    for (i, day) in days.iter().enumerate() {
        if i == 0 || days[i - 1] != *day {
            if col != 0 {
                y += d(183);
                col = 0;
            }
            headings.push((Point(d(16), y + d(6)), day.clone()));
            y += d(32);
        }
        cells.push(Rect {
            x: d(12) + col * cell,
            y,
            w: cell - d(12),
            h: d(170),
        });
        col += 1;
        if col as usize == columns {
            col = 0;
            y += d(183);
        }
    }
    Grid {
        cells,
        headings,
        columns,
        height: y + if col != 0 { d(183) } else { 0 },
    }
}
pub(crate) struct Window {
    hwnd: HWND,
    view: Option<Box<Surface>>,
    queue: Queue,
    entries: Vec<Entry>,
    cache: HashMap<usize, Option<Preview>>,
    visible: Vec<usize>,
    selected: usize,
    columns: usize,
    scroll: i32,
    max_scroll: i32,
    hits: Vec<(Rect, Act)>,
    pressed: Option<Act>,
    hidden: bool,
    status: &'static str,
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}
impl Window {
    fn create(entries: Vec<Entry>) -> io::Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = wide("KakitashiHistory");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hIcon: LoadIconW(instance, std::ptr::without_provenance(1)),
                ..Default::default()
            });
            let h = CreateWindowExW(
                WS_EX_APPWINDOW,
                class.as_ptr(),
                wide("撮影の履歴").as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                990,
                710,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let queue = match Queue::new(h) {
                Ok(q) => q,
                Err(e) => {
                    DestroyWindow(h);
                    return Err(e);
                }
            };
            Ok(Self {
                hwnd: h,
                view: None,
                queue,
                entries,
                cache: HashMap::new(),
                visible: vec![],
                selected: 0,
                columns: 1,
                scroll: 0,
                max_scroll: 0,
                hits: vec![],
                pressed: None,
                hidden: false,
                status: "",
            })
        }
    }
    pub(crate) fn hide(&mut self) -> bool {
        if self.hidden {
            return true;
        }
        unsafe {
            self.pressed = None;
            ShowWindow(self.hwnd, SW_HIDE);
            self.hidden = IsWindowVisible(self.hwnd) == 0;
            self.hidden && DwmFlush() >= 0
        }
    }
    pub(crate) fn restore(&mut self) {
        if self.hidden {
            self.hidden = false;
            self.received();
            unsafe {
                PostMessageW(self.hwnd, UPDATE, 0, 0);
            }
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }
    fn refresh(&mut self, entries: Vec<Entry>) {
        self.pressed = None;
        let prior = self.entries.get(self.selected);
        if let Some(i) = entries.iter().position(|e| Some(e) == prior) {
            self.selected = i;
        }
        self.entries = entries;
        self.selected = self.selected.min(self.entries.len().saturating_sub(1));
        self.cache.clear();
        self.visible.clear();
    }
    fn received(&mut self) {
        while let Ok((file, thumb)) = self.queue.receive.try_recv() {
            if let Some(&i) = self.visible.iter().find(|&&i| self.entries[i] == file) {
                self.cache.insert(i, thumb);
            }
        }
    }
    fn paint(&mut self, saving: bool, follow: bool) {
        let mut rc = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rc);
        }
        let (w, h) = (rc.right, rc.bottom);
        if w < 1 || h < 1 {
            return;
        }
        let mut dpi = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        while dpi > 24 && (px(600, dpi) > w || px(330, dpi) > h) {
            dpi -= 4;
        }
        let d = |n| px(n, dpi);
        let screen = Rect { x: 0, y: 0, w, h };
        if self.view.as_ref().is_none_or(|v| v.size() != (w, h)) {
            let Some(s) = Surface::new(w, h) else { return };
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            self.view = Some(Box::new(s));
        }
        let v = self.view.as_deref().unwrap();
        v.fill(screen, 0x30241b);
        let font = Font::new(d(14));
        let label = |x, y, t: &str| v.label(Point(x, y), &font, 0xffffff, t);
        let mut hits = vec![];
        let area = Rect {
            x: 0,
            y: d(58),
            w,
            h: h - d(138),
        };
        let days = self.entries.iter().map(Entry::day).collect::<Vec<_>>();
        let g = grid(&days, w, dpi);
        self.columns = g.columns;
        self.max_scroll = (g.height - area.h).max(0);
        if follow && let Some(r) = g.cells.get(self.selected) {
            self.scroll = self.scroll.min(r.y).max(r.y + r.h - area.h);
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll);
        let dy = area.y - self.scroll;
        let mut visible = vec![];
        for (p, day) in g.headings {
            if (area.y - d(24)..area.y + area.h).contains(&(p.1 + dy)) {
                label(p.0, p.1 + dy, &day);
            }
        }
        for (i, mut r) in g.cells.into_iter().enumerate() {
            r.y += dy;
            let Some(hit) = intersection(r, area) else {
                continue;
            };
            visible.push(i);
            hits.push((hit, Act::Select(i)));
            v.fill(
                r,
                if i == self.selected {
                    0xffb568
                } else {
                    0x907c6b
                },
            );
            v.fill(
                expand(r, -d(if i == self.selected { 3 } else { 1 })),
                0x44372e,
            );
            let t = self.entries[i].name();
            label(
                r.x + d(10),
                r.y + d(143),
                &format!("{}:{}", &t[9..11], &t[11..13]),
            );
            match self.cache.get(&i) {
                Some(Some(preview)) => {
                    let (a, b) = preview.size;
                    label(r.x + d(70), r.y + d(143), &format!("{a} × {b}"));
                    let data = &preview.image;
                    let thumb = data.fit(r.w - d(14), d(128));
                    if let Some(img) = Surface::new(thumb.w, thumb.h) {
                        img.load(&thumb.pixels);
                        v.copy(
                            &img,
                            Point(r.x + (r.w - thumb.w) / 2, r.y + (d(140) - thumb.h) / 2),
                            Rect {
                                x: 0,
                                y: 0,
                                w: thumb.w,
                                h: thumb.h,
                            },
                        );
                    }
                }
                Some(None) => label(r.x + d(15), r.y + d(58), "読み込めません"),
                None => label(r.x + d(15), r.y + d(58), "読み込み中…"),
            }
        }
        if visible != self.visible {
            self.visible = visible;
            self.cache.retain(|i, _| self.visible.contains(i));
            let _ = self.queue.send.send(
                self.visible
                    .iter()
                    .rev()
                    .filter(|i| !self.cache.contains_key(i))
                    .map(|&i| self.entries[i].clone())
                    .collect(),
            );
        }
        if self.entries.is_empty() {
            label(
                d(20),
                d(104),
                if saving {
                    "まだありません。撮影してコピーすると、ここに並びます。"
                } else {
                    "履歴は残していません。"
                },
            );
        }
        v.fill(
            Rect {
                x: 0,
                y: 0,
                w,
                h: area.y,
            },
            0x30241b,
        );
        v.fill(
            Rect {
                x: 0,
                y: h - d(80),
                w,
                h: d(80),
            },
            0x30241b,
        );
        let bytes: u64 = self.entries.iter().map(|e| e.bytes).sum();
        label(
            d(16),
            d(18),
            &format!("{} 件　{:.1} MB", self.entries.len(), bytes as f64 / 1e6),
        );
        label(d(16), h - d(76), self.status);
        let mut button = |x, y, width, cmd, caption: &str| {
            let r = Rect {
                x,
                y,
                w: width,
                h: d(32),
            };
            v.fill(r, 0x907c6b);
            v.fill(expand(r, -d(1)), 0x493b30);
            let Point(tw, th) = v.measure(&font, caption);
            label(r.x + (r.w - tw) / 2, r.y + (r.h - th) / 2, caption);
            hits.push((r, cmd));
        };
        button(
            w - d(174),
            d(12),
            d(158),
            Act::Toggle,
            if saving {
                "☑ 履歴に残す"
            } else {
                "☐ 履歴に残す"
            },
        );
        if !self.entries.is_empty() {
            let y = h - d(46);
            if self.cache.get(&self.selected).is_some_and(Option::is_some) {
                button(d(12), y, d(86), Act::Copy, "コピー");
                if let Some(Some(thumb)) = self.cache.get(&self.selected) {
                    let available =
                        target().is_some_and(|r| thumb.size.0 <= r.w && thumb.size.1 <= r.h);
                    if available {
                        button(d(105), y, d(100), Act::Edit, "書き足す");
                    } else {
                        v.fill(
                            Rect {
                                x: d(105),
                                y,
                                w: d(100),
                                h: d(32),
                            },
                            0x463b34,
                        );
                        v.label(Point(d(122), y + d(6)), &font, 0xb0a9a2, "書き足す");
                        if self.status.is_empty() {
                            label(
                                d(16),
                                h - d(76),
                                "この画面より大きいため、コピーだけできます",
                            );
                        }
                    }
                }
                button(d(213), y, d(152), Act::Folder, "フォルダーで見る");
            }
            if self.visible.contains(&self.selected) {
                button(d(373), y, d(76), Act::Delete(false), "削除");
            }
            button(w - d(139), y, d(127), Act::Clear, "すべて削除…");
        }
        self.hits = hits;
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, v as *const _ as isize);
            InvalidateRect(self.hwnd, null_mut(), 0);
        }
    }

    fn message(&mut self, m: &MSG, saving: bool) -> Option<Act> {
        let p = Point(m.lParam as i16 as i32, (m.lParam >> 16) as i16 as i32);
        let hit = self
            .hits
            .iter()
            .find(|(r, _)| r.contains(p))
            .map(|(_, a)| *a);
        let mut follow = false;
        match m.message {
            CLOSED => return Some(Act::Close),
            UPDATE => {}
            LOADED => self.received(),
            WM_MOUSEWHEEL => {
                self.pressed = None;
                self.scroll -= ((m.wParam >> 16) as i16 as i32) * 2;
            }
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                return None;
            }
            WM_LBUTTONUP => return self.pressed.take().filter(|&a| hit == Some(a)),
            WM_KEYDOWN => {
                self.pressed = None;
                let offset = match m.wParam as u16 {
                    VK_ESCAPE => return Some(Act::Close),
                    VK_DELETE
                        if m.lParam & (1 << 30) == 0 && self.visible.contains(&self.selected) =>
                    {
                        return Some(Act::Delete(unsafe { GetKeyState(VK_SHIFT as _) < 0 }));
                    }
                    VK_LEFT => -1,
                    VK_RIGHT => 1,
                    VK_UP => -(self.columns as isize),
                    VK_DOWN => self.columns as isize,
                    VK_PRIOR => -(self.visible.len() as isize),
                    VK_NEXT => self.visible.len() as isize,
                    VK_HOME => -(self.entries.len() as isize),
                    VK_END => self.entries.len() as isize,
                    _ => return None,
                };
                self.selected = self
                    .selected
                    .saturating_add_signed(offset)
                    .min(self.entries.len().saturating_sub(1));
                follow = true;
            }
            _ => return None,
        }
        self.paint(saving, follow);
        None
    }
}
impl App {
    pub(crate) fn show_history(&mut self) -> io::Result<()> {
        self.history.wait();
        let vault = self.history.vault.as_ref().ok_or(io::ErrorKind::NotFound)?;
        vault.clean()?;
        let entries = vault.list()?;
        if let Some(win) = &mut self.history.window {
            win.refresh(entries);
        } else {
            self.history.window = Some(Window::create(entries)?);
        }
        let win = self.history.window.as_mut().unwrap();
        win.paint(self.host.saving, false);
        unsafe {
            ShowWindow(win.hwnd, SW_RESTORE);
            SetForegroundWindow(win.hwnd);
        }
        Ok(())
    }
    pub(crate) fn history_event(&mut self, m: &MSG) -> bool {
        let Some(win) = &mut self.history.window else {
            return false;
        };
        if m.hwnd != win.hwnd
            || !matches!(
                m.message,
                CLOSED
                    | UPDATE
                    | LOADED
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_KEYDOWN
                    | WM_MOUSEWHEEL
            )
        {
            return false;
        }
        if win.hidden {
            return true;
        }
        match win.message(m, self.host.saving) {
            Some(Act::Close) => self.history.window = None,
            Some(Act::Edit) => {
                let session = target().and_then(|screen| {
                    let image = Image::decode(&win.entries.get(win.selected)?.read().ok()?)?;
                    Session::from_image(screen, image, self.brush)
                });
                if let Some(s) = session
                    && win.hide()
                {
                    self.trace.start(self.path.as_deref());
                    self.record(Event::HistoryEdit, None);
                    self.record(Event::Start, None);
                    self.present(s, Event::HistoryEdit, false, Instant::now());
                } else {
                    win.restore();
                    win.status = "原寸で開けません。画像と画面の大きさを確認してください。";
                    win.paint(self.host.saving, false);
                }
            }
            Some(Act::Toggle) => {
                let hwnd = win.hwnd;
                if self
                    .toggle_history(hwnd)
                    .and_then(|_| self.show_history())
                    .is_err()
                {
                    self.host.flash("履歴を変更できませんでした。");
                }
            }
            Some(action @ (Act::Copy | Act::Folder | Act::Delete(_) | Act::Clear)) => {
                let file = win.entries.get(win.selected).cloned();
                let owner = win.hwnd;
                self.history.wait();
                if let Some(vault) = &self.history.vault
                    && let Some(file) = file
                {
                    let message = perform(owner, action, &file, vault);
                    let win = self.history.window.as_mut().unwrap();
                    win.status = message;
                    if matches!(action, Act::Delete(_) | Act::Clear) {
                        if let Ok(entries) = vault.list() {
                            win.refresh(entries);
                        } else {
                            win.refresh(vec![]);
                            win.status = "履歴を確認できませんでした。";
                        }
                    }
                    win.paint(self.host.saving, false);
                }
            }
            Some(Act::Select(i)) => {
                win.status = "";
                win.selected = i;
                win.paint(self.host.saving, false);
            }
            None => {}
        }
        true
    }
    pub(crate) fn refresh_history(&mut self) {
        if let (Some(win), Some(vault)) = (&mut self.history.window, &self.history.vault) {
            if let Ok(entries) = vault.list() {
                win.refresh(entries);
            }
            win.paint(self.host.saving, false);
        }
    }
}

unsafe extern "C" {
    fn result_action(owner: HWND, path: *const u16, action: i32) -> i32;
}
fn shell(owner: HWND, item: &Entry, action: i32) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let Ok(path) = item.path() else { return false };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { result_action(owner, wide.as_ptr(), action) != 0 }
}
fn prepare(data: &[u8]) -> Option<kakitashi_platform::clipboard::Clipboard> {
    let image = Image::decode(data)?;
    let surface = Surface::new(image.w, image.h)?;
    surface.load(&image.pixels);
    kakitashi_platform::clipboard::Clipboard::prepare(&surface)
}
fn perform(owner: HWND, a: Act, item: &Entry, vault: &Vault) -> &'static str {
    use kakitashi_platform::clipboard::Attempt;
    match a {
        Act::Copy => {
            if let Some(c) = item.read().ok().and_then(|b| prepare(&b))
                && matches!(unsafe { c.publish(owner) }, Attempt::Done)
            {
                "コピーしました"
            } else {
                "コピーできませんでした。もう一度お試しください。"
            }
        }
        Act::Folder => {
            if shell(owner, item, 9) {
                ""
            } else {
                "フォルダーを開けませんでした。"
            }
        }
        Act::Delete(false) => {
            if shell(owner, item, 10) {
                resident::log("HistoryRecycled");
                "ごみ箱に移しました。"
            } else {
                "ごみ箱に移せません。完全に削除する場合は Shift+Del を使ってください。"
            }
        }
        Act::Clear | Act::Delete(true) => {
            let items = if a == Act::Clear {
                match vault.list() {
                    Ok(v) => v,
                    Err(_) => return "履歴を確認できませんでした。",
                }
            } else {
                vec![item.clone()]
            };
            if !confirm(
                owner,
                "履歴の削除",
                &format!("{} 件を完全に削除します。元に戻せません。", items.len()),
                "完全に削除",
                "やめる",
            ) {
                return "";
            }
            let mut failed = false;
            for entry in items {
                if entry.remove().is_err() {
                    failed = true;
                }
            }
            if failed {
                resident::log("HistoryDeleteFailed");
                "削除できない項目がありました。"
            } else {
                resident::log("HistoryDeleted");
                "削除しました。"
            }
        }
        _ => "",
    }
}
#[test]
fn png_recopy_preserves_pixels_and_rejects_damaged_data() {
    use kakitashi_platform::clipboard::Clipboard;
    let src = Surface::new(3, 2).unwrap();
    src.load(&(0u8..24).collect::<Vec<_>>());
    let (_, data) = Clipboard::image(&src).unwrap();
    let image = Image::decode(&data).unwrap();
    assert_eq!(image.pixels, src.pixels());
    assert!(prepare(&data).is_some());
    for n in [0, 8, 24, data.len() / 2] {
        assert!(prepare(&data[..n]).is_none());
    }
    let mut bad = data;
    let i = bad.len() / 2;
    bad[i] ^= 0x40;
    assert!(prepare(&bad).is_none());
}
#[test]
fn hundred_entries_scroll_by_date_and_load_visible_rows_only() {
    let days = (0..100).map(|n| format!("{}", n / 25)).collect::<Vec<_>>();
    for dpi in [96, 120, 144] {
        let g = grid(&days, 920, dpi);
        assert_eq!(g.cells.len(), 100);
        assert_eq!(g.headings.len(), 4);
        assert!(
            g.cells
                .iter()
                .all(|r| r.x >= 0 && r.x + r.w <= 920 && r.y + r.h <= g.height)
        );
        let visible = |y| {
            g.cells
                .iter()
                .filter(|&&r| {
                    intersection(
                        r,
                        Rect {
                            x: 0,
                            y,
                            w: 920,
                            h: 480,
                        },
                    )
                    .is_some()
                })
                .count()
        };
        assert!((1..=16).contains(&visible(0)));
        assert!((1..=16).contains(&visible(g.height - 480)));
    }
}

#[test]
#[ignore = "release: hidden Win32 window with 100 synthetic PNGs, no desktop capture"]
fn history_100_hidden() {
    use std::hash::{BuildHasher, RandomState};
    let dir = std::env::temp_dir().join(format!(
        "kakitashi-browser-{:x}",
        RandomState::new().hash_one(97)
    ));
    std::fs::create_dir(&dir).unwrap();
    let vault = Vault::new(&dir, Default::default());
    let bytes = {
        let src = Surface::new(1920, 1080).unwrap();
        src.fill(
            Rect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            0x30241b,
        );
        let font = Font::new(22);
        for i in 0..34 {
            src.label(
                Point(50, i * 30),
                &font,
                0xffffff,
                &format!("Synthetic row {i:02}"),
            );
        }
        kakitashi_platform::clipboard::Clipboard::image(&src)
            .unwrap()
            .1
    };
    vault.save(&bytes).unwrap();
    let entry = vault.list().unwrap().pop().unwrap();
    let salt = u16::from_str_radix(&entry.name()[20..24], 16).unwrap();
    for offset in 1..100 {
        let i = salt.wrapping_add(offset);
        std::fs::write(
            entry
                .path()
                .unwrap()
                .with_file_name(format!("{}-{i:04x}.png", &entry.name()[..19])),
            &bytes,
        )
        .unwrap();
    }
    let items = vault.list().unwrap();
    assert_eq!(items.len(), 100);
    let report = |stage: &str| {
        println!("idle {stage}");
        std::thread::sleep(Duration::from_millis(400));
    };
    report("before");
    let start = Instant::now();
    let mut w = Window::create(items).unwrap();
    w.paint(false, false);
    let first = start.elapsed();
    assert_eq!(unsafe { IsWindowVisible(w.hwnd) }, 0);
    let mut worst = Duration::ZERO;
    for i in [0, 40, 99, 0] {
        w.selected = i;
        let start = Instant::now();
        w.paint(false, true);
        worst = worst.max(start.elapsed());
        assert!(w.visible.contains(&i));
        while w.cache.len() != w.visible.len() {
            std::thread::sleep(Duration::from_millis(5));
            w.received();
            assert!(start.elapsed() < Duration::from_secs(20));
        }
        assert!(w.cache.values().all(Option::is_some));
        let t = Instant::now();
        w.paint(false, false);
        worst = worst.max(t.elapsed());
    }
    println!(
        "first={first:?} slowest_paint={worst:?} visible={} png_bytes={}",
        w.visible.len(),
        bytes.len()
    );
    report("open");
    assert!(w.hide());
    drop(w);
    std::thread::sleep(Duration::from_millis(350));
    report("closed");
}
