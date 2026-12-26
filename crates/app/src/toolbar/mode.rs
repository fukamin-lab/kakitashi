// SPDX-License-Identifier: Apache-2.0

use super::{Cancel, Capture, ScrollBy, Toolbar, px};
use kakitashi_doc::{Point, Rect};
use kakitashi_platform::{gfx::Surface, host::notice_image};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Region,
    Scroll,
    Record,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    Auto,
    Manual,
}

// Enable only with completed file actions and startup recovery (R6).
const MODES: &[Mode] = &[Mode::Region, Mode::Scroll];

pub struct ModeBar {
    main: Toolbar,
    options: Toolbar,
    screen: Rect,
    pub ignore_until: Option<Instant>,
    pub drag_screen: Rect,
    pub mode: Mode,
    pub drive: Drive,
}

impl ModeBar {
    pub fn panel_at(&self, p: Point) -> Option<&Toolbar> {
        if self.main.bounds.contains(p) {
            Some(&self.main)
        } else if self.mode == Mode::Scroll && self.options.bounds.contains(p) {
            Some(&self.options)
        } else {
            None
        }
    }

    pub fn cycle(&mut self, backwards: bool) {
        let index = MODES.iter().position(|&m| m == self.mode).unwrap();
        let step = if backwards { MODES.len() - 1 } else { 1 };
        self.mode = MODES[(index + step) % MODES.len()];
    }

    pub fn new(view: &Surface, screen: Rect, dpi: i32) -> Self {
        let mut order = MODES.iter().copied().map(Capture).collect::<Vec<_>>();
        order.push(Cancel);
        let mut row = Toolbar::wrap(view, screen.w, dpi, &order);
        let center = |w| screen.x + (screen.w - w) / 2;
        row.move_to(center(row.bounds.w), screen.y + px(24, dpi));
        let mut options = Toolbar::wrap(
            view,
            screen.w,
            dpi,
            &[ScrollBy(Drive::Auto), ScrollBy(Drive::Manual)],
        );
        options.move_to(
            center(options.bounds.w),
            row.bounds.y + row.bounds.h + px(4, dpi),
        );
        Self {
            main: row,
            options,
            screen,
            ignore_until: None,
            drag_screen: screen,
            mode: Mode::Region,
            drive: Drive::Auto,
        }
    }

    pub fn paint(&self, v: &Surface) -> Rect {
        self.main.draw(v, false, 0, |c| c == Capture(self.mode));
        let mut area = self.main.bounds;
        if self.mode == Mode::Scroll {
            self.options
                .draw(v, false, 0, |c| c == ScrollBy(self.drive));
            let row = self.options.bounds;
            area.h = row.y + row.h - area.y;
        }
        if self.mode != Mode::Region {
            let row = area;
            if let Some(tip) = notice_image(
                if self.mode == Mode::Record {
                    "録画したい部分を囲んでください"
                } else {
                    "動く部分だけを囲んでください。固定の見出しや入力欄は外します"
                },
                self.screen.w,
                self.main.dpi,
            ) {
                let (w, h) = tip.size();
                let x = self.screen.x + (self.screen.w - w) / 2;
                let y = row.y + row.h + px(4, self.main.dpi);
                if y + h <= self.screen.y + self.screen.h {
                    v.copy(&tip, Point(x, y), Rect { x: 0, y: 0, w, h });
                    area.w = area.w.max(w);
                    area.x = area.x.min(x);
                    area.h = y + h - area.y;
                }
            }
        }
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_dpi_desktop_keeps_the_bar_on_one_screen() {
        let v = Surface::new(3840, 1080).unwrap();
        for (x, dpi, top, height) in [(0, 120, 30, 60), (1920, 96, 24, 48)] {
            let screen = Rect {
                x,
                y: 0,
                w: 1920,
                h: 1080,
            };
            let mut bar = ModeBar::new(&v, screen, dpi);
            let main = bar.paint(&v);
            assert_eq!((main.y, main.h), (top, height));
            assert_eq!(main.x + (main.w + 1) / 2, x + 960);
            bar.cycle(false);
            let all = bar.paint(&v);
            assert_eq!(bar.main.bounds, main);
            assert!(all.x >= x && all.x + all.w <= x + screen.w);
            assert!(all.y + all.h > bar.options.bounds.y + bar.options.bounds.h);
            assert!(bar.panel_at(Point(2880 - x, top + 20)).is_none());
        }
    }

    #[test]
    fn rows_fit_the_chosen_monitor_and_start_in_region_each_time() {
        let v = Surface::new(1800, 800).unwrap();
        for (x, w, dpi) in [(0, 800, 96), (800, 1000, 144), (800, 280, 120)] {
            let screen = Rect {
                x,
                y: 20,
                w,
                h: 760,
            };
            let mut bar = ModeBar::new(&v, screen, dpi);
            assert_eq!((bar.mode, bar.drive), (Mode::Region, Drive::Auto));
            let first = bar.paint(&v);
            assert_eq!(first.y, screen.y + px(24, dpi));
            assert_eq!(first.x, x + (w - first.w) / 2);
            assert_eq!(bar.main.items.len(), 3);
            assert!(bar.main.items.last().unwrap().0 == Cancel);
            bar.mode = Mode::Scroll;
            let all = bar.paint(&v);
            assert!(all.h > first.h && all.x >= x && all.x + all.w <= x + w);
            for (_, r) in bar.main.items.iter().chain(&bar.options.items) {
                assert_eq!(r.h, px(32, dpi));
                assert!(all.contains(Point(r.x, r.y)));
                assert!(all.contains(Point(r.x + r.w - 1, r.y + r.h - 1)));
            }
        }
    }
}
