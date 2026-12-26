// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::prep::*;

fn recognize(engine: &OcrEngine, a: &[u8], w: usize, h: usize, cubic: bool) -> String {
    let mut lines = vec![];
    for (y, end, lo, hi) in tiles(h) {
        let (gray, width, height) = resize(&a[y * w..end * w], w, end - y, 2, cubic);
        let dw = DataWriter::new().unwrap();
        dw.WriteBytes(&gray).unwrap();
        let sb = SoftwareBitmap::CreateCopyFromBuffer(
            &dw.DetachBuffer().unwrap(),
            BitmapPixelFormat::Gray8,
            width as i32,
            height as i32,
        )
        .unwrap();
        let result = engine.RecognizeAsync(&sb).unwrap().join().unwrap();
        for l in result.Lines().unwrap() {
            let mut row = Line::default();
            for word in l.Words().unwrap() {
                let r = word.BoundingRect().unwrap();
                row.push(
                    r.X,
                    r.Y + 2. * y as f32,
                    r.Width,
                    r.Height,
                    &word.Text().unwrap().to_string_lossy(),
                );
            }
            let center = (row.y + row.height / 2.) / 2. - PAD as f32;
            if (lo == 0 || center >= lo as f32) && (hi == h || center < hi as f32) {
                lines.push(row);
            }
        }
    }
    arrange(lines)
}
fn gray(c: &Cond, lines: &[String]) -> (Vec<u8>, usize, usize) {
    let (bgra, w, h) = render(c, lines);
    let a = bgra
        .chunks_exact(4)
        .map(|p| ((77 * p[2] as u32 + 150 * p[1] as u32 + 29 * p[0] as u32) >> 8) as u8)
        .collect();
    (a, w as usize, h as usize)
}
pub fn run(args: &[String]) {
    set_pmv2();
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let engine = engine_ja();
    let out = Path::new(&args[3]);
    fs::create_dir_all(out).unwrap();
    let corpus = fs::read_to_string(&args[2]).unwrap();
    let mut cache = std::collections::HashMap::new();
    if args[1] == "time" {
        let mut c = conditions()[0].clone();
        c.px = 13;
        let lines: Vec<_> = corpus
            .lines()
            .filter_map(|s| s.strip_prefix("ui\t"))
            .map(str::to_owned)
            .collect();
        for (count, width, height) in [
            (0, 800, 600),
            (3, 800, 160),
            (43, 800, 600),
            (92, 1920, 1080),
        ] {
            let mut page = vec![255u8; width * height];
            if count > 0 {
                // Render each row independently to control line pitch.
                for (i, line) in lines.iter().take(count).enumerate() {
                    let (data, w, h) = gray(&c, std::slice::from_ref(line));
                    let y0 = i * (height - 8) / count;
                    for y in 0..(h - 48).min((height - 8) / count) {
                        let pixels = &data[(y + 24) * w..(y + 25) * w];
                        for x in 0..width {
                            page[(y0 + y) * width + x] = pixels[x % w];
                        }
                    }
                }
            }
            let mut times = vec![];
            for _ in 0..10 {
                let start = Instant::now();
                let _ = recognize(&engine, &page, width, height, false);
                times.push(start.elapsed().as_millis());
            }
            times.sort_unstable();
            println!(
                "rows={count} median={} max={} ms {:?}",
                (times[4] + times[5]) / 2,
                times[9],
                times
            );
        }
        return;
    }
    let test = |id: &str, idx: usize, img: (Vec<u8>, usize, usize), truth: String| {
        let (a, w, h) = img;
        let base = out.join(format!("{id}.{idx}"));
        let name = |ext: &str| base.with_extension(format!("{idx}.{ext}"));
        fs::write(name("ref"), truth).unwrap();
        let mut data = Vec::new();
        data.extend((w as u32).to_le_bytes());
        data.extend((h as u32).to_le_bytes());
        data.extend(&a);
        fs::write(name("gray"), data).unwrap();
        let start = Instant::now();
        let text = recognize(&engine, &a, w, h, args[1] == "w2");
        fs::write(name("txt"), text).unwrap();
        println!("{id}.{idx} {w} {h} {}", start.elapsed().as_millis());
    };
    if args[1] == "extra" {
        let mut c = conditions()[0].clone();
        for (i, s) in corpus.lines().enumerate() {
            c.px = [13, 15, 16, 18, 20][i % 5];
            c.dark = i % 2 == 1;
            test(
                s.split_once('\t').unwrap().0,
                i,
                gray(&c, &[s.split_once('\t').unwrap().1.to_string()]),
                s.split_once('\t').unwrap().1.to_string(),
            );
        }
        for i in 0..20 {
            test(
                "blank",
                i,
                (vec![(i * 13) as u8; 480 * 160], 480, 160),
                String::new(),
            );
        }
        return;
    }
    let mut manifest = String::new();
    let lane = args.get(4).map(|s| s.parse::<usize>().unwrap());
    let mut number = 0;
    for c in conditions().into_iter().filter(|c| c.upscale == 1) {
        let key = (c.cat, c.font, c.px, c.dark);
        let id = cache.entry(key).or_insert_with(|| c.id.clone());
        manifest.push_str(&format!("{}\t{}\t{}\n", c.id, id, c.px));
        if *id != c.id {
            continue;
        }
        number += 1;
        if lane.is_some_and(|n| number % 2 != n) {
            continue;
        }
        let rows: Vec<_> = corpus
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .filter(|(cat, _)| *cat == c.cat)
            .map(|(_, s)| s.to_owned())
            .collect();
        for (i, lines) in rows.chunks(60).enumerate() {
            test(id, i, gray(&c, lines), lines.join("\n").replace(" | ", " "));
        }
    }
    if lane != Some(1) {
        fs::write(out.join("manifest.tsv"), manifest).unwrap();
    }
}
