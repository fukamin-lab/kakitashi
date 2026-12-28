// SPDX-License-Identifier: Apache-2.0
//! Decode the bounded RGBA8 format emitted by Clipboard::image.
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u8>,
}
impl Image {
    pub fn decode(data: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
        decoder.set_limits(png::Limits {
            bytes: 256 * 1024 * 1024,
        });
        let mut reader = decoder.read_info().ok()?;
        let info = reader.info();
        if info.color_type != png::ColorType::Rgba
            || info.bit_depth != png::BitDepth::Eight
            || info.animation_control.is_some()
            || info.width > 32768
            || info.height > 32768
        {
            return None;
        }
        let size = reader
            .output_buffer_size()
            .filter(|n| *n <= 256 * 1024 * 1024)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(size).ok()?;
        pixels.resize(size, 0);
        let image = reader.next_frame(&mut pixels).ok()?;
        reader.finish().ok()?;
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        Some(Self {
            w: image.width as i32,
            h: image.height as i32,
            pixels,
        })
    }
    /// Average each source box for a readable, non-enlarged inspection preview.
    pub fn fit_average(&self, max_w: i32, max_h: i32) -> Self {
        let (w, h) = self.fitted(max_w, max_h);
        if (w, h) == (self.w, self.h) {
            return Self {
                w,
                h,
                pixels: self.pixels.clone(),
            };
        }
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        let src = self.pixels.as_chunks::<4>().0;
        for y in 0..h {
            let (top, bottom) = (y * self.h / h, (y + 1) * self.h / h);
            for x in 0..w {
                let (left, right) = (x * self.w / w, (x + 1) * self.w / w);
                let mut sums = [0u64; 4];
                for row in top..bottom {
                    let offset = row * self.w;
                    for p in &src[(offset + left) as usize..(offset + right) as usize] {
                        for (total, &channel) in sums.iter_mut().zip(p) {
                            *total += u64::from(channel);
                        }
                    }
                }
                let n = ((right - left) * (bottom - top)) as u64;
                pixels.extend(sums.map(|s| ((s + n / 2) / n) as u8));
            }
        }
        Self { w, h, pixels }
    }
    fn fitted(&self, w: i32, h: i32) -> (i32, i32) {
        let scale = (w as f64 / self.w as f64)
            .min(h as f64 / self.h as f64)
            .min(1.);
        let w = ((self.w as f64 * scale) as i32).max(1);
        let h = ((self.h as f64 * scale) as i32).max(1);
        (w, h)
    }
    pub fn fit(&self, w: i32, h: i32) -> Self {
        let (w, h) = self.fitted(w, h);
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * self.h / h * self.w + x * self.w / w) * 4) as usize;
                pixels.extend_from_slice(&self.pixels[i..i + 4]);
            }
        }
        Self { w, h, pixels }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inspection_averages_all_pixels_including_odd_edges() {
        let img = Image {
            w: 5,
            h: 1,
            pixels: [0, 100, 80, 120, 100]
                .into_iter()
                .flat_map(|v| [v, 0, 0, 255])
                .collect(),
        };
        assert_eq!(
            img.fit_average(2, 1).pixels,
            [50, 0, 0, 255, 100, 0, 0, 255]
        );
        assert_eq!(img.fit_average(400, 300).pixels, img.pixels);
    }
}
