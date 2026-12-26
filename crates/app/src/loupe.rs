// SPDX-License-Identifier: Apache-2.0

use crate::selection::{expand, strips};
use kakitashi_doc::{Point, Rect};
use kakitashi_platform::gfx::{Font, Surface};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::*,
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};

const SIDE: i32 = 49;
const SURFACE: u32 = 0x30241b; // #1B2430 in COLORREF
const TEXT: u32 = 0xffffff;

pub fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let w = (a.x + a.w).min(b.x + b.w) - x;
    let h = (a.y + a.h).min(b.y + b.h) - y;
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}

pub fn monitor_at(bounds: Rect, Point(x, y): Point) -> Option<(Rect, i32)> {
    monitor_for(bounds, Rect { x, y, w: 1, h: 1 })
}

// MonitorFromRect chooses the largest intersection in desktop coordinates.
pub fn monitor_for(bounds: Rect, r: Rect) -> Option<(Rect, i32)> {
    unsafe {
        let left = bounds.x + r.x;
        let top = bounds.y + r.y;
        let monitor = MonitorFromRect(
            &RECT {
                left,
                top,
                right: left + r.w,
                bottom: top + r.h,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let b = info.rcMonitor;
        let screen = Rect {
            x: b.left - bounds.x,
            y: b.top - bounds.y,
            w: b.right - b.left,
            h: b.bottom - b.top,
        };
        let mut x = 0;
        let mut y = 0;
        let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 && x > 0 {
            x as i32
        } else {
            96
        };
        Some((screen, dpi))
    }
}

pub fn px(epx: i32, dpi: i32) -> i32 {
    ((epx * dpi + 48) / 96).max(1)
}

fn place_axis(pos: i32, lo: i32, span: i32, size: i32, gap: i32) -> i32 {
    if pos + gap + size <= lo + span {
        pos + gap
    } else if pos - gap - size >= lo {
        pos - gap - size
    } else {
        (pos - size / 2).clamp(lo, lo + span - size)
    }
}

struct Layout {
    panel: Rect,
    sample: Rect,
    dest: Point,
    center: Rect,
    zoom: i32,
    border: i32,
}

impl Layout {
    fn new(screen: Rect, canvas: Rect, p: Point, dpi: i32) -> Option<Self> {
        Self::place(screen, canvas, p, dpi, 24)
    }
    fn place(screen: Rect, canvas: Rect, p: Point, dpi: i32, footer: i32) -> Option<Self> {
        let gap = px(20, dpi);
        let border = px(1, dpi);
        let footer = px(footer, dpi);
        let panel_and_zoom = (3..=px(4, dpi)).rev().find_map(|zoom| {
            let w = SIDE * zoom + 4 * border;
            let h = w + footer;
            if w > screen.w || h > screen.h {
                return None;
            }
            let x = place_axis(p.0, screen.x, screen.w, w, gap);
            let y = place_axis(p.1, screen.y, screen.h, h, gap);
            let panel = Rect { x, y, w, h };
            (!panel.contains(p)).then_some((panel, zoom))
        })?;
        let (panel, zoom) = panel_and_zoom;
        let top = Point(panel.x + 2 * border, panel.y + 2 * border);
        let wanted = Rect {
            x: p.0 - SIDE / 2,
            y: p.1 - SIDE / 2,
            w: SIDE,
            h: SIDE,
        };
        let sample = intersection(wanted, canvas)?;
        // Pad beyond the canvas instead of shifting the sample at an edge.
        let dest = top.offset((sample.x - wanted.x) * zoom, (sample.y - wanted.y) * zoom);
        let Point(x, y) = top.offset(SIDE / 2 * zoom, SIDE / 2 * zoom);
        Some(Self {
            panel,
            sample,
            dest,
            center: Rect {
                x,
                y,
                w: zoom,
                h: zoom,
            },
            zoom,
            border,
        })
    }
}

pub struct Loupe {
    screen: Rect,
    dpi: i32,
    font: Font,
}

impl Loupe {
    pub fn new(screen: Rect, dpi: i32) -> Self {
        Self {
            screen,
            dpi,
            font: Font::new(px(12, dpi)),
        }
    }

    pub fn on_monitor(&self, p: Point) -> bool {
        self.screen.contains(p)
    }

    pub fn paint(
        &self,
        view: &Surface,
        source: &Surface,
        p: Point,
        selection: Option<Rect>,
        scale: Option<i32>,
    ) -> Option<Rect> {
        let (w, h) = source.size();
        let canvas = Rect { x: 0, y: 0, w, h };
        let screen = intersection(self.screen, canvas)?;
        let extra = selection
            .zip(scale.filter(|&d| d != 96))
            .map(|(r, d)| logical(r.w, r.h, d));
        let l = if extra.is_some() {
            Layout::place(screen, canvas, p, self.dpi, 48)?
        } else {
            Layout::new(screen, canvas, p, self.dpi)?
        };
        reticle(view, source, &l);
        let b = l.border;
        let label = match selection {
            Some(r) => format!("{} × {} px", r.w, r.h),
            None => "0 × 0 px".to_owned(),
        };
        let Point(tw, th) = view.measure(&self.font, &label);
        let y = l.panel.y + 2 * b + SIDE * l.zoom;
        let at = Point(
            l.panel.x + (l.panel.w - tw) / 2,
            y + (px(24, self.dpi) - th) / 2,
        );
        view.label(at, &self.font, TEXT, &label);
        if let Some(extra) = extra {
            fitted(view, &extra, l.panel, y + px(24, self.dpi), self.dpi);
        }
        Some(l.panel)
    }
}

pub fn logical(w: i32, h: i32, dpi: i32) -> String {
    let value = |n: i32| {
        let number = format!("{:.1}", n as f64 * 96.0 / dpi as f64);
        number.trim_end_matches(".0").to_string()
    };
    format!(
        "論理 {} × {}（{}％）",
        value(w),
        value(h),
        (dpi * 100 + 48) / 96
    )
}
fn fitted(v: &Surface, text: &str, panel: Rect, y: i32, dpi: i32) {
    for size in (1..=px(12, dpi)).rev() {
        let font = Font::new(size);
        let Point(w, h) = v.measure(&font, text);
        if w <= panel.w - px(8, dpi) {
            v.label(
                Point(panel.x + (panel.w - w) / 2, y + (px(24, dpi) - h) / 2),
                &font,
                TEXT,
                text,
            );
            break;
        }
    }
}
pub fn scale(bounds: Rect, a: Point, b: Point) -> Option<i32> {
    let dpi = monitor_at(bounds, a)?.1;
    common_scale(dpi, monitor_at(bounds, b)?.1)
}
fn common_scale(a: i32, b: i32) -> Option<i32> {
    (a == b).then_some(a)
}
fn reticle(view: &Surface, source: &Surface, l: &Layout) {
    let b = l.border;
    view.fill(l.panel, 0);
    view.fill(expand(l.panel, -b), TEXT);
    view.fill(expand(l.panel, -2 * b), SURFACE);
    if view.magnify(source, l.dest, l.sample, l.zoom) {
        // Hollow two-tone reticle: leave the exact cursor pixel unobscured.
        for (n, color) in [(2, 0), (1, TEXT)] {
            for edge in strips(expand(l.center, n * b), Some(expand(l.center, (n - 1) * b))) {
                view.fill(edge, color);
            }
        }
    }
}
pub fn detail(v: &Surface, source: &Surface, p: Point, top: Point, size: i32) {
    let (w, h) = source.size();
    let zoom = (size / SIDE).max(1);
    let wanted = Rect {
        x: p.0 - SIDE / 2,
        y: p.1 - SIDE / 2,
        w: SIDE,
        h: SIDE,
    };
    if let Some(sample) = intersection(wanted, Rect { x: 0, y: 0, w, h }) {
        let dest = top.offset((sample.x - wanted.x) * zoom, (sample.y - wanted.y) * zoom);
        let Point(x, y) = top.offset(SIDE / 2 * zoom, SIDE / 2 * zoom);
        reticle(
            v,
            source,
            &Layout {
                panel: Rect {
                    x: top.0 - 2,
                    y: top.1 - 2,
                    w: SIDE * zoom + 4,
                    h: SIDE * zoom + 4,
                },
                sample,
                dest,
                center: Rect {
                    x,
                    y,
                    w: zoom,
                    h: zoom,
                },
                zoom,
                border: 1,
            },
        );
    }
}
pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
pub fn rgb([r, g, b]: [u8; 3]) -> String {
    format!("rgb({r}, {g}, {b})")
}
pub fn chip(view: &Surface, r: Rect, [red, green, blue]: [u8; 3]) {
    view.fill(r, TEXT);
    view.fill(expand(r, -1), u32::from_le_bytes([red, green, blue, 0]));
}
pub fn measure(
    view: &Surface,
    source: &Surface,
    bounds: Rect,
    m: crate::ruler::Measure,
) -> Option<Rect> {
    let p = m.end;
    let (screen, dpi) = monitor_at(bounds, p)?;
    let canvas = Rect {
        x: 0,
        y: 0,
        ..bounds
    };
    let lines = m.labels(bounds);
    let l = Layout::place(
        intersection(screen, canvas)?,
        canvas,
        p,
        dpi,
        24 * lines.len() as i32,
    )?;
    reticle(view, source, &l);
    let y = l.panel.y + 2 * l.border + SIDE * l.zoom;
    for (i, label) in lines.iter().enumerate() {
        fitted(view, label, l.panel, y + i as i32 * px(24, dpi), dpi);
    }
    Some(l.panel)
}
pub fn hover(view: &Surface, source: &Surface, bounds: Rect, p: Point) -> Option<Rect> {
    let (screen, dpi) = monitor_at(bounds, p)?;
    let canvas = Rect {
        x: 0,
        y: 0,
        ..bounds
    };
    let l = Layout::place(intersection(screen, canvas)?, canvas, p, dpi, 48)?;
    let color = source.rgb(p)?;
    reticle(view, source, &l);
    let d = |v| px(v, dpi);
    let y = l.panel.y + 2 * l.border + SIDE * l.zoom;
    let x = l.panel.x + d(10);
    chip(
        view,
        Rect {
            x,
            y: y + d(7),
            w: d(24),
            h: d(30),
        },
        color,
    );
    let [r, g, b] = color;
    for (dy, size, value) in [(2, 18, hex(color)), (25, 12, format!("RGB {r}, {g}, {b}"))] {
        view.label(
            Point(x + d(32), y + d(dy)),
            &Font::new(d(size)),
            TEXT,
            &value,
        );
    }
    Some(l.panel)
}
#[test]
fn frozen_bgra_ignores_alpha_and_display_overlay() {
    let source = Surface::new(2, 1).unwrap();
    source.load(&[48, 36, 27, 0, 0, 255, 255, 255]);
    let c = source.rgb(Point(0, 0)).unwrap();
    assert_eq!(hex(c), "#1B2430");
    assert_eq!(rgb(c), "rgb(27, 36, 48)");
    assert_eq!(source.rgb(Point(1, 0)), Some([255, 255, 0]));
    assert_eq!(source.rgb(Point(2, 0)), None);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crossing_displays_suppresses_ambiguous_values() {
        assert_eq!(common_scale(96, 120), None);
        assert_eq!(common_scale(144, 120), None);
        assert_eq!(common_scale(120, 120), Some(120));
        let all = Rect {
            x: 0,
            y: 0,
            w: 3840,
            h: 1080,
        };
        let v = Surface::new(all.w, all.h).unwrap();
        let src = Surface::new(all.w, all.h).unwrap();
        for (x, dpi, edge) in [(0, 96, 1919), (1920, 120, 1920)] {
            let screen = Rect {
                x,
                y: 0,
                w: 1920,
                h: 1080,
            };
            let p = Point(edge, 540);
            src.fill(
                Rect {
                    x: edge,
                    y: 540,
                    w: 1,
                    h: 1,
                },
                0x352719,
            );
            let l = Layout::place(screen, all, p, dpi, 48).unwrap();
            reticle(&v, &src, &l);
            assert_eq!(intersection(screen, l.panel), Some(l.panel));
            assert_eq!(v.rgb(Point(l.center.x, l.center.y)), Some([25, 39, 53]));
        }
    }
    #[test]
    fn logical_footer_is_conditional_and_fits() {
        assert_eq!(logical(3840, 1080, 120), "論理 3072 × 864（125％）");
        assert_eq!(logical(100, 11, 144), "論理 66.7 × 7.3（150％）");
        let r = Rect {
            x: 0,
            y: 0,
            w: 900,
            h: 700,
        };
        let p = Point(4, 5);
        let source = Surface::new(r.w, r.h).unwrap();
        for dpi in [96, 120, 144] {
            let v = Surface::new(r.w, r.h).unwrap();
            let lens = Loupe::new(r, dpi);
            let old = lens.paint(&v, &source, p, Some(r), None);
            let before = v.pixels();
            let new = lens.paint(&v, &source, p, Some(r), Some(dpi));
            if dpi == 96 {
                assert_eq!(new, old);
                assert!(v.pixels() == before);
            } else {
                assert_eq!(new.unwrap().h - old.unwrap().h, px(24, dpi));
            }
        }
    }
    #[test]
    fn flips_within_each_monitor_and_never_covers_cursor() {
        let desktop = Rect {
            x: 0,
            y: 0,
            w: 4480,
            h: 1440,
        };
        for (screen, dpi, zoom) in [
            (
                Rect {
                    x: 0,
                    y: 200,
                    w: 1920,
                    h: 1080,
                },
                96,
                4,
            ),
            (
                Rect {
                    x: 1920,
                    y: 0,
                    w: 2560,
                    h: 1440,
                },
                120,
                5,
            ),
        ] {
            for x in [0, screen.w / 2, screen.w - 1] {
                for y in [0, screen.h / 2, screen.h - 1] {
                    let p = Point(screen.x + x, screen.y + y);
                    let l = Layout::new(screen, desktop, p, dpi).unwrap();
                    assert_eq!(intersection(l.panel, screen), Some(l.panel));
                    assert!(!l.panel.contains(p));
                    assert_eq!(l.panel.x > p.0, x != screen.w - 1);
                    assert_eq!(l.panel.y > p.1, y != screen.h - 1);
                    assert_eq!(l.zoom, zoom);
                    assert_eq!(l.center.x, l.dest.0 + (p.0 - l.sample.x) * zoom);
                    assert_eq!(l.center.y, l.dest.1 + (p.1 - l.sample.y) * zoom);
                    assert_eq!(intersection(l.sample, desktop), Some(l.sample));
                }
            }
        }
    }

    #[test]
    fn integer_pixels_are_crisp_and_the_reticle_leaves_the_center_visible() {
        let screen = Rect {
            x: 0,
            y: 0,
            w: 800,
            h: 600,
        };
        let source = Surface::new(800, 600).unwrap();
        let view = Surface::new(800, 600).unwrap();
        let pixels: Vec<u8> = (0..600)
            .flat_map(|y| (0..800).flat_map(move |x| [x as u8, y as u8, 71, 255]))
            .collect();
        source.load(&pixels);
        for (p, dpi) in [
            (Point(400, 300), 96),
            (Point(0, 0), 120),
            (Point(799, 599), 144),
        ] {
            let l = Layout::new(screen, screen, p, dpi).unwrap();
            let lens = Loupe::new(screen, dpi);
            assert_eq!(
                lens.paint(&view, &source, p, Some(screen), None),
                Some(l.panel)
            );
            let result = view.pixels();
            let read = |x: i32, y: i32| {
                let i = ((y * 800 + x) * 4) as usize;
                &result[i..i + 4]
            };
            let z = l.zoom;
            for dx in 0..z {
                for dy in 0..z {
                    assert_eq!(
                        read(l.center.x + dx, l.center.y + dy),
                        [p.0 as u8, p.1 as u8, 71, 255]
                    );
                    let offset = if p.0 > 400 { -3 } else { 3 };
                    assert_eq!(
                        read(l.center.x + offset * z + dx, l.center.y + dy),
                        [(p.0 + offset) as u8, p.1 as u8, 71, 255]
                    );
                }
            }
            assert_eq!(read(l.center.x - 1, l.center.y), [255, 255, 255, 255]);
            assert_eq!(read(l.center.x - 1 - l.border, l.center.y), [0, 0, 0, 255]);
        }
    }
}
