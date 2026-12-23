// SPDX-License-Identifier: Apache-2.0
//! Synthetic screen rasterization and end-to-end decode. No desktop, files at
//! runtime, network, or encoder dependency. See scripts/generate-qr-fixtures.rs.
use super::*;
use std::sync::LazyLock;

struct Symbol {
    width: usize,
    bits: &'static [u8],
}
static SYMBOLS: LazyLock<Vec<Symbol>> = LazyLock::new(|| {
    let mut data = include_bytes!("modules.bits").as_slice();
    let mut symbols = Vec::new();
    while let Some((&width, rest)) = data.split_first() {
        let width = width as usize;
        let (bits, tail) = rest.split_at((width * width).div_ceil(8));
        symbols.push(Symbol { width, bits });
        data = tail;
    }
    assert_eq!(symbols.len(), 167);
    symbols
});

fn symbol(version: usize, ec: usize) -> &'static Symbol {
    let code = &SYMBOLS[4 * (version - 1) + ec];
    assert_eq!(code.width, 17 + 4 * version);
    code
}

#[derive(Clone, Copy, Debug)]
enum Style {
    Plain,
    Inverted,
    Gray,
    Margin(usize),
    Logo,
    Rotate,
    Blur(f64),
}

fn blank(width: usize, height: usize) -> Plane {
    Plane {
        bounds: Rect {
            x: 0,
            y: 0,
            w: width as i32,
            h: height as i32,
        },
        pixels: vec![255; width * height],
    }
}

fn raster(code: &Symbol, scale: f64, style: Style) -> Plane {
    let width = code.width;
    let margin = if let Style::Margin(m) = style { m } else { 4 };
    let n = ((width + 2 * margin) as f64 * scale).round() as usize;
    let mut out = blank(n, n);
    let dark = |x: usize, y: usize| {
        let i = x + width * y;
        let logo = matches!(style, Style::Logo)
            && x.abs_diff(width / 2) < width / 10
            && y.abs_diff(width / 2) < width / 10;
        !logo && code.bits[i / 8] & (0x80 >> (i % 8)) != 0
    };
    // At integer scales all sixteen sample points fall in the same module.
    // Fractional pixels use the original 4 x 4 subpixel area approximation.
    let samples = if scale.fract() == 0.0 { 1 } else { 4 };
    let positions: Vec<_> = (0..n * samples)
        .map(|i| {
            let index = ((i as f64 + 0.5) / samples as f64 / scale) as usize;
            index.checked_sub(margin).filter(|&x| x < width)
        })
        .collect();
    for (y, ys) in positions.chunks(samples).enumerate() {
        for (x, xs) in positions.chunks(samples).enumerate() {
            let mut white = samples * samples;
            for &j in ys.iter().flatten() {
                for &i in xs.iter().flatten() {
                    white -= usize::from(dark(i, j));
                }
            }
            let p = (255 * white / (samples * samples)) as u8;
            let index = if matches!(style, Style::Rotate) {
                x * n + (n - 1 - y)
            } else {
                y * n + x
            };
            out.pixels[index] = match style {
                Style::Inverted => 255 - p,
                Style::Gray => 80 + p / 3,
                _ => p,
            };
        }
    }
    if let Style::Blur(sigma) = style {
        blur(&mut out.pixels, n, sigma);
    }
    out
}

fn blur(pixels: &mut [u8], n: usize, sigma: f64) {
    let weights: Vec<_> = (-3..=3)
        .map(|i| (-(i * i) as f64 / (2. * sigma * sigma)).exp())
        .collect();
    let total: f64 = weights.iter().sum();
    for vertical in [false, true] {
        let old = pixels.to_vec();
        for (index, p) in pixels.iter_mut().enumerate() {
            let (x, y) = (index % n, index / n);
            let mut sum = 0.;
            for (i, weight) in weights.iter().enumerate() {
                let offset = |k: usize| (k + i).saturating_sub(3).min(n - 1);
                let from = if vertical {
                    offset(y) * n + x
                } else {
                    y * n + offset(x)
                };
                sum += weight * f64::from(old[from]);
            }
            *p = (sum / total).round() as u8;
        }
    }
}

fn decode(image: Plane) -> Vec<Payload> {
    let crop = image.bounds;
    read(&[image], Some(crop), || false)
        .unwrap()
        .codes
        .into_iter()
        .map(|c| c.data)
        .collect()
}

fn check(v: usize, ec: usize, scale: f64, style: Style) {
    let image = raster(symbol(v, ec), scale, style);
    // Prove the high-density path itself works before calling the general
    // detector. Falling through on 37-L can keep the detector busy for minutes.
    if v >= 32 {
        let mut scan = Scan::default();
        assert!(scan.aligned(&image), "direct v{v} ec{ec} {scale}px");
        assert_eq!(scan.hits[0].bytes, format!("T{v}-{ec}").as_bytes());
    }
    assert!(
        decode(image) == [Payload::Text(format!("T{v}-{ec}"))],
        "v{v} ec{ec} {scale}px {style:?}"
    );
}

#[test]
fn integer_scales() {
    let mut count = 0;
    for v in 1..=10 {
        for ec in 0..4 {
            for s in 1..=8 {
                if cfg!(debug_assertions) && (ec != v % 4 || !matches!(s, 1 | 3)) {
                    continue;
                }
                check(v, ec, s as f64, Style::Plain);
                count += 1;
            }
        }
    }
    println!("integer 1–8px: {count}/{count}");
}

fn versions(start: usize, end: usize) {
    let mut count = 0;
    for v in start..=end {
        for ec in 0..4 {
            for s in [2., 3.] {
                if cfg!(debug_assertions)
                    && !(ec == 0 && s == 2. && (v == start || v == end || v == 37))
                {
                    continue;
                }
                check(v, ec, s, Style::Plain);
                count += 1;
            }
        }
    }
    println!("versions {start}–{end}: {count}/{count}");
}
#[test]
fn versions_11_20() {
    versions(11, 20);
}
#[test]
fn versions_21_26() {
    versions(21, 26);
}
#[test]
fn versions_27_29() {
    versions(27, 29);
}
#[test]
fn versions_30_31() {
    versions(30, 31);
}
#[test]
fn direct_grid_32_40() {
    versions(32, 40);
}

#[test]
fn fractional_scales() {
    let mut count = 0;
    for v in 1..=10 {
        for ec in 0..4 {
            if cfg!(debug_assertions) && (ec != 0 || !matches!(v, 1 | 5 | 10)) {
                continue;
            }
            for s in [2.25, 2.5, 3.33] {
                for style in [Style::Plain, Style::Inverted] {
                    check(v, ec, s, style);
                    count += 1;
                }
            }
        }
    }
    println!("fractional 2.25–3.33px: {count}/{count}");
}

#[test]
fn weak_fractional_band() {
    // Characterization, not a 100% requirement. The original 240 cases
    // yielded 0/80, 62/80 and 80/80. Never accept an incorrect payload.
    let mut hits = [0; 3];
    for v in 1..=10 {
        for ec in 0..4 {
            for (i, s) in [1.25, 1.5, 1.75].into_iter().enumerate() {
                for style in [Style::Plain, Style::Inverted] {
                    let got = decode(raster(symbol(v, ec), s, style));
                    if !got.is_empty() {
                        assert!(
                            got == [Payload::Text(format!("T{v}-{ec}"))],
                            "v{v} ec{ec} {s}px"
                        );
                        hits[i] += 1;
                    }
                }
            }
        }
    }
    let total = hits.iter().sum::<usize>();
    println!("weak 1.25/1.5/1.75px: {hits:?} of 80 each, {total}/240");
    // Per-scale floors prevent improvements at 1.25 px hiding other regressions.
    for (actual, floor) in hits.into_iter().zip([0, 62, 80]) {
        assert!(actual >= floor, "weak-band results {hits:?}");
    }
}

#[test]
fn appearance() {
    use Style::*;
    let mut count = 0;
    for v in 1..=10 {
        for ec in 0..4 {
            if cfg!(debug_assertions) && (ec != 3 || !matches!(v, 1 | 10)) {
                continue;
            }
            for style in [
                Inverted,
                Margin(1),
                Margin(2),
                Gray,
                Rotate,
                Blur(0.6),
                Blur(1.0),
                Logo,
            ] {
                if matches!(style, Logo) && ec != 3 {
                    continue;
                }
                check(v, ec, 4., style);
                count += 1;
            }
        }
    }
    println!("appearance: {count}/{count}");
}
#[test]
fn multiple_codes_in_reading_order() {
    for count in [2usize, 3, 4, 6] {
        let cases = if cfg!(debug_assertions) { 2 } else { 12 };
        for case in 0..cases {
            let step = if case % 2 == 0 { 128 } else { 240 };
            let w = step * count.min(3);
            let mut image = blank(w, step * count.div_ceil(3));
            let mut expected = vec![];
            for i in 0..count {
                let ec = if case % 3 == 0 { 0 } else { i % 4 };
                let style = if case % 4 < 2 && i % 2 == 1 {
                    Style::Inverted
                } else {
                    Style::Plain
                };
                let qr = raster(symbol(1, ec), 4., style);
                expected.push(Payload::Text(format!("T1-{ec}")));
                for (y, row) in qr.pixels.chunks(qr.bounds.w as usize).enumerate() {
                    let k = (i / 3 * step + y) * w + i % 3 * step;
                    image.pixels[k..k + row.len()].copy_from_slice(row);
                }
            }
            assert!(decode(image) == expected, "{count} codes, placement {case}");
        }
        println!("{count} codes: {cases}/{cases} placements");
    }
}

#[test]
fn text_encodings_binary_and_capacity() {
    use Payload::*;
    for (i, expected) in [
        Text("日本語\n2行目".into()),
        Text("日本".into()),
        Empty,
        Binary(3),
        Text("x".repeat(2953)),
        Text("日本".into()),
        Text("日本".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let image = raster(&SYMBOLS[160 + i], if i < 5 { 3. } else { 4. }, Style::Plain);
        assert!(decode(image) == [expected], "payload {i}");
    }
}
