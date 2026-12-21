//! G2 試作の共通部品：時刻、プロセスのメモリ、PNG 書き出し、環境の記録、統計。
//! 出典：Microsoft の公式ドキュメント（GetProcessMemoryInfo、GetLocalTime、SetProcessDpiAwarenessContext、
//! EnumDisplayMonitors、GetDpiForMonitor）と png クレートの公開 API（区分 I）。

use std::fs;
use std::io::Write;
use std::path::Path;

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::core::BOOL;

/// プロセスを Per-Monitor-Aware V2 にする（物理 px で扱うため）。
pub fn set_pmv2() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Private Bytes（PROCESS_MEMORY_COUNTERS_EX.PrivateUsage）。
pub fn private_bytes() -> u64 {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb);
        c.PrivateUsage as u64
    }
}

/// Working Set（WorkingSetSize）。メモリ写像のファイルも含む。
pub fn working_set() -> u64 {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb);
        c.WorkingSetSize as u64
    }
}

/// ピーク時の Private Bytes に近い値（PeakPagefileUsage。Private の最大値の目安）。
pub fn peak_private_bytes() -> u64 {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb);
        c.PeakPagefileUsage as u64
    }
}

/// 現地時刻（この PC は JST）を ISO 風の文字列で。
pub fn local_now() -> String {
    unsafe {
        let t = GetLocalTime();
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}+09:00",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        )
    }
}

/// RGBA8（非乗算）を PNG で書く。
pub fn write_png_rgba(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let f = fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(std::io::Error::other)?;
    wr.write_image_data(rgba).map_err(std::io::Error::other)?;
    Ok(())
}

/// BGRA（GDI の 32bpp DIB、上から下）を RGBA に並べ替え、アルファを 255 にする。
pub fn bgra_to_rgba_opaque(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len());
    for px in bgra.chunks_exact(4) {
        out.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    out
}

#[derive(Debug, Clone)]
pub struct MonitorDesc {
    pub name: String,
    pub rect: RECT,
    pub dpi: u32,
    pub primary: bool,
}

/// モニタの一覧（PMv2 にしてから呼ぶこと）。
pub fn monitors() -> Vec<MonitorDesc> {
    unsafe extern "system" fn cb(hm: HMONITOR, _hdc: HDC, _r: *mut RECT, lp: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(lp.0 as *mut Vec<MonitorDesc>);
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            let _ = GetMonitorInfoW(hm, &mut mi as *mut _ as *mut _);
            let mut dx = 0u32;
            let mut dy = 0u32;
            let _ = GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let n = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            v.push(MonitorDesc {
                name: String::from_utf16_lossy(&mi.szDevice[..n]),
                rect: mi.monitorInfo.rcMonitor,
                dpi: dx,
                primary: (mi.monitorInfo.dwFlags & 1) != 0,
            });
            BOOL(1)
        }
    }
    let mut v: Vec<MonitorDesc> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// 中央値・p95・最小・最大（ミリ秒など）。
pub fn stats(v: &[f64]) -> (f64, f64, f64, f64) {
    if v.is_empty() {
        return (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = if s.len() % 2 == 1 { s[s.len() / 2] } else { (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0 };
    let idx = ((s.len() as f64) * 0.95).ceil() as usize;
    let p95 = s[idx.saturating_sub(1).min(s.len() - 1)];
    (med, p95, s[0], s[s.len() - 1])
}

/// 結果のファイルへ1行追記する。
pub fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let mut f = fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{line}")
}

/// UTF-16 の文字列（NUL 終端）。
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
