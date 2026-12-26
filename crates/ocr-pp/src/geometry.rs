// SPDX-License-Identifier: Apache-2.0
// DB postprocessing for the pinned detector. Pixel centres are integer coordinates.
use super::Image;
#[derive(Clone, Copy, Debug, Default)]
struct P(f64, f64);
impl P {
    fn dot(self, b: P) -> f64 {
        self.0 * b.0 + self.1 * b.1
    }
    fn minus(self, b: P) -> P {
        P(self.0 - b.0, self.1 - b.1)
    }
    fn len(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn perp(self) -> P {
        P(-self.1, self.0)
    }
}
fn hull(mut points: Vec<P>) -> Vec<P> {
    points.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut h: Vec<P> = Vec::new();
    for _ in 0..2 {
        let start = h.len();
        for &c in &points {
            while h.len() >= start + 2 {
                let b = h[h.len() - 1];
                let a = h[h.len() - 2];
                if b.minus(a).perp().dot(c.minus(b)) > 0. {
                    break;
                }
                h.pop();
            }
            h.push(c)
        }
        h.pop();
        points.reverse();
    }
    h
}
struct Rect {
    u: P,
    l: f64,
    r: f64,
    t: f64,
    b: f64,
}
impl Rect {
    fn point(&self, x: f64, y: f64) -> P {
        P(x * self.u.0 - y * self.u.1, x * self.u.1 + y * self.u.0)
    }
    fn corners(&self) -> [P; 4] {
        [
            self.point(self.l, self.t),
            self.point(self.r, self.t),
            self.point(self.r, self.b),
            self.point(self.l, self.b),
        ]
    }
    fn size(&self) -> (f64, f64) {
        (self.r - self.l, self.b - self.t)
    }
    fn fit(points: Vec<P>) -> Option<Self> {
        let h = hull(points);
        if h.len() < 3 {
            return None;
        }
        let mut area = f64::INFINITY;
        let mut best = None;
        for i in 0..h.len() {
            let d = h[(i + 1) % h.len()].minus(h[i]);
            let u = P(d.0 / d.len(), d.1 / d.len());
            let (mut l, mut r, mut t, mut b) = (
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            );
            for p in &h {
                let x = p.dot(u);
                let y = p.dot(u.perp());
                l = l.min(x);
                r = r.max(x);
                t = t.min(y);
                b = b.max(y)
            }
            if (r - l) * (b - t) < area {
                area = (r - l) * (b - t);
                best = Some(Rect { u, l, r, t, b })
            }
        }
        best
    }
    fn expand(&self) -> Option<Self> {
        // Integer round joins, then refit the bounding rectangle.
        let (w, h) = self.size();
        let radius = 1.4 * w * h / (2. * (w + h));
        let corners = self.corners().map(|p| P(p.0.round(), p.1.round()));
        let mut outline = vec![];
        let step = 2. * (1. - (0.25 / radius).min(0.25)).acos();
        let increment = std::f64::consts::TAU
            / (std::f64::consts::TAU / step).min(radius * std::f64::consts::PI);
        for (i, p) in corners.iter().enumerate() {
            let a = corners[(i + 3) % 4].minus(*p).perp();
            let b = p.minus(corners[(i + 1) % 4]).perp();
            let start = a.1.atan2(a.0);
            let arc = (b.1.atan2(b.0) - start).rem_euclid(std::f64::consts::TAU);
            let n = (arc / increment).round().max(1.) as usize;
            for j in 0..=n {
                let theta = start + if j == n { arc } else { j as f64 * increment };
                outline.push(P(
                    (p.0 + radius * theta.cos()).round(),
                    (p.1 + radius * theta.sin()).round(),
                ));
            }
        }
        Rect::fit(outline)
    }
    fn confident(&self, map: &[f32], w: usize, h: usize) -> bool {
        let (a, b) = self.size();
        let mut sum = 0.;
        let mut count = 0;
        for j in 0..=b as usize {
            for i in 0..=a as usize {
                let p = self.point(self.l + i as f64, self.t + j as f64);
                let (x, y) = (p.0.round() as usize, p.1.round() as usize);
                if x < w && y < h {
                    sum += map[y * w + x];
                    count += 1;
                }
            }
        }
        count != 0 && sum >= 0.45 * count as f32
    }
}
pub struct Crop {
    pub x: usize,
    pub y: usize,
    pub img: Image,
}
fn crop(src: &Image, rect: Rect, w: usize, h: usize) -> Option<Crop> {
    let mut pts = rect.corners().map(|p| {
        P(
            (p.0 * src.w as f64 / w as f64)
                .round_ties_even()
                .clamp(0., (src.w - 1) as f64),
            (p.1 * src.h as f64 / h as f64)
                .round_ties_even()
                .clamp(0., (src.h - 1) as f64),
        )
    });
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for pair in pts.chunks_mut(2) {
        pair.sort_by(|a, b| a.1.total_cmp(&b.1))
    }
    let [a, d, b, c] = pts;
    let width = b.minus(a).len() as usize;
    let height = d.minus(a).len() as usize;
    if width.min(height) <= 3 {
        return None;
    }
    // Inverse projective map from the unit square, replicating pixels at the edges.
    let e = b.minus(c);
    let f = d.minus(c);
    let k = a.minus(b).minus(d.minus(c));
    let det = e.perp().dot(f);
    if det.abs() < 1e-6 {
        return None;
    }
    let g = k.perp().dot(f) / det;
    let j = e.perp().dot(k) / det;
    let turn = height * 2 >= 3 * width;
    let mut pixels = vec![0; width * height];
    for y in 0..height {
        for x in 0..width {
            let u = x as f64 / width as f64;
            let v = y as f64 / height as f64;
            let at = |x0: f64, x1: f64, x2: f64| {
                ((1. - u - v) * x0 + u * (1. + g) * x1 + v * (1. + j) * x2) / (1. + u * g + v * j)
            };
            let dest = if turn {
                (width - 1 - x) * height + y
            } else {
                y * width + x
            };
            pixels[dest] = src.cubic(at(a.0, b.0, d.0), at(a.1, b.1, d.1));
        }
    }
    let (w, h) = if turn {
        (height, width)
    } else {
        (width, height)
    };
    Some(Crop {
        x: a.0 as usize,
        y: a.1 as usize,
        img: Image { w, h, pixels },
    })
}
pub fn boxes(src: &Image, map: &[f32], w: usize, h: usize) -> Vec<Crop> {
    let mut active: Vec<bool> = map.iter().map(|&v| v > 0.2).collect();
    let mut out = vec![];
    let mut stack = vec![];
    let mut candidates = 0;
    for i in (0..map.len()).rev() {
        if !active[i] {
            continue;
        }
        candidates += 1;
        if candidates > 3000 {
            break;
        }
        stack.push(i);
        active[i] = false;
        let mut points = vec![];
        while let Some(idx) = stack.pop() {
            let x = idx % w;
            let y = idx / w;
            let mut boundary = false;
            for j in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for k in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let pos = j * w + k;
                    boundary |= map[pos] <= 0.2;
                    if active[pos] {
                        active[pos] = false;
                        stack.push(pos)
                    }
                }
            }
            if boundary || x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                points.push(P(x as f64, y as f64))
            }
        }
        let Some(r) = Rect::fit(points) else { continue };
        let (a, b) = r.size();
        if a.min(b) < 3. || !r.confident(map, w, h) {
            continue;
        }
        if let Some(r) = r.expand()
            && r.size().0.min(r.size().1) >= 5.
            && let Some(c) = crop(src, r, w, h)
        {
            out.push(c)
        }
    }
    out.sort_by_key(|c| (c.y, c.x));
    for i in 1..out.len() {
        let mut j = i;
        while j > 0 && out[j].y.abs_diff(out[j - 1].y) < 10 && out[j].x < out[j - 1].x {
            out.swap(j, j - 1);
            j -= 1
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_components_filter_and_sort() {
        let (w, h) = (192, 96);
        let mut map = vec![0.; w * h];
        for (x, y, p) in [
            (8, 12, 0.99),
            (100, 10, 0.99),
            (15, 62, 0.99),
            (120, 60, 0.35),
        ] {
            for r in y..y + 10 {
                map[r * w + x..r * w + x + 45].fill(p);
            }
        }
        let img = Image {
            w,
            h,
            pixels: vec![91; w * h],
        };
        let regions = boxes(&img, &map, w, h);
        assert_eq!(regions.len(), 3);
        assert!(regions[0].x < regions[1].x && regions[1].y < regions[2].y);
        assert!(
            regions
                .iter()
                .all(|c| c.img.w > 45 && c.img.h > 10 && c.img.pixels.iter().all(|&p| p == 91))
        );
    }
    #[test]
    fn rotated_rectangle_retains_its_axis() {
        let points = vec![
            P(10., 20.),
            P(50., 50.),
            P(44., 58.),
            P(4., 28.),
            P(20., 31.),
        ];
        let rect = Rect::fit(points).unwrap();
        let (w, h) = rect.size();
        assert!((w * h - 500.).abs() < 0.01);
        let (a, b) = rect.expand().unwrap().size();
        assert!(a.max(b) > 50. && a.min(b) > 10.);
    }
}
