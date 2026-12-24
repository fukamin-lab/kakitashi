// SPDX-License-Identifier: Apache-2.0
//! Downward-only stitching of held frames. No window, wheel or timer state.
//!
//! Only a [`Still`] pair reaches the joiner, and outside tests only
//! [`StillGate`] makes one: two frames of one held screen at least
//! [`HOLD_MS`] apart, every frame between them the same. A single frame is
//! only ever located ([`Stitcher::locate`]), never joined. Frames caught in
//! motion are never joined (docs/scroll-design.md 4.1, 4.2 and 5.3).
#[cfg(test)]
mod matrix;
#[cfg(test)]
mod tests;

const MAX_ROWS: usize = 32_000;
const MAX_PIXELS: usize = 32_000_000;
const BAND: usize = 64;
const CELL: usize = 8;
/// A screen counts as held once two equal frames are this far apart.
pub const HOLD_MS: u64 = 50;
/// Interim: the first join needs this much motion (docs/scroll-design.md 5.3).
const FIRST_JOIN: usize = 60;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Trim {
    pub top: usize,
    pub bottom: usize,
    pub left: usize,
    pub right: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Appended(usize),
    Still,
    Undecided,
    Limit,
}

/// Where one frame lies relative to the last joined frame. Guidance only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Located {
    Same,
    Below(usize),
    Above(usize),
    Unknown,
}

pub struct ResultImage<P> {
    pub pixels: Vec<P>,
    pub width: usize,
    pub trim: Trim,
}

/// Two samples of one held screen: the frame to join and a later check.
pub struct Still<P> {
    frame: Vec<P>,
    check: Vec<P>,
}
impl<P> Still<P> {
    /// Tests only: declare two frames to be samples of one held screen.
    #[cfg(test)]
    pub(crate) fn assume(frame: Vec<P>, check: Vec<P>) -> Self {
        Self { frame, check }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// The screen moved: a new run starts with this frame.
    Moving,
    /// The same screen, not yet held long enough, or not held at this frame.
    Settling,
    /// Held: [`StillGate::still`] returns the pair.
    Still,
}

/// Change is tracked per tile of 64 px by this many rows.
const TILE_ROWS: usize = 32;
/// A tile counts as animated once it changed in this many frames in a row of
/// the run. Transient frames of a motion (blends, tears) last fewer.
const ANIMATED: u8 = 4;

struct Run<P> {
    first: Vec<P>,
    gray: Vec<u8>,
    since: u64,
    latest: Vec<P>,
    previous: Vec<u8>,
    at: u64,
    frames: usize,
    step: u32,
    /// Per tile: changes since `first`, and the step of the last one.
    tiles: Vec<(u8, u32)>,
    held: bool,
}

/// Selects held screens from a continuous capture.
///
/// A frame belongs to the current run while at most half of the textured
/// rows differ from the run's first frame ([`held`]) and the change since the
/// previous frame is not a vertical displacement ([`displaced`]). That alone
/// cannot tell every small motion beside large fixed strips from animation,
/// so change is also followed per tile over time. A tile that changed since the first frame
/// counts as animation only while it keeps changing: it must have changed
/// in [`ANIMATED`] frames and in the latest frame. A tile that changed and then stayed
/// quiet for two frames was a one-off change (the end of a motion, a torn
/// frame, a late image): the hold restarts with the latest frame. A pair is
/// released only from a frame at which every changed tile is animating and the
/// run spans [`HOLD_MS`].
///
/// Call [`StillGate::reset`] after sending input. The first held pair after
/// that is for [`Stitcher::push`]; the last frame before the next input is
/// for [`Stitcher::confirm`].
pub struct StillGate<P> {
    width: usize,
    height: usize,
    run: Option<Run<P>>,
}

impl<P: Pixel> StillGate<P> {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            run: None,
        }
    }
    /// Frames captured before an input was sent must not decide what follows.
    pub fn reset(&mut self) {
        self.run = None;
    }
    /// Feed every captured frame with its capture time in milliseconds.
    pub fn push(&mut self, at_ms: u64, frame: Vec<P>) -> Gate {
        let (w, h) = (self.width, self.height);
        if w.checked_mul(h) != Some(frame.len()) {
            self.run = None;
            return Gate::Moving;
        }
        let g = gray(&frame);
        let columns = w.div_ceil(BAND);
        let tiles = h.div_ceil(TILE_ROWS) * columns;
        let fresh = |frame: Vec<P>, g: Vec<u8>| Run {
            first: frame.clone(),
            gray: g.clone(),
            since: at_ms,
            latest: frame,
            previous: g,
            at: at_ms,
            frames: 1,
            step: 0,
            tiles: vec![(0, 0); tiles],
            held: false,
        };
        let Some(run) = self
            .run
            .as_mut()
            .filter(|run| at_ms >= run.at && held(&run.gray, &g, w, h))
        else {
            let moving = self.run.is_some();
            self.run = Some(fresh(frame, g));
            return if moving { Gate::Moving } else { Gate::Settling };
        };
        run.step += 1;
        let mut changed = Vec::new();
        for y in 0..h {
            for x in (0..w).step_by(BAND) {
                let range = y * w + x..y * w + (x + BAND).min(w);
                let (p, q) = (&run.previous[range.clone()], &g[range]);
                let span = |r: &[u8]| r.iter().max().unwrap() - r.iter().min().unwrap();
                if (span(p) >= 12 || span(q) >= 12)
                    && p.iter().zip(q).any(|(u, v)| u.abs_diff(*v) > 4)
                {
                    changed.push((y, x / BAND));
                    let tile = &mut run.tiles[y / TILE_ROWS * columns + x / BAND];
                    if tile.1 != run.step {
                        tile.0 = tile.0.saturating_add(1);
                    }
                    tile.1 = run.step;
                }
            }
        }
        let tiles_now = &run.tiles;
        let animating = |y: usize, n: usize| tiles_now[y / TILE_ROWS * columns + n].0 >= 2;
        if displaced(&run.previous, &g, &changed, animating, w, h) {
            *run = fresh(frame, g);
            return Gate::Moving;
        }
        let step = run.step;
        if run.tiles.iter().any(|&(n, last)| n > 0 && step - last >= 2) {
            *run = fresh(frame, g);
            return Gate::Settling;
        }
        run.latest = frame;
        run.previous = g;
        run.at = at_ms;
        run.frames += 1;
        run.held = run.at - run.since >= HOLD_MS
            && run
                .tiles
                .iter()
                .all(|&(n, last)| n == 0 || (n >= ANIMATED && last == step));
        if run.held {
            Gate::Still
        } else {
            Gate::Settling
        }
    }
    /// The first and latest frame of the current run, while it is held.
    pub fn still(&self) -> Option<Still<P>> {
        let run = self.run.as_ref()?;
        run.held.then(|| Still {
            frame: run.first.clone(),
            check: run.latest.clone(),
        })
    }
}

pub struct Stitcher<P> {
    width: usize,
    height: usize,
    last: Vec<P>,
    last_check: Vec<P>,
    first_join: usize,
    result: Option<ResultImage<P>>,
}

pub trait Pixel: Copy {
    fn gray(self) -> u8;
}
impl Pixel for [u8; 4] {
    fn gray(self) -> u8 {
        let [b, g, r, _] = self;
        ((29 * b as u32 + 150 * g as u32 + 77 * r as u32) >> 8) as u8
    }
}
#[cfg(test)]
impl Pixel for u8 {
    fn gray(self) -> u8 {
        self
    }
}

fn gray<P: Pixel>(v: &[P]) -> Vec<u8> {
    v.iter().map(|p| p.gray()).collect()
}

/// One held screen: at most half of the textured rows may change (animation,
/// late images). Change in more rows counts as motion. docs/scroll-design.md
/// 4.2 sets a third as a provisional value; an animated box or a late image
/// covers more than a third of the textured rows on the S1 text pages.
fn held(a: &[u8], b: &[u8], w: usize, h: usize) -> bool {
    let (changed, textured) = changed_share(a, b, w, h);
    changed * 2 <= textured
}

/// Is the change from `prev` to `cur` in the `changed` 64 px segments
/// explained by one vertical displacement? Each changed pixel must come from
/// the previous frame some rows away; it may lie between two adjacent source
/// rows (fractional positions), and a tenth of them may miss (noise). Animation, late images and
/// other new content are not displaced copies of the previous frame: a random
/// segment fails within a few pixels, so samples essentially never agree on
/// one shift, while motion beside a large animated area still gives a dozen.
/// Segments of `animating` tiles are left out when enough others remain.
fn displaced(
    prev: &[u8],
    cur: &[u8],
    changed: &[(usize, usize)],
    animating: impl Fn(usize, usize) -> bool,
    w: usize,
    h: usize,
) -> bool {
    let columns = |n: usize| n * BAND..((n + 1) * BAND).min(w);
    // Only pixels that changed in place can show where they came from.
    let moved = |y: usize, n: usize| {
        columns(n).filter(move |&x| cur[y * w + x].abs_diff(prev[y * w + x]) > 4)
    };
    let mut informative: Vec<_> = changed
        .iter()
        .copied()
        .filter(|&(y, n)| moved(y, n).count() >= 8)
        .collect();
    let quiet: Vec<_> = informative
        .iter()
        .copied()
        .filter(|&(y, n)| !animating(y, n))
        .collect();
    if quiet.len() >= 12 {
        informative = quiet;
    }
    if informative.len() < 12 {
        return false;
    }
    let samples: Vec<_> = informative
        .iter()
        .step_by(informative.len().div_ceil(256))
        .collect();
    let fits = |y: usize, n: usize, r0: usize| {
        let allowed = moved(y, n).count() / 10;
        let mut misses = 0;
        for x in moved(y, n) {
            let (c, p, q) = (cur[y * w + x], prev[r0 * w + x], prev[(r0 + 1) * w + x]);
            if (c as u16 + 4) < p.min(q) as u16 || c as u16 > p.max(q) as u16 + 4 {
                misses += 1;
                if misses > allowed {
                    return false;
                }
            }
        }
        true
    };
    let range = (h * 3 / 4) as isize;
    // Each shift tests source rows s and s+1 away from zero, so no pair of
    // rows contains the row itself.
    (-range..=range).filter(|&s| s != 0).any(|s| {
        let (mut hits, mut seen) = (0, 0);
        for &&(y, n) in &samples {
            let r0 = y as isize + if s > 0 { s } else { s - 1 };
            if r0 < 0 || r0 + 1 >= h as isize {
                continue;
            }
            seen += 1;
            hits += usize::from(fits(y, n, r0 as usize));
        }
        hits >= 12 && hits * 20 >= seen
    })
}

/// Textured 64 px row segments of two frames, and how many of them changed.
fn changed_segments(a: &[u8], b: &[u8], w: usize, h: usize) -> (usize, usize) {
    let (mut textured, mut changed) = (0usize, 0usize);
    for y in 0..h {
        for x in (0..w).step_by(BAND) {
            let range = y * w + x..y * w + (x + BAND).min(w);
            let (p, q) = (&a[range.clone()], &b[range]);
            let span = |r: &[u8]| r.iter().max().unwrap() - r.iter().min().unwrap();
            if span(p) >= 12 || span(q) >= 12 {
                textured += 1;
                changed += usize::from(p.iter().zip(q).any(|(u, v)| u.abs_diff(*v) > 4));
            }
        }
    }
    (changed, textured)
}

/// Textured rows of two frames, and how many of them changed. Texture and
/// change are judged per 64 px segment, so a flat area changing to another
/// flat value shows no motion. Whole rows, not segments, are counted: fixed
/// textured strips beside the content must not dilute a small motion.
fn changed_share(a: &[u8], b: &[u8], w: usize, h: usize) -> (usize, usize) {
    let (mut textured, mut changed) = (0usize, 0usize);
    for y in 0..h {
        let (mut t, mut c) = (false, false);
        for x in (0..w).step_by(BAND) {
            let range = y * w + x..y * w + (x + BAND).min(w);
            let (p, q) = (&a[range.clone()], &b[range]);
            let span = |r: &[u8]| r.iter().max().unwrap() - r.iter().min().unwrap();
            if span(p) >= 12 || span(q) >= 12 {
                t = true;
                c = c || p.iter().zip(q).any(|(u, v)| u.abs_diff(*v) > 4);
            }
        }
        textured += usize::from(t);
        changed += usize::from(c);
    }
    (changed, textured)
}

fn bands<'a, P: Pixel>(
    data: &'a [u8],
    check: &[P],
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

impl<P: Pixel> Stitcher<P> {
    pub fn new(width: usize, height: usize, first: Still<P>) -> Option<Self> {
        if width < 2 * BAND
            || !(64..=MAX_ROWS).contains(&height)
            || first.frame.len() > MAX_PIXELS
            || width.checked_mul(height)? != first.frame.len()
            || first.check.len() != first.frame.len()
        {
            return None;
        }
        Some(Self {
            width,
            height,
            last: first.frame,
            last_check: first.check,
            first_join: FIRST_JOIN,
            result: None,
        })
    }

    /// Tests only: measure the matcher without the interim first-join guard.
    #[cfg(test)]
    pub(crate) fn without_first_join_guard(mut self) -> Self {
        self.first_join = 1;
        self
    }

    /// Join the next held screen. Changed rows between its two samples, and
    /// between the two samples of the current position, are left out.
    /// All non-Appended outcomes leave the current position and image intact.
    pub fn push(&mut self, next: Still<P>) -> Step {
        self.push_by(next, |a, b, height| offset(a, b, height, false))
    }

    /// `push` with the offset search as a parameter, so tests can measure
    /// other searches through the same validation.
    fn push_by(
        &mut self,
        next: Still<P>,
        search: impl Fn(&[Vec<Row>], &[Vec<Row>], usize) -> Option<usize>,
    ) -> Step {
        let previous_check = std::mem::take(&mut self.last_check);
        let Still { frame, check } = next;
        let step = self.join(&previous_check, frame, &check, search);
        self.last_check = if matches!(step, Step::Appended(_)) {
            check
        } else {
            previous_check
        };
        step
    }

    /// Replace the check sample of the current position with a later frame of
    /// the same position: the last one before the next input is sent.
    /// Content that appeared or changed since the joined frame (late images,
    /// animation) is then left out of the next match, which only removes
    /// evidence. No input was sent in between, so only a different screen must
    /// be refused: at most two thirds of the textured 64 px segments may
    /// differ. An animated box can cover more than half of a sparse page
    /// (54% of the segments on the S1 sparse page). Keeps the old check and
    /// returns false otherwise.
    pub fn confirm(&mut self, later: Vec<P>) -> bool {
        let (w, h) = (self.width, self.height);
        if later.len() != w * h {
            return false;
        }
        let (changed, textured) = changed_segments(&gray(&self.last), &gray(&later), w, h);
        if changed * 3 > textured * 2 {
            return false;
        }
        self.last_check = later;
        true
    }

    /// Position only, from a single frame: for guidance during manual capture
    /// and recovery. Never joins and never changes state. The frame has no
    /// check sample of its own: rows animating at the same screen position in
    /// the current position are left out of it too. The answer passes the same
    /// crop checks as a join, and before the first join the same 60 px rule.
    /// Any ambiguity, including candidates rejected by only a minority of bands
    /// and repeated content behind identical frames, gives `Unknown`.
    pub fn locate(&self, frame: &[P]) -> Located {
        let (w, h) = (self.width, self.height);
        if frame.len() != w * h {
            return Located::Unknown;
        }
        let a = gray(&self.last);
        let pc = gray(&self.last_check);
        let b = gray(frame);
        let same = a.iter().zip(&b).all(|(&x, &y)| x.abs_diff(y) <= 4);
        // Identical frames show no fixed strips: search the known crop or all.
        let trim = match &self.result {
            Some(r) => r.trim,
            None if same => Trim::default(),
            None => edges(&a, &b, w, h),
        };
        let width = w.saturating_sub(trim.left + trim.right);
        let height = h.saturating_sub(trim.top + trim.bottom);
        if width < 2 * BAND || height < 64 {
            return Located::Unknown;
        }
        let here = bands(&a, &self.last_check, trim, w, h);
        let mut there = bands(&b, frame, trim, w, h);
        for (p, q) in there.iter_mut().zip(&here) {
            for (r, s) in p.iter_mut().zip(q) {
                r.changed |= s.changed;
            }
        }
        if same {
            let aliased =
                |p: &[Vec<Row>], q: &[Vec<Row>]| (1..=height * 3 / 4).any(|d| agrees(p, q, d));
            return if aliased(&here, &there) || aliased(&there, &here) {
                Located::Unknown
            } else {
                Located::Same
            };
        }
        let allowed = |d: usize| self.result.is_some() || d >= self.first_join;
        match (
            offset(&here, &there, height, true),
            offset(&there, &here, height, true),
        ) {
            (Some(d), None) if allowed(d) && proven(&a, &b, &pc, &b, trim, d, w, h) => {
                Located::Below(d)
            }
            (None, Some(d)) if allowed(d) && proven(&b, &a, &b, &pc, trim, d, w, h) => {
                Located::Above(d)
            }
            _ => Located::Unknown,
        }
    }

    fn join(
        &mut self,
        previous_check: &[P],
        next: Vec<P>,
        next_check: &[P],
        search: impl Fn(&[Vec<Row>], &[Vec<Row>], usize) -> Option<usize>,
    ) -> Step {
        let (w, h) = (self.width, self.height);
        if [previous_check.len(), next.len(), next_check.len()]
            .iter()
            .any(|&n| n != w * h)
        {
            return Step::Undecided;
        }
        let a = gray(&self.last);
        let b = gray(&next);
        if a.iter().zip(&b).all(|(&x, &y)| x.abs_diff(y) <= 4) {
            return Step::Still;
        }
        let trim = edges(&a, &b, w, h);
        let width = w.saturating_sub(trim.left + trim.right);
        let height = h.saturating_sub(trim.top + trim.bottom);
        if width < 2 * BAND || height < 64 || self.result.as_ref().is_some_and(|r| r.trim != trim) {
            return Step::Undecided;
        }
        let left = bands(&a, previous_check, trim, w, h);
        let right = bands(&b, next_check, trim, w, h);
        let Some(dy) = search(&left, &right, height) else {
            return Step::Undecided;
        };
        // The first join fixes the trim. Small motions cannot prove it.
        if self.result.is_none() && dy < self.first_join {
            return Step::Undecided;
        }
        if !proven(
            &a,
            &b,
            &gray(previous_check),
            &gray(next_check),
            trim,
            dy,
            w,
            h,
        ) {
            return Step::Undecided;
        }
        let prior = self
            .result
            .as_ref()
            .map_or(height, |r| r.pixels.len() / width);
        if prior + dy > MAX_ROWS || (prior + dy) * width > MAX_PIXELS {
            return Step::Limit;
        }
        let append = |out: &mut Vec<P>, frame: &[P], rows: usize| {
            for y in h - trim.bottom - rows..h - trim.bottom {
                out.extend_from_slice(&frame[y * w + trim.left..(y + 1) * w - trim.right]);
            }
        };
        let mut pixels = Vec::new();
        let dest = if let Some(r) = &mut self.result {
            &mut r.pixels
        } else {
            &mut pixels
        };
        if dest.try_reserve((prior + dy) * width - dest.len()).is_err() {
            return Step::Limit;
        }
        if dest.is_empty() {
            append(dest, &self.last, height);
        }
        append(dest, &next, dy);
        if self.result.is_none() {
            self.result = Some(ResultImage {
                width,
                pixels,
                trim,
            });
        }
        self.last = next;
        Step::Appended(dy)
    }
    /// Before any proven overlap, the only safe partial result is the first frame.
    pub fn finish(self) -> ResultImage<P> {
        self.result.unwrap_or(ResultImage {
            width: self.width,
            pixels: self.last,
            trim: Trim::default(),
        })
    }
}

/// Is the crop proven for a join of `b` below `a` by `dy` rows?
#[allow(clippy::too_many_arguments)]
fn proven(
    a: &[u8],
    b: &[u8],
    pc: &[u8],
    nc: &[u8],
    trim: Trim,
    dy: usize,
    w: usize,
    h: usize,
) -> bool {
    // Aligned rows can extend a stationary strip into the first few
    // letters of a table. If the boundary also follows the measured
    // displacement, the crop is not proven. Retry with another step.
    let follows = |x: usize| {
        (trim.top..h - trim.bottom - dy).all(|y| a[(y + dy) * w + x].abs_diff(b[y * w + x]) <= 4)
    };
    if (trim.left > 0 && follows(trim.left - 1)) || (trim.right > 0 && follows(w - trim.right)) {
        return false;
    }
    // The row next to the boundary must break the motion exactly. One row
    // further in, it must also lie outside every raster phase of the moved
    // content: fractional frames blend rows and can fake an exact mismatch.
    // Segments that change between a frame and its check (animation) prove
    // nothing either way.
    let steady = |f: &[u8], c: &[u8], r: usize| -> Vec<bool> {
        (0..w)
            .step_by(BAND)
            .map(|x| (r * w + x..r * w + (x + BAND).min(w)).all(|k| f[k].abs_diff(c[k]) <= 8))
            .collect()
    };
    let fixed_row = |y: usize, top: bool, phases: bool| {
        let r = if top { y } else { y + dy };
        let (sa, sb, sm, sn) = (
            steady(a, pc, r),
            steady(b, nc, r),
            steady(a, pc, y + dy),
            steady(b, nc, y),
        );
        (trim.left..w - trim.right)
            .filter(|&x| {
                let i = y * w + x;
                let j = if top { i } else { i + dy * w };
                let n = x / BAND;
                sa[n]
                    && sb[n]
                    && sm[n]
                    && sn[n]
                    && a[j].abs_diff(b[j]) <= 4
                    && if phases {
                        off_motion(a, w, h, x, y + dy, b[i], 8)
                    } else {
                        a[i + dy * w].abs_diff(b[i]) > 8
                    }
            })
            .take(16)
            .count()
            >= 16
    };
    let bottom = h - trim.bottom - dy;
    if trim.top == 1
        || trim.bottom == 1
        || (trim.top > 1
            && !(fixed_row(trim.top - 1, true, false) && fixed_row(trim.top - 2, true, true)))
        || (trim.bottom > 1
            && !(fixed_row(bottom, false, false) && fixed_row(bottom + 1, false, true)))
    {
        return false;
    }
    !stuck(a, b, pc, nc, trim, dy, w, h)
}

/// Is `v` outside every raster phase of `a` around row `src`? Fractional
/// and half-pixel frames blend adjacent rows, so test the interpolation hull.
fn off_motion(a: &[u8], w: usize, h: usize, x: usize, src: usize, v: u8, slack: u8) -> bool {
    let (mut lo, mut hi) = (u8::MAX, 0);
    for y in src.saturating_sub(1)..=(src + 1).min(h - 1) {
        lo = lo.min(a[y * w + x]);
        hi = hi.max(a[y * w + x]);
    }
    v.saturating_add(slack) < lo || v > hi.saturating_add(slack)
}

/// A textured patch inside the kept area that holds still on screen while the
/// content around it moved by `dy` is an untrimmed fixed element (a floating
/// button, an unrecognized scroll bar). Its pixels would be stitched as page
/// content. Animated pixels, changed between the two samples, do not count.
#[allow(clippy::too_many_arguments)]
fn stuck(
    a: &[u8],
    b: &[u8],
    pc: &[u8],
    nc: &[u8],
    trim: Trim,
    dy: usize,
    w: usize,
    h: usize,
) -> bool {
    const SIDE: usize = 16;
    let (top, bottom) = (trim.top, h - trim.bottom - dy);
    let (left, right) = (trim.left, w - trim.right);
    (top..bottom).step_by(SIDE).any(|cy| {
        (left..right).step_by(SIDE).any(|cx| {
            let (mut lo, mut hi, mut n) = (u8::MAX, 0, 0);
            for y in cy..(cy + SIDE).min(bottom) {
                for x in cx..(cx + SIDE).min(right) {
                    let i = y * w + x;
                    let moved = i + dy * w;
                    lo = lo.min(a[i]);
                    hi = hi.max(a[i]);
                    if a[i].abs_diff(pc[i]) > 8
                        || b[i].abs_diff(nc[i]) > 8
                        || a[moved].abs_diff(pc[moved]) > 8
                    {
                        continue;
                    }
                    n += usize::from(
                        a[i].abs_diff(b[i]) <= 4 && off_motion(a, w, h, x, y + dy, b[i], 12),
                    );
                }
            }
            hi - lo >= 20 && n >= SIDE * SIDE * 3 / 16
        })
    })
}

// Compare at the SAME screen position first. A textured column fixed over the
// central span is not evidence for any vertical motion. Do not trim blank margins.
fn edges(a: &[u8], b: &[u8], w: usize, h: usize) -> Trim {
    let fixed = |x: usize| {
        // Horizontal grid lines can also stay aligned after scrolling by whole rows.
        let mut detail = 0;
        for i in (x + w * (h / 5)..w * (h - h / 5)).step_by(w) {
            if a[i].abs_diff(b[i]) > 4 {
                return false;
            }
            detail += usize::from(a[i].abs_diff(a[i - 3 * w]) > 20);
        }
        detail >= h / 16
    };
    let mut left = (0..w).take_while(|&x| fixed(x)).count();
    let mut right = (0..w).rev().take_while(|&x| fixed(x)).count();
    // A narrow track may have a thumb that has not moved even one pixel yet.
    // Check both frames and require a bounded run of mutually identical columns.
    let track = |x: usize| {
        // Count edges, not rows: an anti-aliased thumb end spans up to two
        // rows. A longer ramp is a gradient, not one edge.
        let runs = |p: &[u8]| {
            let (mut edges, mut ramp) = (0, 0);
            for y in 1..h {
                if p[y * w + x].abs_diff(p[(y - 1) * w + x]) > 6 {
                    ramp += 1;
                    edges += ramp % 2;
                } else {
                    ramp = 0;
                }
            }
            edges
        };
        (1..=3).contains(&runs(a)) && (1..=3).contains(&runs(b))
    };
    if right == 0 && track(w - 1) {
        let n = (0..w)
            .rev()
            .take_while(|&x| {
                (0..h).all(|y| {
                    let i = y * w + x;
                    let j = (y + 1) * w - 1;
                    a[i].abs_diff(a[j]) <= 4 && b[i].abs_diff(b[j]) <= 4
                })
            })
            .count();
        if (4..=24).contains(&n) {
            right = n;
        }
    }
    if left < 4 {
        left = 0;
    }
    if right < 4 {
        right = 0;
    }
    let mut trim = Trim {
        left,
        right,
        ..Trim::default()
    };
    if left + right + 2 * BAND > w {
        return trim;
    }
    // A floating control need not fill a whole band. Probe overlapping
    // half-bands. Ignore columns where stationary motifs repeat up the page.
    let mut tops = Vec::new();
    for x in (left..=w - right - 32).step_by(16) {
        let static_row = |y: usize| {
            let i = y * w + x;
            let (mut lo, mut hi) = (255, 0);
            for j in i..i + 32 {
                if a[j].abs_diff(b[j]) > 4 {
                    return false;
                }
                lo = lo.min(a[j]);
                hi = hi.max(a[j]);
            }
            hi - lo >= 20
        };
        // Repeated flat chat bubble edges can match for dozens of rows.
        // Demand vertical detail as well as horizontal contrast.
        let detailed = |y: usize| {
            let i = y * w + x;
            (0..32)
                .filter(|&dx| (1..12).any(|dy| a[i + dx].abs_diff(a[i + dx + w * dy]) > 20))
                .count()
                >= 12
        };
        let top = (0..h).take_while(|&y| static_row(y)).count();
        if top >= 24 && detailed(0) && detailed(12) && top < h / 3 {
            tops.push(top);
        }
        if (h / 3..h / 2).filter(|&y| static_row(y)).count() >= h / 40 {
            continue;
        }
        let mut run = 0;
        for y in h * 2 / 3..h {
            if static_row(y) {
                run += 1;
                if run == 24 && detailed(y - 23) && detailed(y - 11) {
                    trim.bottom = trim.bottom.max(h - y + 23);
                    break;
                }
            } else {
                run = 0;
            }
        }
    }
    // A single matching bubble or glyph may extend past the header.
    if !tops.is_empty() {
        let mid = tops.len() / 2;
        trim.top = *tops.select_nth_unstable(mid).1;
    }
    trim
}

struct Row<'a> {
    raw: &'a [u8],
    cells: [u8; BAND / CELL],
    textured: bool,
    changed: bool,
}
impl<'a> Row<'a> {
    fn new<P: Pixel>(row: &'a [u8], check: &[P]) -> Self {
        let mut cells = [0; BAND / CELL];
        let (mut lo, mut hi) = (255, 0);
        for (dest, chunk) in cells.iter_mut().zip(row.chunks(CELL)) {
            *dest = (chunk.iter().map(|&v| v as usize).sum::<usize>() / chunk.len()) as u8;
            lo = lo.min(*dest);
            hi = hi.max(*dest);
        }
        let changed = row
            .iter()
            .zip(check)
            .any(|(&p, q)| p.abs_diff(q.gray()) > 8);
        Self {
            raw: row,
            cells,
            textured: hi - lo >= 12,
            changed,
        }
    }
}

// Cost of a strip under three possible raster phases. A half-pixel sample
// can be the average of two adjacent rows in either of the two frames.
fn votes(a: &[Row], b: &[Row], dy: usize, stride: usize) -> Option<[u64; 3]> {
    let mut costs = [0u64; 3];
    let mut seen = 0;
    let mut sampled = 0u64;
    for y in (0..b.len() - dy - 1).step_by(stride) {
        let (p, q) = (&a[y + dy], &b[y]);
        if p.changed || q.changed || (stride > 1 && !(p.textured || q.textured)) {
            continue;
        }
        let (pn, qn) = (&a[y + dy + 1], &b[y + 1]);
        if pn.changed || qn.changed {
            continue;
        }
        seen += usize::from(p.textured || q.textured);
        if stride == 1 {
            // The final vote uses original pixels (including blank areas),
            // so a repeated row with different digits cannot hide in cell means.
            sampled += p.raw.len() as u64;
            for (((&l, &r), &ln), &rn) in p.raw.iter().zip(q.raw).zip(pn.raw).zip(qn.raw) {
                costs[0] += l.abs_diff(r) as u64;
                costs[1] += (((l as u16 + ln as u16) / 2) as u8).abs_diff(r) as u64;
                costs[2] += (((r as u16 + rn as u16) / 2) as u8).abs_diff(l) as u64;
            }
            continue;
        }
        sampled += (BAND / CELL) as u64;
        for i in 0..BAND / CELL {
            let (l, r) = (p.cells[i] as u16, q.cells[i] as u16);
            costs[0] += l.abs_diff(r) as u64;
            costs[1] += ((l + pn.cells[i] as u16) / 2).abs_diff(r) as u64;
            costs[2] += ((r + qn.cells[i] as u16) / 2).abs_diff(l) as u64;
        }
        // Costs never decrease. A strong contradiction already exceeds
        // the entire remaining error budget even if all later rows agree.
        if costs
            .iter()
            .all(|&c| c > (b.len() - dy).div_ceil(stride) as u64 * 8 * 4)
        {
            return Some([u64::MAX; 3]);
        }
    }
    if seen * stride < 16 {
        return None;
    }
    Some(costs.map(|c| c * 100 / sampled))
}

/// Do at least two, and at least half, of the bands that vote accept `dy`?
fn agrees(a: &[Vec<Row>], b: &[Vec<Row>], dy: usize) -> bool {
    let (mut agree, mut voted) = (0, 0);
    for (p, q) in a.iter().zip(b) {
        if let Some(cost) = votes(p, q, dy, 5) {
            voted += 1;
            agree += usize::from(cost.into_iter().min().unwrap() <= 400);
        }
    }
    agree >= 2 && 2 * agree >= voted
}

/// `relaxed` (locating only): a candidate that most textured bands accept
/// elsewhere also makes the answer ambiguous, even if a few bands reject it.
fn offset(a: &[Vec<Row>], b: &[Vec<Row>], height: usize, relaxed: bool) -> Option<usize> {
    let mut possible = Vec::new();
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
        if relaxed && agrees(a, b, d) {
            possible.push(d);
        }
        if score(d, 5).is_none() {
            continue;
        }
        let Some(error) = score(d, 1) else { continue };
        let first = *bounds.get_or_insert(d);
        // Two separate peaks are ambiguous even when close together.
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
    let (d, _) = best.filter(|&(_, e)| second > e + 10)?;
    (!possible.iter().any(|&p| p.abs_diff(d) > 8)).then_some(d)
}
