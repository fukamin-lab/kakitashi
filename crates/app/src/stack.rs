// SPDX-License-Identifier: Apache-2.0
//! A shot enters the in-memory queue only after clipboard publication succeeds.
use super::*;
use kakitashi_platform::image::Image;
pub(super) mod band;
mod layout;
pub(super) mod manage;
pub(super) mod paste;
use std::time::{Duration, Instant};

const FADE: Duration = Duration::from_secs(10);
const LIMIT: usize = 20;
const BYTES: usize = 128_000_000;
const GAP: Duration = Duration::from_secs(600);

struct Shot {
    png: std::sync::Arc<Vec<u8>>,
    saved: manage::Receipt,
    sent: Option<Instant>,
    id: u64,
    thumb: std::cell::OnceCell<Option<Image>>,
}

#[derive(Default)]
pub(super) struct Stack {
    items: Vec<Shot>,
    previous: Vec<Shot>,
    last: Option<Instant>,
    serial: u64,
    pub(super) anchor: Point,
    exposed: bool,
    waiting: Vec<u64>,
    progress: Option<(usize, usize)>,
    blur: bool,
    selected: usize,
    manage: bool,
    undo: Option<manage::Deleted>,
    newest_first: bool,
    focus: Option<band::Button>,
    confirm: bool,
}

impl Shot {
    fn thumbnail(&self) -> Option<&Image> {
        self.thumb
            .get_or_init(|| Some(Image::decode(&self.png)?.fit(320, 180)))
            .as_ref()
    }
}
impl Stack {
    fn next(&self) -> Option<usize> {
        self.items.iter().position(|s| s.sent.is_none())
    }
    fn advance(&mut self, i: usize, now: Instant) {
        self.items[i].sent = Some(now);
        self.last = Some(now);
    }
    fn move_to_top(&mut self, i: usize) {
        if i < self.items.len() {
            self.items[i].sent = None;
            self.items[..=i].rotate_right(1);
            self.selected = 0;
            self.newest_first = false;
        }
    }
    fn join(&mut self) {
        let current = self.items.len();
        if self.manage {
            self.selected += self.previous.len();
        }
        self.newest_first = false;
        self.previous.append(&mut self.items);
        self.items = std::mem::take(&mut self.previous);
        if let Some(d) = &mut self.undo {
            d.index += self.items.len() - current;
        }
    }
    fn expire(&mut self, now: Instant) {
        let selected = self.items.get(self.selected).map(|s| s.id);
        let mut index = 0;
        self.items.retain(|s| {
            let keep = self.waiting.contains(&s.id)
                || s.sent
                    .is_none_or(|t| now.saturating_duration_since(t) < FADE);
            if !keep
                && let Some(d) = &mut self.undo
                && d.index > index
            {
                d.index -= 1;
            }
            index += usize::from(keep);
            keep
        });
        if self.undo.as_ref().is_some_and(|d| d.expired(now)) {
            self.undo = None;
        }
        self.selected = self
            .items
            .iter()
            .position(|s| Some(s.id) == selected)
            .unwrap_or(self.selected.min(self.items.len().saturating_sub(1)));
        if self.count() == 0 {
            self.exposed = false;
        }
    }
    pub(crate) fn visible(&self, _now: Instant) -> bool {
        self.exposed && self.count() > 0
    }

    fn remaining(&self) -> usize {
        self.items.iter().filter(|s| s.sent.is_none()).count()
    }
    fn size(&self) -> usize {
        self.previous
            .iter()
            .chain(&self.items)
            .chain(self.undo.iter().map(|d| &d.shot))
            .map(|s| s.png.len())
            .sum()
    }
    fn count(&self) -> usize {
        self.items.len() + self.previous.len() + usize::from(self.undo.is_some())
    }
    fn accepts(&self, n: usize) -> bool {
        self.count() < LIMIT && n <= BYTES - self.size()
    }
    pub(crate) fn add_copy(&mut self, data: Vec<u8>, saved: manage::Receipt) -> bool {
        if !self.add(data, Instant::now()) {
            return false;
        }
        self.items.last_mut().unwrap().saved = saved;
        true
    }
    pub(super) fn add(&mut self, png: Vec<u8>, now: Instant) -> bool {
        if png.len() > BYTES {
            return false;
        }
        self.expire(now);
        if self.last.is_some_and(|t| now.duration_since(t) >= GAP) || self.remaining() == 0 {
            if self.remaining() + usize::from(self.undo.is_some()) >= LIMIT
                || self
                    .items
                    .iter()
                    .filter(|s| s.sent.is_none())
                    .chain(self.undo.iter().map(|d| &d.shot))
                    .map(|s| s.png.len())
                    .sum::<usize>()
                    > BYTES - png.len()
            {
                return false;
            }
            self.previous = std::mem::take(&mut self.items);
            self.previous.retain(|s| s.sent.is_none());
            for shot in &mut self.previous {
                shot.thumb.take();
            }
        }
        if self.previous.len() + self.remaining() + usize::from(self.undo.is_some()) >= LIMIT
            || self
                .previous
                .iter()
                .chain(&self.items)
                .filter(|s| s.sent.is_none())
                .chain(self.undo.iter().map(|d| &d.shot))
                .map(|s| s.png.len())
                .sum::<usize>()
                > BYTES - png.len()
        {
            return false;
        }
        while !self.accepts(png.len()) {
            let Some((i, _)) = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, s)| s.sent.is_some())
                .min_by_key(|(_, s)| s.id)
            else {
                return false;
            };
            self.items.remove(i);
        }
        if self.count() == 0 {
            self.exposed = false;
        }
        self.newest_first = false;
        self.serial += 1;
        self.items.push(Shot {
            // The encoder grows geometrically. Keep only the finished bytes.
            png: std::sync::Arc::new(png.into_boxed_slice().into_vec()),
            saved: Default::default(),
            sent: None,
            id: self.serial,
            thumb: Default::default(),
        });
        self.exposed |= self.items.len() >= 2;
        self.last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sent_deadlines_are_independent_and_next_is_always_visual() {
        let t = Instant::now();
        let mut q = Stack::default();
        for i in 0..3 {
            q.add(vec![i], t);
        }
        q.advance(2, t);
        assert_eq!(q.next(), Some(0));
        q.advance(0, t + Duration::from_secs(1));
        q.expire(t + FADE - Duration::from_millis(1));
        assert_eq!(q.count(), 3);
        q.expire(t + FADE);
        assert_eq!(q.count(), 2);
        q.expire(t + FADE + Duration::from_secs(1));
        assert_eq!(q.count(), 1);
        assert!(q.visible(t) && q.blocks_swap());
        q.add(vec![4], t + GAP * 2);
        assert_eq!(q.previous.len(), 1);
        q.advance(0, t + GAP * 2);
        q.expire(t + GAP * 2 + FADE);
        assert!(q.visible(t) && q.blocks_swap());
        q.join();
        assert_eq!(*q.items[0].png, [1]);
    }
    #[test]
    fn shrink_and_expire_completed_only() {
        let mut s = Stack::default();
        let mut png = Vec::with_capacity(1_000_000);
        png.push(1);
        let t = Instant::now();
        s.add(png, t);
        assert_eq!(s.items[0].png.capacity(), 1);
        s.expire(t + GAP);
        assert_eq!(s.remaining(), 1);
        s.items[0].sent = Some(Instant::now());
        s.expire(t + GAP);
        assert!(s.items.is_empty());
    }
    #[test]
    fn split_keeps_only_one_unfinished_predecessor() {
        let mut q = Stack::default();
        let t = Instant::now();
        assert!(q.add(vec![1], t));
        assert!(q.add(vec![2], t + GAP - Duration::from_millis(1)));
        assert_eq!(q.items.len(), 2);
        q.items[0].sent = Some(Instant::now());
        q.add(vec![3], t + GAP * 2);
        assert_eq!(q.previous.len(), 1);
        assert_eq!(*q.previous[0].png, [2]);
        q.add(vec![4], t + GAP * 3);
        assert_eq!(*q.previous[0].png, [3]);
        assert_eq!(*q.items[0].png, [4]);
        q.items[0].sent = Some(Instant::now());
        q.add(vec![5], t + GAP * 3);
        assert_eq!(q.count(), 1);
    }
    #[test]
    fn oldest_sent_first_and_pending_images_never_evicted_for_capacity() {
        let mut q = Stack::default();
        let t = Instant::now();
        for i in 0..20 {
            assert!(q.add(vec![i], t));
        }
        assert!(!q.add(vec![21], t));
        assert!(!q.accepts(BYTES));
        q.items[7].sent = Some(Instant::now());
        q.items[9].sent = Some(Instant::now());
        q.items.swap(7, 9);
        assert!(q.add(vec![21], t));
        assert_eq!(q.count(), 20);
        assert!(!q.items.iter().any(|s| *s.png == [7]));
        q.items.pop();
        assert!(q.accepts(BYTES - 19));
        assert!(!q.accepts(BYTES - 18));
    }
}
