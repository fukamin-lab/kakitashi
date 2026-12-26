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
    pub fn fit(&self, w: i32, h: i32) -> Self {
        let scale = (w as f64 / self.w as f64)
            .min(h as f64 / self.h as f64)
            .min(1.);
        let w = ((self.w as f64 * scale) as i32).max(1);
        let h = ((self.h as f64 * scale) as i32).max(1);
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
