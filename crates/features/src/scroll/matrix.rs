// SPDX-License-Identifier: Apache-2.0
//! Design spike's exact synthetic screens, effect order and xorshift stream.
use super::*;
use std::{process::Command, time::Instant};
const PW: usize = 1000;
const PH: usize = 9000;
const H: usize = 800;
struct Rng(u64);
impl Rng {
    fn n(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn r(&mut self, a: usize, b: usize) -> usize {
        a + (self.n() % (b - a) as u64) as usize
    }
}
#[derive(Clone, Copy, Default, Debug)]
struct Fx {
    head: usize,
    foot: usize,
    side: usize,
    float: bool,
    bar: bool,
    noise: bool,
    sub: bool,
    anim: bool,
    lazy: bool,
}
fn frame(p: &[u8], o: usize, fx: Fx, k: usize, rng: &mut Rng) -> Vec<u8> {
    let mut f = vec![0u8; PW * H];
    for y in 0..H {
        let a = &p[(o + y) * PW..(o + y + 1) * PW];
        let b = &p[(o + y + 1) * PW..(o + y + 2) * PW];
        // sub-pixel resampling: every second frame is drawn at +0.5 px
        for x in 0..PW {
            f[y * PW + x] = if fx.sub && k % 2 == 1 {
                ((a[x] as u16 + b[x] as u16) / 2) as u8
            } else {
                a[x]
            };
        }
    }
    if fx.lazy && k.is_multiple_of(2) {
        for y in 420..700 {
            for x in 300..800 {
                f[y * PW + x] = 225
            }
        }
    } // placeholder that later becomes content
    if fx.anim {
        for y in 250..450 {
            for x in 500..800 {
                f[y * PW + x] = (rng.n() % 256) as u8
            }
        }
    }
    let tex = |x: usize, y: usize| -> u8 {
        if (x / 7 + y / 5).is_multiple_of(3) || (x / 11) % 4 == y / 9 % 4 {
            60
        } else {
            235
        }
    };
    for y in 0..fx.head {
        for x in 0..PW {
            f[y * PW + x] = tex(x, y)
        }
    }
    for y in H - fx.foot..H {
        for x in 0..PW {
            f[y * PW + x] = tex(x + 3, y)
        }
    }
    for y in 0..H {
        for x in 0..fx.side {
            f[y * PW + x] = tex(x, y + x / 40)
        }
    }
    if fx.float {
        for y in H - 90..H - 26 {
            for x in PW - 110..PW - 46 {
                f[y * PW + x] = tex(x, y)
            }
        }
    }
    if fx.bar {
        let t = o * (H - 80) / PH;
        for y in 0..H {
            for x in PW - 12..PW {
                f[y * PW + x] = if y >= t && y < t + 80 { 120 } else { 240 }
            }
        }
    }
    if fx.noise {
        for v in &mut f {
            *v = (*v as i32 + (rng.n() % 5) as i32 - 2).clamp(0, 255) as u8
        }
    }
    f
}
fn effects() -> [(&'static str, Fx); 10] {
    [
        ("plain", Fx::default()),
        (
            "head+foot",
            Fx {
                head: 64,
                foot: 56,
                ..Fx::default()
            },
        ),
        (
            "sidebar",
            Fx {
                side: 220,
                ..Fx::default()
            },
        ),
        (
            "float+bar",
            Fx {
                float: true,
                bar: true,
                ..Fx::default()
            },
        ),
        (
            "noise",
            Fx {
                noise: true,
                ..Fx::default()
            },
        ),
        (
            "half-px",
            Fx {
                sub: true,
                ..Fx::default()
            },
        ),
        (
            "anim",
            Fx {
                anim: true,
                ..Fx::default()
            },
        ),
        (
            "lazy",
            Fx {
                lazy: true,
                ..Fx::default()
            },
        ),
        (
            "all-fixed",
            Fx {
                head: 64,
                foot: 56,
                side: 220,
                float: true,
                bar: true,
                ..Fx::default()
            },
        ),
        (
            "all+noise+anim",
            Fx {
                head: 64,
                foot: 56,
                side: 220,
                float: true,
                bar: true,
                noise: true,
                anim: true,
                ..Fx::default()
            },
        ),
    ]
}

// Use the tar bundled with Windows. Read only one named member to stdout.
fn page(name: &str) -> Vec<u8> {
    let result = Command::new("tar")
        .args([
            "-xOf",
            concat!(env!("CARGO_MANIFEST_DIR"), "/src/scroll/pages.tar.gz"),
            &format!("{name}.raw"),
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout.len(), PW * PH);
    result.stdout
}

impl Fx {
    fn trim(self) -> Trim {
        Trim {
            top: self.head,
            bottom: if self.float { 90 } else { self.foot },
            left: self.side,
            right: if self.bar { 12 } else { 0 },
        }
    }
}
/// A stitcher at a held position. `guard: false` measures the matcher without
/// the interim 60 px first-join rule.
fn held_at(first: Vec<u8>, check: Vec<u8>, guard: bool) -> Stitcher<u8> {
    let s = Stitcher::new(PW, H, Still::assume(first, check)).unwrap();
    if guard {
        s
    } else {
        s.without_first_join_guard()
    }
}

fn guard_tag(guard: bool) -> &'static str {
    if guard { "" } else { " (no first-join guard)" }
}

const PAIR_SEED: u64 = 88172645463325252;

/// Returns `[ok, undecided, still, wrong]` and the joins without overlap.
fn pairs(p: &str, page: &[u8], seed: u64, guard: bool) -> ([usize; 4], usize) {
    let mut rng = Rng(seed);
    let mut results = [0; 4];
    let mut elapsed = std::time::Duration::ZERO;
    let mut run = |o, dy, fx, rng: &mut Rng| {
        let a = frame(page, o, fx, 0, rng);
        let b = frame(page, o + dy, fx, 1, rng);
        let a2 = frame(page, o, fx, 0, rng);
        let b2 = frame(page, o + dy, fx, 1, rng);
        let t = Instant::now();
        let mut stitch = held_at(a, a2, guard);
        let step = stitch.push(Still::assume(b, b2));
        if matches!(step, Step::Appended(_)) {
            let trim = stitch.finish().trim;
            assert_eq!(trim, fx.trim(), "pair {p} {o} dy={dy}");
        }
        if dy < H {
            elapsed += t.elapsed();
        }
        step
    };
    for (n, fx) in effects() {
        for k in 0..30 {
            let dy = match k % 3 {
                0 => rng.r(1, 60),
                1 => rng.r(60, 300),
                _ => rng.r(300, 480),
            };
            let o = rng.r(0, PH - 2 * H - 600);
            let i = match run(o, dy, fx, &mut rng) {
                Step::Appended(d) if d.abs_diff(dy) <= 1 && p != "samerows" => 0,
                Step::Appended(d) => {
                    eprintln!("wrong pair {p} {n} {o}: expected {dy} got {d}");
                    3
                }
                Step::Still => 2,
                Step::Undecided => 1,
                Step::Limit => panic!(),
            };
            results[i] += 1;
        }
    }
    let mut false_joins = 0;
    for _ in 0..50 {
        let o = rng.r(0, PH - 3 * H);
        let (n, fx) = effects()[rng.r(0, 10)];
        let dy = rng.r(H, H + 400);
        if let Step::Appended(d) = run(o, dy, fx, &mut rng) {
            eprintln!("false join {p} {n} {o} dy={dy} d={d}");
            false_joins += 1;
        }
    }
    eprintln!(
        "PAIRS {p}{} seed {seed}: [ok, undecided, still, wrong] {results:?}; no overlap {false_joins}/50 joined; {:.2} ms/pair",
        guard_tag(guard),
        elapsed.as_secs_f64() * 1000. / 300.
    );
    assert_eq!(results[3] + false_joins, 0);
    (results, false_joins)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Complete,
    Stopped,
    Wrong,
}

fn consecutive(page: &[u8], fx: Fx, seed: u64, guard: bool) -> Outcome {
    let mut rng = Rng(seed);
    let start = rng.r(0, 200);
    let mut off = start;
    let mut k = 0;
    let first = frame(page, off, fx, k, &mut rng);
    let mut stitch = held_at(first.clone(), first, guard);
    let mut complete = true;
    let mut distance = 0;
    let loaded = |i| Fx {
        lazy: fx.lazy && i == 0,
        ..fx
    };
    while off + 500 + H + 2 < 5200 {
        let full = rng.r(120, 430);
        let mut advanced = false;
        for part in [full, full / 2, full / 4] {
            let b = frame(page, off + part, loaded(k + 1), k + 1, &mut rng);
            let a2 = frame(page, off, loaded(k), k, &mut rng);
            let b2 = frame(page, off + part, loaded(k + 1), k + 1, &mut rng);
            // The last frame before this movement confirms the current position.
            stitch.confirm(a2);
            if let Step::Appended(d) = stitch.push(Still::assume(b, b2)) {
                if d.abs_diff(part) > usize::from(fx.sub) {
                    eprintln!("wrong shift {d} actual {part}");
                    return Outcome::Wrong;
                }
                off += part;
                distance += d;
                k += 1;
                advanced = true;
                break;
            }
        }
        if !advanced {
            complete = false;
            break;
        }
    }
    let out = stitch.finish();
    if k == 0 {
        assert!(!complete);
        assert_eq!(out.pixels.len(), PW * H);
        return Outcome::Stopped;
    }
    let trim = fx.trim();
    if out.trim != trim
        || out.width != PW - trim.left - trim.right
        || out.pixels.len() != out.width * (distance + H - trim.top - trim.bottom)
    {
        eprintln!("wrong trim {:?} expected {trim:?}", out.trim);
        return Outcome::Wrong;
    }
    // Check every retained row, including partial results. The design allows
    // one pixel of drift per half-sampled step. Try the exact position first.
    let slack = if fx.sub { k + 1 } else { 0 };
    if distance.abs_diff(off - start) > slack {
        return Outcome::Wrong;
    }
    for (i, row) in out.pixels.chunks_exact(out.width).enumerate() {
        let y = i + trim.top;
        let matches = |r: usize| {
            let at = r * PW + trim.left;
            let original = &page[at..at + row.len()];
            if original == row {
                return true;
            }
            row.iter().enumerate().all(|(j, &v)| {
                let x = j + trim.left;
                let p = original[j];
                v.abs_diff(p) <= 3
                    || (fx.anim && (500..800).contains(&x))
                    || (fx.lazy && (420..700).contains(&y) && (300..800).contains(&x))
                    || (fx.sub
                        && v.abs_diff(((p as u16 + page[at + j + PW] as u16) / 2) as u8) <= 3)
            })
        };
        let pos = start + y;
        if !matches(pos) && !(pos.saturating_sub(slack)..=pos + slack).any(matches) {
            eprintln!("wrong pixels y={y} start={start}");
            return Outcome::Wrong;
        }
    }
    if complete {
        Outcome::Complete
    } else {
        Outcome::Stopped
    }
}

// Snapshot the old RNG before each run. A different retry count in one test
// must not alter the next 209 starting positions.
//
// The S1 floors (docs/scroll-design.md 9.1) apply to the matcher itself. The
// product adds the interim first-join rule (5.3), which blocks first joins
// under 60 px: it must stay at zero wrong, and its completion is reported.
fn matrix(p: &str) {
    let data = page(p);
    for guard in [false, true] {
        let mut seeds = include_str!("starts.txt")
            .lines()
            .filter(|line| line.split_whitespace().next() == Some(p));
        let mut results = [0; 3];
        for (name, fx) in effects() {
            for _ in 0..3 {
                let mut fields = seeds.next().unwrap().split_whitespace();
                assert_eq!(fields.nth(1), Some(name));
                let seed = fields.next().unwrap().parse().unwrap();
                let outcome = consecutive(&data, fx, seed, guard);
                if outcome == Outcome::Wrong {
                    eprintln!("{outcome:?} {p} {name} {seed}");
                }
                if name == "plain" && matches!(p, "article" | "code" | "table" | "chat") {
                    assert_eq!(outcome, Outcome::Complete);
                }
                if p == "samerows" {
                    assert_eq!(outcome, Outcome::Stopped);
                }
                results[outcome as usize] += 1;
            }
        }
        assert!(seeds.next().is_none());
        let tag = guard_tag(guard);
        eprintln!("RUNS {p}{tag}: [complete, stopped, wrong] {results:?}");
        if matches!(p, "article" | "code" | "chat" | "table") {
            let clean = (1..=20)
                .filter(|i| {
                    let r = consecutive(&data, Fx::default(), i * 1234567, guard);
                    assert_ne!(r, Outcome::Wrong);
                    r == Outcome::Complete
                })
                .count();
            eprintln!("PLAIN {p}{tag}: {clean}/20");
            assert!(clean >= 19);
        }
        let (pairs, _) = pairs(p, &data, PAIR_SEED, guard);
        assert_eq!(results[2], 0);
        if !guard {
            let floor = match p {
                "samerows" => 0,
                "sparse" => 15,
                "photo" => 21,
                "table" => 24,
                _ => 27,
            };
            assert!(results[0] >= floor);
            assert!(p == "samerows" || pairs[0] >= 200);
        }
    }
}

/// S1b (docs/scroll-design.md 9.2): 2,100 more pairs on a seed never used to
/// tune the matcher.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "full 1000x800 matrix: run cargo test --release -p kakitashi-features scroll"
)]
fn pairs_on_a_new_seed() {
    std::thread::scope(|s| {
        for p in [
            "article", "code", "chat", "table", "sparse", "photo", "samerows",
        ] {
            s.spawn(move || {
                let data = page(p);
                pairs(p, &data, 0x2545_f491_4f6c_dd1d, true);
                pairs(p, &data, 0x2545_f491_4f6c_dd1d, false);
            });
        }
    });
}

macro_rules! corpus {
    ($($name:ident),*)=>{$(
        #[test]
        #[cfg_attr(debug_assertions, ignore = "full 1000x800 matrix: run cargo test --release -p kakitashi-features scroll")]
        fn $name(){matrix(stringify!($name));}
    )*}
}
corpus!(article, code, chat, table, sparse, photo, samerows);

mod regimes;
