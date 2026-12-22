// SPDX-License-Identifier: Apache-2.0

use kakitashi_doc::{Point, Rect};
use kakitashi_platform::gfx::Surface;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MIN: i32 = 16;
const RADIUS: i32 = 4;
pub const MARGIN: i32 = RADIUS + 1;

// Keep targets separated even for a short initial drag at the edge of a monitor.
pub fn initial(a: Point, b: Point, bounds: Rect) -> Option<Rect> {
    fn span(a: i32, b: i32, limit: i32) -> (i32, i32) {
        let length = (a - b).abs().max(MIN).min(limit);
        let start = if a < b { a } else { a - length };
        (start.clamp(0, limit - length), length)
    }
    if a.0 == b.0 || a.1 == b.1 {
        return None;
    }
    let (x, w) = span(a.0, b.0, bounds.w);
    let (y, h) = span(a.1, b.1, bounds.h);
    Some(Rect { x, y, w, h })
}

// -1 moves the leading side, 1 the trailing side, 0 leaves that axis fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle(i32, i32);
const HANDLES: [Handle; 8] = [
    Handle(-1, -1),
    Handle(1, -1),
    Handle(1, 1),
    Handle(-1, 1),
    Handle(0, -1),
    Handle(1, 0),
    Handle(0, 1),
    Handle(-1, 0),
];

impl Handle {
    fn center(self, r: Rect) -> Point {
        Point(r.x + (self.0 + 1) * r.w / 2, r.y + (self.1 + 1) * r.h / 2)
    }
    pub fn hit(r: Rect, p: Point) -> Option<Self> {
        // Nearest handle wins when small targets overlap. The edge itself also drags.
        HANDLES
            .into_iter()
            .filter_map(|h| {
                let Point(x, y) = h.center(r);
                let (dx, dy) = ((x - p.0).abs(), (y - p.1).abs());
                let edge = (h.0 == 0 && dy <= 2 && dx <= r.w / 2)
                    || (h.1 == 0 && dx <= 2 && dy <= r.h / 2);
                (dx.max(dy) <= 6 || edge).then_some((dx + dy, h))
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, h)| h)
    }
    pub fn cursor(self) -> *const u16 {
        match self {
            Handle(0, _) => IDC_SIZENS,
            Handle(_, 0) => IDC_SIZEWE,
            Handle(x, y) if x == y => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Resize {
    pub handle: Handle,
    pub start: Point,
    pub original: Rect,
}

fn axis(lo: i32, size: i32, side: i32, delta: i32, limit: i32) -> (i32, i32) {
    let hi = lo + size;
    match side {
        -1 => {
            let left = (lo + delta).clamp(0, hi - MIN.min(limit));
            (left, hi - left)
        }
        1 => (lo, (size + delta).clamp(MIN.min(limit), limit - lo)),
        _ => (lo, size),
    }
}

impl Resize {
    pub fn at(self, p: Point, bounds: Rect) -> Rect {
        let r = self.original;
        let (x, w) = axis(r.x, r.w, self.handle.0, p.0 - self.start.0, bounds.w);
        let (y, h) = axis(r.y, r.h, self.handle.1, p.1 - self.start.1, bounds.h);
        Rect { x, y, w, h }
    }
}

pub fn expand(r: Rect, n: i32) -> Rect {
    Rect {
        x: r.x - n,
        y: r.y - n,
        w: r.w + 2 * n,
        h: r.h + 2 * n,
    }
}

// Non-overlapping strips of outer remaining after removing the shared interior.
pub fn strips(outer: Rect, keep: Option<Rect>) -> Vec<Rect> {
    let Some(k) = keep else { return vec![outer] };
    let x = k.x.max(outer.x);
    let y = k.y.max(outer.y);
    let right = outer.x + outer.w;
    let bottom = outer.y + outer.h;
    let end_x = (k.x + k.w).min(right);
    let end_y = (k.y + k.h).min(bottom);
    if x >= end_x || y >= end_y {
        return vec![outer];
    }
    [
        Rect {
            h: y - outer.y,
            ..outer
        },
        Rect {
            y: end_y,
            h: bottom - end_y,
            ..outer
        },
        Rect {
            x: outer.x,
            y,
            w: x - outer.x,
            h: end_y - y,
        },
        Rect {
            x: end_x,
            y,
            w: right - end_x,
            h: end_y - y,
        },
    ]
    .into_iter()
    .filter(|r| r.w > 0 && r.h > 0)
    .collect()
}

pub fn frame(v: &Surface, r: Rect, handles: bool) {
    let (w, h) = v.size();
    // Normally outside the crop. Move the outline inward at a canvas boundary.
    let x = (r.x - 2).max(0);
    let y = (r.y - 2).max(0);
    let outer = Rect {
        x,
        y,
        w: (r.x + r.w + 2).min(w) - x,
        h: (r.y + r.h + 2).min(h) - y,
    };
    for (n, color) in [(0, 0), (1, 0xffffff)] {
        for line in strips(expand(outer, -n), Some(expand(outer, -n - 1))) {
            if line.w > 0 && line.h > 0 {
                v.fill(line, color);
            }
        }
    }
    if handles {
        for handle in HANDLES {
            let Point(x, y) = handle.center(r);
            let block = expand(Rect { x, y, w: 1, h: 1 }, RADIUS);
            v.fill(block, 0);
            v.fill(expand(block, -1), 0xffffff);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiny_drags_stay_on_canvas_and_clicks_do_not_select() {
        let bounds = Rect {
            x: -80,
            y: -20,
            w: 160,
            h: 100,
        };
        assert_eq!(initial(Point(1, 1), Point(1, 3), bounds), None);
        assert_eq!(
            initial(Point(1, 1), Point(0, 0), bounds),
            Some(Rect {
                x: 0,
                y: 0,
                w: 16,
                h: 16
            })
        );
        assert_eq!(
            initial(Point(158, 98), Point(159, 99), bounds),
            Some(Rect {
                x: 144,
                y: 84,
                w: 16,
                h: 16
            })
        );
    }
    #[test]
    fn all_eight_handles_keep_opposite_sides_and_clamp() {
        let bounds = Rect {
            x: -100,
            y: -80,
            w: 200,
            h: 150,
        };
        let original = Rect {
            x: 30,
            y: 20,
            w: 100,
            h: 80,
        };
        for handle in HANDLES {
            let start = handle.center(original).offset(1, -1);
            assert_eq!(Handle::hit(original, start), Some(handle));
            let drag = Resize {
                handle,
                start,
                original,
            };
            assert_eq!(drag.at(start, bounds), original);
            let Handle(dx, dy) = handle;
            let small = drag.at(start.offset(-500 * dx, -500 * dy), bounds);
            let large = drag.at(start.offset(500 * dx, 500 * dy), bounds);
            assert_eq!(
                (small.x, small.w),
                match dx {
                    -1 => (114, 16),
                    1 => (30, 16),
                    _ => (30, 100),
                }
            );
            assert_eq!(
                (small.y, small.h),
                match dy {
                    -1 => (84, 16),
                    1 => (20, 16),
                    _ => (20, 80),
                }
            );
            assert_eq!(
                (large.x, large.w),
                match dx {
                    -1 => (0, 130),
                    1 => (30, 170),
                    _ => (30, 100),
                }
            );
            assert_eq!(
                (large.y, large.h),
                match dy {
                    -1 => (0, 100),
                    1 => (20, 130),
                    _ => (20, 80),
                }
            );
        }
        assert_eq!(Handle::hit(original, Point(30, 44)), Some(Handle(-1, 0)));
        assert_eq!(Handle::hit(original, Point(80, 60)), None);
    }
}
