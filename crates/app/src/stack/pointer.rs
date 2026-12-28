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
