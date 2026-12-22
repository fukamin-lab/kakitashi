// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Point(pub i32, pub i32);
impl Point {
    pub fn offset(self, x: i32, y: i32) -> Self {
        Self(self.0 + x, self.1 + y)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn between(a: Point, b: Point) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs(),
            h: (a.1 - b.1).abs(),
        }
    }
    pub fn contains(self, p: Point) -> bool {
        (self.x..self.x + self.w).contains(&p.0) && (self.y..self.y + self.h).contains(&p.1)
    }
    pub fn clamp(self, p: Point) -> Point {
        Point(
            p.0.clamp(self.x, self.x + self.w - 1),
            p.1.clamp(self.y, self.y + self.h - 1),
        )
    }
    pub fn local(self, p: Point) -> Point {
        p.offset(-self.x, -self.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub color: u32,
    pub width: i32,
}
impl Style {
    pub fn font_px(self) -> i32 {
        16 + 3 * self.width
    }
    pub fn stamp_radius(self, number: usize) -> i32 {
        // Diameter 32/38/46 px, with room for additional digits.
        14 + self.width + 6 * (number.max(1).ilog10() as i32 - 1).max(0)
    }
}
#[derive(Debug)]
pub enum Shape {
    Path(Vec<Point>),
    Mosaic(Rect),
    Stamp {
        center: Point,
        number: usize,
    },
    Text {
        origin: Point,
        body: String,
        size: Point,
    },
}
#[derive(Debug)]
pub struct Mark {
    pub style: Style,
    pub shape: Shape,
}
impl Mark {
    pub fn hit(&self, p: Point) -> bool {
        match &self.shape {
            Shape::Mosaic(area) => area.contains(p),
            Shape::Stamp { center, number } => {
                let dx = i64::from(p.0 - center.0);
                let dy = i64::from(p.1 - center.1);
                dx * dx + dy * dy <= i64::from(self.style.stamp_radius(*number)).pow(2)
            }
            Shape::Text {
                origin: Point(x, y),
                size: Point(w, h),
                ..
            } => Rect {
                x: *x,
                y: *y,
                w: *w,
                h: *h,
            }
            .contains(p),
            Shape::Path(v) => v.windows(2).any(|s| {
                let Point(x, y) = p.offset(-s[0].0, -s[0].1);
                let Point(dx, dy) = s[1].offset(-s[0].0, -s[0].1);
                let (x, y, dx, dy) = (x as f64, y as f64, dx as f64, dy as f64);
                let t = ((x * dx + y * dy) / (dx * dx + dy * dy).max(1.)).clamp(0., 1.);
                (x - dx * t).hypot(y - dy * t) <= 4. + self.style.width as f64 / 2.
            }),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pen,
    Arrow,
    Box,
    Mosaic,
    Text,
    Stamp,
    Erase,
}
pub fn path(tool: Tool, points: &[Point], width: i32) -> Vec<Point> {
    let a = points[0];
    let b = *points.last().unwrap();
    if a == b && points.len() < 3 {
        return vec![a, a.offset(1, 0)];
    }
    match tool {
        Tool::Box => vec![a, Point(b.0, a.1), b, Point(a.0, b.1), a],
        Tool::Arrow => {
            let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
            let scale = ((9. + 2. * width as f64) / dx.hypot(dy)).min(0.65);
            let wing = |side: f64| {
                b.offset(
                    (scale * (-dx + side * dy)).round() as i32,
                    (scale * (-dy - side * dx)).round() as i32,
                )
            };
            vec![a, b, wing(0.5), b, wing(-0.5)]
        }
        _ => points.to_vec(),
    }
}

// Store only the changed object. Undo also restores the original stacking order.
struct Change {
    index: usize,
    before: Option<Arc<Mark>>,
    after: Option<Arc<Mark>>,
}
#[derive(Default)]
pub struct AnnotDoc {
    marks: Vec<Arc<Mark>>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl AnnotDoc {
    /// Even an empty canvas can contain recoverable work after Undo or erasing.
    pub fn has_history(&self) -> bool {
        !self.undo.is_empty() || !self.redo.is_empty()
    }
    /// Only placements consume a number. Erasing a stamp does not reissue it.
    pub fn next_stamp(&self) -> usize {
        self.undo
            .iter()
            .rev()
            .find_map(|change| {
                if let Shape::Stamp { number, .. } = change.after.as_ref()?.shape {
                    Some(number + 1)
                } else {
                    None
                }
            })
            .unwrap_or(1)
    }
    pub fn marks(&self) -> &[Arc<Mark>] {
        &self.marks
    }
    pub fn top(&self, p: Point) -> Option<usize> {
        self.marks.iter().rposition(|m| m.hit(p))
    }
    pub fn put(&mut self, index: Option<usize>, mark: Mark) {
        self.change(index.unwrap_or(self.marks.len()), Some(Arc::new(mark)))
    }
    pub fn erase(&mut self, p: Point) {
        if let Some(i) = self.top(p) {
            self.change(i, None)
        }
    }
    fn change(&mut self, index: usize, after: Option<Arc<Mark>>) {
        let c = Change {
            index,
            before: self.marks.get(index).cloned(),
            after,
        };
        self.apply(&c, true);
        self.undo.push(c);
        self.redo.clear();
    }
    fn apply(&mut self, c: &Change, forward: bool) {
        let (old, new) = if forward {
            (&c.before, &c.after)
        } else {
            (&c.after, &c.before)
        };
        if old.is_some() {
            self.marks.remove(c.index);
        }
        if let Some(m) = new {
            self.marks.insert(c.index, m.clone());
        }
    }
    pub fn undo(&mut self) {
        if let Some(c) = self.undo.pop() {
            self.apply(&c, false);
            self.redo.push(c)
        }
    }
    pub fn redo(&mut self) {
        if let Some(c) = self.redo.pop() {
            self.apply(&c, true);
            self.undo.push(c)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stamp_numbers_follow_undo_history_not_visible_count() {
        let mut doc = AnnotDoc::default();
        let put = |d: &mut AnnotDoc, x| {
            let number = d.next_stamp();
            d.put(
                None,
                Mark {
                    style: Style { color: 0, width: 2 },
                    shape: Shape::Stamp {
                        center: Point(x, 30),
                        number,
                    },
                },
            );
        };
        assert_eq!(doc.next_stamp(), 1);
        put(&mut doc, 20);
        put(&mut doc, 60);
        doc.erase(Point(60, 30));
        assert_eq!(doc.marks().len(), 1);
        assert_eq!(doc.next_stamp(), 3);
        doc.undo();
        doc.undo();
        assert_eq!(doc.next_stamp(), 2);
        doc.redo();
        assert_eq!(doc.next_stamp(), 3);
        doc.undo();
        put(&mut doc, 100);
        doc.redo();
        assert!(matches!(
            doc.marks()[1].shape,
            Shape::Stamp {
                center: Point(100, 30),
                number: 2
            }
        ));
        assert_eq!(doc.next_stamp(), 3);
    }
    fn line(y: i32) -> Mark {
        Mark {
            style: Style { color: 1, width: 2 },
            shape: Shape::Path(vec![Point(0, y), Point(60, y)]),
        }
    }
    #[test]
    fn erase_restore_and_branch() {
        let mut d = AnnotDoc::default();
        d.put(None, line(0));
        d.put(None, line(3));
        d.erase(Point(30, 0));
        assert_eq!(d.marks().len(), 1);
        d.undo();
        assert_eq!(d.top(Point(30, 0)), Some(1));
        d.redo();
        assert_eq!(d.marks().len(), 1);
        d.undo();
        d.put(Some(1), line(40));
        d.redo();
        assert_eq!(d.top(Point(30, 40)), Some(1));
        d.undo();
        assert_eq!(d.top(Point(30, 40)), None);
    }
    #[test]
    fn reverse_drag_and_cross_origin() {
        let r = Rect::between(Point(10, 20), Point(-20, -30));
        assert_eq!(r.local(Point(0, 0)), Point(20, 30));
        assert_eq!(r.w, 30);
        let mut m = line(0);
        m.shape = Shape::Path(path(Tool::Box, &[Point(50, 50), Point(0, 0)], 2));
        assert!(!m.hit(Point(25, 25)));
        assert!(m.hit(Point(25, 50)));
        assert_eq!(path(Tool::Arrow, &[Point(1, 1), Point(33, 40)], 2).len(), 5);
    }
}
