// SPDX-License-Identifier: Apache-2.0
use super::{Button, Kind, Panel, Point, Rect};
use crate::loupe::{self, intersection, monitor_at, px};
use kakitashi_platform::gfx::{Font, Surface};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

pub(super) struct Sample {
    pub point: Point,
    color: [u8; 3],
    measure: Option<crate::ruler::Measure>,
    pub values: Vec<String>,
    area: Rect,
}
impl Sample {
    fn pick(source: &Surface, p: Point) -> Option<Self> {
        let color = source.rgb(p)?;
        Some(Self {
            point: p,
            measure: None,
            color,
            values: vec![loupe::hex(color), loupe::rgb(color)],
            area: Rect::default(),
        })
    }
}

impl Panel {
    pub(crate) fn measured(m: crate::ruler::Measure) -> Self {
        let mut panel = Self::new(Kind::Inspect, false);
        panel.sample = Some(Sample {
            point: m.end,
            color: [0; 3],
            measure: Some(m),
            values: vec![m.copy()],
            area: Rect::default(),
        });
        panel
    }
    pub(super) fn restart_line(&self, p: Point) -> bool {
        self.copy.is_none()
            && self
                .sample
                .as_ref()
                .is_some_and(|s| s.measure.is_some() && !s.area.contains(p))
    }
    pub(crate) fn picked(source: &Surface, p: Point) -> Option<Self> {
        let mut panel = Self::new(Kind::Inspect, false);
        panel.sample = Some(Sample::pick(source, p)?);
        Some(panel)
    }
    pub(crate) fn inspect(
        &mut self,
        v: &Surface,
        source: &Surface,
        bounds: Rect,
    ) -> Option<Vec<Rect>> {
        let sample = self.sample.as_mut()?;
        let p = sample.point;
        let mut damage = vec![];
        if let Some(m) = sample.measure
            && let Some(r) = m.paint(v)
        {
            damage.push(r);
        }
        let canvas = Rect {
            x: 0,
            y: 0,
            ..bounds
        };
        let (monitor, mut dpi) = monitor_at(bounds, p).unwrap_or((canvas, 96));
        let screen = intersection(monitor, canvas).unwrap_or(canvas);
        while dpi > 12 && (px(480, dpi) > screen.w || px(278, dpi) > screen.h) {
            dpi = dpi * 7 / 8;
        }
        let d = |n| px(n, dpi);
        let area = super::panel::anchor(
            screen,
            Rect {
                x: p.0,
                y: p.1,
                w: 1,
                h: 1,
            },
            d(480),
            d(278),
            d(12),
        );
        sample.area = area;
        let at = |x, y| Point(area.x + d(x), area.y + d(y));
        v.fill(area, 0x907c6b);
        v.fill(crate::selection::expand(area, -d(1)), 0x30241b);
        loupe::detail(v, source, p, at(16, 16), d(196));
        let font = Font::new(d(14));
        let label = |x, y, s: &str| v.label(at(x, y), &font, 0xffffff, s);
        if let Some(m) = sample.measure {
            for (i, text) in m.labels(bounds).iter().enumerate() {
                label(230, 16 + 21 * i as i32, text);
            }
        } else {
            let Point(x, y) = at(230, 16);
            loupe::chip(
                v,
                Rect {
                    x,
                    y,
                    w: d(28),
                    h: d(28),
                },
                sample.color,
            );
            v.label(at(266, 18), &Font::new(d(18)), 0xffffff, &sample.values[0]);
            label(230, 50, &sample.values[1]);
        }
        label(16, 218, "矢印キーで 1 画素ずつ動かせます");
        label(
            16,
            241,
            if self.copy.is_some() {
                "コピー待機中…"
            } else {
                self.message
            },
        );
        self.buttons.clear();
        for (i, (b, caption)) in [
            (Button::Copy(0), "HEX をコピー"),
            (Button::Copy(1), "RGB をコピー"),
            (Button::Close, "閉じる"),
        ]
        .into_iter()
        .enumerate()
        {
            let caption = if sample.measure.is_some() && i == 0 {
                "数値をコピー"
            } else {
                caption
            };
            if sample.measure.is_some() && i == 1 {
                continue;
            }
            if self.copy.is_some() && b != Button::Close {
                continue;
            }
            let Point(x, y) = at(230, 82 + 42 * i as i32);
            let r = Rect {
                x,
                y,
                w: d(230),
                h: d(32),
            };
            v.fill(r, 0x907c6b);
            v.fill(
                crate::selection::expand(r, -d(1)),
                if i == 0 { 0xd66f2f } else { 0x30241b },
            );
            let Point(w, h) = v.measure(&font, caption);
            v.label(
                Point(x + (r.w - w) / 2, y + (r.h - h) / 2),
                &font,
                0xffffff,
                caption,
            );
            self.buttons.push((r, b));
        }
        damage.push(area);
        Some(damage)
    }
    pub(super) fn adjust(&mut self, msg: &MSG, p: Point, source: &Surface) -> bool {
        let Some(sample) = &self.sample else {
            return false;
        };
        if self.copy.is_some() {
            return false;
        }
        let next = match msg.message {
            WM_KEYDOWN => match msg.wParam as u16 {
                VK_UP => sample.point.offset(0, -1),
                VK_DOWN => sample.point.offset(0, 1),
                VK_LEFT => sample.point.offset(-1, 0),
                VK_RIGHT => sample.point.offset(1, 0),
                _ => return false,
            },
            WM_LBUTTONDOWN if !sample.area.contains(p) => p,
            _ => return false,
        };
        let (w, h) = source.size();
        if let Some(mut m) = sample.measure
            && (Rect { x: 0, y: 0, w, h }).contains(next)
        {
            m.end = next;
            *self = Self::measured(m);
        } else if sample.measure.is_none()
            && let Some(value) = Sample::pick(source, next)
        {
            self.sample = Some(value);
            self.message = "";
        }
        self.pressed = None;
        true
    }
}
