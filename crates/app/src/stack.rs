// SPDX-License-Identifier: Apache-2.0
//! A shot enters the in-memory queue only after clipboard publication succeeds.
use super::*;
use kakitashi_platform::image::Image;
pub(super) mod band;
mod layout;
pub(super) mod manage;
pub(super) mod paste;
use std::time::{Duration, Instant};

const LIMIT: usize = 20;
const BYTES: usize = 128_000_000;
const GAP: Duration = Duration::from_secs(600);

struct Shot {
    png: Vec<u8>,
    saved: manage::Receipt,
    sent: bool,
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
    chosen: Option<u64>,
    waiting: usize,
    progress: Option<usize>,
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
        self.items
            .iter()
            .position(|s| Some(s.id) == self.chosen && !s.sent)
            .or_else(|| self.items.iter().position(|s| !s.sent))
    }
    fn pick(&mut self, i: usize) {
        if let Some(s) = self.items.get_mut(i) {
            s.sent = false;
            self.chosen = Some(s.id);
        }
    }
    fn join(&mut self) {
        if self.manage {
            self.selected += self.previous.len();
        }
        self.newest_first = false;
        self.previous.append(&mut self.items);
        self.items = std::mem::take(&mut self.previous);
        self.chosen = None;
    }
    fn expire(&mut self, now: Instant) {
        if !self.manage
            && !self.confirm
            && !self.items.is_empty()
            && self.remaining() == 0
            && self.last.is_some_and(|t| now.duration_since(t) >= GAP)
        {
            self.items.clear();
            self.chosen = None;
            self.manage = false;
            self.confirm = false;
        }
    }
    pub(crate) fn visible(&self, now: Instant) -> bool {
        self.manage && self.undo.is_some()
            || self.items.len() >= 2
                && (self.manage
                    || self.confirm
                    || self.remaining() > 0
                    || self.last.is_some_and(|t| now.duration_since(t) < GAP))
    }

    fn remaining(&self) -> usize {
        self.items.iter().filter(|s| !s.sent).count()
    }
    fn size(&self) -> usize {
        self.previous
            .iter()
            .chain(&self.items)
            .map(|s| s.png.len())
            .sum()
    }
    fn count(&self) -> usize {
        self.items.len() + self.previous.len()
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
        if self.last.is_some_and(|t| now.duration_since(t) >= GAP) || self.remaining() == 0 {
            if self.remaining() >= LIMIT
                || self
                    .items
                    .iter()
                    .filter(|s| !s.sent)
                    .map(|s| s.png.len())
                    .sum::<usize>()
                    > BYTES - png.len()
            {
                return false;
            }
            self.previous = std::mem::take(&mut self.items);
            self.previous.retain(|s| !s.sent);
            for shot in &mut self.previous {
                shot.thumb.take();
            }
        }
        if self.previous.len() + self.remaining() >= LIMIT
            || self
                .previous
                .iter()
                .chain(&self.items)
                .filter(|s| !s.sent)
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
                .filter(|(_, s)| s.sent)
                .min_by_key(|(_, s)| s.id)
            else {
                return false;
            };
            self.items.remove(i);
        }
        self.newest_first = false;
        self.serial += 1;
        self.items.push(Shot {
            // The encoder grows geometrically. Keep only the finished bytes.
            png: png.into_boxed_slice().into_vec(),
            saved: Default::default(),
            sent: false,
            id: self.serial,
            thumb: Default::default(),
        });
        self.last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        s.items[0].sent = true;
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
        q.items[0].sent = true;
        q.add(vec![3], t + GAP * 2);
        assert_eq!(q.previous.len(), 1);
        assert_eq!(q.previous[0].png, [2]);
        q.add(vec![4], t + GAP * 3);
        assert_eq!(q.previous[0].png, [3]);
        assert_eq!(q.items[0].png, [4]);
        q.items[0].sent = true;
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
        q.items[7].sent = true;
        q.items[9].sent = true;
        q.items.swap(7, 9);
        assert!(q.add(vec![21], t));
        assert_eq!(q.count(), 20);
        assert!(!q.items.iter().any(|s| s.png == [7]));
        q.items.pop();
        assert!(q.accepts(BYTES - 19));
        assert!(!q.accepts(BYTES - 18));
    }
}
