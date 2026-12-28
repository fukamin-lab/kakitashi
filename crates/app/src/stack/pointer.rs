// SPDX-License-Identifier: Apache-2.0
//! Input decisions use the timestamp in MSG (wrapping milliseconds), never dispatch time.
use super::*;

#[derive(Clone, Copy)]
struct Press<T> {
    id: u64,
    at: u32,
    origin: Point,
    target: Option<T>,
}
struct Down<T> {
    press: Press<T>,
    pair: Option<Press<T>>,
    moved: bool,
    changed: bool,
}
pub(super) struct Pointer<T> {
    down: Option<Down<T>>,
    first: Option<Press<T>>,
    consumed: Option<(u64, u32)>,
}
impl<T> Default for Pointer<T> {
    fn default() -> Self {
        Self {
            down: None,
            first: None,
            consumed: None,
        }
    }
}
#[derive(Debug, PartialEq)]
pub(super) enum Release<T> {
    Ignore,
    Select(u64),
    Paste(u64, T),
    NoTarget,
    Changed,
}
impl<T: Copy + Eq> Pointer<T> {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn active(&self) -> bool {
        self.down.is_some()
    }
    pub fn pairing(&self) -> bool {
        self.down.as_ref().is_some_and(|d| d.pair.is_some())
    }
    pub fn press(&mut self, id: u64, at: u32, origin: Point, target: Option<T>, interval: u32) {
        self.down = None;
        let pair = self
            .first
            .take()
            .filter(|old| old.id == id && at.wrapping_sub(old.at) <= interval);
        if self
            .consumed
            .is_some_and(|(last, t)| last == id && at.wrapping_sub(t) <= interval)
        {
            return;
        }
        self.down = Some(Down {
            press: Press {
                id,
                at,
                origin,
                target,
            },
            pair,
            moved: false,
            changed: pair.is_some_and(|old| old.target != target),
        });
    }
    pub fn motion(&mut self, pt: Point, limit: Point) {
        if let Some(d) = &mut self.down {
            let start = d.press.origin;
            d.moved |=
                pt.0.abs_diff(start.0) > limit.0 as u32 || pt.1.abs_diff(start.1) > limit.1 as u32;
        }
    }
    pub fn release(&mut self, hit: Option<u64>, at: u32, target: Option<T>) -> Release<T> {
        let Some(d) = self.down.take() else {
            return Release::Ignore;
        };
        let press = d.press;
        if hit != Some(press.id) || d.moved {
            return Release::Ignore;
        }
        if d.pair.is_none() {
            self.first = Some(press);
            return Release::Select(press.id);
        }
        self.consumed = Some((press.id, at));
        if d.changed || target != press.target {
            return Release::Changed;
        }
        match target {
            Some(t) => Release::Paste(press.id, t),
            None => Release::NoTarget,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::stack) enum DropZone {
    Outside,
    Delete,
    Stay,
    Insert { slot: usize, line: i32 },
}
impl DropZone {
    pub fn confirmed_by(self, preview: Self) -> bool {
        self != Self::Delete || preview == Self::Delete
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Hint {
    pub id: u64,
    pub zone: DropZone,
}
pub(super) struct Drag {
    pub hint: Hint,
    pub bounds: Rect,
    pub point: Point,
    pub esc: bool,
    scroll: Option<(bool, Instant)>,
}
impl Drag {
    pub fn new(id: u64, bounds: Rect, point: Point, esc: bool) -> Self {
        Self {
            hint: Hint {
                id,
                zone: DropZone::Stay,
            },
            bounds,
            point,
            esc,
            scroll: None,
        }
    }
    pub fn scroll_due(&mut self, direction: Option<bool>, now: Instant) -> bool {
        let Some(down) = direction else {
            self.scroll = None;
            return false;
        };
        if let Some((old, due)) = self.scroll
            && old == down
        {
            if now < due {
                return false;
            }
            self.scroll = Some((down, now + Duration::from_millis(600)));
            true
        } else {
            self.scroll = Some((down, now + Duration::from_millis(400)));
            false
        }
    }
}
impl<T> Pointer<T> {
    pub fn moved_id(&self) -> Option<u64> {
        self.down.as_ref().filter(|d| d.moved).map(|d| d.press.id)
    }
}
pub(super) fn landing(
    rect: Rect,
    pt: Point,
    dpi: i32,
    list: &layout::Layout,
    from: usize,
) -> (DropZone, Option<bool>) {
    let scale = |v| px(v, dpi);
    let x = pt.0 - rect.x;
    let y = pt.1 - rect.y;
    let outside = (-x).max(x - rect.w);
    if outside > scale(32) {
        return (DropZone::Delete, None);
    }
    if outside > 0 || x < rect.w - scale(104) {
        return (DropZone::Outside, None);
    }
    let Some(first) = list.rows.first() else {
        return (DropZone::Stay, None);
    };
    let last = list.rows.last().unwrap();
    let end = last.y + last.height;
    let scroll = if y < scale(first.y) && list.above > 0 {
        Some(false)
    } else if y >= scale(end) && list.below > 0 {
        Some(true)
    } else {
        None
    };
    let (slot, line) = list
        .rows
        .iter()
        .find(|r| y < (scale(r.y) + scale(r.y + r.height)) / 2)
        .map_or((last.index + 1, scale(end)), |r| (r.index, scale(r.y - 4)));
    if slot == from || slot == from + 1 {
        (DropZone::Stay, scroll)
    } else {
        (DropZone::Insert { slot, line }, scroll)
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;
    use DropZone::*;
    #[test]
    fn only_sideways_beyond_the_margin_deletes() {
        for dpi in [96, 120, 144, 168, 192] {
            let d = |x| px(x, dpi);
            for width in [104, 306] {
                let r = Rect {
                    x: -d(width),
                    y: -100,
                    w: d(width),
                    h: d(500),
                };
                let list = page(&Stack::default(), 5, None, Rect { h: d(720), ..r }, dpi);
                let zone = |x, y| landing(r, Point(x, y), dpi, &list, 2).0;
                assert_eq!(zone(r.x - d(32), 0), Outside);
                assert_eq!(zone(r.x - d(32) - 1, 0), Delete);
                assert_eq!(zone(d(32), 0), Outside);
                assert_eq!(zone(d(32) + 1, 0), Delete);
                assert!(matches!(zone(-1, -5000), Insert { slot: 0, .. }));
                assert!(matches!(zone(-1, 5000), Insert { slot: 5, .. }));
                if width == 306 {
                    assert_eq!(zone(r.x + 1, 0), Outside);
                }
                let mid = r.y + (d(list.rows[2].y) + d(list.rows[2].y + 51)) / 2;
                assert_eq!(zone(-1, mid - 1), Stay);
                assert_eq!(zone(-1, mid), Stay);
            }
        }
    }
    #[test]
    fn every_visible_midpoint_selects_the_correct_slot() {
        for n in 2..=20 {
            for dpi in [96, 120, 144, 168, 192] {
                let d = |v| px(v, dpi);
                let r = Rect {
                    x: -d(104),
                    y: 0,
                    w: d(104),
                    h: d(640),
                };
                let mut page_start = 0;
                loop {
                    let list = page(&Stack::default(), n, Some(page_start), r, dpi);
                    for from in 0..n {
                        for row in &list.rows {
                            let mid = (d(row.y) + d(row.y + row.height)) / 2;
                            for (y, slot) in [(mid - 1, row.index), (mid, row.index + 1)] {
                                let zone = landing(r, Point(-1, y), dpi, &list, from).0;
                                if slot == from || slot == from + 1 {
                                    assert_eq!(zone, Stay);
                                } else {
                                    assert!(matches!(zone,Insert{slot:s,..} if s==slot));
                                }
                            }
                        }
                    }
                    if list.below == 0 {
                        break;
                    }
                    page_start = list.scroll(true);
                }
            }
        }
    }
    #[test]
    fn cancelled_press_loses_both_drag_and_paste_candidates() {
        let mut p = Pointer::default();
        for _ in 0..2 {
            p.press(3, 10, Point(0, 0), Some(1), 500);
            p.motion(Point(40, 0), Point(8, 8));
            assert!(p.moved_id().is_some());
            p.reset();
            assert!(!p.active());
            assert_eq!(p.release(Some(3), 15, Some(1)), Release::Ignore);
        }
    }
    #[test]
    fn a_missing_last_move_cannot_authorize_unannounced_deletion() {
        assert!(!Delete.confirmed_by(Stay));
        assert!(!Delete.confirmed_by(Outside));
        assert!(!Delete.confirmed_by(Insert { slot: 0, line: 0 }));
        assert!(Delete.confirmed_by(Delete));
        assert!(Stay.confirmed_by(Delete));
    }
    #[test]
    fn edge_scroll_delays_reset_on_direction_change() {
        let t = Instant::now();
        let mut drag = Drag::new(7, Rect::default(), Point::default(), false);
        let mut due = |d, ms| drag.scroll_due(d, t + Duration::from_millis(ms));
        assert!(!due(Some(true), 0));
        assert!(!due(Some(true), 399));
        assert!(due(Some(true), 400));
        assert!(!due(Some(true), 999));
        assert!(due(Some(true), 1000));
        assert!(!due(Some(false), 1600));
        assert!(!due(None, 2000));
        assert!(!due(Some(false), 2010));
        assert!(due(Some(false), 2410));
    }
    #[test]
    fn moving_on_second_down_cancels_the_paste_even_after_return() {
        let mut p = Pointer::default();
        let at = Point(0, 0);
        p.press(3, 0, at, Some(1), 500);
        assert_eq!(p.release(Some(3), 10, Some(1)), Release::Select(3));
        p.press(3, 100, at, Some(1), 500);
        p.motion(Point(8, -8), Point(8, 8));
        assert_eq!(p.moved_id(), None);
        p.motion(Point(0, 9), Point(8, 8));
        assert_eq!(p.moved_id(), Some(3));
        p.motion(at, Point(8, 8));
        assert_eq!(p.release(Some(3), 200, Some(1)), Release::Ignore);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Release::*;
    const P: Point = Point(-20, 60);
    fn click(p: &mut Pointer<u32>, id: u64, at: u32) -> Release<u32> {
        p.press(id, at, P, Some(1), 500);
        p.release(Some(id), at.wrapping_add(12), Some(1))
    }
    #[test]
    fn same_image_only_and_triple_click_suppresses_only_that_image() {
        let mut p = Pointer::default();
        assert_eq!(click(&mut p, 3, 1), Select(3));
        assert_eq!(click(&mut p, 4, 100), Select(4));
        assert_eq!(click(&mut p, 4, 200), Paste(4, 1));
        assert_eq!(click(&mut p, 4, 300), Ignore);
        assert_eq!(click(&mut p, 1, 310), Select(1));
        assert_eq!(click(&mut p, 1, 420), Paste(1, 1));
    }
    #[test]
    fn message_clock_handles_rollover_and_delayed_delivery() {
        let mut p = Pointer::default();
        assert_eq!(click(&mut p, 2, u32::MAX - 199), Select(2));
        assert_eq!(click(&mut p, 2, 300), Paste(2, 1));
        assert_eq!(click(&mut p, 2, 900), Select(2));
        assert_eq!(click(&mut p, 2, 1401), Select(2));
    }
    #[test]
    fn verify_destination_at_both_downs_and_final_release() {
        for (second, end) in [(2, 1), (1, 2), (2, 2)] {
            let mut p = Pointer::default();
            click(&mut p, 1, 0);
            p.press(1, 150, P, Some(second), 500);
            assert!(p.pairing());
            assert_eq!(p.release(Some(1), 180, Some(end)), Changed);
        }
        let mut p = Pointer::<u32>::default();
        p.press(1, 0, P, None, 500);
        p.release(Some(1), 50, None);
        p.press(1, 200, P, None, 500);
        assert_eq!(p.release(Some(1), 210, None), NoTarget);
    }
    #[test]
    fn second_press_does_not_commit_until_released_on_the_same_id() {
        let mut p = Pointer::default();
        click(&mut p, 1, 0);
        p.press(1, 100, P, Some(1), 500);
        assert_eq!(p.release(Some(2), 150, Some(1)), Ignore);
        click(&mut p, 1, 200);
        p.press(1, 300, P, Some(1), 500);
        p.motion(Point(-29, 60), Point(8, 8));
        p.motion(P, Point(8, 8));
        assert_eq!(p.release(Some(1), 320, Some(1)), Ignore);
    }
}
