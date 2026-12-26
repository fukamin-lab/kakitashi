// SPDX-License-Identifier: Apache-2.0
use super::{Plane, Rect, Session, Status, intersection, slot::Slot};
use crate::{loupe::monitor_for, ocr};
use std::io::{self, Read, Write};

pub(super) fn plane(s: &Session, whole: bool) -> Option<Plane> {
    let region = s.region?;
    let bounds = if whole {
        intersection(
            monitor_for(s.bounds, region)?.0,
            Rect {
                x: 0,
                y: 0,
                ..s.bounds
            },
        )?
    } else {
        region
    };
    let mut p = Plane {
        bounds,
        pixels: s.source.luma(bounds)?,
    };
    mask(&mut p, s.masks());
    Some(p)
}

// Erase the union first so an overlapping rectangle can never sample hidden pixels.
// Replicate a neighbouring shade per rectangle, using white for full coverage.
fn mask(p: &mut Plane, areas: impl Iterator<Item = Rect>) {
    let b = p.bounds;
    let rects: Vec<_> = areas.filter_map(|r| intersection(b, r)).collect();
    let index = |x: i32, y: i32| ((y - b.y) * b.w + x - b.x) as usize;
    for erase in [true, false] {
        for &r in &rects {
            let shade = if erase {
                255
            } else {
                [
                    (r.x - 1, r.y),
                    (r.x + r.w, r.y),
                    (r.x, r.y - 1),
                    (r.x, r.y + r.h),
                ]
                .into_iter()
                .find(|&(x, y)| b.contains(kakitashi_doc::Point(x, y)))
                .map_or(255, |(x, y)| p.pixels[index(x, y)])
            };
            for y in r.y..r.y + r.h {
                let i = index(r.x, y);
                p.pixels[i..i + r.w as usize].fill(shade);
            }
        }
    }
}

fn response(r: &mut impl Read) -> io::Result<Result<String, Status>> {
    let mut status = [0];
    r.read_exact(&mut status)?;
    match status[0] {
        0 => {
            let mut len = [0; 4];
            r.read_exact(&mut len)?;
            let n = u32::from_le_bytes(len) as usize;
            if n > ocr::MAX_TEXT {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut data = vec![0; n];
            r.read_exact(&mut data)?;
            Ok(String::from_utf8(data).map_err(|_| Status::Error))
        }
        1 => Ok(Err(Status::Language)),
        2 => Ok(Err(Status::Timeout)),
        _ => Ok(Err(Status::Error)),
    }
}
impl Slot {
    pub(super) fn recognize(&self, p: &Plane) -> Result<String, Status> {
        self.exchange(
            ocr::ARG,
            |w| {
                w.write_all(&p.bounds.w.to_le_bytes())?;
                w.write_all(&p.bounds.h.to_le_bytes())?;
                w.write_all(&p.pixels)
            },
            response,
        )
        .map_err(|_| Status::Error)?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_and_clipped_masks_are_independent_of_hidden_values() {
        let bounds = Rect {
            x: 21,
            y: 30,
            w: 8,
            h: 6,
        };
        let masks = [
            Rect {
                x: 18,
                y: 30,
                w: 7,
                h: 6,
            },
            Rect {
                x: 23,
                y: 29,
                w: 4,
                h: 8,
            },
        ];
        for hidden in [0, 40, 200] {
            let mut p = Plane {
                bounds,
                pixels: [hidden, hidden, hidden, hidden, hidden, hidden, 98, 98].repeat(6),
            };
            mask(&mut p, masks.into_iter());
            assert!(
                p.pixels.chunks(8).all(
                    |row| row[6..] == [98, 98] && row[..6].iter().all(|&b| b == 255 || b == 98)
                )
            );
            mask(&mut p, [bounds].into_iter());
            assert_eq!(p.pixels, [255; 48]);
        }
    }
    #[test]
    fn short_or_invalid_reply_is_never_a_result() {
        for b in [&[0, 3, 0, 0, 0, b'a'][..], &[0, 255, 255, 255, 255], &[]] {
            assert!(response(&mut &b[..]).is_err());
        }
        assert_eq!(response(&mut &[1][..]).unwrap(), Err(Status::Language));
        assert_eq!(response(&mut &[2][..]).unwrap(), Err(Status::Timeout));
    }
}
