// SPDX-License-Identifier: Apache-2.0
//! All dimensions here are logical pixels. Scale absolute edges once when drawing.
pub(super) struct Row {
    pub index: usize,
    pub y: i32,
    pub height: i32,
}
pub(super) struct Layout {
    pub height: i32,
    pub rows: Vec<Row>,
    pub above: usize,
    up: usize,
    pub below: usize,
    pub footer: i32,
}
impl Layout {
    pub fn scroll(&self, down: bool) -> usize {
        if down && self.below > 0 {
            self.above + self.rows.len().min(4)
        } else if !down {
            self.up
        } else {
            self.above
        }
    }
}

pub(super) fn arrange(
    sent: &[bool],
    next: Option<usize>,
    selected: Option<usize>,
    first: Option<usize>,
    previous: bool,
    available: i32,
) -> Layout {
    let n = sent.len();
    let top = if previous { 80 } else { 48 };
    let bottom = if selected.is_some() {
        8
    } else if next.is_none() {
        116
    } else {
        84
    };
    let limit = available.min(640);
    let height = |i: usize| {
        if Some(i) == next {
            80
        } else if sent[i] {
            24
        } else {
            51
        }
    };
    let fit = |start: usize| {
        let mut y = top + if start > 0 { 28 } else { 0 };
        let mut end = start;
        while end < n {
            let edge = y + height(end) + 4;
            if edge + bottom + if end + 1 < n { 28 } else { 0 } > limit {
                break;
            }
            y = edge;
            end += 1;
        }
        end
    };
    let mut last = n.saturating_sub(1);
    while last > 0 && fit(last - 1) == n {
        last -= 1;
    }
    let focus = selected.or(next).unwrap_or(n.saturating_sub(1));
    let above = first
        .unwrap_or_else(|| {
            let mut start = focus;
            while start > 0 && fit(start - 1) > focus && focus - start <= (fit(start) - start) / 2 {
                start -= 1;
            }
            start
        })
        .min(last);
    let end = fit(above);
    let mut y = top + if above > 0 { 28 } else { 0 };
    let rows = (above..end)
        .map(|index| {
            let row = Row {
                index,
                y,
                height: height(index),
            };
            y += row.height + 4;
            row
        })
        .collect();
    let below = n - end;
    let footer = y + if below > 0 { 28 } else { 0 };
    Layout {
        height: footer + bottom,
        rows,
        above,
        up: (above.saturating_sub(4)..above)
            .find(|&i| fit(i) >= above)
            .unwrap_or(above),
        below,
        footer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_anchors_fit_and_pages_reach_every_card() {
        for n in 2..=20 {
            for pos in 0..=n {
                let next = (pos < n).then_some(pos);
                for variant in 0..3 {
                    let sent: Vec<_> = (0..n)
                        .map(|i| {
                            next.is_none()
                                || i != pos
                                    && match variant {
                                        0 => false,
                                        1 => i < pos,
                                        _ => i % 2 == 0,
                                    }
                        })
                        .collect();
                    for selected in [None, Some(n - 1 - pos.min(n - 1))] {
                        for previous in [false, true] {
                            for h in [360, 486, 640, 1040] {
                                let page =
                                    |start| arrange(&sent, next, selected, start, previous, h);
                                let auto = page(None);
                                assert!(
                                    auto.rows.iter().any(|r| r.index
                                        == selected.or(next).unwrap_or(n.saturating_sub(1)))
                                );
                                let mut top = 0;
                                loop {
                                    let p = page(Some(top));
                                    assert!(p.height <= 640.min(h));
                                    assert_eq!(p.above + p.rows.len() + p.below, n);
                                    if p.above > 0 {
                                        let prev = page(Some(p.scroll(false)));
                                        assert!(
                                            prev.above < p.above
                                                && prev.above + prev.rows.len() >= p.above
                                        );
                                    }
                                    assert!(
                                        p.rows.last().unwrap().y + p.rows.last().unwrap().height
                                            <= p.footer
                                    );
                                    if p.below == 0 {
                                        assert_eq!(p.scroll(true), p.above);
                                        assert_eq!(page(Some(usize::MAX)).above, p.above);
                                        break;
                                    }
                                    let new = page(Some(p.scroll(true))).above;
                                    assert!(new > p.above && new <= p.above + p.rows.len());
                                    top = new;
                                }
                                assert_eq!(page(Some(0)).scroll(false), 0);
                            }
                        }
                    }
                }
            }
        }
    }
}
