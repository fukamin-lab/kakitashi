// SPDX-License-Identifier: Apache-2.0
//! Downward-only stitching of settled frames. No window, wheel or timer state.
#[cfg(test)]
mod matrix;
#[cfg(test)]
mod tests;

const MAX_ROWS: usize = 32_000;
const MAX_PIXELS: usize = 32_000_000;
const BAND: usize = 64;
const CELL: usize = 8;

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

pub struct ResultImage<P> {
    pub pixels: Vec<P>,
    pub width: usize,
    pub trim: Trim,
}

pub struct Stitcher<P> {
    width: usize,
    height: usize,
    last: Vec<P>,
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

impl<P: Pixel> Stitcher<P> {
    pub fn new(width: usize, height: usize, first: Vec<P>) -> Option<Self> {
        if width < 2 * BAND
            || !(64..=MAX_ROWS).contains(&height)
            || first.len() > MAX_PIXELS
            || width.checked_mul(height)? != first.len()
        {
            return None;
        }
        Some(Self {
            width,
            height,
            last: first,
            result: None,
        })
    }

    /// Supply a second sample at each stopped position to mask animated content.
    /// All non-Appended outcomes leave the previous position and partial image intact.
    pub fn push(&mut self, previous_check: &[P], next: Vec<P>, next_check: &[P]) -> Step {
        let (w, h) = (self.width, self.height);
        if [previous_check.len(), next.len(), next_check.len()]
            .iter()
            .any(|&n| n != w * h)
        {
            return Step::Undecided;
        }
        let gray = |v: &[P]| v.iter().map(|p| p.gray()).collect::<Vec<_>>();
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
        let left = bands(&a, previous_check, trim, w, h);
        let right = bands(&b, next_check, trim, w, h);
        let Some(dy) = offset(&left, &right, height) else {
            return Step::Undecided;
        };
        // Aligned rows can extend a stationary strip into the first few
        // letters of a table. If the boundary also follows the measured
        // displacement, the crop is not proven. Retry with another step.
        let follows = |x: usize| {
            (trim.top..h - trim.bottom - dy)
                .all(|y| a[(y + dy) * w + x].abs_diff(b[y * w + x]) <= 4)
        };
        if (trim.left > 0 && follows(trim.left - 1)) || (trim.right > 0 && follows(w - trim.right))
        {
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
        let runs = |p: &[u8]| {
            (1..h)
                .filter(|&y| p[y * w + x].abs_diff(p[(y - 1) * w + x]) > 6)
                .take(4)
                .count()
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

fn offset(a: &[Vec<Row>], b: &[Vec<Row>], height: usize) -> Option<usize> {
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
    best.filter(|&(_, e)| second > e + 10).map(|(d, _)| d)
}
