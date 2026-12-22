// SPDX-License-Identifier: Apache-2.0

use kakitashi_doc::{AnnotDoc, Mark, Point, Rect, Shape, Style};

pub const BLOCK: i32 = 24;

/// One opaque BGRA pixel per canvas tile, shared by every mask in a capture.
/// Average before cropping so resizing never changes the mosaic grid or colors.
pub fn mosaic_grid(pixels: &[u8], w: usize, h: usize) -> Vec<u8> {
    let n = BLOCK as usize;
    let mut grid = Vec::with_capacity(w.div_ceil(n) * h.div_ceil(n) * 4);
    for y in (0..h).step_by(n) {
        for x in (0..w).step_by(n) {
            let cols = n.min(w - x);
            let rows = n.min(h - y);
            let mut sum = [0u32; 3];
            for row in y..y + rows {
                let start = 4 * (row * w + x);
                for [b, g, r, _] in pixels[start..start + 4 * cols].as_chunks::<4>().0 {
                    sum[0] += u32::from(*b);
                    sum[1] += u32::from(*g);
                    sum[2] += u32::from(*r);
                }
            }
            grid.extend(sum.map(|s| (s / (cols * rows) as u32) as u8));
            grid.push(255);
        }
    }
    grid
}

/// Choose the more contrasting ink against a Win32 COLORREF.
pub fn stamp_ink(color: u32) -> u32 {
    fn linear(c: u8) -> f64 {
        let c = f64::from(c) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let [r, g, b, _] = color.to_le_bytes();
    let y = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
    if (y + 0.05) / 0.05 >= 1.05 / (y + 0.05) {
        0
    } else {
        0xffffff
    }
}

pub trait TextRasterizer {
    fn text(&self, at: Point, style: Style, body: &str);
}
pub trait Canvas: TextRasterizer {
    fn stroke(&self, points: &[Point], style: Style);
    fn stamp(&self, center: Point, number: usize, style: Style);
    fn mosaic(&self, grid: &Self, area: Rect) -> bool;
}
pub fn draw<C: Canvas>(
    canvas: &C,
    doc: &AnnotDoc,
    editing: Option<usize>,
    preview: Option<&Mark>,
    grid: Option<&C>,
) -> bool {
    for mark in doc
        .marks()
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != editing)
        .map(|(_, m)| m.as_ref())
        .chain(preview)
    {
        match &mark.shape {
            Shape::Mosaic(area) => {
                if !grid.is_some_and(|grid| canvas.mosaic(grid, *area)) {
                    return false;
                }
            }
            Shape::Stamp { center, number } => canvas.stamp(*center, *number, mark.style),
            Shape::Text { origin, body, .. } => canvas.text(*origin, mark.style, body),
            Shape::Path(path) => canvas.stroke(path, mark.style),
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mosaic_averages_channels_and_partial_edge_blocks() {
        let pixels: Vec<u8> = (0..25)
            .flat_map(|y| (0..26).flat_map(move |x| [x, y, 80, 255]))
            .collect();
        assert_eq!(
            mosaic_grid(&pixels, 26, 25),
            [
                11, 11, 80, 255, 24, 11, 80, 255, 11, 24, 80, 255, 24, 24, 80, 255
            ]
        );
    }
    #[test]
    fn stamp_ink_uses_colorref_channel_order() {
        assert_eq!(stamp_ink(0x3349f4), 0);
        assert_eq!(stamp_ink(0xed671c), 0xffffff);
        assert_eq!(stamp_ink(0), 0xffffff);
        assert_eq!(stamp_ink(0xffffff), 0);
    }
}
