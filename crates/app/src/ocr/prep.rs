// SPDX-License-Identifier: Apache-2.0
// O1: Gray8, replicate the edge rather than reading adjacent screen content.
pub const PAD: usize = 16;
pub fn resize(
    src: &[u8],
    w: usize,
    h: usize,
    scale: usize,
    cubic: bool,
) -> (Vec<u8>, usize, usize) {
    let width = (w + 2 * PAD) * scale;
    let height = (h + 2 * PAD) * scale;
    let mut dst = Vec::with_capacity(width * height);
    let sample = |x: isize, y: isize| {
        src[y.clamp(0, h as isize - 1) as usize * w + x.clamp(0, w as isize - 1) as usize] as f32
    };
    for y in 0..height {
        let fy = (y as f32 + 0.5) / scale as f32 - 0.5 - PAD as f32;
        let top = fy.floor() as isize;
        let ty = fy - top as f32;
        for x in 0..width {
            let fx = (x as f32 + 0.5) / scale as f32 - 0.5 - PAD as f32;
            let left = fx.floor() as isize;
            let tx = fx - left as f32;
            let interpolate = |t: f32, a: f32, b: f32, c: f32, d: f32| {
                b + 0.5
                    * t
                    * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
            };
            let row = |y| {
                let b = sample(left, y);
                let c = sample(left + 1, y);
                if cubic {
                    interpolate(tx, sample(left - 1, y), b, c, sample(left + 2, y))
                } else {
                    b + (c - b) * tx
                }
            };
            let b = row(top);
            let c = row(top + 1);
            let v = if cubic {
                interpolate(ty, row(top - 1), b, c, row(top + 2))
            } else {
                b + (c - b) * ty
            };
            dst.push(v.round() as u8);
        }
    }
    (dst, width, height)
}
#[derive(Default)]
pub struct Line {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub text: String,
    end: f32,
}
impl Line {
    pub fn push(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str) {
        if self.text.is_empty() {
            self.y = y;
            self.x = x;
        } else {
            // Japanese glyph bearings are often wider than Latin bearings.
            let latin = self.text.ends_with(|c: char| c.is_ascii())
                && s.starts_with(|c: char| c.is_ascii());
            if x - self.end > self.height.max(h) * if latin { 0.27 } else { 0.48 } {
                self.text.push(' ');
            }
        }
        self.x = self.x.min(x);
        self.y = self.y.min(y);
        self.height = self.height.max(h);
        self.end = x + w;
        self.text.push_str(s);
    }
}
pub fn arrange(mut lines: Vec<Line>) -> String {
    lines.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut start = 0;
    while start < lines.len() {
        let mut end = start + 1;
        while end < lines.len() && lines[end].y - lines[start].y <= 0.5 * lines[end].height.max(1.)
        {
            end += 1;
        }
        lines[start..end].sort_by(|a, b| a.x.total_cmp(&b.x));
        start = end;
    }
    lines
        .into_iter()
        .map(|l| l.text)
        .collect::<Vec<_>>()
        .join("\r\n")
}
pub fn tiles(h: usize) -> impl Iterator<Item = (usize, usize, usize, usize)> {
    (0..h)
        .step_by(2200)
        .take_while(move |&y| y == 0 || y + 200 < h)
        .map(move |y| {
            let end = (y + 2400).min(h);
            (
                y,
                end,
                if y == 0 { 0 } else { y + 100 },
                if end == h { h } else { end - 100 },
            )
        })
}
