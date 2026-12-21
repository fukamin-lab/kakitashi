//! G2(b) EDIT 入力と確定描画のずれ（PLAN-v2 3.4 (b)）。
//!
//! 窓は一度も表示しない（親を非表示のまま、EDIT の位置は EM_POSFROMCHAR、見た目は WM_PRINTCLIENT で取る。PLAN-v2 17.2「隠し起動」）。
//! 出典（区分 I）：Microsoft の公式ドキュメント（Edit Control の EM_POSFROMCHAR・EM_SETMARGINS・WM_PRINTCLIENT、
//! GDI の CreateFontW・GetTextExtentExPointW・ExtTextOutW・GetTextMetricsW、DirectWrite の CreateTextLayout・
//! CreateGdiCompatibleTextLayout・HitTestTextPosition・GetLineMetrics・SetLineSpacing、Direct2D の DC render target、
//! IMM の ImmAssociateContextEx・ImmGetContext）と cosmic-text 0.19 の公開 API。
//!
//! 使い方：
//!   g2b-text measure <outdir>     … ずれの全組み合わせ（TSV と要約）
//!   g2b-text samples <outdir>     … U1 用の見本画像（合成背景の上）と重ね合わせ画像
//!   g2b-text glyph <outdir>       … 代替フォントの字形（日本語か中国語か）の判定
//!   g2b-text init <method>        … 1回分の初期化時間とメモリ増分（別プロセスで呼ぶ）
//!   g2b-text initbench <outdir>   … init を方式ごとに別プロセスで 7 回ずつ
//!   g2b-text ime <outdir>         … IME の切り離し（入力コンテキストの関連付け）の機械確認

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Instant;

use cosmic_text::{Attrs, Buffer, Color as CtColor, Family, FontSystem, Hinting, Metrics, Shaping, SwashCache, Wrap};
use g2common::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

// ---------------------------------------------------------------- 試験条件

const FONTS: [&str; 3] = ["Yu Gothic UI", "Meiryo", "Segoe UI"];
const SIZES: [f64; 5] = [12.0, 16.0, 24.0, 36.0, 48.0]; // 論理 px（100% のとき）
const SCALES: [f64; 4] = [1.0, 1.25, 1.5, 2.0];
const ZOOMS: [f64; 3] = [0.5, 1.0, 2.0];

fn strings() -> Vec<(&'static str, &'static str)> {
    vec![
        ("ja", "今日の会議資料を確認してください。修正点は三つあります。直骨海"),
        ("en", "The quick brown fox jumps over 13 lazy dogs. 0123456789 WiMi"),
        ("mix", "Kakitashi の設定で PNG 形式を選び、Ctrl+V で貼り付ける（v1.2）。"),
        ("sym", "【注意】※「重要」→ ①②③ ±×÷ ≒≠ ～・… #$%&@ ¥€"),
        ("emoji", "確認OK 👍 完了 ✅ 注意 ⚠️ 🎉🙂 済"),
        ("multi", "一行目のテキスト\r\n二行目 second line 12345\r\n三行目：最後の行です。"),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Method {
    Gdi,
    Dw,
    DwGdiClassic,
    Ct,
    CtHint,
}
const METHODS: [Method; 5] = [Method::Gdi, Method::Dw, Method::DwGdiClassic, Method::Ct, Method::CtHint];
impl Method {
    fn name(self) -> &'static str {
        match self {
            Method::Gdi => "gdi",
            Method::Dw => "dwrite-natural",
            Method::DwGdiClassic => "dwrite-gdiclassic",
            Method::Ct => "cosmic-text",
            Method::CtHint => "cosmic-text-hinted",
        }
    }
}

/// 位置（文書 px、テキスト枠の左上を原点）。UTF-16 の添字ごと。
#[derive(Default, Debug, Clone)]
struct Pos {
    x: Vec<Option<f64>>, // 文字の先頭の x（CR/LF・下位サロゲートは None）
    line: Vec<usize>,
    baselines: Vec<f64>, // 行ごとのベースライン y
}

fn split_lines_u16(s: &str) -> (Vec<u16>, Vec<(usize, usize)>) {
    // 全体の UTF-16 と、行ごとの [start, end)（CRLF を除く）
    let u: Vec<u16> = s.encode_utf16().collect();
    let mut lines = Vec::new();
    let mut st = 0;
    let mut i = 0;
    while i < u.len() {
        if u[i] == 13 && i + 1 < u.len() && u[i + 1] == 10 {
            lines.push((st, i));
            i += 2;
            st = i;
        } else {
            i += 1;
        }
    }
    lines.push((st, u.len()));
    (u, lines)
}

fn is_low_surrogate(c: u16) -> bool {
    (0xDC00..0xE000).contains(&c)
}

// ---------------------------------------------------------------- 窓と EDIT（非表示）

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

struct Host {
    parent: HWND,
    edit: HWND,
}

impl Host {
    fn new() -> Host {
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: w!("G2bHost"), ..Default::default() };
            RegisterClassW(&wc);
            // WS_VISIBLE を付けない＝表示しない
            let parent = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("G2bHost"),
                w!("g2b"),
                WS_POPUP,
                0,
                0,
                6000,
                3000,
                None,
                None,
                Some(inst),
                None,
            )
            .unwrap();
            let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL | ES_LEFT) as u32);
            let edit = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), style, 0, 0, 6000, 3000, Some(parent), None, Some(inst), None)
                .unwrap();
            Host { parent, edit }
        }
    }

    fn set(&self, font: HFONT, text: &str) {
        unsafe {
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
            // EC_LEFTMARGIN|EC_RIGHTMARGIN, 余白 0
            SendMessageW(self.edit, EM_SETMARGINS, Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)), Some(LPARAM(0)));
            let wt = wide(text);
            let _ = SetWindowTextW(self.edit, PCWSTR(wt.as_ptr()));
        }
    }

    fn pos_from_char(&self, i: usize) -> (i32, i32) {
        unsafe {
            let r = SendMessageW(self.edit, EM_POSFROMCHAR, Some(WPARAM(i)), Some(LPARAM(0))).0 as u32;
            ((r & 0xFFFF) as u16 as i16 as i32, (r >> 16) as u16 as i16 as i32)
        }
    }
}

fn gdi_font(face: &str, px: i32) -> HFONT {
    unsafe {
        let f = wide(face);
        CreateFontW(
            -px,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(f.as_ptr()),
        )
    }
}

struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}
impl Dib {
    fn new(w: i32, h: i32) -> Dib {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, bmp.into());
            Dib { dc, bmp, old, bits: bits as *mut u8, w, h }
        }
    }
    fn px(&self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }
    fn fill_from_rgba(&self, rgba: &[u8]) {
        let p = self.px();
        for (d, s) in p.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
    }
    fn to_rgba(&self) -> Vec<u8> {
        unsafe { let _ = GdiFlush(); };
        bgra_to_rgba_opaque(self.px())
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn text_metrics(face: &str, px: i32) -> TEXTMETRICW {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = gdi_font(face, px);
        let old = SelectObject(dc, f.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
        tm
    }
}

// ---------------------------------------------------------------- EDIT の位置

fn edit_positions(host: &Host, face: &str, doc_px: f64, zoom: f64, text: &str) -> (Pos, i32) {
    let px = ((doc_px * zoom).round() as i32).max(1);
    let font = gdi_font(face, px);
    host.set(font, text);
    let tm = text_metrics(face, px);
    let (u, lines) = split_lines_u16(text);
    let (x0, y0) = host.pos_from_char(0);
    let mut pos = Pos { x: vec![None; u.len()], line: vec![0; u.len()], baselines: vec![] };
    for (li, &(s, e)) in lines.iter().enumerate() {
        let mut top = None;
        for i in s..e {
            pos.line[i] = li;
            if is_low_surrogate(u[i]) {
                continue;
            }
            let (x, y) = host.pos_from_char(i);
            if top.is_none() {
                top = Some(y);
            }
            pos.x[i] = Some((x - x0) as f64 / zoom);
        }
        let t = top.unwrap_or(0);
        pos.baselines.push(((t - y0) as f64 + tm.tmAscent as f64) / zoom);
    }
    unsafe {
        let _ = DeleteObject(font.into());
    }
    (pos, px)
}

// ---------------------------------------------------------------- GDI

fn gdi_positions(face: &str, doc_px: f64, text: &str) -> Pos {
    let px = doc_px.round() as i32;
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = gdi_font(face, px);
        let old = SelectObject(dc, f.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        let (u, lines) = split_lines_u16(text);
        let mut pos = Pos { x: vec![None; u.len()], line: vec![0; u.len()], baselines: vec![] };
        for (li, &(s, e)) in lines.iter().enumerate() {
            let seg = &u[s..e];
            let mut dx = vec![0i32; seg.len().max(1)];
            let mut fit = 0i32;
            let mut sz = SIZE::default();
            let _ = GetTextExtentExPointW(dc, PCWSTR(seg.as_ptr()), seg.len() as i32, i32::MAX, Some(&mut fit), Some(dx.as_mut_ptr()), &mut sz);
            for i in s..e {
                pos.line[i] = li;
                if is_low_surrogate(u[i]) {
                    continue;
                }
                let k = i - s;
                pos.x[i] = Some(if k == 0 { 0.0 } else { dx[k - 1] as f64 });
            }
            pos.baselines.push((li as i32 * tm.tmHeight + tm.tmAscent) as f64);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
        pos
    }
}

fn gdi_render(dib: &Dib, face: &str, px: i32, text: &str, x: i32, y: i32, color: COLORREF) {
    unsafe {
        let f = gdi_font(face, px);
        let old = SelectObject(dib.dc, f.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dib.dc, &mut tm);
        SetBkMode(dib.dc, TRANSPARENT);
        SetTextColor(dib.dc, color);
        let _ = SetTextAlign(dib.dc, TA_TOP | TA_LEFT);
        let (u, lines) = split_lines_u16(text);
        for (li, &(s, e)) in lines.iter().enumerate() {
            let seg = &u[s..e];
            let _ = ExtTextOutW(dib.dc, x, y + li as i32 * tm.tmHeight, ETO_OPTIONS(0), None, PCWSTR(seg.as_ptr()), seg.len() as u32, None);
        }
        let _ = GdiFlush();
        SelectObject(dib.dc, old);
        let _ = DeleteObject(f.into());
    }
}

// ---------------------------------------------------------------- DirectWrite

struct Dw {
    f: IDWriteFactory,
    d2d: ID2D1Factory,
}
impl Dw {
    fn new() -> Dw {
        unsafe {
            let f: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            Dw { f, d2d }
        }
    }
    fn layout(&self, face: &str, px: f64, text: &str, gdi_classic: bool) -> IDWriteTextLayout {
        unsafe {
            let fw = wide(face);
            let fmt = self
                .f
                .CreateTextFormat(
                    PCWSTR(fw.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px as f32,
                    w!("ja-JP"),
                )
                .unwrap();
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let u: Vec<u16> = text.encode_utf16().collect();
            if gdi_classic {
                // EDIT に合わせる案：GDI 互換の計測（GDI classic）＋行の高さを EDIT（tmHeight/tmAscent）にそろえる
                let tm = text_metrics(face, px.round() as i32);
                let _ = fmt.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, tm.tmHeight as f32, tm.tmAscent as f32);
                self.f.CreateGdiCompatibleTextLayout(&u, &fmt, 100000.0, 100000.0, 1.0, None, false).unwrap()
            } else {
                self.f.CreateTextLayout(&u, &fmt, 100000.0, 100000.0).unwrap()
            }
        }
    }
    fn positions(&self, face: &str, doc_px: f64, text: &str, gdi_classic: bool) -> Pos {
        let lay = self.layout(face, doc_px, text, gdi_classic);
        let (u, lines) = split_lines_u16(text);
        let mut pos = Pos { x: vec![None; u.len()], line: vec![0; u.len()], baselines: vec![] };
        unsafe {
            let mut n = 0u32;
            let _ = lay.GetLineMetrics(None, &mut n);
            let mut lm = vec![DWRITE_LINE_METRICS::default(); n as usize];
            let _ = lay.GetLineMetrics(Some(&mut lm), &mut n);
            let mut top = 0.0f64;
            for (li, &(s, e)) in lines.iter().enumerate() {
                let m = lm.get(li).copied().unwrap_or_default();
                pos.baselines.push(top + m.baseline as f64);
                top += m.height as f64;
                for i in s..e {
                    pos.line[i] = li;
                    if is_low_surrogate(u[i]) {
                        continue;
                    }
                    let mut x = 0f32;
                    let mut y = 0f32;
                    let mut ht = DWRITE_HIT_TEST_METRICS::default();
                    let _ = lay.HitTestTextPosition(i as u32, false, &mut x, &mut y, &mut ht);
                    pos.x[i] = Some(x as f64);
                }
            }
        }
        pos
    }
    fn render(&self, dib: &Dib, face: &str, px: f64, text: &str, x: f32, y: f32, rgb: (f32, f32, f32), gdi_classic: bool) {
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: if std::env::var("G2B_D2D_SW").is_ok() { D2D1_RENDER_TARGET_TYPE_SOFTWARE } else { D2D1_RENDER_TARGET_TYPE_DEFAULT },
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = self.d2d.CreateDCRenderTarget(&props).unwrap();
            let rc = RECT { left: 0, top: 0, right: dib.w, bottom: dib.h };
            rt.BindDC(dib.dc, &rc).unwrap();
            let lay = self.layout(face, px, text, gdi_classic);
            let col = D2D1_COLOR_F { r: rgb.0, g: rgb.1, b: rgb.2, a: 1.0 };
            let br = rt.CreateSolidColorBrush(&col, None).unwrap();
            rt.BeginDraw();
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            rt.DrawTextLayout(windows_numerics::Vector2 { x, y }, &lay, &br, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            let _ = rt.EndDraw(None, None);
        }
    }
}

// ---------------------------------------------------------------- cosmic-text

struct Ct {
    fs: FontSystem,
    cache: SwashCache,
}
impl Ct {
    fn new() -> Ct {
        Ct { fs: FontSystem::new(), cache: SwashCache::new() }
    }
    fn buffer(&mut self, face: &str, px: f64, text: &str, hint: bool) -> Buffer {
        let tm = text_metrics(face, px.round() as i32);
        // 行の高さは EDIT にそろえる（tmHeight）。cosmic-text は行の高さを呼び出し側が与える API のため。
        let mut b = Buffer::new(&mut self.fs, Metrics::new(px as f32, tm.tmHeight as f32));
        b.set_wrap(Wrap::None);
        b.set_size(None, None);
        b.set_hinting(if hint { Hinting::Enabled } else { Hinting::Disabled });
        let t = text.replace("\r\n", "\n");
        b.set_text(&t, &Attrs::new().family(Family::Name(face)), Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fs, false);
        b
    }
    fn positions(&mut self, face: &str, doc_px: f64, text: &str, hint: bool) -> (Pos, BTreeMap<String, usize>) {
        let b = self.buffer(face, doc_px, text, hint);
        let (u, lines) = split_lines_u16(text);
        let mut pos = Pos { x: vec![None; u.len()], line: vec![0; u.len()], baselines: vec![0.0; lines.len()] };
        let mut used: BTreeMap<String, usize> = BTreeMap::new();
        for run in b.layout_runs() {
            let li = run.line_i;
            pos.baselines[li] = run.line_y as f64;
            let (ls, _le) = lines[li];
            // UTF-8 のバイト位置 → UTF-16 の添字
            let line_str = run.text;
            let mut b2u = vec![0usize; line_str.len() + 1];
            let mut acc = 0usize;
            for (bi, ch) in line_str.char_indices() {
                b2u[bi] = acc;
                acc += ch.len_utf16();
            }
            b2u[line_str.len()] = acc;
            for g in run.glyphs.iter() {
                let ui = ls + b2u[g.start];
                if ui < u.len() && pos.x[ui].is_none() {
                    pos.x[ui] = Some(g.x as f64);
                }
                if let Some(face) = self.fs.db().face(g.font_id) {
                    let fam = face.families.first().map(|f| f.0.clone()).unwrap_or_default();
                    *used.entry(fam).or_default() += 1;
                }
            }
            for i in ls.._le {
                pos.line[i] = li;
            }
        }
        (pos, used)
    }
    fn render(&mut self, canvas: &mut [u8], cw: i32, ch: i32, face: &str, px: f64, text: &str, ox: i32, oy: i32, rgb: (u8, u8, u8), hint: bool) {
        let mut b = self.buffer(face, px, text, hint);
        let col = CtColor::rgb(rgb.0, rgb.1, rgb.2);
        b.draw(&mut self.fs, &mut self.cache, col, |x, y, w, h, c| {
            let a = c.a() as u32;
            if a == 0 {
                return;
            }
            for yy in y..y + h as i32 {
                for xx in x..x + w as i32 {
                    let px_ = xx + ox;
                    let py_ = yy + oy;
                    if px_ < 0 || py_ < 0 || px_ >= cw || py_ >= ch {
                        continue;
                    }
                    let o = ((py_ * cw + px_) * 4) as usize;
                    for k in 0..3 {
                        let s = [c.r(), c.g(), c.b()][k] as u32;
                        let d = canvas[o + k] as u32;
                        canvas[o + k] = ((s * a + d * (255 - a)) / 255) as u8;
                    }
                    canvas[o + 3] = 255;
                }
            }
        });
    }
}

// ---------------------------------------------------------------- 比較

#[derive(Default, Debug, Clone, Copy)]
struct Drift {
    line_start: f64, // (i) 各行の先頭の文字の x のずれの最大
    char_max: f64,   // (ii) 各文字の x のずれの最大
    baseline: f64,   // (iii-a) 各行のベースラインの y のずれの最大
    pitch: f64,      // (iii-b) 行送りのずれの最大
}

/// クラスタの内側にしか現れない文字（異体字セレクタ、ZWJ、結合文字）。位置が API ごとに定義の違う値になるので比べない。
fn is_cluster_internal(c: u16) -> bool {
    (0xFE00..=0xFE0F).contains(&c) || c == 0x200D || (0x0300..=0x036F).contains(&c) || (0x3099..=0x309A).contains(&c)
}

fn compare(edit: &Pos, r: &Pos, u: &[u16]) -> Drift {
    let mut d = Drift::default();
    let mut first_of_line: BTreeMap<usize, usize> = BTreeMap::new();
    for i in 0..edit.x.len() {
        if is_cluster_internal(u[i]) {
            continue;
        }
        if let (Some(a), Some(b)) = (edit.x[i], r.x.get(i).copied().flatten()) {
            let diff = (a - b).abs();
            d.char_max = d.char_max.max(diff);
            first_of_line.entry(edit.line[i]).or_insert(i);
        }
    }
    for (_, &i) in first_of_line.iter() {
        let diff = (edit.x[i].unwrap() - r.x[i].unwrap()).abs();
        d.line_start = d.line_start.max(diff);
    }
    let n = edit.baselines.len().min(r.baselines.len());
    for k in 0..n {
        d.baseline = d.baseline.max((edit.baselines[k] - r.baselines[k]).abs());
        if k > 0 {
            let pe = edit.baselines[k] - edit.baselines[k - 1];
            let pr = r.baselines[k] - r.baselines[k - 1];
            d.pitch = d.pitch.max((pe - pr).abs());
        }
    }
    d
}

fn cmd_measure(out: &Path) {
    set_pmv2();
    let host = Host::new();
    let dw = Dw::new();
    let mut ct = Ct::new();
    let tsv = out.join("g2b-measure.tsv");
    let _ = std::fs::remove_file(&tsv);
    append_line(&tsv, "method\tfont\tstring\tscale\tsize_logical\tdoc_px\tzoom\tedit_px\tline_start\tchar_max\tbaseline\tpitch\tct_fonts").unwrap();
    // 方式×拡大率ごとの最大値
    let mut agg: BTreeMap<(String, String), Drift> = BTreeMap::new();
    let mut agg_font: BTreeMap<(String, String, String), Drift> = BTreeMap::new();
    let mut n = 0usize;
    for face in FONTS {
        for (sid, text) in strings() {
            for scale in SCALES {
                for size in SIZES {
                    let doc_px = size * scale;
                    // 確定描画の位置（拡大率に依らない。文書 px）
                    let r_gdi = gdi_positions(face, doc_px, text);
                    let r_dw = dw.positions(face, doc_px, text, false);
                    let r_dwg = dw.positions(face, doc_px, text, true);
                    let (r_ct, used) = ct.positions(face, doc_px, text, false);
                    let (r_cth, _) = ct.positions(face, doc_px, text, true);
                    let used_s = used.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join(",");
                    for zoom in ZOOMS {
                        let (e, epx) = edit_positions(&host, face, doc_px, zoom, text);
                        for m in METHODS {
                            let r = match m {
                                Method::Gdi => &r_gdi,
                                Method::Dw => &r_dw,
                                Method::DwGdiClassic => &r_dwg,
                                Method::Ct => &r_ct,
                                Method::CtHint => &r_cth,
                            };
                            let d = compare(&e, r, &text.encode_utf16().collect::<Vec<u16>>());
                            n += 1;
                            append_line(
                                &tsv,
                                &format!(
                                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}",
                                    m.name(),
                                    face,
                                    sid,
                                    scale,
                                    size,
                                    doc_px,
                                    zoom,
                                    epx,
                                    d.line_start,
                                    d.char_max,
                                    d.baseline,
                                    d.pitch,
                                    if matches!(m, Method::Ct | Method::CtHint) { used_s.as_str() } else { "" }
                                ),
                            )
                            .unwrap();
                            let a = agg.entry((m.name().to_string(), format!("{zoom}"))).or_default();
                            a.line_start = a.line_start.max(d.line_start);
                            a.char_max = a.char_max.max(d.char_max);
                            a.baseline = a.baseline.max(d.baseline);
                            a.pitch = a.pitch.max(d.pitch);
                            let b = agg_font.entry((m.name().to_string(), format!("{zoom}"), face.to_string())).or_default();
                            b.line_start = b.line_start.max(d.line_start);
                            b.char_max = b.char_max.max(d.char_max);
                            b.baseline = b.baseline.max(d.baseline);
                            b.pitch = b.pitch.max(d.pitch);
                        }
                    }
                }
            }
        }
    }
    let sum = out.join("g2b-measure-summary.tsv");
    let _ = std::fs::remove_file(&sum);
    append_line(&sum, &format!("# {} 組み合わせ、{}", n, local_now())).unwrap();
    append_line(&sum, "method\tzoom\tfont\tline_start_max\tchar_max\tbaseline_max\tpitch_max").unwrap();
    for ((m, z), d) in &agg {
        append_line(&sum, &format!("{m}\t{z}\t(all)\t{:.3}\t{:.3}\t{:.3}\t{:.3}", d.line_start, d.char_max, d.baseline, d.pitch)).unwrap();
    }
    for ((m, z, f), d) in &agg_font {
        append_line(&sum, &format!("{m}\t{z}\t{f}\t{:.3}\t{:.3}\t{:.3}\t{:.3}", d.line_start, d.char_max, d.baseline, d.pitch)).unwrap();
    }
    println!("measure: {n} rows -> {}", tsv.display());
}

// ---------------------------------------------------------------- EDIT の見た目（WM_PRINTCLIENT）

fn edit_render(host: &Host, face: &str, px: i32, text: &str, w: i32, h: i32) -> Vec<u8> {
    let font = gdi_font(face, px);
    host.set(font, text);
    let dib = Dib::new(w, h);
    dib.px().fill(255); // EDIT が塗らない部分を白にする
    unsafe {
        let _ = SetWindowPos(host.edit, None, 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        SendMessageW(host.edit, WM_PRINTCLIENT, Some(WPARAM(dib.dc.0 as usize)), Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as isize)));
        let _ = DeleteObject(font.into());
    }
    dib.to_rgba()
}

// ---------------------------------------------------------------- 見本画像（U1 への入力）

fn synthetic_bg(w: i32, h: i32) -> Vec<u8> {
    // 合成背景：上半分は明るい UI 風（グラデーション＋細い枠）、下半分は暗い配色、右に市松
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            let (r, g, b) = if y < h / 2 {
                let t = x as f32 / w as f32;
                ((246.0 - 20.0 * t) as u8, (247.0 - 10.0 * t) as u8, 250)
            } else {
                let t = x as f32 / w as f32;
                ((32.0 + 16.0 * t) as u8, (34.0 + 10.0 * t) as u8, 40)
            };
            let checker = x > w - 120 && ((x / 10 + y / 10) % 2 == 0);
            let (r, g, b) = if checker { (200, 200, 200) } else { (r, g, b) };
            v[o..o + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    v
}

fn sample_lines() -> Vec<(&'static str, i32, &'static str)> {
    vec![
        ("Yu Gothic UI", 16, "Yu Gothic UI 16px：今日の会議資料を確認。Ctrl+V で貼る 👍 直骨海"),
        ("Yu Gothic UI", 24, "Yu Gothic UI 24px：修正点は三つ（v1.2）✅"),
        ("Meiryo", 16, "Meiryo 16px：日英混在 Mixed text 0123 ①②③"),
        ("Meiryo", 24, "Meiryo 24px：注意 ⚠️ 記号【※】～"),
        ("Segoe UI", 16, "Segoe UI 16px: The quick brown fox 直骨海 漢字は代替"),
        ("Segoe UI", 24, "Segoe UI 24px: Done ✅ 🎉 確認"),
    ]
}

fn cmd_samples(out: &Path) {
    set_pmv2();
    let host = Host::new();
    let dw = Dw::new();
    let mut ct = Ct::new();
    let (w, h) = (1100, 560);
    let bg = synthetic_bg(w, h);
    let lines = sample_lines();
    for m in METHODS {
        let mut canvas = bg.clone();
        let dib = Dib::new(w, h);
        dib.fill_from_rgba(&canvas);
        let mut y = 14;
        for dark in [false, true] {
            let (rgbf, rgb8, cref) =
                if dark { ((1.0, 1.0, 1.0), (255u8, 255u8, 255u8), COLORREF(0x00FFFFFF)) } else { ((0.0, 0.0, 0.0), (0, 0, 0), COLORREF(0)) };
            if dark {
                y = h / 2 + 14;
            }
            for &(face, px, t) in &lines {
                match m {
                    Method::Gdi => gdi_render(&dib, face, px, t, 16, y, cref),
                    Method::Dw => dw.render(&dib, face, px as f64, t, 16.0, y as f32, rgbf, false),
                    Method::DwGdiClassic => dw.render(&dib, face, px as f64, t, 16.0, y as f32, rgbf, true),
                    Method::Ct | Method::CtHint => {}
                }
                if matches!(m, Method::Ct | Method::CtHint) {
                    ct.render(&mut canvas, w, h, face, px as f64, t, 16, y, rgb8, m == Method::CtHint);
                }
                y += px + 14;
            }
        }
        let rgba = if matches!(m, Method::Ct | Method::CtHint) { canvas } else { dib.to_rgba() };
        write_png_rgba(&out.join(format!("g2b-sample-{}.png", m.name())), w as u32, h as u32, &rgba).unwrap();
    }
    // 入力中の EDIT（白背景・黒文字。EDIT は背景を自前で塗る）
    {
        let (ew, eh) = (1100, 280);
        let mut all = vec![255u8; (ew * eh * 4) as usize];
        let mut y = 14;
        for &(face, px, t) in &lines {
            let img = edit_render(&host, face, px, t, ew, px * 2);
            for yy in 0..px * 2 {
                if y + yy >= eh {
                    break;
                }
                let so = (yy * ew * 4) as usize;
                let dst = (((y + yy) * ew + 16) * 4) as usize;
                let n = ((ew - 16) * 4) as usize;
                all[dst..dst + n].copy_from_slice(&img[so..so + n]);
            }
            y += px + 14;
        }
        write_png_rgba(&out.join("g2b-sample-edit-input.png"), ew as u32, eh as u32, &all).unwrap();
    }
    // 重ね合わせ：EDIT（入力中）を赤、確定描画を青緑で重ね、3倍に拡大。揃っていれば黒、ずれは赤と青緑の縁になる
    for (face, px, zoom) in [("Yu Gothic UI", 24, 1.0f64), ("Meiryo", 16, 1.0), ("Segoe UI", 16, 1.0), ("Yu Gothic UI", 24, 0.5), ("Yu Gothic UI", 24, 2.0)] {
        let t = "Kakitashi の設定で PNG 形式を選び、Ctrl+V で貼る（v1.2）。";
        let (cw, chh) = (900, (px as f64 * 2.0) as i32);
        let epx = ((px as f64 * zoom).round() as i32).max(1);
        let ecw = ((cw as f64) * zoom).ceil() as i32;
        let ech = ((chh as f64) * zoom).ceil() as i32;
        let e_raw = edit_render(&host, face, epx, t, ecw, ech);
        // EDIT の画像を文書 px へ（最近傍で 1/zoom 倍）
        let mut e = vec![255u8; (cw * chh * 4) as usize];
        for y in 0..chh {
            for x in 0..cw {
                let sx = ((x as f64) * zoom) as i32;
                let sy = ((y as f64) * zoom) as i32;
                if sx < ecw && sy < ech {
                    let so = ((sy * ecw + sx) * 4) as usize;
                    let o = ((y * cw + x) * 4) as usize;
                    e[o..o + 4].copy_from_slice(&e_raw[so..so + 4]);
                }
            }
        }
        let (ex0, ey0) = host.pos_from_char(0);
        for m in METHODS {
            let white = vec![255u8; (cw * chh * 4) as usize];
            let r = match m {
                Method::Ct | Method::CtHint => {
                    let mut c = white.clone();
                    ct.render(&mut c, cw, chh, face, px as f64, t, (ex0 as f64 / zoom) as i32, (ey0 as f64 / zoom) as i32, (0, 0, 0), m == Method::CtHint);
                    c
                }
                _ => {
                    let dib = Dib::new(cw, chh);
                    dib.fill_from_rgba(&white);
                    let x = (ex0 as f64 / zoom) as i32;
                    let y = (ey0 as f64 / zoom) as i32;
                    match m {
                        Method::Gdi => gdi_render(&dib, face, px, t, x, y, COLORREF(0)),
                        Method::Dw => dw.render(&dib, face, px as f64, t, x as f32, y as f32, (0.0, 0.0, 0.0), false),
                        _ => dw.render(&dib, face, px as f64, t, x as f32, y as f32, (0.0, 0.0, 0.0), true),
                    }
                    dib.to_rgba()
                }
            };
            let sc = 3;
            let crop_w = 420;
            let mut ov = vec![255u8; (crop_w * sc * chh * sc * 4) as usize];
            for y in 0..chh {
                for x in 0..crop_w {
                    let o = ((y * cw + x) * 4) as usize;
                    let le = (e[o] as u32 + e[o + 1] as u32 + e[o + 2] as u32) / 3; // 明るさ
                    let lr = (r[o] as u32 + r[o + 1] as u32 + r[o + 2] as u32) / 3;
                    // EDIT のインクは赤以外の成分を、確定描画のインクは赤の成分を減らす
                    let px_ = [lr as u8, le as u8, le as u8, 255];
                    for dy in 0..sc {
                        for dx in 0..sc {
                            let oo = ((((y * sc + dy) * crop_w * sc) + x * sc + dx) * 4) as usize;
                            ov[oo..oo + 4].copy_from_slice(&px_);
                        }
                    }
                }
            }
            write_png_rgba(
                &out.join(format!("g2b-overlay-{}-{}px-zoom{}-{}.png", face.replace(' ', ""), px, zoom, m.name())),
                (crop_w * sc) as u32,
                (chh * sc) as u32,
                &ov,
            )
            .unwrap();
        }
    }
    println!("samples -> {}", out.display());
}

// ---------------------------------------------------------------- 代替フォントの字形（日本語か中国語か）

fn gray_ink(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).map(|p| 255 - ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3) as u8).collect()
}

fn best_sad(a: &[u8], b: &[u8], w: i32, h: i32, r: i32) -> f64 {
    let mut best = f64::MAX;
    for dy in -r..=r {
        for dx in -r..=r {
            let mut s = 0u64;
            for y in 0..h {
                for x in 0..w {
                    let x2 = x + dx;
                    let y2 = y + dy;
                    let bv = if x2 >= 0 && y2 >= 0 && x2 < w && y2 < h { b[(y2 * w + x2) as usize] } else { 0 };
                    s += (a[(y * w + x) as usize] as i32 - bv as i32).unsigned_abs() as u64;
                }
            }
            best = best.min(s as f64);
        }
    }
    best
}

fn cmd_glyph(out: &Path) {
    set_pmv2();
    let host = Host::new();
    let dw = Dw::new();
    let mut ct = Ct::new();
    let (w, h) = (128, 128);
    let px = 96;
    let res = out.join("g2b-glyph.tsv");
    let _ = std::fs::remove_file(&res);
    append_line(&res, "method\tbase_font\tchar\tclosest_ref\tclosest_sad\tsecond_ref\tsecond_sad\tlang_of_closest\tct_font_used").unwrap();
    // 参照フォント（日本語・簡体字・繁体字・韓国語）。最も近い参照の名前で、どのフォントへ代替されたかを判定する
    let refs: [(&str, &str); 9] = [
        ("Yu Gothic UI", "JP"),
        ("Meiryo UI", "JP"),
        ("Meiryo", "JP"),
        ("MS UI Gothic", "JP"),
        ("Microsoft YaHei UI", "SC"),
        ("SimSun", "SC"),
        ("Microsoft JhengHei UI", "TC"),
        ("PMingLiU", "TC"),
        ("Malgun Gothic", "KO"),
    ];
    let white = vec![255u8; (w * h * 4) as usize];
    let render = |m: &str, face: &str, c: &str, ct: &mut Ct| -> Vec<u8> {
        match m {
            "edit" => edit_render(&host, face, px, c, w, h),
            "gdi" => {
                let d = Dib::new(w, h);
                d.fill_from_rgba(&white);
                gdi_render(&d, face, px, c, 8, 4, COLORREF(0));
                d.to_rgba()
            }
            "dwrite" => {
                let d = Dib::new(w, h);
                d.fill_from_rgba(&white);
                dw.render(&d, face, px as f64, c, 8.0, 4.0, (0.0, 0.0, 0.0), false);
                d.to_rgba()
            }
            _ => {
                let mut cv = white.clone();
                ct.render(&mut cv, w, h, face, px as f64, c, 8, 4, (0, 0, 0), false);
                cv
            }
        }
    };
    for m in ["edit", "gdi", "dwrite", "cosmic-text"] {
        for base in ["Segoe UI", "Tahoma", "Arial"] {
            for c in ["直", "骨", "海", "誤", "画", "今", "写"] {
                let a = gray_ink(&render(m, base, c, &mut ct));
                // 参照は同じ描画方式で各フォントを明示して描く（EDIT の参照は GDI。EDIT は GDI で描くため）
                let refm = if m == "edit" { "gdi" } else { m };
                let mut sc: Vec<(f64, &str, &str)> = refs
                    .iter()
                    .map(|&(f, lang)| (best_sad(&a, &gray_ink(&render(refm, f, c, &mut ct)), w, h, 6), f, lang))
                    .collect();
                sc.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
                let used = if m == "cosmic-text" {
                    let (_, u) = ct.positions(base, px as f64, c, false);
                    u.keys().cloned().collect::<Vec<_>>().join(",")
                } else {
                    String::new()
                };
                append_line(&res, &format!("{m}\t{base}\t{c}\t{}\t{:.0}\t{}\t{:.0}\t{}\t{used}", sc[0].1, sc[0].0, sc[1].1, sc[1].0, sc[0].2)).unwrap();
                if base == "Segoe UI" && c == "直" {
                    let img = render(m, base, c, &mut ct);
                    write_png_rgba(&out.join(format!("g2b-glyph-{m}-SegoeUI-fallback-直.png")), w as u32, h as u32, &img).unwrap();
                }
            }
        }
    }
    println!("glyph -> {}", res.display());
}

// ---------------------------------------------------------------- 初期化の時間とメモリ

fn cmd_init(method: &str) {
    set_pmv2();
    let t = "Kakitashi の設定で PNG 形式を選び、Ctrl+V で貼る 👍";
    let m0 = private_bytes();
    let w0 = working_set();
    let t0 = Instant::now();
    match method {
        "gdi" => {
            let d = Dib::new(800, 64);
            gdi_render(&d, "Yu Gothic UI", 24, t, 0, 0, COLORREF(0));
            let _ = gdi_positions("Yu Gothic UI", 24.0, t);
        }
        "dwrite-layout" => {
            let dw = Dw::new();
            let _ = dw.positions("Yu Gothic UI", 24.0, t, false);
        }
        "dwrite" | "dwrite-d2d-sw" => {
            if method == "dwrite-d2d-sw" {
                unsafe { std::env::set_var("G2B_D2D_SW", "1") };
            }
            let dw = Dw::new();
            let d = Dib::new(800, 64);
            dw.render(&d, "Yu Gothic UI", 24.0, t, 0.0, 0.0, (0.0, 0.0, 0.0), false);
            let _ = dw.positions("Yu Gothic UI", 24.0, t, false);
        }
        "cosmic-text" => {
            let mut ct = Ct::new();
            let mut c = vec![255u8; 800 * 64 * 4];
            ct.render(&mut c, 800, 64, "Yu Gothic UI", 24.0, t, 0, 0, (0, 0, 0), false);
        }
        "edit" => {
            let host = Host::new();
            let f = gdi_font("Yu Gothic UI", 24);
            host.set(f, t);
            let _ = host.pos_from_char(5);
        }
        _ => panic!("unknown method"),
    }
    let dt = t0.elapsed().as_secs_f64() * 1000.0;
    let m1 = private_bytes();
    let w1 = working_set();
    println!("{method}\t{dt:.2}\t{}\t{}", (m1 as i64 - m0 as i64) as f64 / 1048576.0, (w1 as i64 - w0 as i64) as f64 / 1048576.0);
}

fn cmd_initbench(out: &Path) {
    let exe = std::env::current_exe().unwrap();
    let res = out.join("g2b-init.tsv");
    let _ = std::fs::remove_file(&res);
    append_line(&res, "method\trun\tinit_ms\tprivate_delta_MiB\tworkingset_delta_MiB").unwrap();
    for m in ["gdi", "dwrite-layout", "dwrite-d2d-sw", "dwrite", "cosmic-text", "edit"] {
        let mut ts = vec![];
        let mut ms = vec![];
        let mut ws = vec![];
        for run in 0..7 {
            let o = std::process::Command::new(&exe).arg("init").arg(m).output().unwrap();
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let f: Vec<&str> = s.split('\t').collect();
            if f.len() == 4 {
                ts.push(f[1].parse::<f64>().unwrap());
                ms.push(f[2].parse::<f64>().unwrap());
                ws.push(f[3].parse::<f64>().unwrap());
                append_line(&res, &format!("{m}\t{run}\t{}\t{}\t{}", f[1], f[2], f[3])).unwrap();
            }
        }
        let (tm, tp, _, _) = stats(&ts);
        let (mm, mp, _, _) = stats(&ms);
        let (wm, wp, _, _) = stats(&ws);
        append_line(&res, &format!("# {m}\tmedian_ms={tm:.2}\tp95_ms={tp:.2}\tprivate_median_MiB={mm:.2}\tprivate_max_MiB={mp:.2}\tws_median_MiB={wm:.2}\tws_max_MiB={wp:.2}")).unwrap();
    }
    println!("initbench -> {}", res.display());
}

// ---------------------------------------------------------------- IME の切り離し（機械で確かめられる範囲）

fn cmd_ime(out: &Path) {
    let host = Host::new();
    let res = out.join("g2b-ime.tsv");
    let _ = std::fs::remove_file(&res);
    unsafe {
        let ctx = |h: HWND| -> bool {
            let c = ImmGetContext(h);
            let ok = !c.is_invalid();
            if ok {
                let _ = ImmReleaseContext(h, c);
            }
            ok
        };
        append_line(&res, &format!("step\tparent_has_ctx\tedit_has_ctx\t({})", local_now())).unwrap();
        append_line(&res, &format!("initial\t{}\t{}", ctx(host.parent), ctx(host.edit))).unwrap();
        // オーバーレイ（親）と子から IME を外す
        let r1 = ImmAssociateContextEx(host.parent, HIMC::default(), IACE_CHILDREN);
        append_line(&res, &format!("after ImmAssociateContextEx(parent, NULL, IACE_CHILDREN)={}\t{}\t{}", r1.as_bool(), ctx(host.parent), ctx(host.edit))).unwrap();
        // EDIT のときだけ既定の入力コンテキストへ戻す
        let r2 = ImmAssociateContextEx(host.edit, HIMC::default(), IACE_DEFAULT);
        append_line(&res, &format!("after ImmAssociateContextEx(edit, NULL, IACE_DEFAULT)={}\t{}\t{}", r2.as_bool(), ctx(host.parent), ctx(host.edit))).unwrap();
        // EDIT を閉じたあと（再び外す）
        let r3 = ImmAssociateContextEx(host.edit, HIMC::default(), 0);
        append_line(&res, &format!("after ImmAssociateContextEx(edit, NULL, 0)={}\t{}\t{}", r3.as_bool(), ctx(host.parent), ctx(host.edit))).unwrap();
    }
    let _ = BOOL(0);
    println!("ime -> {}", res.display());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");
    let out = PathBuf::from(args.get(2).cloned().unwrap_or_else(|| "out".into()));
    match cmd {
        "measure" => cmd_measure(&out),
        "samples" => cmd_samples(&out),
        "glyph" => cmd_glyph(&out),
        "init" => cmd_init(args.get(2).map(|s| s.as_str()).unwrap_or("gdi")),
        "initbench" => cmd_initbench(&out),
        "ime" => cmd_ime(&out),
        "dump" => {
            // dump <font> <doc_px> <zoom> <text> … 文字ごとの x（文書 px）を方式ごとに出す（調べ用）
            set_pmv2();
            let face = args[2].as_str();
            let px: f64 = args[3].parse().unwrap();
            let z: f64 = args[4].parse().unwrap();
            let t = args[5].as_str();
            let host = Host::new();
            let dw = Dw::new();
            let mut ct = Ct::new();
            let (e, epx) = edit_positions(&host, face, px, z, t);
            let g = gdi_positions(face, px, t);
            let d = dw.positions(face, px, t, false);
            let d2 = dw.positions(face, px, t, true);
            let (c, used) = ct.positions(face, px, t, false);
            println!("edit_px={epx} ct_fonts={used:?}");
            println!("idx\tch\tedit\tgdi\tdw\tdwg\tct");
            let u: Vec<u16> = t.encode_utf16().collect();
            for i in 0..u.len() {
                let f = |p: &Pos| p.x[i].map(|v| format!("{v:.2}")).unwrap_or("-".into());
                println!("{i}\t{}\t{}\t{}\t{}\t{}\t{}", String::from_utf16_lossy(&u[i..i + 1]), f(&e), f(&g), f(&d), f(&d2), f(&c));
            }
            println!("baselines edit={:?} gdi={:?} dw={:?} dwg={:?} ct={:?}", e.baselines, g.baselines, d.baselines, d2.baselines, c.baselines);
        }
        _ => eprintln!("usage: g2b-text measure|samples|glyph|init <m>|initbench|ime <outdir>"),
    }
}
