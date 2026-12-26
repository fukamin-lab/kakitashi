// SPDX-License-Identifier: Apache-2.0
use crate::loupe::{intersection, logical, scale};
use kakitashi_doc::{Point, Rect, Style};
use kakitashi_platform::gfx::Surface;
use kakitashi_render::Canvas;

#[derive(Clone, Copy)]
pub struct Measure {
    pub start: Point,
    pub end: Point,
}
impl Measure {
    pub fn new(a: Point, mut b: Point, shift: bool) -> Self {
        if shift {
            if (a.0 - b.0).abs() >= (a.1 - b.1).abs() {
                b.1 = a.1
            } else {
                b.0 = a.0
            }
        }
        Self { start: a, end: b }
    }
    pub fn delta(self) -> (i32, i32) {
        (self.end.0 - self.start.0, self.end.1 - self.start.1)
    }
    fn metrics(self) -> (f64, f64) {
        let (dx, dy) = self.delta();
        let (x, y) = (f64::from(dx.abs()), f64::from(dy.abs()));
        (x.hypot(y), y.atan2(x).to_degrees())
    }
    pub fn copy(self) -> String {
        let (dx, dy) = self.delta();
        let (length, angle) = self.metrics();
        format!("{dx} × {dy} px、長さ {length:.1} px、{angle:.1}°")
    }
    pub fn labels(self, bounds: Rect) -> Vec<String> {
        let (dx, dy) = self.delta();
        let (length, angle) = self.metrics();
        let mut lines = vec![
            format!("ΔX {dx}　ΔY {dy}"),
            format!("長さ {length:.1} px　{angle:.1}°"),
        ];
        if let Some(dpi) = scale(bounds, self.start, self.end).filter(|&dpi| dpi != 96) {
            lines.push(logical(dx.abs(), dy.abs(), dpi));
        }
        lines
    }
    pub fn paint(self, v: &Surface) -> Option<Rect> {
        let (w, h) = v.size();
        let (a, b) = (self.start, self.end);
        let saved = [(a, v.rgb(a)?), (b, v.rgb(b)?)];
        for (color, width) in [(0, 3), (0xffffff, 1)] {
            let style = Style { color, width };
            v.stroke(&[a, b], style);
            for p in [a, b] {
                v.stroke(&[p.offset(-7, 0), p.offset(7, 0)], style);
                v.stroke(&[p.offset(0, -7), p.offset(0, 7)], style);
            }
        }
        for (Point(x, y), [r, g, b]) in saved {
            v.fill(Rect { x, y, w: 1, h: 1 }, u32::from_le_bytes([r, g, b, 0]));
        }
        intersection(
            Rect { x: 0, y: 0, w, h },
            crate::selection::expand(Rect::between(a, b), 10),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans_are_exclusive_and_preserve_direction() {
        let m = Measure::new(Point(-100, -10), Point(-103, -6), false);
        assert_eq!(m.copy(), "-3 × 4 px、長さ 5.0 px、53.1°");
        assert_eq!(Measure::new(m.start, m.end, true).delta(), (0, 4));
        assert_eq!(
            Measure::new(Point(-1, 7), Point(0, 7), false).delta(),
            (1, 0)
        );
        let a = Point(9, 40);
        let b = Point(110, 10);
        let r = crate::selection::initial(
            a,
            b,
            Rect {
                x: 0,
                y: 0,
                w: 200,
                h: 100,
            },
        )
        .unwrap();
        assert_eq!(Measure::new(a, b, false).delta(), (r.w, -r.h));
        assert_eq!(Measure::new(a, b, true).delta(), (101, 0));
    }
    #[test]
    fn endpoints_are_clear_even_one_pixel_apart() {
        let v = Surface::new(100, 100).unwrap();
        v.fill(
            Rect {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
            },
            0x30241b,
        );
        let m = Measure::new(Point(45, 60), Point(46, 60), false);
        m.paint(&v).unwrap();
        for p in [m.start, m.end] {
            assert_eq!(v.rgb(p), Some([27, 36, 48]));
        }
    }
}
