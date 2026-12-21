//! G2(a) 全モニタ取得 → オーバーレイ表示（PLAN-v2 3.4 (a)）。
//!
//! このセッションで実行したのは、画面の中身を取らない部分だけ：
//!   devcost      … セッションごとに作り直す前提の、デバイスと取得の準備の費用（フレームは取らない。WGC は StartCapture しないので黄色枠も出ない）
//!   devcost-once … 同じものを新しいプロセスの1回目として（devcost-cold から呼ぶ）
//!   devcost-cold … devcost-once を別プロセスで 7 回
//!   env          … モニタ構成、ピークメモリの合格線の式の値、WGC の対応
//! 画面を取る測定（capture）は、PLAN-v2 17.2 により、本人と決めた時間帯に、合成のデスクトップを前面に出してから行う。
//! 誤って流さないよう、`capture` は `--consent-17-2` を付けないと動かない。**このセッションでは実行していない（コンパイルだけ）。**
//! 出典（区分 I）：Microsoft の公式ドキュメント（BitBlt・CreateDIBSection、Desktop Duplication API の IDXGIOutput1::DuplicateOutput・
//! AcquireNextFrame、D3D11CreateDevice、Windows.Graphics.Capture の GraphicsCaptureItem・Direct3D11CaptureFramePool・
//! IGraphicsCaptureItemInterop::CreateForMonitor・CreateDirect3D11DeviceFromDXGIDevice、DwmFlush）と xcap 0.9／0.10 の公開 API。

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use g2common::*;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, w};

#[derive(Clone, Copy)]
struct Mon {
    h: HMONITOR,
    r: RECT,
}

fn mons() -> Vec<Mon> {
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, r: *mut RECT, lp: LPARAM) -> BOOL {
        unsafe {
            (*(lp.0 as *mut Vec<Mon>)).push(Mon { h: hm, r: *r });
        }
        BOOL(1)
    }
    let mut v: Vec<Mon> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn d3d_device() -> (ID3D11Device, ID3D11DeviceContext) {
    unsafe {
        let mut dev = None;
        let mut ctx = None;
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .unwrap();
        (dev.unwrap(), ctx.unwrap())
    }
}

fn dxgi_outputs(dev: &ID3D11Device) -> Vec<IDXGIOutput1> {
    unsafe {
        let dxdev: IDXGIDevice = dev.cast().unwrap();
        let ad = dxdev.GetAdapter().unwrap();
        let mut v = vec![];
        let mut i = 0;
        while let Ok(o) = ad.EnumOutputs(i) {
            v.push(o.cast::<IDXGIOutput1>().unwrap());
            i += 1;
        }
        v
    }
}

fn winrt_device(dev: &ID3D11Device) -> IDirect3DDevice {
    unsafe {
        let dxdev: IDXGIDevice = dev.cast().unwrap();
        CreateDirect3D11DeviceFromDXGIDevice(&dxdev).unwrap().cast().unwrap()
    }
}

fn wgc_item(m: HMONITOR) -> GraphicsCaptureItem {
    unsafe {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().unwrap();
        interop.CreateForMonitor(m).unwrap()
    }
}

/// 準備の費用を1回測る（フレームは取らない）。戻り値：(ms, private の増分 MiB)
fn setup_once(kind: &str) -> (f64, f64) {
    let ms0 = private_bytes();
    let t0 = Instant::now();
    match kind {
        "gdi-alloc" => unsafe {
            // 全モニタ分の DIB を作るだけ（BitBlt はしない）
            let ms = mons();
            let mut keep = vec![];
            let sdc = GetDC(None);
            for m in &ms {
                let w = m.r.right - m.r.left;
                let h = m.r.bottom - m.r.top;
                let dc = CreateCompatibleDC(Some(sdc));
                let mut bi = BITMAPINFO::default();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w;
                bi.bmiHeader.biHeight = -h;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                let mut bits: *mut c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                keep.push((dc, bmp));
            }
            let dt = t0.elapsed().as_secs_f64() * 1000.0;
            let dm = (private_bytes() as f64 - ms0 as f64) / 1048576.0;
            for (dc, bmp) in keep {
                let _ = DeleteObject(bmp.into());
                let _ = DeleteDC(dc);
            }
            ReleaseDC(None, sdc);
            return (dt, dm);
        },
        "d3d11-device" => {
            let _d = d3d_device();
        }
        "dxgi-dup" => {
            let (d, _c) = d3d_device();
            let outs = dxgi_outputs(&d);
            let mut dups = vec![];
            for o in &outs {
                dups.push(unsafe { o.DuplicateOutput(&d) });
            }
            let ok = dups.iter().filter(|r| r.is_ok()).count();
            if ok != outs.len() {
                eprintln!("DuplicateOutput ok {ok}/{}", outs.len());
            }
        }
        "wgc-setup" => {
            let (d, _c) = d3d_device();
            let wd = winrt_device(&d);
            let mut pools = vec![];
            for m in mons() {
                let item = wgc_item(m.h);
                let sz = item.Size().unwrap();
                let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&wd, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, sz).unwrap();
                // CreateCaptureSession までは作るが StartCapture はしない（取得も黄色枠も起きない）
                let sess = pool.CreateCaptureSession(&item).unwrap();
                pools.push((item, pool, sess));
            }
            for (_, p, s) in pools {
                let _ = s.Close();
                let _ = p.Close();
            }
        }
        "xcap10-enum" => {
            let v = xcap::Monitor::all().unwrap();
            assert!(!v.is_empty());
        }
        "xcap09-enum" => {
            let v = xcap09::Monitor::all().unwrap();
            assert!(!v.is_empty());
        }
        _ => panic!("kind"),
    }
    let dt = t0.elapsed().as_secs_f64() * 1000.0;
    let dm = (private_bytes() as f64 - ms0 as f64) / 1048576.0;
    (dt, dm)
}

const KINDS: [&str; 6] = ["gdi-alloc", "d3d11-device", "dxgi-dup", "wgc-setup", "xcap10-enum", "xcap09-enum"];

fn cmd_devcost(out: &Path) {
    set_pmv2();
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let f = out.join("g2a-devcost-warm.tsv");
    let _ = std::fs::remove_file(&f);
    append_line(&f, &format!("kind\tn\tmedian_ms\tp95_ms\tmin_ms\tmax_ms\tprivate_delta_MiB(median)\t({})", local_now())).unwrap();
    for k in KINDS {
        let mut ts = vec![];
        let mut ms = vec![];
        for _ in 0..20 {
            let (t, m) = setup_once(k);
            ts.push(t);
            ms.push(m);
        }
        let (a, b, c, d) = stats(&ts);
        let (mm, _, _, _) = stats(&ms);
        append_line(&f, &format!("{k}\t20\t{a:.2}\t{b:.2}\t{c:.2}\t{d:.2}\t{mm:.2}")).unwrap();
    }
    print!("{}", std::fs::read_to_string(&f).unwrap());
}

fn cmd_devcost_cold(out: &Path) {
    let exe = std::env::current_exe().unwrap();
    let f = out.join("g2a-devcost-cold.tsv");
    let _ = std::fs::remove_file(&f);
    append_line(&f, &format!("kind\trun\tms(first in fresh process)\tprivate_delta_MiB\t({})", local_now())).unwrap();
    for k in KINDS {
        let mut ts = vec![];
        for run in 0..7 {
            let o = std::process::Command::new(&exe).args(["devcost-once", k]).output().unwrap();
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let p: Vec<&str> = s.split('\t').collect();
            if p.len() == 2 {
                ts.push(p[0].parse::<f64>().unwrap());
            }
            append_line(&f, &format!("{k}\t{run}\t{s}")).unwrap();
        }
        let (a, b, _, _) = stats(&ts);
        append_line(&f, &format!("# {k}\tmedian_ms={a:.2}\tp95_ms={b:.2}")).unwrap();
    }
    print!("{}", std::fs::read_to_string(&f).unwrap());
}

fn cmd_env(out: &Path) {
    set_pmv2();
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let f = out.join("g2a-env.tsv");
    let _ = std::fs::remove_file(&f);
    append_line(&f, &format!("# {}", local_now())).unwrap();
    let ms = monitors();
    let mut px: u64 = 0;
    for m in &ms {
        let w = (m.rect.right - m.rect.left) as u64;
        let h = (m.rect.bottom - m.rect.top) as u64;
        px += w * h;
        append_line(&f, &format!("monitor\t{}\tprimary={}\trect=({},{})-({},{})\tdpi={} ({}%)", m.name, m.primary, m.rect.left, m.rect.top, m.rect.right, m.rect.bottom, m.dpi, m.dpi * 100 / 96)).unwrap();
    }
    let limit = px * 4 * 3 + 50 * 1024 * 1024;
    append_line(&f, &format!("total_pixels\t{px}")).unwrap();
    append_line(&f, &format!("peak_memory_pass_line(px*4*3+50MiB)\t{} bytes = {:.1} MiB", limit, limit as f64 / 1048576.0)).unwrap();
    append_line(&f, &format!("peak_memory_floor(x1.5)\t{:.1} MiB", limit as f64 * 1.5 / 1048576.0)).unwrap();
    append_line(&f, &format!("GraphicsCaptureSession::IsSupported\t{:?}", GraphicsCaptureSession::IsSupported())).unwrap();
    let (d, _) = d3d_device();
    for (i, o) in dxgi_outputs(&d).iter().enumerate() {
        let desc = unsafe { o.GetDesc().unwrap() };
        let n = desc.DeviceName.iter().position(|&c| c == 0).unwrap_or(32);
        append_line(&f, &format!("dxgi_output\t{i}\t{}\tattached={}", String::from_utf16_lossy(&desc.DeviceName[..n]), desc.AttachedToDesktop.as_bool())).unwrap();
    }
    print!("{}", std::fs::read_to_string(&f).unwrap());
}

// ---------------------------------------------------------------- 画面を取る測定（このセッションでは未実行）

struct Frame {
    mon: Mon,
    w: i32,
    h: i32,
    bgra: Vec<u8>,
}

fn cap_gdi(ms: &[Mon]) -> Vec<Frame> {
    unsafe {
        let sdc = GetDC(None);
        let mut v = vec![];
        for m in ms {
            let w = m.r.right - m.r.left;
            let h = m.r.bottom - m.r.top;
            let dc = CreateCompatibleDC(Some(sdc));
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, bmp.into());
            let _ = BitBlt(dc, 0, 0, w, h, Some(sdc), m.r.left, m.r.top, SRCCOPY | CAPTUREBLT);
            let _ = GdiFlush();
            let bgra = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            v.push(Frame { mon: *m, w, h, bgra });
        }
        ReleaseDC(None, sdc);
        v
    }
}

fn read_texture(d: &ID3D11Device, c: &ID3D11DeviceContext, tex: &ID3D11Texture2D) -> (i32, i32, Vec<u8>) {
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.MiscFlags = 0;
        let mut st = None;
        d.CreateTexture2D(&desc, None, Some(&mut st)).unwrap();
        let st = st.unwrap();
        c.CopyResource(&st, tex);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        c.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
        let (w, h) = (desc.Width as i32, desc.Height as i32);
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            std::ptr::copy_nonoverlapping((map.pData as *const u8).add((y as u32 * map.RowPitch) as usize), out.as_mut_ptr().add((y * w * 4) as usize), (w * 4) as usize);
        }
        c.Unmap(&st, 0);
        (w, h, out)
    }
}

fn cap_dxgi(ms: &[Mon]) -> Vec<Frame> {
    let (d, c) = d3d_device(); // セッションごとに作り直す（計画どおり、作り直しの費用を含めて測る）
    let outs = dxgi_outputs(&d);
    let mut v = vec![];
    for o in outs {
        unsafe {
            let desc = o.GetDesc().unwrap();
            let m = ms.iter().find(|m| m.h == desc.Monitor).copied().unwrap_or(ms[0]);
            let dup = o.DuplicateOutput(&d).unwrap();
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            // 最初のフレームは変化が無いと来ないことがあるので、短い待ちで数回
            for _ in 0..10 {
                if dup.AcquireNextFrame(100, &mut info, &mut res).is_ok() && info.LastPresentTime != 0 {
                    break;
                }
                if res.is_some() {
                    let _ = dup.ReleaseFrame();
                    res = None;
                }
            }
            if let Some(r) = res {
                let tex: ID3D11Texture2D = r.cast().unwrap();
                let (w, h, bgra) = read_texture(&d, &c, &tex);
                let _ = dup.ReleaseFrame();
                v.push(Frame { mon: m, w, h, bgra });
            }
        }
    }
    v
}

fn cap_wgc(ms: &[Mon]) -> Vec<Frame> {
    let (d, c) = d3d_device();
    let wd = winrt_device(&d);
    let mut v = vec![];
    for m in ms {
        let item = wgc_item(m.h);
        let sz = item.Size().unwrap();
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&wd, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, sz).unwrap();
        let sess = pool.CreateCaptureSession(&item).unwrap();
        let _ = sess.SetIsCursorCaptureEnabled(false);
        sess.StartCapture().unwrap();
        let t0 = Instant::now();
        let frame = loop {
            if let Ok(f) = pool.TryGetNextFrame() {
                break Some(f);
            }
            if t0.elapsed() > Duration::from_millis(1000) {
                break None;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        if let Some(f) = frame {
            let surf = f.Surface().unwrap();
            let acc: IDirect3DDxgiInterfaceAccess = surf.cast().unwrap();
            let tex: ID3D11Texture2D = unsafe { acc.GetInterface().unwrap() };
            let (w, h, bgra) = read_texture(&d, &c, &tex);
            v.push(Frame { mon: *m, w, h, bgra });
            let _ = f.Close();
        }
        let _ = sess.Close();
        let _ = pool.Close();
    }
    v
}

fn cap_xcap(ms: &[Mon], v09: bool) -> Vec<Frame> {
    let mut v = vec![];
    if v09 {
        for (i, mm) in xcap09::Monitor::all().unwrap().into_iter().enumerate() {
            let img = mm.capture_image().unwrap();
            let (w, h) = (img.width() as i32, img.height() as i32);
            let rgba = img.into_raw();
            v.push(Frame { mon: ms[i.min(ms.len() - 1)], w, h, bgra: rgba });
        }
    } else {
        for (i, mm) in xcap::Monitor::all().unwrap().into_iter().enumerate() {
            let img = mm.capture_image().unwrap();
            let (w, h) = (img.width() as i32, img.height() as i32);
            let rgba = img.into_raw();
            v.push(Frame { mon: ms[i.min(ms.len() - 1)], w, h, bgra: rgba });
        }
    }
    v
}

static mut OVERLAY_PAINTED: u32 = 0;

unsafe extern "system" fn overlay_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Frame;
            if !p.is_null() {
                let f = &*p;
                let mut bi = BITMAPINFO::default();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = f.w;
                bi.bmiHeader.biHeight = -f.h;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                let _ = SetDIBitsToDevice(dc, 0, 0, f.w as u32, f.h as u32, 0, 0, 0, f.h as u32, f.bgra.as_ptr() as *const c_void, &bi, DIB_RGB_COLORS);
            }
            let _ = EndPaint(h, &ps);
            OVERLAY_PAINTED += 1;
            return LRESULT(0);
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

/// 取得 → 暗幕の合成 → モニタごとの窓に表示し、全部の窓が描き終わるまで。
fn one_session(path: &str, ms: &[Mon]) -> (f64, u64) {
    let t0 = Instant::now();
    let mut frames = match path {
        "gdi" => cap_gdi(ms),
        "dxgi" => cap_dxgi(ms),
        "wgc" => cap_wgc(ms),
        "xcap10" => cap_xcap(ms, false),
        "xcap09" => cap_xcap(ms, true),
        _ => panic!(),
    };
    for f in frames.iter_mut() {
        for p in f.bgra.chunks_exact_mut(4) {
            p[0] /= 2;
            p[1] /= 2;
            p[2] /= 2;
        }
    }
    let mut wins = vec![];
    unsafe {
        OVERLAY_PAINTED = 0;
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        for f in &frames {
            let h = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("G2aOverlay"),
                w!("g2a"),
                WS_POPUP,
                f.mon.r.left,
                f.mon.r.top,
                f.mon.r.right - f.mon.r.left,
                f.mon.r.bottom - f.mon.r.top,
                None,
                None,
                Some(inst),
                None,
            )
            .unwrap();
            SetWindowLongPtrW(h, GWLP_USERDATA, f as *const Frame as isize);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            wins.push(h);
        }
        let mut msg = MSG::default();
        while OVERLAY_PAINTED < wins.len() as u32 {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            DispatchMessageW(&msg);
        }
        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
    }
    let dt = t0.elapsed().as_secs_f64() * 1000.0;
    let peak = private_bytes();
    unsafe {
        for h in wins {
            let _ = DestroyWindow(h);
        }
    }
    drop(frames);
    (dt, peak)
}

fn cmd_capture(out: &Path, consent: bool) {
    if !consent {
        eprintln!("capture は PLAN-v2 17.2 の了承（時間帯・告知・合成のデスクトップ）を得てから --consent-17-2 を付けて流す。");
        std::process::exit(2);
    }
    set_pmv2();
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let wc = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: inst, lpszClassName: w!("G2aOverlay"), ..Default::default() };
        RegisterClassW(&wc);
    }
    let ms = mons();
    let f = out.join("g2a-capture.tsv");
    append_line(&f, &format!("path\tn\tmedian_ms\tp95_ms\tpeak_private_MiB\tsettle_ms\t({})", local_now())).unwrap();
    for path in ["gdi", "dxgi", "wgc", "xcap10", "xcap09"] {
        let base = private_bytes();
        let mut ts = vec![];
        let mut peak = 0u64;
        for _ in 0..50 {
            if unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } as u16 & 0x8000 != 0 {
                eprintln!("Esc で中止");
                return;
            }
            let (t, p) = one_session(path, &ms);
            ts.push(t);
            peak = peak.max(p);
            std::thread::sleep(Duration::from_millis(300));
        }
        // 待機の水準へ戻るまで
        let t0 = Instant::now();
        while private_bytes() > base + 2 * 1024 * 1024 && t0.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let (a, b, _, _) = stats(&ts);
        append_line(&f, &format!("{path}\t50\t{a:.1}\t{b:.1}\t{:.1}\t{:.0}", peak as f64 / 1048576.0, t0.elapsed().as_secs_f64() * 1000.0)).unwrap();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(a.get(2).cloned().unwrap_or_else(|| "out".into()));
    match a.get(1).map(|s| s.as_str()) {
        Some("devcost") => cmd_devcost(&out),
        Some("devcost-cold") => cmd_devcost_cold(&out),
        Some("devcost-once") => {
            set_pmv2();
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let (t, m) = setup_once(&a[2]);
            println!("{t:.2}\t{m:.2}");
        }
        Some("env") => cmd_env(&out),
        Some("capture") => cmd_capture(&out, a.iter().any(|s| s == "--consent-17-2")),
        _ => eprintln!("usage: g2a-capture devcost|devcost-cold|env <outdir> | capture <outdir> --consent-17-2"),
    }
}
