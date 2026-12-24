// SPDX-License-Identifier: Apache-2.0
//! Extra S1 regimes from docs/scroll-research.md 7.4 items 2 and 3, and the
//! S1b checks of docs/scroll-design.md 9.2, on the same synthetic pages and
//! effects as the S1 matrix.
//!
//! (A) many consecutive 1-119 px steps, with a confirmation sample per position
//! (B) mid-motion frames fed straight to the matcher against a held reference
//! (C) no confirmation sample: each frame doubles as its own check
//! (D) a test-side offset search that scores only a predicted window, run
//!     through the product's validation (`push_by`); with the window disabled
//!     it is asserted step-for-step equal to the product
//! (E) S1b: continuous 17 ms frame sequences through the still gate
//! (F) S1b: late images, with and without the frame before the next movement
//! (G) S1b: position-only matching from one frame
//! (H) S1b: time per pair and per gate frame, BGRA
//!
//! B, C and D measure the matcher outside its contract and only print their
//! tallies: on 2026-12-23 the zero-wrong property did not hold for (B) moving
//! check samples and torn frames, (C) on the uniform table with an animated
//! region, or (D) whenever the window contains a period alias. In the product
//! such frames are kept from the matcher by the still gate, which (E) asserts.
//! B and D also run without the interim first-join guard, so the crop fixes
//! are measured on their own.
//! Run: cargo test --release -p kakitashi-features regimes -- --nocapture
//!
//! Outcomes: ok = joined at the true offset (half-pixel effect: +-1) with the
//! expected trim; wrong = any other join; degraded = joined a blurred frame at a
//! geometrically plausible offset (pixels in the strip are not the page);
//! undecided / still = abstained, nothing appended.
use super::*;

const STEPS: usize = 60;
const RUNS: usize = 3;

#[derive(Default, Clone, Copy, Debug)]
struct Tally {
    ok: usize,
    wrong: usize,
    degraded: usize,
    undecided: usize,
    still: usize,
}
impl Tally {
    fn add(&mut self, other: Tally) {
        self.ok += other.ok;
        self.wrong += other.wrong;
        self.degraded += other.degraded;
        self.undecided += other.undecided;
        self.still += other.still;
    }
    fn abstained(&self) -> usize {
        self.undecided + self.still
    }
}
impl std::fmt::Display for Tally {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ok {} wrong {} degraded {} abstained {} (undecided {} still {})",
            self.ok,
            self.wrong,
            self.degraded,
            self.abstained(),
            self.undecided,
            self.still
        )
    }
}

fn seed(page: &str, effect: usize, run: usize, salt: u64) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ salt;
    for b in page.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    (h ^ ((effect as u64) << 32) ^ ((run as u64) << 48)) | 1
}

/// Geometry and trim only. Valid for frames rendered cleanly at one position.
fn judge(label: &str, step: Step, truth: usize, stitch: &Stitcher<u8>, fx: Fx) -> Tally {
    let mut t = Tally::default();
    match step {
        Step::Appended(d) => {
            let trim = stitch.result.as_ref().unwrap().trim;
            if trim == fx.trim() && d.abs_diff(truth) <= usize::from(fx.sub) {
                t.ok = 1;
            } else {
                eprintln!("  WRONG {label}: got {d} truth {truth} trim {trim:?} {fx:?}");
                t.wrong = 1;
            }
        }
        Step::Still => t.still = 1,
        Step::Undecided => t.undecided = 1,
        Step::Limit => panic!("limit reached"),
    }
    t
}

/// Do the rows appended after a settled reference at `o` continue the page?
/// `lenient` accepts any value within rows r-1..=r+1 (fractional phases).
fn continues(
    page: &[u8],
    o: usize,
    stitch: &Stitcher<u8>,
    d: usize,
    fx: Fx,
    lenient: bool,
) -> bool {
    let r = stitch.result.as_ref().unwrap();
    let trim = r.trim;
    if trim != fx.trim() {
        return false;
    }
    let w = r.width;
    let rows = r.pixels.len() / w;
    (0..d).all(|i| {
        let row = &r.pixels[(rows - d + i) * w..(rows - d + i + 1) * w];
        let pr = o + H - trim.bottom + i;
        let frame_y = H - trim.bottom - d + i;
        row.iter().enumerate().all(|(j, &v)| {
            let x = j + trim.left;
            if fx.anim && (500..800).contains(&x) && (250..450).contains(&frame_y) {
                return true;
            }
            let p = |r: usize| page[r * PW + x];
            if lenient || fx.sub {
                // A fractional blend of half-pixel frames spans rows r-1..=r+2.
                let rows = pr - 1..=pr + 1 + usize::from(lenient && fx.sub);
                let lo = rows.clone().map(p).min().unwrap();
                let hi = rows.map(p).max().unwrap();
                v as u16 + 3 >= lo as u16 && v as u16 <= hi as u16 + 3
            } else {
                v.abs_diff(p(pr)) <= 3
            }
        })
    })
}

fn mean(frames: &[Vec<u8>], weights: &[f64]) -> Vec<u8> {
    let total: f64 = weights.iter().sum();
    (0..frames[0].len())
        .map(|i| {
            let s: f64 = frames
                .iter()
                .zip(weights)
                .map(|(f, w)| f[i] as f64 * w)
                .sum();
            (s / total).round() as u8
        })
        .collect()
}

// ---------------------------------------------------------------- (A) and (C)

/// Content moves 1-119 px between consecutive captured frames. After an
/// abstention the reference stays and the gap grows, as in continuous capture.
fn small_steps(
    p: &str,
    page: &[u8],
    fx: Fx,
    seed: u64,
    confirm: bool,
    late: bool,
) -> (Tally, bool) {
    let mut rng = Rng(seed);
    let mut cur = rng.r(0, 200);
    let loaded = |k: usize| Fx {
        lazy: fx.lazy && k == 0,
        ..fx
    };
    let first = frame(page, cur, loaded(0), 0, &mut rng);
    let check = if confirm {
        frame(page, cur, loaded(0), 0, &mut rng)
    } else {
        first.clone()
    };
    let mut stitch = Stitcher::new(PW, H, Still::assume(first, check)).unwrap();
    if late {
        // The image arrives after the position was held; the frame just before
        // the next movement shows it and becomes the confirmation sample.
        let shown = Fx { lazy: false, ..fx };
        assert!(stitch.confirm(frame(page, cur, shown, 0, &mut rng)));
    }
    let mut ref_pos = cur;
    let mut tally = Tally::default();
    for k in 1..=STEPS {
        let m = rng.r(1, 120);
        if cur + m + H + 2 >= PH {
            break;
        }
        cur += m;
        let next = frame(page, cur, loaded(k), k, &mut rng);
        let check = if confirm {
            frame(page, cur, loaded(k), k, &mut rng)
        } else {
            next.clone()
        };
        let truth = cur - ref_pos;
        let step = stitch.push(Still::assume(next, check));
        tally.add(judge(
            &format!("{} {p} step {k}", if confirm { "A" } else { "C-small" }),
            step,
            truth,
            &stitch,
            fx,
        ));
        if matches!(step, Step::Appended(_)) {
            ref_pos = cur;
        } else if truth > 440 {
            // Beyond 75% of the smallest trimmed height: overlap is lost for good.
            return (tally, false);
        }
    }
    (tally, true)
}

fn run_small(p: &str, confirm: bool) -> Tally {
    let data = page(p);
    let mut all = Tally::default();
    let mut lost = 0;
    for (e, (name, fx)) in effects().into_iter().enumerate() {
        let mut t = Tally::default();
        for run in 0..RUNS {
            let (r, finished) = small_steps(p, &data, fx, seed(p, e, run, 0xa), confirm, false);
            t.add(r);
            lost += usize::from(!finished);
        }
        eprintln!("  {p} {name}: {t}");
        all.add(t);
    }
    let tag = if confirm {
        "A small+confirm"
    } else {
        "C small no-confirm"
    };
    eprintln!("REGIME {tag} {p}: {all}; runs lost {lost}/{}", 10 * RUNS);
    if confirm {
        assert_eq!(all.wrong, 0, "repeated small steps joined wrongly on {p}");
    }
    all
}

/// S1 pair sampling (1-59, 60-299, 300-479 px; 50 non-overlapping pairs)
/// with each frame used as its own confirmation sample.
fn pairs_no_confirm(p: &str) -> (Tally, usize) {
    let data = page(p);
    let mut rng = Rng(seed(p, 0, 0, 0xc));
    let mut all = Tally::default();
    for (_, fx) in effects() {
        for k in 0..30 {
            let dy = match k % 3 {
                0 => rng.r(1, 60),
                1 => rng.r(60, 300),
                _ => rng.r(300, 480),
            };
            let o = rng.r(0, PH - 2 * H - 600);
            let a = frame(&data, o, fx, 0, &mut rng);
            let b = frame(&data, o + dy, fx, 1, &mut rng);
            let mut s = held_at(a.clone(), a, true);
            let step = s.push(Still::assume(b.clone(), b));
            all.add(judge(&format!("C-pairs {p}"), step, dy, &s, fx));
        }
    }
    let mut false_joins = 0;
    for _ in 0..50 {
        let o = rng.r(0, PH - 3 * H);
        let (_, fx) = effects()[rng.r(0, 10)];
        let dy = rng.r(H, H + 400);
        let a = frame(&data, o, fx, 0, &mut rng);
        let b = frame(&data, o + dy, fx, 1, &mut rng);
        let mut s = held_at(a.clone(), a, true);
        let step = s.push(Still::assume(b.clone(), b));
        false_joins += usize::from(matches!(step, Step::Appended(_)));
    }
    eprintln!("REGIME C pairs no-confirm {p}: {all}; no overlap {false_joins}/50 joined");
    (all, false_joins)
}

// ---------------------------------------------------------------------- (B)

/// Settled reference at `o`; the next frame is caught while content moves.
/// 0 moving check: next sharp at o+dy, its check sample already further on
/// 1 fractional: next and check rest at o+dy+{0.25,0.5,0.75}
/// 2 blur: next is the mean of positions o+dy..=o+dy+v (v 2-24), check identical
/// 3 tear: next is half new, half old (both directions), check identical
fn mid_motion(p: &str, guard: bool, salt: u64) -> [Tally; 4] {
    let data = page(p);
    let mut rng = Rng(seed(p, 0, 0, salt));
    let mut out = [Tally::default(); 4];
    for (_, fx) in effects() {
        for k in 0..30 {
            let dy = match k % 3 {
                0 => rng.r(1, 60),
                1 => rng.r(60, 300),
                _ => rng.r(300, 480),
            };
            let o = rng.r(0, PH - 2 * H - 600);
            for (variant, t) in out.iter_mut().enumerate() {
                let a = frame(&data, o, fx, 0, &mut rng);
                let a2 = frame(&data, o, fx, 0, &mut rng);
                let mut span = 0;
                let (b, b2) = match variant {
                    0 => {
                        let u = rng.r(1, 31);
                        (
                            frame(&data, o + dy, fx, 1, &mut rng),
                            frame(&data, o + dy + u, fx, 1, &mut rng),
                        )
                    }
                    1 => {
                        let f = [0.25, 0.5, 0.75][k % 3];
                        let mut sample = || {
                            let lo = frame(&data, o + dy, fx, 1, &mut rng);
                            let hi = frame(&data, o + dy + 1, fx, 1, &mut rng);
                            mean(&[lo, hi], &[1. - f, f])
                        };
                        (sample(), sample())
                    }
                    2 => {
                        span = rng.r(2, 25);
                        let frames: Vec<_> = (0..=span)
                            .map(|j| frame(&data, o + dy + j, fx, 1, &mut rng))
                            .collect();
                        let b = mean(&frames, &vec![1.; frames.len()]);
                        (b.clone(), b)
                    }
                    _ => {
                        let split = rng.r(150, 650);
                        let new = frame(&data, o + dy, fx, 1, &mut rng);
                        let old = frame(&data, o, fx, 1, &mut rng);
                        let (top, bottom) = if k % 2 == 0 {
                            (&new, &old)
                        } else {
                            (&old, &new)
                        };
                        let mut b = bottom.clone();
                        b[..split * PW].copy_from_slice(&top[..split * PW]);
                        (b.clone(), b)
                    }
                };
                let mut s = held_at(a, a2, guard);
                let step = s.push(Still::assume(b, b2));
                match step {
                    Step::Appended(d) => {
                        if continues(&data, o, &s, d, fx, variant == 1) {
                            t.ok += 1;
                        } else if variant == 2
                            && (dy..=dy + span).contains(&d)
                            && s.result.as_ref().unwrap().trim == fx.trim()
                        {
                            t.degraded += 1;
                        } else {
                            eprintln!(
                                "  WRONG B v{variant} k{k} {p} {fx:?} o={o} dy={dy} span={span} got {d} trim {:?} expected {:?}",
                                s.result.as_ref().unwrap().trim,
                                fx.trim()
                            );
                            t.wrong += 1;
                        }
                    }
                    Step::Still => t.still += 1,
                    Step::Undecided => t.undecided += 1,
                    Step::Limit => panic!(),
                }
            }
        }
    }
    for (name, t) in ["moving-check", "fractional", "blur", "tear"]
        .iter()
        .zip(&out)
    {
        eprintln!(
            "REGIME B {name} {p}{} salt {salt:#x}: {t}",
            guard_tag(guard)
        );
    }
    out
}

// ---------------------------------------------------------------------- (D)

/// Test-side copy of `offset`: candidates outside `window` are never scored,
/// so they can neither win nor make the search ambiguous.
fn offset_in(
    a: &[Vec<Row>],
    b: &[Vec<Row>],
    height: usize,
    window: Option<(usize, usize)>,
) -> Option<usize> {
    let score = |dy: usize, stride: usize| {
        let mut n = 0;
        let mut sums = [0u64; 3];
        for (p, q) in a.iter().zip(b) {
            if let Some(cost) = votes(p, q, dy, stride) {
                n += 1;
                for i in 0..3 {
                    sums[i] = if cost[i] > 400 {
                        u64::MAX
                    } else {
                        sums[i].saturating_add(cost[i])
                    };
                }
                if sums == [u64::MAX; 3] {
                    return None;
                }
            }
        }
        (n >= 2).then(|| sums.into_iter().min().unwrap() / n)
    };
    let mut best = None;
    let mut second = u64::MAX;
    let mut bounds = None;
    let mut last = None;
    for d in 1..=height * 3 / 4 {
        if window.is_some_and(|(lo, hi)| d < lo || d > hi) {
            continue;
        }
        if score(d, 5).is_none() {
            continue;
        }
        let Some(error) = score(d, 1) else { continue };
        let first = *bounds.get_or_insert(d);
        if d - first > 8 || last.is_some_and(|prev| d != prev + 1) {
            return None;
        }
        last = Some(d);
        if best.is_none_or(|(_, e)| error < e) {
            if let Some((_, e)) = best {
                second = e;
            }
            best = Some((d, error));
        } else {
            second = second.min(error);
        }
    }
    best.filter(|&(_, e)| second > e + 10).map(|(d, _)| d)
}

const MODELS: [&str; 5] = [
    "none",
    "exact+-8",
    "off-by-16..40",
    "scale+-25%",
    "upper-only",
];

/// The window each model would allow for a true offset `dy` (prediction
/// errors are cycled deterministically by case index `k`).
fn window(model: usize, dy: usize, k: usize) -> Option<(usize, usize)> {
    let around =
        |c: isize, tol: isize| Some(((c - tol).max(1) as usize, (c + tol).max(1) as usize));
    let dy = dy as isize;
    match model {
        0 => None,
        1 => around(dy, 8),
        2 => around(dy + [-24, -16, 16, 24, 40][k % 5], 8),
        3 => {
            // The sent amount is known, the app's px per notch is off by 20-25%.
            let p = dy as f64 * [0.8, 1.25][k % 2];
            Some((
                (p * 0.75).floor().max(1.) as usize,
                (p * 1.25).ceil() as usize,
            ))
        }
        _ => {
            // Mid-motion: content has moved at most the full sent amount.
            Some((1, (dy + dy / 2 * (k % 3) as isize / 2).max(1) as usize))
        }
    }
}

fn prediction(p: &str, guard: bool) -> [Tally; 5] {
    let data = page(p);
    let mut rng = Rng(seed(p, 0, 0, 0xd));
    let mut out = [Tally::default(); 5];
    let mut equal = 0;
    for (_, fx) in effects() {
        for k in 0..30 {
            let dy = match k % 3 {
                0 => rng.r(1, 60),
                1 => rng.r(60, 300),
                _ => rng.r(300, 480),
            };
            let o = rng.r(0, PH - 2 * H - 600);
            let a = frame(&data, o, fx, 0, &mut rng);
            let b = frame(&data, o + dy, fx, 1, &mut rng);
            let a2 = frame(&data, o, fx, 0, &mut rng);
            let b2 = frame(&data, o + dy, fx, 1, &mut rng);
            let mut product = held_at(a.clone(), a2.clone(), guard);
            let reference = product.push(Still::assume(b.clone(), b2.clone()));
            for (model, t) in out.iter_mut().enumerate() {
                let mut s = held_at(a.clone(), a2.clone(), guard);
                let w = window(model, dy, k);
                let step = s.push_by(Still::assume(b.clone(), b2.clone()), |l, r, h| {
                    offset_in(l, r, h, w)
                });
                if model == 0 {
                    assert_eq!(
                        step, reference,
                        "copied offset differs from product: {p} {fx:?} o={o} dy={dy}"
                    );
                    if let (Some(x), Some(y)) = (&s.result, &product.result) {
                        assert!(x.pixels == y.pixels && x.trim == y.trim);
                    }
                    equal += 1;
                }
                t.add(judge(
                    &format!("D {} {p} o={o}", MODELS[model]),
                    step,
                    dy,
                    &s,
                    fx,
                ));
            }
        }
    }
    // Content jumped past the frame while the prediction still says 1-479 px.
    let mut jumps = [0usize; 5];
    for k in 0..50 {
        let o = rng.r(0, PH - 3 * H);
        let (_, fx) = effects()[rng.r(0, 10)];
        let dy = rng.r(H, H + 400);
        let claimed = rng.r(1, 480);
        let a = frame(&data, o, fx, 0, &mut rng);
        let b = frame(&data, o + dy, fx, 1, &mut rng);
        let a2 = frame(&data, o, fx, 0, &mut rng);
        let b2 = frame(&data, o + dy, fx, 1, &mut rng);
        for (model, j) in jumps.iter_mut().enumerate() {
            let mut s = held_at(a.clone(), a2.clone(), guard);
            let w = window(model, claimed, k);
            let step = s.push_by(Still::assume(b.clone(), b2.clone()), |l, r, h| {
                offset_in(l, r, h, w)
            });
            if matches!(step, Step::Appended(_)) {
                *j += 1;
            }
        }
    }
    for (model, t) in out.iter_mut().enumerate() {
        t.wrong += jumps[model];
        eprintln!(
            "REGIME D {} {p}{}: {t}; no-overlap joins {}/50",
            MODELS[model],
            guard_tag(guard),
            jumps[model]
        );
    }
    eprintln!("  copy equal to product on {equal}/300 pairs");
    out
}

// ------------------------------------------------------------------ the tests

macro_rules! regime {
    ($($name:ident: $body:expr;)*) => {$(
        #[test]
        #[cfg_attr(debug_assertions, ignore = "full 1000x800 regimes: run cargo test --release -p kakitashi-features regimes")]
        fn $name() { $body }
    )*}
}

const PAGES: [&str; 7] = [
    "article", "code", "chat", "table", "sparse", "photo", "samerows",
];

fn each(f: impl Fn(&str) + Sync) {
    std::thread::scope(|s| {
        for p in PAGES {
            let f = &f;
            s.spawn(move || f(p));
        }
    });
}

regime! {
    a_small_steps_with_confirmation: each(|p| { run_small(p, true); });
    b_mid_motion: each(|p| { mid_motion(p, true, 0xb); });
    b_mid_motion_no_guard: each(|p| { mid_motion(p, false, 0xb); });
    b_mid_motion_new_seed: each(|p| { mid_motion(p, true, 0x5b1b); mid_motion(p, false, 0x5b1b); });
    c_small_steps_without_confirmation: each(|p| { run_small(p, false); });
    c_pairs_without_confirmation: each(|p| { pairs_no_confirm(p); });
    d_motion_prediction: each(|p| { prediction(p, true); });
    d_motion_prediction_no_guard: each(|p| { prediction(p, false); });
}

// ----------------------------------------------------------- S1b (E)-(H)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Label {
    Rest(usize),
    Moving,
}

const SEQUENCE: [&str; 4] = ["moving", "blur", "tear", "fractional-rest"];

#[derive(Default, Clone, Copy, Debug)]
struct Gated {
    sequences: usize,
    held_pairs: usize,
    moving_pairs: usize,
    alike: usize,
    settled: usize,
    join: Tally,
}

/// (E) Continuous capture through the still gate, one frame every 17 ms:
/// six frames held at `o`, the motion of the variant, eight frames (119 ms)
/// held at the new position. Every pair the gate releases is checked against the frame
/// labels: a pair whose span includes a moving frame, or frames of two
/// positions, counts as a moving pair. The first pair of each position goes to
/// the stitcher (the last frame before the input confirms the first), so the
/// join is judged too.
/// 0 moving: 1-6 sharp frames easing to the target, sometimes 1 px short
/// 1 blur: 1-3 frames each the mean of 2-24 positions
/// 2 tear: one or two frames half new, half old
/// 3 fractional-rest: sharp motion, then rest at a quarter-pixel phase
fn gate_sequences(p: &str) -> [Gated; 4] {
    let data = page(p);
    let mut rng = Rng(seed(p, 0, 0, 0xe));
    let mut out = [Gated::default(); 4];
    for (_, fx) in effects() {
        for k in 0..30 {
            let dy = match k % 3 {
                0 => rng.r(1, 60),
                1 => rng.r(60, 300),
                _ => rng.r(300, 480),
            };
            let o = rng.r(0, PH - 2 * H - 600);
            for (variant, g) in out.iter_mut().enumerate() {
                let sharp = |pos: usize, rng: &mut Rng| {
                    let label = if pos == o {
                        Label::Rest(0)
                    } else if pos == o + dy && variant != 3 {
                        Label::Rest(1)
                    } else {
                        Label::Moving
                    };
                    (frame(&data, pos, fx, usize::from(pos != o), rng), label)
                };
                let mut frames = Vec::new();
                for _ in 0..6 {
                    frames.push(sharp(o, &mut rng));
                }
                let start = frames.len();
                let ease = |i: usize, m: usize| {
                    let t = i as f64 / (m + 1) as f64;
                    o + (dy as f64 * (1. - (1. - t) * (1. - t))).round() as usize
                };
                match variant {
                    1 => {
                        for i in 1..=rng.r(1, 4) {
                            let at = ease(i, 3);
                            let span = rng.r(2, 25);
                            let parts: Vec<_> = (0..=span)
                                .map(|j| frame(&data, at + j, fx, 1, &mut rng))
                                .collect();
                            frames.push((mean(&parts, &vec![1.; parts.len()]), Label::Moving));
                        }
                    }
                    2 => {
                        for t in 0..1 + usize::from(k % 3 == 0) {
                            let split = rng.r(150, 650);
                            let new = frame(&data, o + dy, fx, 1, &mut rng);
                            let old =
                                frame(&data, if t == 0 { o } else { ease(1, 2) }, fx, 1, &mut rng);
                            let (top, bottom) = if k % 2 == 0 {
                                (&new, &old)
                            } else {
                                (&old, &new)
                            };
                            let mut b = bottom.clone();
                            b[..split * PW].copy_from_slice(&top[..split * PW]);
                            frames.push((b, Label::Moving));
                        }
                    }
                    _ => {
                        let m = rng.r(1, 7);
                        for i in 1..=m {
                            frames.push(sharp(ease(i, m), &mut rng));
                        }
                        if variant == 0 && dy > 1 && k % 2 == 0 {
                            frames.push(sharp(o + dy - 1, &mut rng));
                        }
                    }
                }
                let f = [0.25, 0.5, 0.75][k % 3];
                for _ in 0..8 {
                    if variant == 3 {
                        let lo = frame(&data, o + dy, fx, 1, &mut rng);
                        let hi = frame(&data, o + dy + 1, fx, 1, &mut rng);
                        frames.push((mean(&[lo, hi], &[1. - f, f]), Label::Rest(1)));
                    } else {
                        frames.push(sharp(o + dy, &mut rng));
                    }
                }
                g.sequences += 1;
                let mut gate = StillGate::new(PW, H);
                let mut stitch = None;
                let mut joined = false;
                for (i, (f, label)) in frames.iter().enumerate() {
                    if i == start {
                        // The input is sent: the last frame before it confirms.
                        if let Some(s) = stitch.as_mut() {
                            Stitcher::confirm(s, frames[i - 1].0.clone());
                        }
                        gate.reset();
                    }
                    if gate.push(17 * i as u64, f.clone()) != Gate::Still {
                        continue;
                    }
                    let pair = gate.still().unwrap();
                    g.held_pairs += 1;
                    let from = (0..=i).rev().find(|&j| frames[j].0 == pair.frame).unwrap();
                    let clean = matches!(label, Label::Rest(_))
                        && pair.check == *f
                        && frames[from..=i].iter().all(|(_, l)| l == label);
                    // A frame labelled moving may still show the same screen as
                    // the rest frame: every pixel within 8 levels outside the
                    // animated box (sub-threshold motion of a smooth photo).
                    let differs = |m: &[u8]| {
                        m.iter().zip(&pair.check).enumerate().any(|(j, (&u, &v))| {
                            let (x, y) = (j % PW, j / PW);
                            u.abs_diff(v) > 8
                                && !(fx.anim && (500..800).contains(&x) && (250..450).contains(&y))
                        })
                    };
                    if !clean {
                        let alike = frames[from..=i]
                            .iter()
                            .all(|(m, l)| *l != Label::Moving || !differs(m));
                        eprintln!(
                            "  {} {} {p} {fx:?} o={o} dy={dy}: frames {from}..={i} {:?}",
                            if alike { "ALIKE PAIR" } else { "MOVING PAIR" },
                            SEQUENCE[variant],
                            frames[from..=i].iter().map(|(_, l)| *l).collect::<Vec<_>>()
                        );
                        if alike {
                            g.alike += 1;
                        } else {
                            g.moving_pairs += 1;
                        }
                    }
                    match (label, stitch.as_mut()) {
                        (Label::Rest(0), None) => {
                            stitch = Some(Stitcher::new(PW, H, pair).unwrap());
                        }
                        (Label::Rest(1), Some(s)) if !joined => {
                            joined = true;
                            g.settled += 1;
                            let step = s.push(pair);
                            g.join.add(match step {
                                Step::Appended(d)
                                    if continues(&data, o, s, d, fx, variant == 3) =>
                                {
                                    Tally {
                                        ok: 1,
                                        ..Tally::default()
                                    }
                                }
                                Step::Appended(d) => {
                                    eprintln!(
                                        "  WRONG E {} {p} {fx:?} o={o} dy={dy} got {d} trim {:?}",
                                        SEQUENCE[variant],
                                        s.result.as_ref().unwrap().trim
                                    );
                                    Tally {
                                        wrong: 1,
                                        ..Tally::default()
                                    }
                                }
                                Step::Still => Tally {
                                    still: 1,
                                    ..Tally::default()
                                },
                                Step::Undecided => Tally {
                                    undecided: 1,
                                    ..Tally::default()
                                },
                                Step::Limit => panic!(),
                            });
                        }
                        _ => {}
                    }
                }
                if !joined {
                    eprintln!(
                        "  UNSETTLED {} {p} {fx:?} o={o} dy={dy} start {}",
                        SEQUENCE[variant],
                        stitch.is_some()
                    );
                }
            }
        }
    }
    for (name, g) in SEQUENCE.iter().zip(&out) {
        eprintln!(
            "REGIME E gate {name} {p}: sequences {} held pairs {} moving pairs {} (same screen within 8 levels {}) settled {} ({:.1}%); join {}",
            g.sequences,
            g.held_pairs,
            g.moving_pairs,
            g.alike,
            g.settled,
            100. * g.settled as f64 / g.sequences as f64,
            g.join
        );
    }
    out
}

/// (F) Late images: A's small steps on the lazy page, with the position's
/// check sample taken before the image arrived (as in A) or replaced by the
/// frame just before the next movement.
fn late_images(p: &str) -> [(Tally, usize); 2] {
    let data = page(p);
    let fx = effects()[7].1;
    assert!(fx.lazy);
    let mut out = [(Tally::default(), 0); 2];
    for (late, (t, joined)) in out.iter_mut().enumerate() {
        for run in 0..RUNS {
            let (r, _) = small_steps(p, &data, fx, seed(p, 7, run, 0xa), true, late == 1);
            *joined += usize::from(r.ok + r.wrong > 0);
            t.add(r);
        }
        eprintln!(
            "REGIME F late image {p} {}: {t}; runs with a join {joined}/{RUNS}",
            [
                "check before the image",
                "confirmed before the next movement"
            ][late]
        );
    }
    out
}

/// (G) Position only, from one frame: down, up and without overlap.
fn locating(p: &str) -> [Tally; 3] {
    let data = page(p);
    let mut rng = Rng(seed(p, 0, 0, 0x6));
    let mut out = [Tally::default(); 3];
    for (_, fx) in effects() {
        for k in 0..30 {
            let o = rng.r(H + 500, PH - 2 * H - 600);
            let a = frame(&data, o, fx, 0, &mut rng);
            let a2 = frame(&data, o, fx, 0, &mut rng);
            let s = Stitcher::new(PW, H, Still::assume(a, a2)).unwrap();
            for (case, t) in out.iter_mut().enumerate() {
                let d = match (case, k % 3) {
                    (2, _) => rng.r(H, H + 400),
                    (_, 0) => rng.r(1, 60),
                    (_, 1) => rng.r(60, 300),
                    _ => rng.r(300, 480),
                };
                let at = if case == 1 { o - d } else { o + d };
                let there = frame(&data, at, fx, 1, &mut rng);
                let slack = usize::from(fx.sub);
                let r = s.locate(&there);
                let right = match (case, r) {
                    (_, Located::Unknown) => None,
                    (0 | 2, Located::Below(x)) => Some(case == 0 && x.abs_diff(d) <= slack),
                    // Half-pixel frames sit 0.5 px lower than the reference.
                    (1, Located::Above(x)) => Some(x.abs_diff(d) <= slack),
                    _ => Some(false),
                };
                match right {
                    None => t.undecided += 1,
                    Some(true) => t.ok += 1,
                    Some(false) => {
                        eprintln!("  WRONG G {p} case {case} {fx:?} o={o} d={d} got {r:?}");
                        t.wrong += 1;
                    }
                }
            }
        }
    }
    for (name, t) in ["down", "up", "no overlap"].iter().zip(&out) {
        eprintln!("REGIME G locate {name} {p}: {t}");
    }
    out
}

/// (H) Time per pair for BGRA frames: stitcher creation plus one join, on
/// the S1 pair distribution. One thread, nothing else running.
fn timing(width: usize, height: usize) -> (f64, f64) {
    let pages = [page("article"), page("photo")];
    let mut rng = Rng(0x7177);
    // Article on the left, photo on the right of 1,000 px.
    let color = |o: usize| -> Vec<[u8; 4]> {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (y, x)))
            .map(|(y, x)| {
                let v = pages[x / PW % 2][(o + y) * PW + x % PW];
                [v, v.saturating_sub((x % 40) as u8), v / 2 + 100, 255]
            })
            .collect()
    };
    let (mut join, mut gate) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    let n = 30;
    for k in 0..n {
        let dy = [rng.r(1, 60), rng.r(60, 300), rng.r(300, 480)][k % 3];
        let o = rng.r(0, PH - 2 * H - 600);
        let (a, b) = (color(o), color(o + dy));
        let mut g = StillGate::new(width, height);
        let t = std::time::Instant::now();
        g.push(0, a.clone());
        g.push(60, a.clone());
        gate += t.elapsed() / 2;
        let t = std::time::Instant::now();
        let mut s = Stitcher::new(width, height, g.still().unwrap()).unwrap();
        std::hint::black_box(s.push(Still::assume(b.clone(), b)));
        join += t.elapsed();
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000. / n as f64;
    eprintln!(
        "TIMING {width}x{height} BGRA: {:.1} ms per pair (creation + join), {:.1} ms per gate frame",
        ms(join),
        ms(gate)
    );
    (ms(join), ms(gate))
}

regime! {
    e_still_gate_sequences: each(|p| {
        for g in gate_sequences(p) {
            assert_eq!(g.moving_pairs, 0, "a moving pair passed the gate on {p}");
            assert_eq!(g.join.wrong, 0, "a gated pair joined wrongly on {p}");
        }
    });
    f_late_images: each(|p| {
        let [_, (t, _)] = late_images(p);
        assert_eq!(t.wrong, 0);
    });
    g_position_only: each(|p| {
        for t in locating(p) {
            assert_eq!(t.wrong, 0, "wrong position on {p}");
        }
    });
    h_timing: {
        let (small, _) = timing(1000, 800);
        timing(1900, 1000);
        // Recorded in isolation; this bound only catches gross regressions
        // when other tests share the machine.
        assert!(small <= 180.);
    };
}
