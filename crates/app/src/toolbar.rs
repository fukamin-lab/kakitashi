// SPDX-License-Identifier: Apache-2.0

use crate::{
    loupe::{intersection, monitor_at, monitor_for, px},
    selection::expand,
    session::Command::{self, *},
};
use kakitashi_doc::{Point, Rect, Style, Tool};
use kakitashi_platform::gfx::{Font, Surface};
use kakitashi_render::Canvas;
use kakitashi_store::Brush;

pub mod mode;
use mode::{Drive, Mode};

const SURFACE: u32 = 0x30241b;
const ACCENT: u32 = 0xd66f2f;
const WHITE: u32 = 0xffffff;

// The first swatch anchors the four adjacent buttons as a single layout group.
const ORDER: [Command; 15] = [
    Select(Tool::Pen),
    Select(Tool::Arrow),
    Select(Tool::Box),
    Select(Tool::Mosaic),
    Select(Tool::Text),
    Select(Tool::Stamp),
    Select(Tool::Erase),
    ReadQr,
    ReadOcr,
    Pick,
    Ruler,
    Swatch(Brush::PALETTE[0]),
    Width,
    Undo,
    Redo,
];

fn label(command: Command, pending: bool, width: &str) -> &str {
    match command {
        Capture(Mode::Region) => "範囲",
        Capture(Mode::Scroll) => "スクロール",
        Capture(Mode::Record) => "録画",
        ScrollBy(Drive::Auto) => "自動",
        ScrollBy(Drive::Manual) => "手動",
        Select(Tool::Pen) => "ペン",
        Select(Tool::Arrow) => "矢印",
        Select(Tool::Box) => "四角",
        Select(Tool::Mosaic) => "モザイク",
        Select(Tool::Text) => "文字",
        Select(Tool::Stamp) => "番号",
        Select(Tool::Erase) => "消す",
        ReadQr => "QR",
        ReadOcr => "OCR",
        Pick => "スポイト",
        Ruler => "定規",
        Width => width,
        Undo => "戻す",
        Redo => "やり直す",
        Copy if pending => "待機中",
        Copy => "コピー",
        Reselect => "範囲を再選択",
        Cancel => "取消",
        Swatch(_) => "",
    }
}

#[derive(Default)]
pub struct Toolbar {
    pub bounds: Rect,
    dpi: i32,
    wrap_limit: i32,
    items: Vec<(Command, Rect)>,
}

impl Toolbar {
    pub fn anchor(&mut self, view: &Surface, bounds: Rect, region: Rect) {
        let full = Rect {
            x: 0,
            y: 0,
            ..bounds
        };
        // The exclusive right/bottom coordinates may already be on another monitor.
        let corner = Point(region.x + region.w - 1, region.y + region.h - 1);
        let (screen, dpi) = monitor_at(bounds, corner).unwrap_or((full, 96));
        self.anchor_on(
            view,
            intersection(screen, full).unwrap_or(full),
            region,
            dpi,
        );
    }

    fn anchor_on(&mut self, view: &Surface, screen: Rect, r: Rect, mut dpi: i32) {
        // Reuse measured button widths during resize, including the waiting label.
        loop {
            if self.dpi != dpi || self.wrap_limit != screen.w {
                *self = Self::wrap(view, screen.w, dpi, &[Copy, Reselect, Cancel]);
            }
            // Wrap first. On tiny desktops leave room for the editing bar too.
            if self.bounds.w <= screen.w && self.bounds.h + px(64, dpi) <= screen.h {
                break;
            }
            if dpi <= 1 {
                return;
            }
            dpi = dpi * 3 / 4;
        }
        let gap = px(8, dpi).max(7); // handle hit radius is six physical pixels
        let Rect { w, h, .. } = self.bounds;
        let max_x = screen.x + screen.w - w;
        let max_y = screen.y + screen.h - h;
        let right = r.x + r.w;
        let bottom = r.y + r.h;
        let x = (right - w).clamp(screen.x, max_x);
        let y = (bottom - h).clamp(screen.y, max_y);
        let (x, y) = if right + gap <= max_x {
            (right + gap, y)
        } else if bottom + gap <= max_y {
            (x, bottom + gap)
        } else if r.x - gap - w >= screen.x {
            (r.x - gap - w, y)
        } else if r.y - gap - h >= screen.y {
            (x, r.y - gap - h)
        } else {
            (right - gap - w, bottom - gap - h)
        };
        self.move_to(x.clamp(screen.x, max_x), y.clamp(screen.y, max_y));
    }

    pub fn at(view: &Surface, bounds: Rect, region: Rect, actions: Rect) -> Self {
        let full = Rect {
            x: 0,
            y: 0,
            ..bounds
        };
        let (screen, dpi) = monitor_for(bounds, region).unwrap_or((full, 96));
        Self::avoiding(
            view,
            intersection(screen, full).unwrap_or(full),
            region,
            dpi,
            actions,
        )
    }

    fn avoiding(view: &Surface, screen: Rect, region: Rect, dpi: i32, actions: Rect) -> Self {
        let bar = Self::layout(view, screen, region, dpi);
        if intersection(bar.bounds, expand(actions, px(8, dpi))).is_none() {
            return bar;
        }
        // Keep the corner fixed. Reuse the normal wrapping and placement in
        // each free band, preferring full scale and unobscured content.
        let right = actions.x + actions.w;
        let bottom = actions.y + actions.h;
        [
            Rect {
                w: actions.x - screen.x,
                ..screen
            },
            Rect {
                x: right,
                w: screen.x + screen.w - right,
                ..screen
            },
            Rect {
                h: actions.y - screen.y,
                ..screen
            },
            Rect {
                y: bottom,
                h: screen.y + screen.h - bottom,
                ..screen
            },
        ]
        .into_iter()
        .filter_map(|band| intersection(screen, band))
        .map(|band| Self::layout(view, band, region, dpi))
        .filter(|candidate| !candidate.items.is_empty())
        .min_by_key(|candidate| {
            let b = candidate.bounds;
            let overlap = intersection(b, region).map_or(0, |r| r.w * r.h);
            (
                -candidate.dpi,
                overlap,
                (b.x - bar.bounds.x).abs() + (b.y - bar.bounds.y).abs(),
            )
        })
        .unwrap_or_default()
    }

    pub(super) fn layout(view: &Surface, screen: Rect, region: Rect, mut dpi: i32) -> Self {
        let r = intersection(screen, region).unwrap_or(screen);
        let right = screen.x + screen.w;
        let bottom = screen.y + screen.h;
        // Wrap before reducing scale. Only very small desktops need the latter.
        let bar = loop {
            let gap = px(8, dpi);
            let bar = Self::wrap(view, screen.w - 2 * gap, dpi, &ORDER);
            if bar.bounds.h + 2 * gap <= screen.h && bar.bounds.w + 2 * gap <= screen.w {
                break bar;
            }
            if dpi <= 1 {
                return Self::default();
            }
            dpi = dpi * 3 / 4;
        };
        let gap = px(8, dpi);
        let w = bar.bounds.w;
        let h = bar.bounds.h;
        let x = (r.x + (r.w - w) / 2).clamp(screen.x + gap, right - gap - w);
        if r.y + r.h + gap + h <= bottom {
            return bar.place(x, r.y + r.h + gap);
        }
        if r.y - gap - h >= screen.y {
            return bar.place(x, r.y - gap - h);
        }

        // Try the roomier side first, reflowing to fit the available column.
        let left_space = r.x - screen.x;
        let right_space = right - r.x - r.w;
        let side = Self::wrap(view, left_space.max(right_space) - 2 * gap, dpi, &ORDER);
        let sw = side.bounds.w;
        let sh = side.bounds.h;
        if sw + 2 * gap <= left_space.max(right_space) && sh + 2 * gap <= screen.h {
            let sx = if left_space > right_space {
                r.x - gap - sw
            } else {
                r.x + r.w + gap
            };
            let sy = (r.y + (r.h - sh) / 2).clamp(screen.y + gap, bottom - gap - sh);
            return side.place(sx, sy);
        }
        // Leave the bottom handles clear when the selection fills the screen.
        bar.place(
            x,
            (r.y + r.h - gap - h).clamp(screen.y + gap, bottom - gap - h),
        )
    }

    fn place(mut self, x: i32, y: i32) -> Self {
        self.move_to(x, y);
        self
    }

    fn move_to(&mut self, x: i32, y: i32) {
        for (_, rect) in &mut self.items {
            rect.x += x - self.bounds.x;
            rect.y += y - self.bounds.y;
        }
        self.bounds.x = x;
        self.bounds.y = y;
    }

    fn wrap(view: &Surface, limit: i32, dpi: i32, order: &[Command]) -> Self {
        let d = |n| px(n, dpi);
        let font = Font::new(d(14));
        let pad = d(8);
        let gap = d(4);
        let h = d(32);
        let mut items = Vec::with_capacity(order.len());
        let (mut x, mut y, mut width) = (pad, pad, 0);
        for &command in order {
            let w = if matches!(command, Swatch(_)) {
                4 * h + 3 * gap
            } else {
                // Keep the layout stable during retry and width changes.
                let label_width = |pending| view.measure(&font, label(command, pending, "9 px")).0;
                let text = if command == Copy {
                    label_width(false).max(label_width(true))
                } else {
                    label_width(false)
                };
                2 * pad + d(20) + gap + text
            };
            if x > pad {
                let space = if matches!(command, ReadQr | Swatch(_) | Undo | Reselect | Cancel) {
                    d(12)
                } else {
                    gap
                };
                if x + space + w + pad > limit {
                    x = pad;
                    y += h + gap;
                } else {
                    x += space;
                }
            }
            if matches!(command, Swatch(_)) {
                for (i, rgb) in Brush::PALETTE.into_iter().enumerate() {
                    items.push((
                        Swatch(rgb),
                        Rect {
                            x: x + i as i32 * (h + gap),
                            y,
                            w: h,
                            h,
                        },
                    ));
                }
            } else {
                items.push((command, Rect { x, y, w, h }));
            }
            x += w;
            width = width.max(x + pad);
        }
        Self {
            bounds: Rect {
                x: 0,
                y: 0,
                w: width,
                h: y + h + pad,
            },
            dpi,
            wrap_limit: limit,
            items,
        }
    }

    pub fn hit(&self, p: Point) -> Option<Command> {
        self.items
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(c, _)| *c)
    }

    #[cfg(test)]
    pub fn center(&self, command: Command) -> Point {
        let (_, r) = self.items.iter().find(|(c, _)| *c == command).unwrap();
        Point(r.x + r.w / 2, r.y + r.h / 2)
    }

    pub fn paint(
        &self,
        v: &Surface,
        tool: Tool,
        brush: Brush,
        pending: bool,
        inspect: Option<Command>,
    ) {
        self.draw(v, pending, brush.width(), |c| {
            c == inspect.unwrap_or(Select(tool)) || c == Swatch(brush.rgb())
        });
    }

    fn draw(&self, v: &Surface, pending: bool, stroke: i32, selected: impl Fn(Command) -> bool) {
        if self.items.is_empty() {
            return;
        }
        let d = |n| px(n, self.dpi);
        let font = Font::new(d(14));
        let width = format!("{stroke} px");
        v.fill(self.bounds, 0x907c6b);
        v.fill(expand(self.bounds, -d(1)), SURFACE);
        let mut last_right = self.bounds.x;
        for &(command, r) in &self.items {
            let cy = r.y + r.h / 2;
            if r.x - last_right == d(12) {
                v.fill(
                    Rect {
                        x: r.x - d(6),
                        y: cy - d(10),
                        w: d(1),
                        h: d(20),
                    },
                    0x57473a,
                );
            }
            last_right = r.x + r.w;
            if selected(command) {
                v.fill(
                    r,
                    if matches!(command, Swatch(_)) {
                        WHITE
                    } else {
                        ACCENT
                    },
                );
                v.fill(expand(r, -d(2)), 0x6e4427);
            } else if command == Copy {
                v.fill(r, ACCENT);
            }
            if let Swatch(rgb) = command {
                let tile = Rect {
                    x: r.x + (r.w - d(16)) / 2,
                    y: cy - d(8),
                    w: d(16),
                    h: d(16),
                };
                v.fill(expand(tile, d(1)), 0x907c6b);
                v.fill(tile, rgb.swap_bytes() >> 8);
                continue;
            }
            let text = label(command, pending, &width);
            let Point(w, h) = v.measure(&font, text);
            let x = r.x + (r.w - w - d(20) - d(4)) / 2;
            glyph(v, command, Point(x, cy - d(10)), self.dpi, stroke);
            v.label(Point(x + d(20) + d(4), cy - h / 2), &font, WHITE, text);
        }
    }
}

// Strokes use a 20 epx grid. No symbol fonts or external icon data.
fn glyph(v: &Surface, command: Command, Point(x, y): Point, dpi: i32, width: i32) {
    let line = |points: &[(i32, i32)]| {
        let path: Vec<_> = points
            .iter()
            .map(|&(a, b)| Point(x + px(a, dpi), y + px(b, dpi)))
            .collect();
        v.stroke(
            &path,
            Style {
                color: WHITE,
                width: px(2, dpi),
            },
        );
    };
    match command {
        Select(Tool::Pen) => line(&[(2, 18), (3, 13), (14, 2), (18, 6), (7, 17), (2, 18)]),
        Select(Tool::Arrow) => {
            line(&[(2, 18), (17, 3)]);
            line(&[(7, 3), (17, 3), (17, 13)]);
        }
        Select(Tool::Box) => line(&[(2, 4), (18, 4), (18, 16), (2, 16), (2, 4)]),
        Select(Tool::Mosaic) => {
            for i in [2, 7, 12] {
                for j in [2, 7, 12] {
                    v.fill(
                        Rect {
                            x: x + px(i, dpi),
                            y: y + px(j, dpi),
                            w: px(4, dpi),
                            h: px(4, dpi),
                        },
                        if (i + j) % 2 == 0 { WHITE } else { 0x907c6b },
                    );
                }
            }
        }
        Select(Tool::Text) => {
            line(&[(3, 7), (3, 3), (17, 3), (17, 7)]);
            line(&[(10, 3), (10, 17)]);
            line(&[(6, 17), (14, 17)]);
        }
        Select(Tool::Stamp) => {
            line(&[
                (6, 2),
                (14, 2),
                (18, 6),
                (18, 14),
                (14, 18),
                (6, 18),
                (2, 14),
                (2, 6),
                (6, 2),
            ]);
            line(&[(8, 8), (11, 6), (11, 14)]);
        }
        Select(Tool::Erase) => {
            line(&[
                (6, 17),
                (2, 13),
                (12, 3),
                (18, 9),
                (10, 17),
                (6, 17),
                (18, 17),
            ]);
            line(&[(6, 9), (12, 15)]);
        }
        Width => v.fill(
            Rect {
                x: x + px(1, dpi),
                y: y + px(10, dpi) - px(width, dpi) / 2,
                w: px(18, dpi),
                h: px(width, dpi),
            },
            WHITE,
        ),
        Ruler => {
            line(&[(2, 5), (18, 5), (18, 15), (2, 15), (2, 5)]);
            for x in [5, 10, 15] {
                line(&[(x, 5), (x, if x == 10 { 11 } else { 9 })]);
            }
        }
        Pick => {
            line(&[(2, 18), (4, 13), (14, 3), (17, 6), (7, 16), (2, 18)]);
            line(&[(10, 4), (16, 10)]);
        }
        ReadOcr => {
            for (x, dx) in [(2, 4), (18, -4)] {
                for (y, dy) in [(2, 4), (18, -4)] {
                    line(&[(x + dx, y), (x, y), (x, y + dy)]);
                }
            }
            line(&[(6, 7), (14, 7)]);
            line(&[(10, 7), (10, 14)]);
        }
        ReadQr => {
            for (x, y) in [(2, 2), (12, 2), (2, 12)] {
                line(&[(x, y), (x + 6, y), (x + 6, y + 6), (x, y + 6), (x, y)]);
            }
            line(&[(12, 18), (12, 12), (18, 12), (18, 15)]);
            line(&[(16, 18), (18, 18)]);
        }
        Undo => {
            line(&[(8, 3), (2, 8), (8, 13)]);
            line(&[(2, 8), (13, 8), (17, 12), (17, 17)]);
        }
        Redo => {
            line(&[(12, 3), (18, 8), (12, 13)]);
            line(&[(18, 8), (7, 8), (3, 12), (3, 17)]);
        }
        Copy => {
            line(&[(4, 13), (2, 13), (2, 2), (13, 2), (13, 4)]);
            line(&[(7, 7), (18, 7), (18, 18), (7, 18), (7, 7)]);
        }
        Capture(Mode::Record) => {
            line(&[(2, 4), (13, 4), (13, 16), (2, 16), (2, 4)]);
            line(&[(13, 9), (18, 5), (18, 15), (13, 11)]);
        }
        Capture(Mode::Scroll) => {
            line(&[(10, 2), (10, 18)]);
            line(&[(5, 7), (10, 2), (15, 7)]);
            line(&[(5, 13), (10, 18), (15, 13)]);
        }
        ScrollBy(Drive::Auto) => line(&[(5, 3), (16, 10), (5, 17), (5, 3)]),
        ScrollBy(Drive::Manual) => {
            line(&[(7, 10), (7, 3), (13, 3), (13, 10)]);
            line(&[(3, 10), (10, 17), (17, 10)]);
        }
        Capture(Mode::Region) | Reselect => {
            // Four corners of a new selection, distinct from a drawn box.
            line(&[(2, 7), (2, 2), (7, 2)]);
            line(&[(13, 2), (18, 2), (18, 7)]);
            line(&[(18, 13), (18, 18), (13, 18)]);
            line(&[(7, 18), (2, 18), (2, 13)]);
            line(&[(7, 10), (13, 10)]);
            line(&[(10, 7), (10, 13)]);
        }
        Cancel => {
            line(&[(3, 3), (17, 17)]);
            line(&[(17, 3), (3, 17)]);
        }
        Swatch(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_follows_crop_and_keeps_handles_clear() {
        let v = Surface::new(1, 1).unwrap();
        let screen = Rect {
            x: 1920,
            y: 120,
            w: 1920,
            h: 1080,
        };
        let r = Rect {
            x: 2320,
            y: 220,
            w: 400,
            h: 300,
        };
        let at = |r| Toolbar::layout(&v, screen, r, 120).bounds;
        assert_eq!(at(r).y, r.y + r.h + 10);
        let low = Rect { y: 900, ..r };
        assert_eq!(at(low).y + at(low).h, low.y - 10);
        let tall = Rect {
            y: 120,
            h: 1080,
            ..r
        };
        assert_eq!(at(tall).x, tall.x + tall.w + 10);
        let right = Rect { x: 3440, ..tall };
        assert_eq!(at(right).x + at(right).w, right.x - 10);
        assert_eq!(at(screen).y + at(screen).h, 1190);
        for crop in [
            r,
            low,
            tall,
            right,
            screen,
            Rect {
                x: 1200,
                w: 2200,
                ..r
            },
        ] {
            let b = at(crop);
            assert_eq!(intersection(b, screen), Some(b));
            if crop != screen {
                assert_eq!(intersection(b, crop), None);
            }
        }
    }

    #[test]
    fn actions_follow_the_corner_and_fall_back_outside_before_covering_content() {
        let v = Surface::new(1, 1).unwrap();
        let mut panel = Toolbar::default();
        let screen = Rect {
            x: 1920,
            y: 120,
            w: 1600,
            h: 900,
        };
        let mut place = |r: Rect| {
            panel.anchor_on(&v, screen, r, 120);
            assert_eq!(panel.items.len(), 3);
            assert!(panel.center(Copy).0 < panel.center(Reselect).0);
            assert!(panel.center(Reselect).0 < panel.center(Cancel).0);
            for &(c, rect) in &panel.items {
                assert_eq!(rect.h, 40);
                assert!(panel.hit(panel.center(c)) == Some(c));
            }
            let b = panel.bounds;
            assert_eq!(intersection(b, screen), Some(b));
            b
        };
        let r = Rect {
            x: 2200,
            y: 260,
            w: 500,
            h: 300,
        };
        let right = place(r);
        assert_eq!((right.x, right.y + right.h), (2710, 560));
        let moved = place(Rect {
            x: 2310,
            y: 300,
            ..r
        });
        assert_eq!((moved.x, moved.y), (right.x + 110, right.y + 40));
        let below = place(Rect { x: 3000, ..r });
        assert_eq!((below.x + below.w, below.y), (3500, 570));
        let left = place(Rect {
            x: 3020,
            y: 720,
            ..r
        });
        assert_eq!((left.x + left.w, left.y + left.h), (3010, 1020));
        let above = place(Rect {
            y: 720,
            h: 300,
            ..screen
        });
        assert_eq!(above.y + above.h, 710);
        let inside = place(screen);
        assert_eq!((inside.x + inside.w, inside.y + inside.h), (3510, 1010));
        // Most of this selection lies on the other display.
        let across = place(Rect {
            x: 300,
            w: 1800,
            ..r
        });
        assert_eq!(across.x, 2110);
    }

    #[test]
    fn tools_leave_all_three_corner_buttons_clickable_even_on_narrow_screens() {
        let v = Surface::new(1, 1).unwrap();
        let mut panel = Toolbar::default();
        for (w, h, dpi) in [
            (1920, 1080, 120),
            (1280, 720, 144),
            (600, 900, 192),
            (320, 240, 192),
            (160, 100, 96),
        ] {
            let screen = Rect { x: 0, y: 0, w, h };
            for region in [
                screen,
                Rect {
                    w: w / 2,
                    h: h / 2,
                    x: w / 2,
                    y: 0,
                },
                Rect {
                    w: 16,
                    h: 16,
                    x: w - 16,
                    y: h - 16,
                },
            ] {
                panel.anchor_on(&v, screen, region, dpi);
                let bar = Toolbar::avoiding(&v, screen, region, dpi, panel.bounds);
                assert_eq!(bar.items.len(), 18, "{screen:?} {region:?}");
                assert_eq!(intersection(bar.bounds, panel.bounds), None);
                assert_eq!(intersection(bar.bounds, screen), Some(bar.bounds));
                assert_eq!(intersection(panel.bounds, screen), Some(panel.bounds));
                for c in [Copy, Reselect, Cancel] {
                    assert!(panel.hit(panel.center(c)) == Some(c));
                    assert!(!bar.items.iter().any(|&(cmd, _)| cmd == c));
                }
            }
        }
    }

    #[test]
    fn narrow_desktops_keep_every_action_and_four_adjacent_swatches() {
        for (w, h, dpi) in [
            (1280, 720, 144),
            (600, 900, 192),
            (320, 240, 192),
            (160, 100, 96),
        ] {
            let v = Surface::new(w, h).unwrap();
            let screen = Rect { x: 0, y: 0, w, h };
            let bar = Toolbar::layout(&v, screen, screen, dpi);
            assert_eq!(intersection(screen, bar.bounds), Some(bar.bounds));
            assert_eq!(bar.items.len(), 18);
            assert!(bar.hit(Point(bar.bounds.x, bar.bounds.y)).is_none());
            for &(c, b) in &bar.items {
                assert_eq!(intersection(b, bar.bounds), Some(b));
                assert!(bar.hit(bar.center(c)) == Some(c));
            }
            let row = Brush::PALETTE.map(|rgb| bar.center(Swatch(rgb)));
            assert!(row.windows(2).all(|p| p[0].0 < p[1].0 && p[0].1 == p[1].1));
            bar.paint(&v, Tool::Pen, Brush::default(), false, None);
        }
    }
}
