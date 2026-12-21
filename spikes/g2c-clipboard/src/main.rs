//! G2(c) クリップボード（PLAN-v2 3.4 (c)）のうち、貼り付け先のアプリを要らない部分。
//!
//! 本人のクリップボードと Win+V の履歴に触れないよう、**専用のウィンドウステーション**（とその中のデスクトップ）に
//! プロセスを移してから試す。クリップボードはウィンドウステーションごとに別なので、WinSta0（本人の対話デスクトップ）
//! のクリップボードは変わらない。試験の前後で WinSta0 の GetClipboardSequenceNumber を比べて確かめる。
//! 窓は作るが、表示しない（非対話のデスクトップの上。PLAN-v2 17.2）。
//! 出典（区分 I）：Microsoft の公式ドキュメント（Window Stations、CreateWindowStationW、SetProcessWindowStation、
//! CreateDesktopW、SetThreadDesktop、Clipboard Formats、Standard Clipboard Formats の synthesized formats、
//! OpenClipboard・EmptyClipboard・SetClipboardData・EnumClipboardFormats・GetClipboardSequenceNumber・
//! AddClipboardFormatListener、Cloud Clipboard and Clipboard History Formats、BITMAPV5HEADER）と
//! arboard 3.7・png 0.18 の公開 API。
//!
//! 使い方：g2c-clipboard all <outdir>

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use g2common::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const CF_DIB_: u32 = 8;
const CF_DIBV5_: u32 = 17;
const CF_BITMAP_: u32 = 2;
const CF_UNICODETEXT_: u32 = 13;

static OUT: Mutex<Option<PathBuf>> = Mutex::new(None);
fn log(file: &str, line: &str) {
    let p = OUT.lock().unwrap().clone().unwrap().join(file);
    append_line(&p, line).unwrap();
    println!("[{file}] {line}");
}

// ---------------------------------------------------------------- 専用のウィンドウステーション

struct Station {
    orig: HWINSTA,
    desk: HDESK,
}

fn enter_private_station() -> Station {
    unsafe {
        let orig = GetProcessWindowStation().unwrap();
        // 名前つき（"KakitashiG2c"）は ERROR_ACCESS_DENIED だった（2026-12-21 22:17）。名前なし（NULL）で作る
        let ws = CreateWindowStationW(PCWSTR::null(), 0, 0x37F /* WINSTA_ALL_ACCESS */, None).expect("CreateWindowStationW");
        SetProcessWindowStation(ws).expect("SetProcessWindowStation");
        let desk = CreateDesktopW(w!("g2c"), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), 0x01FF /* DESKTOP_ALL */ | 0x000F0000, None).expect("CreateDesktopW");
        SetThreadDesktop(desk).expect("SetThreadDesktop");
        Station { orig, desk }
    }
}

fn wnd_class() {
    unsafe extern "system" fn wp(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_CLIPBOARDUPDATE {
                LISTEN_HOOK.with(|f| {
                    if let Some(cb) = f.borrow_mut().as_mut() {
                        cb(h);
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(h, m, a, b)
        }
    }
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let wc = WNDCLASSW { lpfnWndProc: Some(wp), hInstance: inst, lpszClassName: w!("G2cOwner"), ..Default::default() };
        RegisterClassW(&wc);
    }
}

thread_local! {
    static LISTEN_HOOK: std::cell::RefCell<Option<Box<dyn FnMut(HWND)>>> = const { std::cell::RefCell::new(None) };
}

fn hidden_window() -> HWND {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        // メッセージ専用の窓（HWND_MESSAGE）はクリップボードの所有者になれる。表示されない
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("G2cOwner"), w!("g2c"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(inst), None).unwrap()
    }
}

// ---------------------------------------------------------------- 画像とクリップボード形式

fn synth_rgba(w: u32, h: u32) -> Vec<u8> {
    // 左半分は不透明、右半分はアルファのグラデーション（透過の扱いを見る）。UI 風のブロックも置く
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            let block = (x / 40 + y / 24) % 5 == 0;
            let (r, g, b) = if block { (30, 90, 200) } else { ((x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 160) };
            let a = if x < w / 2 { 255 } else { (255 - (x - w / 2) * 255 / (w / 2).max(1)) as u8 };
            v[o..o + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    v
}

fn png_bytes(rgba: &[u8], w: u32, h: u32, comp: png::Compression) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(comp);
        let mut wr = enc.write_header().unwrap();
        wr.write_image_data(rgba).unwrap();
    }
    out
}

/// BITMAPV5HEADER（32bpp、BI_BITFIELDS、アルファのマスクあり、下から上）＋画素。アルファは非乗算のまま。
fn dibv5_bytes(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut hd = BITMAPV5HEADER::default();
    hd.bV5Size = std::mem::size_of::<BITMAPV5HEADER>() as u32;
    hd.bV5Width = w as i32;
    hd.bV5Height = h as i32;
    hd.bV5Planes = 1;
    hd.bV5BitCount = 32;
    hd.bV5Compression = BI_BITFIELDS;
    hd.bV5SizeImage = w * h * 4;
    hd.bV5XPelsPerMeter = 3780;
    hd.bV5YPelsPerMeter = 3780;
    hd.bV5RedMask = 0x00FF0000;
    hd.bV5GreenMask = 0x0000FF00;
    hd.bV5BlueMask = 0x000000FF;
    hd.bV5AlphaMask = 0xFF000000;
    hd.bV5CSType = 0x73524742; // LCS_sRGB 'sRGB'
    hd.bV5Intent = 4; // LCS_GM_IMAGES
    let mut out = vec![0u8; hd.bV5Size as usize];
    unsafe { std::ptr::copy_nonoverlapping(&hd as *const _ as *const u8, out.as_mut_ptr(), hd.bV5Size as usize) };
    for y in (0..h).rev() {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            out.extend_from_slice(&[rgba[o + 2], rgba[o + 1], rgba[o], rgba[o + 3]]);
        }
    }
    out
}

/// BITMAPINFOHEADER（32bpp、BI_RGB、下から上）。アルファの扱いは定義されない。
fn dib_bytes(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let hd = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: w * h * 4,
        biXPelsPerMeter: 3780,
        biYPelsPerMeter: 3780,
        ..Default::default()
    };
    let mut out = vec![0u8; hd.biSize as usize];
    unsafe { std::ptr::copy_nonoverlapping(&hd as *const _ as *const u8, out.as_mut_ptr(), hd.biSize as usize) };
    for y in (0..h).rev() {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            out.extend_from_slice(&[rgba[o + 2], rgba[o + 1], rgba[o], rgba[o + 3]]);
        }
    }
    out
}

fn hglobal_from(bytes: &[u8]) -> HANDLE {
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).expect("GlobalAlloc");
        let p = GlobalLock(g) as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(g);
        HANDLE(g.0)
    }
}

fn wbytes(t: &str) -> Vec<u8> {
    wide(t).iter().flat_map(|c| c.to_le_bytes()).collect()
}

fn dword_global(v: u32) -> HANDLE {
    hglobal_from(&v.to_le_bytes())
}

fn fmt_name(f: u32) -> String {
    match f {
        1 => "CF_TEXT".into(),
        2 => "CF_BITMAP".into(),
        7 => "CF_OEMTEXT".into(),
        8 => "CF_DIB".into(),
        13 => "CF_UNICODETEXT".into(),
        16 => "CF_LOCALE".into(),
        17 => "CF_DIBV5".into(),
        _ => unsafe {
            let mut buf = [0u16; 256];
            let n = GetClipboardFormatNameW(f, &mut buf);
            if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("#{f}") }
        },
    }
}

fn reg(name: &str) -> u32 {
    let w = wide(name);
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

fn open_retry(owner: Option<HWND>) -> bool {
    for _ in 0..50 {
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn enum_formats() -> Vec<u32> {
    let mut v = vec![];
    let mut f = 0u32;
    loop {
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            break;
        }
        v.push(f);
    }
    v
}

/// 取り出した DIB/DIBV5 の見出しの要点
fn describe_dib(f: u32) -> String {
    unsafe {
        let h = match GetClipboardData(f) {
            Ok(h) => h,
            Err(e) => return format!("GetClipboardData err {:?}", e.code()),
        };
        let g = HGLOBAL(h.0);
        let sz = GlobalSize(g);
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return "lock failed".into();
        }
        let hs = *(p as *const u32);
        let bih = &*(p as *const BITMAPINFOHEADER);
        let mut s = format!("size={sz} hdr={hs} {}x{} bpp={} comp={} xppm={}", bih.biWidth, bih.biHeight, bih.biBitCount, bih.biCompression, bih.biXPelsPerMeter);
        if hs >= std::mem::size_of::<BITMAPV5HEADER>() as u32 {
            let v5 = &*(p as *const BITMAPV5HEADER);
            s += &format!(" alphaMask={:08X} cs={:08X}", v5.bV5AlphaMask, v5.bV5CSType);
        }
        // 右上（透過の部分）の画素のアルファ。下から上なので最初の行が一番下
        let off = hs as usize + if bih.biCompression == 3 && hs == 40 { 12 } else { 0 };
        let w = bih.biWidth as usize;
        let hh = bih.biHeight.unsigned_abs() as usize;
        if bih.biBitCount == 32 && sz >= off + w * hh * 4 {
            let top_row = if bih.biHeight > 0 { hh - 1 } else { 0 };
            let px = p.add(off + (top_row * w + (w - 2)) * 4);
            s += &format!(" px(topright)=BGRA({},{},{},{})", *px, *px.add(1), *px.add(2), *px.add(3));
        }
        let _ = GlobalUnlock(g);
        s
    }
}

// ---------------------------------------------------------------- 試験

fn t_f13(owner: HWND) {
    let f = "g2c-f13.tsv";
    log(f, &format!("case\tresult\t({})", local_now()));
    unsafe {
        // 所有者なし（OpenClipboard(NULL)）
        let ok = OpenClipboard(None).is_ok();
        let e = EmptyClipboard();
        let h = hglobal_from(&wbytes("g2c"));
        let r = SetClipboardData(CF_UNICODETEXT_, Some(h));
        let le = GetLastError();
        log(f, &format!("OpenClipboard(NULL)\topen={ok} empty={:?} SetClipboardData={} lasterr={:?}", e.is_ok(), r.is_ok(), le));
        let _ = CloseClipboard();
        let avail = IsClipboardFormatAvailable(CF_UNICODETEXT_).is_ok();
        log(f, &format!("after close (NULL owner)\tCF_UNICODETEXT available={avail}"));
        // 所有者あり
        let ok = OpenClipboard(Some(owner)).is_ok();
        let _ = EmptyClipboard();
        let h = hglobal_from(&wbytes("g2c"));
        let r = SetClipboardData(CF_UNICODETEXT_, Some(h));
        log(f, &format!("OpenClipboard(owner)\topen={ok} SetClipboardData={}", r.is_ok()));
        let _ = CloseClipboard();
        let avail = IsClipboardFormatAvailable(CF_UNICODETEXT_).is_ok();
        let own = GetClipboardOwner().map(|h| h == owner).unwrap_or(false);
        log(f, &format!("after close (owner)\tCF_UNICODETEXT available={avail} owner_is_ours={own}"));
    }
}

fn t_formats(owner: HWND) {
    let f = "g2c-formats.tsv";
    log(f, &format!("combo\tset_ms\tformats_after_close(in enum order)\tread CF_DIB\tread CF_DIBV5\tread PNG\t({})", local_now()));
    let (w, h) = (800u32, 600u32);
    let rgba = synth_rgba(w, h);
    let png = png_bytes(&rgba, w, h, png::Compression::Fast);
    let v5 = dibv5_bytes(&rgba, w, h);
    let dib = dib_bytes(&rgba, w, h);
    let cf_png = reg("PNG");
    let ex_mon = reg("ExcludeClipboardContentFromMonitorProcessing");
    let can_hist = reg("CanIncludeInClipboardHistory");
    let can_cloud = reg("CanUploadToCloudClipboard");
    let combos: Vec<(&str, Vec<u32>, bool)> = vec![
        ("PNG only", vec![cf_png], false),
        ("CF_DIBV5 only", vec![CF_DIBV5_], false),
        ("CF_DIB only", vec![CF_DIB_], false),
        ("PNG,CF_DIBV5,CF_DIB", vec![cf_png, CF_DIBV5_, CF_DIB_], false),
        ("CF_DIBV5,PNG,CF_DIB", vec![CF_DIBV5_, cf_png, CF_DIB_], false),
        ("CF_DIB,CF_DIBV5,PNG", vec![CF_DIB_, CF_DIBV5_, cf_png], false),
        ("PNG,CF_DIBV5 + exclusion formats", vec![cf_png, CF_DIBV5_], true),
    ];
    for (name, list, excl) in combos {
        unsafe {
            assert!(open_retry(Some(owner)));
            let t0 = Instant::now();
            let _ = EmptyClipboard();
            for &cf in &list {
                let data: &[u8] = if cf == cf_png {
                    &png
                } else if cf == CF_DIBV5_ {
                    &v5
                } else {
                    &dib
                };
                let r = SetClipboardData(cf, Some(hglobal_from(data)));
                if r.is_err() {
                    log(f, &format!("{name}: SetClipboardData({}) failed {:?}", fmt_name(cf), r.err()));
                }
            }
            if excl {
                let _ = SetClipboardData(can_hist, Some(dword_global(0)));
                let _ = SetClipboardData(can_cloud, Some(dword_global(0)));
                let _ = SetClipboardData(ex_mon, Some(dword_global(0)));
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let _ = CloseClipboard();
            assert!(open_retry(Some(owner)));
            let fm: Vec<String> = enum_formats().into_iter().map(fmt_name).collect();
            let r_dib = if IsClipboardFormatAvailable(CF_DIB_).is_ok() { describe_dib(CF_DIB_) } else { "n/a".into() };
            let r_v5 = if IsClipboardFormatAvailable(CF_DIBV5_).is_ok() { describe_dib(CF_DIBV5_) } else { "n/a".into() };
            let r_png = if IsClipboardFormatAvailable(cf_png).is_ok() {
                match GetClipboardData(cf_png) {
                    Ok(hh) => format!("size={}", GlobalSize(HGLOBAL(hh.0))),
                    Err(e) => format!("err {:?}", e.code()),
                }
            } else {
                "n/a".into()
            };
            let _ = CloseClipboard();
            log(f, &format!("{name}\t{ms:.2}\t{}\t{r_dib}\t{r_v5}\t{r_png}", fm.join(",")));
        }
    }
    log(f, &format!("# sizes: PNG(Fast)={} bytes, DIBV5={} bytes, DIB={} bytes (800x600, 半分透過)", png.len(), v5.len(), dib.len()));
}

fn t_png_speed() {
    let f = "g2c-png-speed.tsv";
    log(f, &format!("image\tcompression\tencode_ms(median of 5)\tbytes\t({})", local_now()));
    for (label, w, h) in [("4K 3840x2160", 3840u32, 2160u32), ("FHD 1920x1080", 1920, 1080)] {
        let rgba = synth_rgba(w, h);
        for (cn, c) in [("Fastest", png::Compression::Fastest), ("Fast", png::Compression::Fast), ("Balanced", png::Compression::Balanced)] {
            let mut ts = vec![];
            let mut n = 0;
            for _ in 0..5 {
                let t0 = Instant::now();
                let b = png_bytes(&rgba, w, h, c);
                ts.push(t0.elapsed().as_secs_f64() * 1000.0);
                n = b.len();
            }
            let (m, _, _, _) = stats(&ts);
            log(f, &format!("{label}\t{cn}\t{m:.1}\t{n}"));
        }
    }
}

fn t_huge(owner: HWND) {
    let f = "g2c-huge.tsv";
    log(f, &format!("step\tvalue\t({})", local_now()));
    let (w, h) = (4000u32, 20000u32);
    let m0 = private_bytes();
    let t0 = Instant::now();
    let rgba = synth_rgba(w, h);
    log(f, &format!("synth rgba ms\t{:.0}", t0.elapsed().as_secs_f64() * 1000.0));
    let t0 = Instant::now();
    let png = png_bytes(&rgba, w, h, png::Compression::Fast);
    log(f, &format!("png(Fast) encode ms\t{:.0}\tbytes={}", t0.elapsed().as_secs_f64() * 1000.0, png.len()));
    let t0 = Instant::now();
    let v5 = dibv5_bytes(&rgba, w, h);
    log(f, &format!("dibv5 build ms\t{:.0}\tbytes={}", t0.elapsed().as_secs_f64() * 1000.0, v5.len()));
    let cf_png = reg("PNG");
    unsafe {
        assert!(open_retry(Some(owner)));
        let t0 = Instant::now();
        let _ = EmptyClipboard();
        let r1 = SetClipboardData(cf_png, Some(hglobal_from(&png))).is_ok();
        let r2 = SetClipboardData(CF_DIBV5_, Some(hglobal_from(&v5))).is_ok();
        let _ = CloseClipboard();
        log(f, &format!("set PNG+DIBV5 ms\t{:.0}\tpng_ok={r1} dibv5_ok={r2}", t0.elapsed().as_secs_f64() * 1000.0));
        assert!(open_retry(Some(owner)));
        let t0 = Instant::now();
        let d = describe_dib(CF_DIB_);
        log(f, &format!("read synthesized CF_DIB ms\t{:.0}\t{d}", t0.elapsed().as_secs_f64() * 1000.0));
        let t0 = Instant::now();
        let b = GetClipboardData(CF_BITMAP_).is_ok();
        log(f, &format!("read synthesized CF_BITMAP ms\t{:.0}\tok={b}", t0.elapsed().as_secs_f64() * 1000.0));
        let _ = CloseClipboard();
        log(f, &format!("peak private MiB (process)\t{:.0}\tbefore={:.0}", peak_private_bytes() as f64 / 1048576.0, m0 as f64 / 1048576.0));
        assert!(open_retry(Some(owner)));
        let _ = EmptyClipboard();
        let _ = CloseClipboard();
    }
}

/// 所有者と再試行の置き場の比較（F13 の (1)(2)）。別スレッドがクリップボードを 500 ms 握っている間に書き込む。
fn t_contention(desk: HDESK) {
    let f = "g2c-contention.tsv";
    log(f, &format!("variant\tfirst_open_fail_us\tattempts\ttime_to_success_ms\tui_max_gap_ms\t({})", local_now()));
    for variant in ["(1) UI thread owner + UI timer retry", "(2) worker thread owner + sleep retry"] {
        let hold = Arc::new(AtomicBool::new(false));
        let h2 = hold.clone();
        let deskv = desk.0 as isize;
        let holder = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(deskv as *mut c_void)).unwrap();
            let hw = hidden_window();
            assert!(OpenClipboard(Some(hw)).is_ok());
            h2.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(500));
            let _ = CloseClipboard();
            let _ = DestroyWindow(hw);
        });
        while !hold.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let t_start = Instant::now();
        if variant.starts_with("(1)") {
            // UI スレッド（このスレッド）：所有者の窓、単発タイマーで 30 ms ごとに再試行。メッセージループの間隔を測る
            unsafe {
                let owner = hidden_window();
                let mut attempts = 0;
                let t0 = Instant::now();
                let first_ok = OpenClipboard(Some(owner)).is_ok();
                let first_us = t0.elapsed().as_secs_f64() * 1e6;
                attempts += 1;
                let mut done = first_ok;
                let mut last = Instant::now();
                let mut max_gap = 0.0f64;
                let _ = SetTimer(Some(owner), 1, 30, None);
                let _ = SetTimer(Some(owner), 2, 5, None); // UI の応答性の目安（5 ms ごとに来るはず）
                let mut msg = MSG::default();
                while !done {
                    let r = GetMessageW(&mut msg, None, 0, 0);
                    if r.0 <= 0 {
                        break;
                    }
                    let now = Instant::now();
                    max_gap = max_gap.max(now.duration_since(last).as_secs_f64() * 1000.0);
                    last = now;
                    if msg.message == WM_TIMER && msg.wParam.0 == 1 {
                        attempts += 1;
                        if OpenClipboard(Some(owner)).is_ok() {
                            done = true;
                        }
                    }
                }
                let _ = KillTimer(Some(owner), 1);
                let _ = KillTimer(Some(owner), 2);
                let _ = EmptyClipboard();
                let _ = SetClipboardData(CF_UNICODETEXT_, Some(hglobal_from(&wbytes("v1"))));
                let _ = CloseClipboard();
                let _ = DestroyWindow(owner);
                log(f, &format!("{variant}\t{first_us:.0}\t{attempts}\t{:.0}\t{max_gap:.1}", t_start.elapsed().as_secs_f64() * 1000.0));
            }
        } else {
            let deskw = desk.0 as isize;
            let res = std::thread::spawn(move || unsafe {
                SetThreadDesktop(HDESK(deskw as *mut c_void)).unwrap();
                let owner = hidden_window();
                let t0 = Instant::now();
                let mut ok = OpenClipboard(Some(owner)).is_ok();
                let first_us = t0.elapsed().as_secs_f64() * 1e6;
                let mut attempts = 1;
                while !ok {
                    std::thread::sleep(Duration::from_millis(30));
                    attempts += 1;
                    ok = OpenClipboard(Some(owner)).is_ok();
                }
                let _ = EmptyClipboard();
                let _ = SetClipboardData(CF_UNICODETEXT_, Some(hglobal_from(&wbytes("v2"))));
                let _ = CloseClipboard();
                let _ = DestroyWindow(owner);
                (first_us, attempts)
            })
            .join()
            .unwrap();
            log(f, &format!("{variant}\t{:.0}\t{}\t{:.0}\t(UI thread not involved)", res.0, res.1, t_start.elapsed().as_secs_f64() * 1000.0));
        }
        holder.join().unwrap();
    }
}

/// キュー貼りの代わりの試験（クリップボードの層だけ）：10 枚以上を短い間隔で書き換え、別スレッドの読み手が
/// WM_CLIPBOARDUPDATE を受けるたびに読む。抜け・重複・順の入れ違いがないか。貼り付けの入力（SendInput）と貼り付け先は含まない。
fn t_rapid(desk: HDESK) {
    let f = "g2c-rapid.tsv";
    log(f, &format!("interval_ms\tn_written\tseen_sequence\tmissing\tdup_or_out_of_order\t({})", local_now()));
    let cf_idx = reg("Kakitashi.G2c.Index");
    let cf_png = reg("PNG");
    let (w, h) = (1280u32, 720u32);
    let rgba = synth_rgba(w, h);
    let png = png_bytes(&rgba, w, h, png::Compression::Fast);
    let v5 = dibv5_bytes(&rgba, w, h);
    for interval in [200u64, 50, 10, 0] {
        let seen = Arc::new(Mutex::new(Vec::<u32>::new()));
        let s2 = seen.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let st2 = stop.clone();
        let ready = Arc::new(AtomicBool::new(false));
        let r2 = ready.clone();
        let deskv = desk.0 as isize;
        let reader = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(deskv as *mut c_void)).unwrap();
            let hw = hidden_window();
            AddClipboardFormatListener(hw).unwrap();
            let s3 = s2.clone();
            LISTEN_HOOK.with(|f| {
                *f.borrow_mut() = Some(Box::new(move |h: HWND| {
                    if open_retry(Some(h)) {
                        if let Ok(hh) = GetClipboardData(cf_idx) {
                            let p = GlobalLock(HGLOBAL(hh.0)) as *const u32;
                            if !p.is_null() {
                                s3.lock().unwrap().push(*p);
                                let _ = GlobalUnlock(HGLOBAL(hh.0));
                            }
                        }
                        let _ = CloseClipboard();
                    }
                }));
            });
            r2.store(true, Ordering::SeqCst);
            let mut msg = MSG::default();
            while !st2.load(Ordering::SeqCst) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = RemoveClipboardFormatListener(hw);
            let _ = DestroyWindow(hw);
        });
        while !ready.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let owner = hidden_window();
        let n = 12u32;
        for i in 1..=n {
            unsafe {
                if !open_retry(Some(owner)) {
                    log(f, &format!("open failed at {i}"));
                    continue;
                }
                let _ = EmptyClipboard();
                let _ = SetClipboardData(cf_png, Some(hglobal_from(&png)));
                let _ = SetClipboardData(CF_DIBV5_, Some(hglobal_from(&v5)));
                let _ = SetClipboardData(cf_idx, Some(dword_global(i)));
                let _ = CloseClipboard();
            }
            std::thread::sleep(Duration::from_millis(interval));
        }
        std::thread::sleep(Duration::from_millis(500));
        stop.store(true, Ordering::SeqCst);
        reader.join().unwrap();
        unsafe {
            let _ = DestroyWindow(owner);
        }
        let s = seen.lock().unwrap().clone();
        let missing: Vec<u32> = (1..=n).filter(|i| !s.contains(i)).collect();
        let bad = s.windows(2).filter(|p| p[1] <= p[0]).count();
        log(f, &format!("{interval}\t{n}\t{:?}\t{:?}\t{bad}", s, missing));
    }
}

fn t_arboard() {
    let f = "g2c-arboard.tsv";
    log(f, &format!("case\tresult\tformats_after(in enum order)\t({})", local_now()));
    use arboard::SetExtWindows;
    let (w, h) = (800usize, 600usize);
    let rgba = synth_rgba(w as u32, h as u32);
    for excl in [false, true] {
        let mut cb = arboard::Clipboard::new().unwrap();
        let img = arboard::ImageData { width: w, height: h, bytes: std::borrow::Cow::Borrowed(&rgba) };
        let t0 = Instant::now();
        let r = if excl { cb.set().exclude_from_history().exclude_from_cloud().exclude_from_monitoring().image(img) } else { cb.set_image(img) };
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        drop(cb);
        let fm = unsafe {
            if open_retry(None) {
                let v: Vec<String> = enum_formats().into_iter().map(fmt_name).collect();
                let own = GetClipboardOwner().map(|o| !o.is_invalid()).unwrap_or(false);
                let _ = CloseClipboard();
                format!("{} | owner_window_present={own}", v.join(","))
            } else {
                "open failed".into()
            }
        };
        log(f, &format!("arboard set_image{}\t{:?} ({ms:.1} ms)\t{fm}", if excl { " + exclude_from_history/cloud/monitoring" } else { "" }, r.is_ok()));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s.as_str()) != Some("all") {
        eprintln!("usage: g2c-clipboard all <outdir>");
        return;
    }
    let out = PathBuf::from(&a[2]);
    for fname in ["g2c-isolation.tsv", "g2c-f13.tsv", "g2c-formats.tsv", "g2c-png-speed.tsv", "g2c-huge.tsv", "g2c-contention.tsv", "g2c-rapid.tsv", "g2c-arboard.tsv"] {
        let _ = std::fs::remove_file(out.join(fname));
    }
    *OUT.lock().unwrap() = Some(out.clone());
    // WinSta0（本人の対話デスクトップ）のクリップボードの通し番号。変わっていなければ、本人のクリップボードに触れていない
    let seq0 = unsafe { GetClipboardSequenceNumber() };
    let st = enter_private_station();
    let seq_private = unsafe { GetClipboardSequenceNumber() };
    log("g2c-isolation.tsv", &format!("start\t{}\tWinSta0 seq={seq0}\tprivate station seq={seq_private}", local_now()));
    wnd_class();
    let owner = hidden_window();
    t_f13(owner);
    t_formats(owner);
    t_png_speed();
    t_huge(owner);
    t_contention(st.desk);
    t_rapid(st.desk);
    t_arboard();
    let seq_private_end = unsafe { GetClipboardSequenceNumber() };
    unsafe {
        let _ = DestroyWindow(owner);
        SetProcessWindowStation(st.orig).unwrap();
    }
    let seq1 = unsafe { GetClipboardSequenceNumber() };
    log(
        "g2c-isolation.tsv",
        &format!("end\t{}\tWinSta0 seq={seq1} (start {seq0}, unchanged={})\tprivate station seq at end={seq_private_end}", local_now(), seq0 == seq1),
    );
    let _ = Path::new("");
}
