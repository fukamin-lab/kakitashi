// SPDX-License-Identifier: Apache-2.0
//! Frozen luminance planes and decoded locations use overlay-local coordinates.
#[cfg(test)]
mod matrix;
#[cfg(test)]
mod tests;
use kakitashi_doc::{Point, Rect};
use rqrr::PreparedImage;
use windows_sys::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};

pub struct Plane {
    pub bounds: Rect,
    pub pixels: Vec<u8>,
}
#[derive(PartialEq, Eq)]
pub enum Payload {
    Text(String),
    Empty,
    Binary(usize),
}
pub struct Code {
    pub center: Point,
    pub data: Payload,
}
pub struct Results {
    pub codes: Vec<Code>,
    pub unreadable: bool,
}

fn cp932(bytes: &[u8]) -> Option<String> {
    let mut out = vec![0u16; bytes.len()];
    let n = i32::try_from(bytes.len()).ok()?;
    // SAFETY: one UTF-16 unit per input byte suffices for code page 932.
    let len = unsafe {
        MultiByteToWideChar(
            932,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            n,
            out.as_mut_ptr(),
            n,
        )
    };
    if len == 0 {
        return None;
    }
    String::from_utf16(&out[..len as usize]).ok()
}
fn payload(bytes: &[u8]) -> Payload {
    if bytes.is_empty() {
        return Payload::Empty;
    }
    match std::str::from_utf8(bytes)
        .ok()
        .map(str::to_owned)
        .or_else(|| cp932(bytes))
    {
        Some(s)
            if !s
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) =>
        {
            Payload::Text(s)
        }
        _ => Payload::Binary(bytes.len()),
    }
}
pub fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
}

/// Reject ambiguous authorities before displaying a host or invoking the shell.
pub fn web_host(s: &str) -> Option<&str> {
    if s.chars().count() > 2048
        || s.chars().any(|c| {
            invisible(c) || c.is_whitespace() || matches!(c, '\\' | '"' | '\'' | '<' | '>' | '\x60')
        })
    {
        return None;
    }
    let (scheme, rest) = s.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let address = authority.rsplit('@').next()?;
    let (host, tail) = if address.starts_with('[') {
        let end = address.find(']')?;
        address[1..end].parse::<std::net::Ipv6Addr>().ok()?;
        address.split_at(end + 1)
    } else {
        let (host, tail) = address.split_at(address.find(':').unwrap_or(address.len()));
        if host.len() > 253
            || host
                .strip_suffix('.')
                .unwrap_or(host)
                .split('.')
                .any(|part| {
                    part.is_empty()
                        || part.len() > 63
                        || part.starts_with('-')
                        || part.ends_with('-')
                        || !part.chars().all(|c| c.is_alphanumeric() || c == '-')
                })
        {
            return None;
        }
        (host, tail)
    };
    if !tail.is_empty() {
        let port = tail.strip_prefix(':')?;
        if !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        port.parse::<u16>().ok()?;
    }
    Some(host)
}

fn otsu(pixels: &[u8]) -> u8 {
    let mut bins = [0u64; 256];
    for &p in pixels {
        bins[p as usize] += 1;
    }
    let total = pixels.len() as f64;
    let sum = bins
        .iter()
        .enumerate()
        .map(|(i, n)| i as f64 * *n as f64)
        .sum::<f64>();
    let (mut weight, mut left, mut best, mut threshold) = (0., 0., 0., 127);
    for (i, count) in bins.into_iter().enumerate() {
        weight += count as f64;
        left += i as f64 * count as f64;
        if weight == 0. || weight == total {
            continue;
        }
        let score = (total * left - weight * sum).powi(2) / (weight * (total - weight));
        if score > best {
            best = score;
            threshold = i as u8;
        }
    }
    threshold
}

struct Hit {
    center: Point,
    radius: i32,
    bytes: Vec<u8>,
}
#[derive(Default)]
struct Scan {
    hits: Vec<Hit>,
    unreadable: bool,
    region: Option<Rect>,
}

impl Scan {
    // Dense, perfectly aligned symbols with repetitive data can keep rqrr's
    // finder search busy for minutes (observed at version 37-L). When all ink
    // forms one exact square lattice, verify the finder patterns and use the
    // public grid decoder directly. A failed check falls through to detection.
    fn aligned(&mut self, plane: &Plane) -> bool {
        let Rect { x, y, w, h } = plane.bounds;
        if w.min(h) < 145 {
            return false;
        }
        let threshold = otsu(&plane.pixels);
        let background = plane.pixels[0] <= threshold;
        let ink = |p: u8| (p <= threshold) != background;
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (j, row) in plane.pixels.chunks_exact(w as usize).enumerate() {
            if let Some(i) = row.iter().position(|&v| ink(v)) {
                left = left.min(i as i32);
                top = top.min(j as i32);
                right = right.max(row.iter().rposition(|&v| ink(v)).unwrap() as i32 + 1);
                bottom = j as i32 + 1;
            }
        }
        let side = right - left;
        if side < 145 || side != bottom - top {
            return false;
        }
        for n in (145..=177).step_by(4) {
            if side % n != 0 {
                continue;
            }
            let step = side / n;
            let bit = |i: i32, j: i32| {
                ink(plane.pixels
                    [((top + j * step + step / 2) * w + left + i * step + step / 2) as usize])
            };
            let finder = |u: i32, v: i32| {
                (0i32..7).all(|j| {
                    (0i32..7).all(|i| bit(u + i, v + j) == ((i - 3).abs().max((j - 3).abs()) != 2))
                })
            };
            if !finder(0, 0) || !finder(n - 7, 0) || !finder(0, n - 7) {
                continue;
            }
            let grid = rqrr::SimpleGrid::from_func(n as usize, |i, j| bit(i as i32, j as i32));
            let mut bytes = vec![];
            if rqrr::Grid::new(grid).decode_to(&mut bytes).is_ok() {
                let center = Point(x + left + side / 2, y + top + side / 2);
                if self.region.is_none_or(|r| r.contains(center)) {
                    self.hits.push(Hit {
                        center,
                        radius: side / 4,
                        bytes,
                    });
                }
                return true;
            }
        }
        false
    }
    fn passes(
        &mut self,
        image: &Plane,
        tile: Rect,
        scale: i32,
        adaptive: bool,
        stop: &impl Fn() -> bool,
    ) -> Option<()> {
        let (w, h) = ((tile.w * scale) as usize, (tile.h * scale) as usize);
        if w < 20 || h < 20 {
            return Some(());
        }
        let mut pixels = Vec::with_capacity(w * h);
        let stride = image.bounds.w as usize;
        let row = |y: usize| {
            let start = (tile.y as usize + y) * stride + tile.x as usize;
            &image.pixels[start..start + tile.w as usize]
        };
        if scale == 1 {
            for y in 0..h {
                pixels.extend_from_slice(row(y));
            }
        } else {
            // Interpolate luminance *before* thresholding. Repeating pixels
            // merely repeats the phase error of fractional display scaling.
            let unit = 2 * scale as usize;
            let axis = |i: usize, n: i32| {
                let at = (2 * i + 1)
                    .saturating_sub(scale as usize)
                    .min((n as usize - 1) * unit);
                (at / unit, (at / unit + 1).min(n as usize - 1), at % unit)
            };
            let xs: Vec<_> = (0..w).map(|x| axis(x, tile.w)).collect();
            for y in 0..h {
                let (a, b, fy) = axis(y, tile.h);
                let (top, bottom) = (row(a), row(b));
                for &(i, j, fx) in &xs {
                    let mix = |line: &[u8]| line[i] as usize * (unit - fx) + line[j] as usize * fx;
                    pixels.push(
                        ((mix(top) * (unit - fy) + mix(bottom) * fy + unit * unit / 2)
                            / (unit * unit)) as u8,
                    );
                }
            }
        }
        let threshold = otsu(&pixels);
        for invert in [false, true] {
            for local in [false, true] {
                if local && !adaptive {
                    continue;
                }
                if stop() {
                    return None;
                }
                let mut prepared = if local {
                    PreparedImage::prepare_from_greyscale(w, h, |x, y| {
                        let p = pixels[y * w + x];
                        if invert { 255 - p } else { p }
                    })
                } else {
                    PreparedImage::prepare_from_bitmap(w, h, |x, y| {
                        (pixels[y * w + x] <= threshold) ^ invert
                    })
                };
                for grid in prepared.detect_grids() {
                    if stop() {
                        return None;
                    }
                    let points = &grid.bounds;
                    let center = Point(
                        image.bounds.x
                            + tile.x
                            + points.iter().map(|p| p.x).sum::<i32>() / (4 * scale),
                        image.bounds.y
                            + tile.y
                            + points.iter().map(|p| p.y).sum::<i32>() / (4 * scale),
                    );
                    if self.region.is_some_and(|r| !r.contains(center)) {
                        continue;
                    }
                    let mut bytes = Vec::new();
                    if grid.decode_to(&mut bytes).is_err() {
                        self.unreadable = true;
                        continue;
                    }
                    let radius = ((points[0].x - points[2].x)
                        .abs()
                        .max((points[0].y - points[2].y).abs())
                        / (4 * scale))
                        .max(3);
                    if !self.hits.iter().any(|hit| {
                        hit.bytes == bytes
                            && (hit.center.0 - center.0)
                                .abs()
                                .max((hit.center.1 - center.1).abs())
                                <= radius.min(hit.radius)
                    }) {
                        self.hits.push(Hit {
                            center,
                            radius,
                            bytes,
                        });
                    }
                }
            }
        }
        Some(())
    }
}

/// A missing region means a separate plane per monitor.
pub fn read(planes: &[Plane], region: Option<Rect>, stop: impl Fn() -> bool) -> Option<Results> {
    let mut scan = Scan {
        region,
        ..Default::default()
    };
    for plane in planes {
        let Rect { w, h, .. } = plane.bounds;
        if w <= 0 || h <= 0 || plane.pixels.len() != w as usize * h as usize || stop() {
            return None;
        }
        if scan.aligned(plane) {
            continue;
        }
        let full = Rect { x: 0, y: 0, w, h };
        scan.passes(plane, full, 1, true, &stop)?;
        if region.is_some() {
            let (tw, th) = ((w + 1) / 2, (h + 1) / 2);
            for y in [0, (h - th) / 2, h - th] {
                for x in [0, (w - tw) / 2, w - tw] {
                    scan.passes(plane, Rect { x, y, w: tw, h: th }, 1, false, &stop)?;
                }
            }
            if scan.hits.is_empty() {
                for scale in 2..=4 {
                    if i64::from(w) * i64::from(h) * scale * scale > 4_000_000 {
                        break;
                    }
                    scan.passes(plane, full, scale as i32, false, &stop)?;
                    if !scan.hits.is_empty() {
                        break;
                    }
                }
            }
        }
    }
    if region.is_none() && scan.hits.is_empty() {
        for plane in planes {
            let Rect { w, h, .. } = plane.bounds;
            for y in (0..h).step_by(936) {
                for x in (0..w).step_by(936) {
                    scan.passes(
                        plane,
                        Rect {
                            x,
                            y,
                            w: (w - x).min(1000),
                            h: (h - y).min(1000),
                        },
                        2,
                        false,
                        &stop,
                    )?;
                    if x + 1000 >= w {
                        break;
                    }
                }
                if y + 1000 >= h {
                    break;
                }
            }
        }
    }
    if stop() {
        return None;
    }
    scan.hits.sort_by_key(|h| (h.center.1, h.center.0));
    // Group small localization differences on a row before sorting left to right.
    let mut row = &mut scan.hits[..];
    while let Some(first) = row.first() {
        let n = row
            .iter()
            .take_while(|h| h.center.1 - first.center.1 <= first.radius.min(h.radius))
            .count();
        row[..n].sort_by_key(|h| h.center.0);
        row = &mut row[n..];
    }
    Some(Results {
        codes: scan
            .hits
            .into_iter()
            .map(|h| Code {
                center: h.center,
                data: payload(&h.bytes),
            })
            .collect(),
        unreadable: scan.unreadable,
    })
}
