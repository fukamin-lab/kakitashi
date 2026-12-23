// SPDX-License-Identifier: Apache-2.0
//! Extra S1 regimes from docs/scroll-research.md 7.4 items 2 and 3, on the same
//! synthetic pages and effects as the S1 matrix. Product code is unchanged.
//!
//! (A) many consecutive 1-119 px steps, with a confirmation sample per position
//! (B) mid-motion frames fed against a settled reference
//! (C) no confirmation sample: each frame doubles as its own check
//! (D) a test-side prototype that searches only a predicted offset window. It
//!     copies `push` and `offset`; the copy is proven step-for-step equal to the
//!     product matcher with the window disabled.
//!
//! Only (A) and the copy equivalence in (D) are asserted. On 2026-12-23 the
//! zero-wrong property did not hold for (B) moving check samples and torn frames,
//! (C) on the uniform table with an animated region, or (D) whenever the
//! window contains a period alias, so those tests only print their tallies.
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
fn small_steps(p: &str, page: &[u8], fx: Fx, seed: u64, confirm: bool) -> (Tally, bool) {
    let mut rng = Rng(seed);
    let mut cur = rng.r(0, 200);
    let loaded = |k: usize| Fx {
        lazy: fx.lazy && k == 0,
        ..fx
    };
    let first = frame(page, cur, loaded(0), 0, &mut rng);
    let mut reference_check = if confirm {
        frame(page, cur, loaded(0), 0, &mut rng)
    } else {
        first.clone()
    };
    let mut stitch = Stitcher::new(PW, H, first).unwrap();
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
        let step = stitch.push(&reference_check, next, &check);
        tally.add(judge(
            &format!("{} {p} step {k}", if confirm { "A" } else { "C-small" }),
            step,
            truth,
            &stitch,
            fx,
        ));
        if matches!(step, Step::Appended(_)) {
            reference_check = check;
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
            let (r, finished) = small_steps(p, &data, fx, seed(p, e, run, 0xa), confirm);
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
            let mut s = Stitcher::new(PW, H, a.clone()).unwrap();
            let step = s.push(&a, b.clone(), &b);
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
        let mut s = Stitcher::new(PW, H, a.clone()).unwrap();
        false_joins += usize::from(matches!(s.push(&a, b.clone(), &b), Step::Appended(_)));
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
fn mid_motion(p: &str) -> [Tally; 4] {
    let data = page(p);
    let mut rng = Rng(seed(p, 0, 0, 0xb));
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
                let mut s = Stitcher::new(PW, H, a).unwrap();
                let step = s.push(&a2, b, &b2);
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
        eprintln!("REGIME B {name} {p}: {t}");
    }
    out
}

// ---------------------------------------------------------------------- (D)

/// Test-side copy of `Stitcher::push`; only the offset search differs.
fn push_in(
    s: &mut Stitcher<u8>,
    previous_check: &[u8],
    next: Vec<u8>,
    next_check: &[u8],
    window: Option<(usize, usize)>,
) -> Step {
    let (w, h) = (s.width, s.height);
    if [previous_check.len(), next.len(), next_check.len()]
        .iter()
        .any(|&n| n != w * h)
    {
        return Step::Undecided;
    }
    let a = s.last.clone();
    let b = next.clone();
    if a.iter().zip(&b).all(|(&x, &y)| x.abs_diff(y) <= 4) {
        return Step::Still;
    }
    let trim = edges(&a, &b, w, h);
    let width = w.saturating_sub(trim.left + trim.right);
    let height = h.saturating_sub(trim.top + trim.bottom);
    if width < 2 * BAND || height < 64 || s.result.as_ref().is_some_and(|r| r.trim != trim) {
        return Step::Undecided;
    }
    fn bands<'a>(
        data: &'a [u8],
        check: &[u8],
        trim: Trim,
        w: usize,
        h: usize,
    ) -> Vec<Vec<Row<'a>>> {
        (trim.left..w - trim.right)
            .step_by(BAND)
            .map(|x| {
                let end = (x + BAND).min(w - trim.right);
                (trim.top..h - trim.bottom)
                    .map(|y| {
                        let range = y * w + x..y * w + end;
                        Row::new(&data[range.clone()], &check[range])
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    }
    let left = bands(&a, previous_check, trim, w, h);
    let right = bands(&b, next_check, trim, w, h);
    let Some(dy) = offset_in(&left, &right, height, window) else {
        return Step::Undecided;
    };
    let follows = |x: usize| {
        (trim.top..h - trim.bottom - dy).all(|y| a[(y + dy) * w + x].abs_diff(b[y * w + x]) <= 4)
    };
    if (trim.left > 0 && follows(trim.left - 1)) || (trim.right > 0 && follows(w - trim.right)) {
        return Step::Undecided;
    }
    let fixed_row = |y: usize, top: bool| {
        (trim.left..w - trim.right)
            .filter(|&x| {
                let i = y * w + x;
                let j = if top { i } else { i + dy * w };
                a[j].abs_diff(b[j]) <= 4 && a[i + dy * w].abs_diff(b[i]) > 8
            })
            .take(16)
            .count()
            >= 16
    };
    if (trim.top > 0 && !fixed_row(trim.top - 1, true))
        || (trim.bottom > 0 && !fixed_row(h - trim.bottom - dy, false))
    {
        return Step::Undecided;
    }
    let prior = s.result.as_ref().map_or(height, |r| r.pixels.len() / width);
    if prior + dy > MAX_ROWS || (prior + dy) * width > MAX_PIXELS {
        return Step::Limit;
    }
    let append = |out: &mut Vec<u8>, frame: &[u8], rows: usize| {
        for y in h - trim.bottom - rows..h - trim.bottom {
            out.extend_from_slice(&frame[y * w + trim.left..(y + 1) * w - trim.right]);
        }
    };
    let mut pixels = Vec::new();
    let last = s.last.clone();
    let dest = if let Some(r) = &mut s.result {
        &mut r.pixels
    } else {
        &mut pixels
    };
    if dest.try_reserve((prior + dy) * width - dest.len()).is_err() {
        return Step::Limit;
    }
    if dest.is_empty() {
        append(dest, &last, height);
    }
    append(dest, &next, dy);
    if s.result.is_none() {
        s.result = Some(ResultImage {
            width,
            pixels,
            trim,
        });
    }
    s.last = next;
    Step::Appended(dy)
}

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

fn prediction(p: &str) -> [Tally; 5] {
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
            let mut product = Stitcher::new(PW, H, a.clone()).unwrap();
            let reference = product.push(&a2, b.clone(), &b2);
            for (model, t) in out.iter_mut().enumerate() {
                let mut s = Stitcher::new(PW, H, a.clone()).unwrap();
                let step = push_in(&mut s, &a2, b.clone(), &b2, window(model, dy, k));
                if model == 0 {
                    assert_eq!(
                        step, reference,
                        "copied push differs from product: {p} {fx:?} o={o} dy={dy}"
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
            let mut s = Stitcher::new(PW, H, a.clone()).unwrap();
            if matches!(
                push_in(&mut s, &a2, b.clone(), &b2, window(model, claimed, k)),
                Step::Appended(_)
            ) {
                *j += 1;
            }
        }
    }
    for (model, t) in out.iter_mut().enumerate() {
        t.wrong += jumps[model];
        eprintln!(
            "REGIME D {} {p}: {t}; no-overlap joins {}/50",
            MODELS[model], jumps[model]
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
    b_mid_motion: each(|p| { mid_motion(p); });
    c_small_steps_without_confirmation: each(|p| { run_small(p, false); });
    c_pairs_without_confirmation: each(|p| { pairs_no_confirm(p); });
    d_motion_prediction: each(|p| { prediction(p); });
}
