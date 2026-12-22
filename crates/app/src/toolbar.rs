// SPDX-License-Identifier: Apache-2.0

use crate::{
    loupe::{intersection, monitor_for, px},
    selection::expand,
    session::Command::{self, *},
};
use kakitashi_doc::{Point, Rect, Style, Tool};
use kakitashi_platform::gfx::{Font, Surface};
use kakitashi_render::Canvas;
use kakitashi_store::Brush;

const SURFACE: u32 = 0x30241b;
const ACCENT: u32 = 0xd66f2f;
const WHITE: u32 = 0xffffff;

// The first swatch anchors the four adjacent buttons as a single layout group.
const ORDER: [Command; 13] = [
    Select(Tool::Pen),
    Select(Tool::Arrow),
    Select(Tool::Box),
    Select(Tool::Mosaic),
    Select(Tool::Text),
    Select(Tool::Stamp),
    Select(Tool::Erase),
    Swatch(Brush::PALETTE[0]),
    Width,
    Undo,
    Redo,
    Copy,
    Cancel,
];

fn label(command: Command, pending: bool, width: &str) -> &str {
    match command {
        Select(Tool::Pen) => "ペン",
        Select(Tool::Arrow) => "矢印",
        Select(Tool::Box) => "四角",
        Select(Tool::Mosaic) => "モザイク",
        Select(Tool::Text) => "文字",
        Select(Tool::Stamp) => "番号",
        Select(Tool::Erase) => "消す",
        Width => width,
        Undo => "戻す",
        Redo => "やり直す",
        Copy if pending => "待機中",
        Copy => "コピー",
        Cancel => "取消",
        Swatch(_) => "",
    }
}

#[derive(Default)]
pub struct Toolbar {
    pub bounds: Rect,
    dpi: i32,
    items: Vec<(Command, Rect)>,
}

impl Toolbar {
    pub fn at(view: &Surface, bounds: Rect, region: Rect) -> Self {
        let full = Rect {
            x: 0,
            y: 0,
            ..bounds
        };
        let (screen, dpi) = monitor_for(bounds, region).unwrap_or((full, 96));
        Self::layout(
            view,
            intersection(screen, full).unwrap_or(full),
            region,
            dpi,
        )
    }

    pub(super) fn layout(view: &Surface, screen: Rect, region: Rect, mut dpi: i32) -> Self {
        let r = intersection(screen, region).unwrap_or(screen);
        let right = screen.x + screen.w;
        let bottom = screen.y + screen.h;
        // Wrap before reducing scale. Only very small desktops need the latter.
        let bar = loop {
            let gap = px(8, dpi);
            let bar = Self::wrap(view, screen.w - 2 * gap, dpi);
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
        let side = Self::wrap(view, left_space.max(right_space) - 2 * gap, dpi);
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
        self.bounds.x = x;
        self.bounds.y = y;
        for (_, rect) in &mut self.items {
            rect.x += x;
            rect.y += y;
        }
        self
    }

    fn wrap(view: &Surface, limit: i32, dpi: i32) -> Self {
        let d = |n| px(n, dpi);
        let font = Font::new(d(14));
        let pad = d(8);
        let gap = d(4);
        let h = d(32);
        let mut items = Vec::with_capacity(16);
        let (mut x, mut y, mut width) = (pad, pad, 0);
        for command in ORDER {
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
                let space = if matches!(command, Swatch(_) | Undo | Copy | Cancel) {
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

    pub fn paint(&self, v: &Surface, tool: Tool, brush: Brush, pending: bool) {
        if self.items.is_empty() {
            return;
        }
        let d = |n| px(n, self.dpi);
        let font = Font::new(d(14));
        let width = format!("{} px", brush.width());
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
            if command == Select(tool) || command == Swatch(brush.rgb()) {
                v.fill(
                    r,
                    if command == Select(tool) {
                        ACCENT
                    } else {
                        WHITE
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
            glyph(v, command, Point(x, cy - d(10)), self.dpi, brush.width());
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
            assert_eq!(bar.items.len(), 16);
            assert!(bar.hit(Point(bar.bounds.x, bar.bounds.y)).is_none());
            for &(c, b) in &bar.items {
                assert_eq!(intersection(b, bar.bounds), Some(b));
                assert!(bar.hit(bar.center(c)) == Some(c));
            }
            let row = Brush::PALETTE.map(|rgb| bar.center(Swatch(rgb)));
            assert!(row.windows(2).all(|p| p[0].0 < p[1].0 && p[0].1 == p[1].1));
            bar.paint(&v, Tool::Pen, Brush::default(), false);
        }
    }
}
