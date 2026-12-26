//! G2(d) Windows 標準 OCR（Windows.Media.Ocr）の日本語精度（PLAN-v2 3.4 (d)）。
//!
//! 合成画像は OS の文字描画（GDI、ClearType 品質）でメモリ上の 32bpp DIB に描く。窓は出さない（PLAN-v2 17.2）。
//! 計画の「試験用の窓に描いてから G2(a) の経路で撮影する」とは違う（撮影の段を省いた）。違いは報告に書く。
//! 出典（区分 I）：Microsoft の公式ドキュメント（Windows.Media.Ocr.OcrEngine・OcrResult・OcrLine・MaxImageDimension、
//! SoftwareBitmap.CreateCopyFromBuffer、DataWriter、GDI の ExtTextOutW・CreateFontW）。
//!
//! 使い方：g2d-ocr run <corpus.tsv> <outdir>   … 全条件を流し、正解と OCR の結果を書き出す（採点は score_cer.py）
//!         g2d-ocr info <outdir>               … 言語・MaxImageDimension・言語パックが無いときの挙動

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use g2common::*;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{HSTRING, PCWSTR};

#[derive(Clone)]
struct Cond {
    id: String,
    cat: &'static str,
    font: &'static str,
    px: i32,
    dark: bool,
    upscale: u32, // 1, 2, 3（小さい文字の拡大の効果）
    table: bool,
}

fn conditions() -> Vec<Cond> {
    let mut v = Vec::new();
    // UI 文字：9〜12 pt 相当 × 100・125・150％ × 明暗。Yu Gothic UI（日本語 UI の既定に近い）
    for pt in [9.0f64, 10.0, 11.0, 12.0] {
        for sc in [1.0f64, 1.25, 1.5] {
            for dark in [false, true] {
                let px = (pt * 96.0 / 72.0 * sc).round() as i32;
                v.push(Cond {
                    id: format!("ui-{pt}pt-{}pct-{}", (sc * 100.0) as i32, if dark { "dark" } else { "light" }),
                    cat: "ui",
                    font: "Yu Gothic UI",
                    px,
                    dark,
                    upscale: 1,
                    table: false,
                });
            }
        }
    }
    // 小さい文字の拡大：UI の全条件を 2 倍、9pt・10pt の 100％ は 3 倍も
    for pt in [9.0f64, 10.0, 11.0, 12.0] {
        for (sc, up) in [(1.0f64, 2u32), (1.25, 2), (1.5, 2), (1.0, 3)] {
            if up == 3 && pt > 10.0 {
                continue;
            }
            for dark in [false, true] {
                let px = (pt * 96.0 / 72.0 * sc).round() as i32;
                v.push(Cond {
                    id: format!("ui-{pt}pt-{}pct-{}-x{up}", (sc * 100.0) as i32, if dark { "dark" } else { "light" }),
                    cat: "ui",
                    font: "Yu Gothic UI",
                    px,
                    dark,
                    upscale: up,
                    table: false,
                });
            }
        }
    }
    // コード：等幅（BIZ UDGothic、Consolas＋代替）
    for (f, px) in [("BIZ UDGothic", 14), ("Consolas", 14), ("BIZ UDGothic", 21)] {
        for dark in [false, true] {
            v.push(Cond {
                id: format!("code-{}-{px}px-{}", f.replace(' ', ""), if dark { "dark" } else { "light" }),
                cat: "code",
                font: f,
                px,
                dark,
                upscale: 1,
                table: false,
            });
        }
    }
    // 記事の本文
    for (f, px) in [("Yu Gothic", 16), ("Meiryo", 16), ("Yu Gothic", 24)] {
        for dark in [false, true] {
            v.push(Cond {
                id: format!("article-{}-{px}px-{}", f.replace(' ', ""), if dark { "dark" } else { "light" }),
                cat: "article",
                font: f,
                px,
                dark,
                upscale: 1,
                table: false,
            });
        }
    }
    // 表（罫線つき）
    for px in [13, 16] {
        for dark in [false, true] {
            v.push(Cond {
                id: format!("table-YuGothicUI-{px}px-{}", if dark { "dark" } else { "light" }),
                cat: "table",
                font: "Yu Gothic UI",
                px,
                dark,
                upscale: 1,
                table: true,
            });
        }
    }
    // 日英混在
    for (f, px) in [("Segoe UI", 14), ("Yu Gothic UI", 14), ("Meiryo UI", 16)] {
        for dark in [false, true] {
            v.push(Cond {
                id: format!("mixed-{}-{px}px-{}", f.replace(' ', ""), if dark { "dark" } else { "light" }),
                cat: "mixed",
                font: f,
                px,
                dark,
                upscale: 1,
                table: false,
            });
        }
    }
    v
}

fn font(face: &str, px: i32) -> HFONT {
    unsafe {
        let f = wide(face);
        CreateFontW(-px, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, PCWSTR(f.as_ptr()))
    }
}

/// 行の並びを GDI で描いて BGRA を返す。表は「|」で区切ったセルを列に置き、罫線を引く。
fn render(c: &Cond, lines: &[String]) -> (Vec<u8>, i32, i32) {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = font(c.font, c.px);
        let oldf = SelectObject(dc, f.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut tm);
        let lh = (tm.tmHeight as f64 * 1.5).round() as i32;
        let margin = 24;
        // 幅を決める
        let mut maxw = 0;
        let mut colw: Vec<i32> = vec![];
        for l in lines {
            if c.table {
                for (k, cell) in l.split(" | ").enumerate() {
                    let u: Vec<u16> = cell.encode_utf16().collect();
                    let mut sz = SIZE::default();
                    let _ = GetTextExtentPoint32W(dc, &u, &mut sz);
                    if colw.len() <= k {
                        colw.push(0);
                    }
                    colw[k] = colw[k].max(sz.cx + 24);
                }
            } else {
                let u: Vec<u16> = l.encode_utf16().collect();
                let mut sz = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &u, &mut sz);
                maxw = maxw.max(sz.cx);
            }
        }
        if c.table {
            maxw = colw.iter().sum();
        }
        let w = maxw + margin * 2;
        let h = lh * lines.len() as i32 + margin * 2;
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let oldb = SelectObject(dc, bmp.into());
        let (bg, fg, grid) = if c.dark { (0x00202020u32, 0x00E6E6E6u32, 0x00505050u32) } else { (0x00FFFFFF, 0x00000000, 0x00C8C8C8) };
        let brush = CreateSolidBrush(COLORREF(bg));
        let rc = RECT { left: 0, top: 0, right: w, bottom: h };
        FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(fg));
        for (i, l) in lines.iter().enumerate() {
            let y = margin + i as i32 * lh + (lh - tm.tmHeight) / 2;
            if c.table {
                let mut x = margin;
                for (k, cell) in l.split(" | ").enumerate() {
                    let u: Vec<u16> = cell.encode_utf16().collect();
                    let _ = ExtTextOutW(dc, x + 12, y, ETO_OPTIONS(0), None, PCWSTR(u.as_ptr()), u.len() as u32, None);
                    x += colw[k];
                }
            } else {
                let u: Vec<u16> = l.encode_utf16().collect();
                let _ = ExtTextOutW(dc, margin, y, ETO_OPTIONS(0), None, PCWSTR(u.as_ptr()), u.len() as u32, None);
            }
        }
        if c.table {
            let pen = CreatePen(PS_SOLID, 1, COLORREF(grid));
            let oldp = SelectObject(dc, pen.into());
            for i in 0..=lines.len() as i32 {
                let _ = MoveToEx(dc, margin, margin + i * lh, None);
                let _ = LineTo(dc, w - margin, margin + i * lh);
            }
            let mut x = margin;
            for cw in colw.iter().chain(std::iter::once(&0)) {
                let _ = MoveToEx(dc, x, margin, None);
                let _ = LineTo(dc, x, h - margin);
                x += cw;
            }
            SelectObject(dc, oldp);
            let _ = DeleteObject(pen.into());
        }
        let _ = GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        SelectObject(dc, oldb);
        SelectObject(dc, oldf);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
        let mut px = px;
        for p in px.chunks_exact_mut(4) {
            p[3] = 255;
        }
        (px, w, h)
    }
}

/// 双一次補間で n 倍に拡大（BGRA）。
fn upscale(src: &[u8], w: i32, h: i32, n: u32) -> (Vec<u8>, i32, i32) {
    let nw = w * n as i32;
    let nh = h * n as i32;
    let mut d = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let fy = ((y as f64 + 0.5) / n as f64 - 0.5).max(0.0);
        let y0 = (fy as i32).min(h - 1);
        let y1 = (y0 + 1).min(h - 1);
        let ty = fy - y0 as f64;
        for x in 0..nw {
            let fx = ((x as f64 + 0.5) / n as f64 - 0.5).max(0.0);
            let x0 = (fx as i32).min(w - 1);
            let x1 = (x0 + 1).min(w - 1);
            let tx = fx - x0 as f64;
            for k in 0..4 {
                let g = |xx: i32, yy: i32| src[((yy * w + xx) * 4 + k) as usize] as f64;
                let v = g(x0, y0) * (1.0 - tx) * (1.0 - ty) + g(x1, y0) * tx * (1.0 - ty) + g(x0, y1) * (1.0 - tx) * ty + g(x1, y1) * tx * ty;
                d[((y * nw + x) * 4 + k) as usize] = v.round() as u8;
            }
        }
    }
    (d, nw, nh)
}

/// 縮小（面積平均）。最大辺を max にする。
fn downscale_to(src: &[u8], w: i32, h: i32, max: i32) -> (Vec<u8>, i32, i32, f64) {
    let s = (max as f64 / w.max(h) as f64).min(1.0);
    let nw = ((w as f64) * s).floor().max(1.0) as i32;
    let nh = ((h as f64) * s).floor().max(1.0) as i32;
    let mut d = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let sy0 = (y as f64 / s) as i32;
        let sy1 = (((y + 1) as f64 / s) as i32).min(h).max(sy0 + 1);
        for x in 0..nw {
            let sx0 = (x as f64 / s) as i32;
            let sx1 = (((x + 1) as f64 / s) as i32).min(w).max(sx0 + 1);
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for yy in sy0..sy1 {
                for xx in sx0..sx1 {
                    let o = ((yy * w + xx) * 4) as usize;
                    for k in 0..4 {
                        acc[k] += src[o + k] as u64;
                    }
                    n += 1;
                }
            }
            for k in 0..4 {
                d[((y * nw + x) * 4 + k as i32) as usize] = (acc[k] / n) as u8;
            }
        }
    }
    (d, nw, nh, s)
}

struct OcrLineOut {
    text: String,
    y: f64, // 行の上端（画像の座標）
}

fn ocr(engine: &OcrEngine, bgra: &[u8], w: i32, h: i32) -> windows::core::Result<(Vec<OcrLineOut>, f64)> {
    let dw = DataWriter::new()?;
    dw.WriteBytes(bgra)?;
    let buf = dw.DetachBuffer()?;
    let sb = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buf, BitmapPixelFormat::Bgra8, w, h, BitmapAlphaMode::Premultiplied)?;
    let t0 = Instant::now();
    let res = engine.RecognizeAsync(&sb)?.join()?;
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    // OcrResult.Lines は上から順とは限らない（領域ごとにまとまって返る）ので、位置で並べ直す：
    // 上端で並べ、上端の差が行の高さの半分未満なら同じ行として左から並べる
    let mut raw: Vec<(f64, f64, f64, String)> = vec![];
    for line in res.Lines()? {
        let text = line.Text()?.to_string_lossy();
        let (mut y, mut x, mut hmax) = (f64::MAX, f64::MAX, 0.0f64);
        for wd in line.Words()? {
            let r = wd.BoundingRect()?;
            y = y.min(r.Y as f64);
            x = x.min(r.X as f64);
            hmax = hmax.max(r.Height as f64);
        }
        raw.push((y, x, hmax, text));
    }
    raw.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut rows: Vec<(usize, f64, f64, String)> = vec![];
    let mut row = 0usize;
    let mut row_y = f64::MIN;
    for (y, x, hh, t) in raw {
        if rows.is_empty() || y - row_y > 0.5 * hh.max(1.0) {
            if !rows.is_empty() {
                row += 1;
            }
            row_y = y;
        }
        rows.push((row, x, y, t));
    }
    rows.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
    let out = rows.into_iter().map(|(_, _, y, text)| OcrLineOut { text, y }).collect();
    Ok((out, ms))
}

fn engine_ja() -> OcrEngine {
    let lang = Language::CreateLanguage(&HSTRING::from("ja")).unwrap();
    OcrEngine::TryCreateFromLanguage(&lang).unwrap()
}

fn cmd_info(out: &Path) {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let p = out.join("g2d-info.txt");
    let _ = fs::remove_file(&p);
    append_line(&p, &format!("time\t{}", local_now())).unwrap();
    let max = OcrEngine::MaxImageDimension().unwrap();
    append_line(&p, &format!("MaxImageDimension\t{max}")).unwrap();
    let langs: Vec<String> = OcrEngine::AvailableRecognizerLanguages().unwrap().into_iter().map(|l| l.LanguageTag().unwrap().to_string_lossy()).collect();
    append_line(&p, &format!("AvailableRecognizerLanguages\t{}", langs.join(","))).unwrap();
    for tag in ["ja", "ja-JP", "en-US", "en", "zh-Hans"] {
        let lang = Language::CreateLanguage(&HSTRING::from(tag)).unwrap();
        let sup = OcrEngine::IsLanguageSupported(&lang).unwrap_or(false);
        let eng = OcrEngine::TryCreateFromLanguage(&lang);
        let desc = match &eng {
            Ok(e) => format!("Ok(engine lang={})", e.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|s| s.to_string_lossy()).unwrap_or_default()),
            Err(e) => format!("Err({:?} {})", e.code(), e.message()),
        };
        append_line(&p, &format!("TryCreateFromLanguage({tag})\tIsLanguageSupported={sup}\t{desc}")).unwrap();
    }
    let up = OcrEngine::TryCreateFromUserProfileLanguages();
    append_line(
        &p,
        &format!(
            "TryCreateFromUserProfileLanguages\t{}",
            match up {
                Ok(e) => format!("Ok(lang={})", e.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|s| s.to_string_lossy()).unwrap_or_default()),
                Err(e) => format!("Err({:?})", e.code()),
            }
        ),
    )
    .unwrap();
    print!("{}", fs::read_to_string(&p).unwrap());
}

fn cmd_run(corpus: &Path, out: &Path, baseline: bool) {
    set_pmv2();
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let engine = engine_ja();
    let max = OcrEngine::MaxImageDimension().unwrap() as i32;
    let text = fs::read_to_string(corpus).unwrap();
    let mut by_cat: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for l in text.lines() {
        let (c, s) = l.split_once('\t').unwrap();
        by_cat.entry(c.to_string()).or_default().push(s.to_string());
    }
    let res_dir = out.join("results");
    fs::create_dir_all(&res_dir).unwrap();
    let timing = out.join("g2d-timing.tsv");
    let _ = fs::remove_file(&timing);
    append_line(&timing, &format!("cond\tchunk\tw\th\tocr_ms\tlines_truth\tlines_ocr\t({})", local_now())).unwrap();
    for c in conditions().into_iter().filter(|c| !baseline || c.upscale == 1) {
        let lines = &by_cat[c.cat];
        // 画像の高さが MaxImageDimension を超えないよう、行を分ける（拡大後も超えないように）
        let mut chunk = 0;
        let mut i = 0;
        let mut truth_all = String::new();
        let mut ocr_all = String::new();
        while i < lines.len() {
            // おおよその行の高さから、1枚に入る行数を決める
            let lh_est = (c.px as f64 * 1.5 * 1.35) as i32 * c.upscale as i32;
            let per = (((max - 200) / lh_est.max(1)) as usize).clamp(1, 60);
            let part: Vec<String> = lines[i..(i + per).min(lines.len())].to_vec();
            let (mut img, mut w, mut h) = render(&c, &part);
            if w > max / c.upscale as i32 {
                // 横が長すぎる行は MaxImageDimension を超えるので、ここでは超えない条件だけを作る（超える場合は別の試験で扱う）
                eprintln!("warn: {} chunk {} width {} > {}", c.id, chunk, w, max);
            }
            if c.upscale > 1 {
                let (a, b, d) = upscale(&img, w, h, c.upscale);
                img = a;
                w = b;
                h = d;
            }
            if chunk == 0 {
                let rgba = bgra_to_rgba_opaque(&img);
                // 見本として最初の1枚の上の部分だけを保存（大きさを抑える）
                let hh = h.min(400);
                write_png_rgba(&out.join("samples").join(format!("{}.png", c.id)), w as u32, hh as u32, &rgba[..(w * hh * 4) as usize]).unwrap();
            }
            let (ls, ms) = match ocr(&engine, &img, w, h) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("ocr error {} {}: {:?}", c.id, chunk, e);
                    (vec![], f64::NAN)
                }
            };
            let tr = if c.table { part.iter().map(|l| l.replace(" | ", " ")).collect::<Vec<_>>().join("\n") } else { part.join("\n") };
            let oc = ls.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
            truth_all.push_str(&tr);
            truth_all.push('\n');
            ocr_all.push_str(&oc);
            ocr_all.push('\n');
            append_line(&timing, &format!("{}\t{}\t{}\t{}\t{:.1}\t{}\t{}", c.id, chunk, w, h, ms, part.len(), ls.len())).unwrap();
            i += per;
            chunk += 1;
        }
        fs::write(res_dir.join(format!("{}.truth.txt", c.id)), truth_all).unwrap();
        fs::write(res_dir.join(format!("{}.ocr.txt", c.id)), ocr_all).unwrap();
        println!("{} done ({} chunks)", c.id, chunk);
    }
    if baseline { return; }
    // ---- 大きい画像の扱い：記事の本文を k 回並べた縦長の画像。k=2 は 2600 px 超・MaxImageDimension 以下、k=5 は MaxImageDimension 超
    let big = out.join("g2d-big.tsv");
    let _ = fs::remove_file(&big);
    append_line(&big, &format!("case\tstrategy\tw\th\tocr_ms_total\tlines_ocr\tnote\t({}; MaxImageDimension={max})", local_now())).unwrap();
    for k in [2usize, 5] {
        let id = format!("big{k}");
        let c = Cond { id: id.clone(), cat: "article", font: "Yu Gothic", px: 16, dark: false, upscale: 1, table: false };
        let mut lines = vec![];
        for _ in 0..k {
            lines.extend(by_cat["article"].clone());
        }
        let (img, w, h) = render(&c, &lines);
        fs::write(res_dir.join(format!("{id}.truth.txt")), lines.join("\n")).unwrap();
        // (1) そのまま
        match ocr(&engine, &img, w, h) {
            Ok((ls, ms)) => {
                fs::write(res_dir.join(format!("{id}-direct.ocr.txt")), ls.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")).unwrap();
                append_line(&big, &format!("{id}\tdirect\t{w}\t{h}\t{ms:.1}\t{}\t", ls.len())).unwrap();
            }
            Err(e) => {
                fs::write(res_dir.join(format!("{id}-direct.ocr.txt")), "").unwrap();
                append_line(&big, &format!("{id}\tdirect\t{w}\t{h}\t-\t0\terror {:?} {}", e.code(), e.message())).unwrap();
            }
        }
        // (2) 縮小（最大辺を 2600 に。計画が想定した上限）と、MaxImageDimension に
        for lim in [2600, max] {
            let (d, dw_, dh, s) = downscale_to(&img, w, h, lim);
            match ocr(&engine, &d, dw_, dh) {
                Ok((ls, ms)) => {
                    fs::write(res_dir.join(format!("{id}-down{lim}.ocr.txt")), ls.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")).unwrap();
                    append_line(&big, &format!("{id}\tdownscale_to_{lim}(x{s:.3})\t{dw_}\t{dh}\t{ms:.1}\t{}\t", ls.len())).unwrap();
                }
                Err(e) => {
                    append_line(&big, &format!("{id}\tdownscale_to_{lim}\t{dw_}\t{dh}\t-\t0\terror {:?}", e.code())).unwrap();
                }
            }
        }
        // (3) 重なりつきの分割（切れ端の高さ 2500、重なり 200）と行の結合
        let tile_h = 2500;
        let overlap = 200;
        let mut y0 = 0;
        let mut merged: Vec<(f64, String)> = vec![];
        let mut total_ms = 0.0;
        let mut tiles = 0;
        loop {
            let y1 = (y0 + tile_h).min(h);
            let th = y1 - y0;
            let part = &img[(y0 * w * 4) as usize..(y1 * w * 4) as usize];
            let (ls, ms) = ocr(&engine, part, w, th).unwrap();
            total_ms += ms;
            tiles += 1;
            // この切れ端が受け持つ範囲：[y0 + overlap/2, y1 - overlap/2)（最初と最後は端まで）。行の上端で振り分ける
            let lo = if y0 == 0 { 0.0 } else { (y0 + overlap / 2) as f64 };
            let hi = if y1 >= h { f64::MAX } else { (y1 - overlap / 2) as f64 };
            for l in ls {
                let gy = l.y + y0 as f64;
                if gy >= lo && gy < hi {
                    merged.push((gy, l.text));
                }
            }
            if y1 >= h {
                break;
            }
            y0 = y1 - overlap;
        }
        merged.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        fs::write(res_dir.join(format!("{id}-tiles.ocr.txt")), merged.iter().map(|l| l.1.clone()).collect::<Vec<_>>().join("\n")).unwrap();
        append_line(&big, &format!("{id}\ttiles(h={tile_h},overlap={overlap},n={tiles})\t{w}\t{h}\t{total_ms:.1}\t{}\t", merged.len())).unwrap();
    }
    println!("big done");
}

mod prep;
mod retest;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("run" | "w0") => cmd_run(&PathBuf::from(&a[2]), &PathBuf::from(&a[3]), a[1] == "w0"),
        Some("w1" | "w2" | "extra" | "time") => retest::run(&a),
        Some("info") => cmd_info(&PathBuf::from(&a[2])),
        _ => eprintln!("usage: g2d-ocr run <corpus.tsv> <outdir> | info <outdir>"),
    }
}
