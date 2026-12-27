// SPDX-License-Identifier: Apache-2.0
mod geometry;
use rten::{Model, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use std::sync::Arc;
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u8>,
}
impl Image {
    fn sample(&self, x: isize, y: isize) -> u8 {
        self.pixels[y.clamp(0, self.h as isize - 1) as usize * self.w
            + x.clamp(0, self.w as isize - 1) as usize]
    }
    fn cubic(&self, x: f64, y: f64) -> u8 {
        fn weights(v: f64) -> (isize, [f64; 4]) {
            let v = (v * 32.).round_ties_even() / 32.;
            let t = v - v.floor();
            let u = 1. - t;
            (
                v.floor() as isize - 1,
                [
                    -0.75 * t * u * u,
                    1. - 2.25 * t * t + 1.25 * t * t * t,
                    1. - 2.25 * u * u + 1.25 * u * u * u,
                    -0.75 * u * t * t,
                ],
            )
        }
        let (x, a) = weights(x);
        let (y, b) = weights(y);
        let mut sum = 0.;
        for (j, dy) in b.iter().enumerate() {
            for (i, dx) in a.iter().enumerate() {
                sum += self.sample(x + i as isize, y + j as isize) as f64 * dx * dy;
            }
        }
        sum.round() as u8
    }
    fn resize(&self, w: usize, h: usize) -> Vec<u8> {
        let axis = |i: usize, src: usize, dst: usize| {
            let f = ((i as f64 + 0.5) * src as f64 / dst as f64 - 0.5) as f32;
            (
                f.floor() as isize,
                ((f - f.floor()) * 2048.).round_ties_even() as i32,
            )
        };
        let mut out = Vec::with_capacity(w * h);
        for j in 0..h {
            let (y, b) = axis(j, self.h, h);
            for i in 0..w {
                let (x, a) = axis(i, self.w, w);
                let line = |y| {
                    (self.sample(x, y) as i32 * (2048 - a) + self.sample(x + 1, y) as i32 * a) >> 4
                };
                out.push(
                    ((((line(y) * (2048 - b)) >> 16) + ((line(y + 1) * b) >> 16) + 2) >> 2) as u8,
                );
            }
        }
        out
    }
}

pub struct Engine {
    det: Model,
    rec: Model,
    chars: Vec<String>,
    pool: Arc<ThreadPool>,
}
pub type Error = Box<dyn std::error::Error>;
impl Engine {
    pub fn new(det: Vec<u8>, rec: Vec<u8>, dictionary: &str) -> Result<Self, Error> {
        let entries = dictionary
            .split_once("  character_dict:\n")
            .ok_or("dictionary")?
            .1;
        let mut chars = vec![String::new()];
        for line in entries.lines() {
            let s = line.strip_prefix("  - ").ok_or("entry")?;
            chars.push(
                if let Some(s) = s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                    s.replace("''", "'")
                } else {
                    s.to_owned()
                },
            )
        }
        chars.push(" ".into());
        if chars.len() != 18710 {
            return Err("dictionary size".into());
        }
        let n = (std::thread::available_parallelism()?.get() / 2).clamp(1, 6);
        Ok(Self {
            det: Model::load(det)?,
            rec: Model::load(rec)?,
            chars,
            pool: Arc::new(ThreadPool::with_num_threads(n)),
        })
    }
    fn infer(&self, model: &Model, input: NdTensor<f32, 4>) -> Result<Vec<f32>, Error> {
        let opts = RunOptions::default().with_thread_pool(Some(self.pool.clone()));
        let y = model
            .run_one(input.into(), Some(opts))?
            .into_tensor::<f32>()
            .ok_or("tensor")?;
        Ok(y.into_data())
    }
    pub fn read(&self, img: &Image) -> Result<String, Error> {
        self.read_progress(img, |_, _| true)
    }
    pub fn read_progress(
        &self,
        img: &Image,
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<String, Error> {
        if img.w == 0 || img.h == 0 || img.w.checked_mul(img.h) != Some(img.pixels.len()) {
            return Err("size".into());
        }
        let dim = |n: usize| ((n as f64 / 32.).round_ties_even() as usize).max(1) * 32;
        let (w, h) = (dim(img.w), dim(img.h));
        let gray = img.resize(w, h);
        let mut input = Vec::with_capacity(w * h * 3);
        for (mean, sd) in [(0.485, 0.229), (0.456, 0.224), (0.406, 0.225)] {
            input.extend(gray.iter().map(|&p| (p as f32 / 255. - mean) / sd));
        }
        let heat = self.infer(&self.det, NdTensor::from_data([1, 3, h, w], input))?;
        if heat.len() != w * h {
            return Err("bad map".into());
        }
        let boxes = geometry::boxes(img, &heat, w, h);
        let widths: Vec<_> = boxes
            .iter()
            .map(|c| (48 * c.img.w).div_ceil(c.img.h))
            .collect();
        let mut ids: Vec<_> = (0..boxes.len()).collect();
        ids.sort_by_key(|&i| widths[i]);
        let mut lines = vec![String::new(); ids.len()];
        if !ids.is_empty() && !progress(0, ids.len()) {
            return Err("pipe".into());
        }
        for (index, batch) in ids.chunks(6).enumerate() {
            let w = 320.max(widths[*batch.last().unwrap()]);
            if w > 8192 {
                return Err("line too wide".into());
            }
            let mut data = vec![0.; batch.len() * 3 * 48 * w];
            for (j, &i) in batch.iter().enumerate() {
                let width = widths[i];
                let gray = boxes[i].img.resize(width, 48);
                for c in 0..3 {
                    for (y, row) in gray.chunks(width).enumerate() {
                        let pos = ((j * 3 + c) * 48 + y) * w;
                        for (k, &p) in row.iter().enumerate() {
                            data[pos + k] = p as f32 / 127.5 - 1.;
                        }
                    }
                }
            }
            let logits = self.infer(
                &self.rec,
                NdTensor::from_data([batch.len(), 3, 48, w], data),
            )?;
            if logits.is_empty() || !logits.len().is_multiple_of(batch.len() * self.chars.len()) {
                return Err("bad logits".into());
            }
            for (&i, line) in batch.iter().zip(logits.chunks(logits.len() / batch.len())) {
                let mut prev = 0;
                for scores in line.chunks(self.chars.len()) {
                    let mut best = 0;
                    for k in 1..scores.len() {
                        if scores[k] > scores[best] {
                            best = k
                        }
                    }
                    if best != prev {
                        lines[i].push_str(&self.chars[best])
                    }
                    prev = best;
                }
            }
            if !progress(index * 6 + batch.len(), ids.len()) {
                return Err("pipe".into());
            }
        }
        let mut text = String::new();
        let mut row = 0;
        for (i, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            if text.is_empty() {
                row = boxes[i].y
            } else if row.abs_diff(boxes[i].y) < 10 {
                text.push(' ')
            } else {
                text.push_str("\r\n");
                row = boxes[i].y
            }
            text.push_str(line);
        }
        Ok(text)
    }
}
#[test]
fn constant_resize() {
    let a = Image {
        w: 2,
        h: 2,
        pixels: vec![211; 4],
    };
    assert_eq!(a.resize(7, 12), vec![211; 84]);
    assert_eq!(a.cubic(-0.1, 0.4), 211)
}
