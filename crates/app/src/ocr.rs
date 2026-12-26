// SPDX-License-Identifier: Apache-2.0
mod prep;
mod winrt;
use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};
pub const ARG: &str = "--ocr-worker";
pub const MAX_TEXT: usize = 8 * 1024 * 1024;
#[derive(Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Error {
    Language = 1,
    Timeout,
    Failed,
}
pub fn tiles(height: usize) -> usize {
    prep::tiles(height).count()
}
pub fn limit(height: usize) -> Duration {
    Duration::from_secs((5 + 5 * prep::tiles(height).take(11).count() as u64).min(60))
}
fn process(input: &mut impl Read) -> Result<String, Error> {
    let mut raw = [0u8; 8];
    input.read_exact(&mut raw).map_err(|_| Error::Failed)?;
    let w = u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(raw[4..].try_into().unwrap()) as usize;
    let len = w
        .checked_mul(h)
        .filter(|&n| n > 0 && n <= 128 * 1024 * 1024)
        .ok_or(Error::Failed)?;
    if w > 1_000_000 || h > 1_000_000 {
        return Err(Error::Failed);
    }
    let mut gray = vec![0; len];
    input.read_exact(&mut gray).map_err(|_| Error::Failed)?;
    let result = winrt::read(&gray, w, h, Instant::now() + limit(h))?;
    if result.len() > MAX_TEXT {
        return Err(Error::Failed);
    }
    Ok(result)
}
pub fn main() {
    let outcome = process(&mut io::stdin().lock());
    let mut out = io::stdout().lock();
    match outcome {
        Ok(s) => {
            let _ = out
                .write_all(&[0])
                .and_then(|_| out.write_all(&(s.len() as u32).to_le_bytes()))
                .and_then(|_| out.write_all(s.as_bytes()));
        }
        Err(e) => {
            let _ = out.write_all(&[e as u8]);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_and_oversize_frames_fail_before_recognition() {
        for data in [&[0u8; 8], [255; 8].as_ref(), &[2, 0, 0, 0, 2, 0, 0, 0]] {
            assert_eq!(process(&mut &data[..]), Err(Error::Failed));
        }
    }
    #[test]
    fn tiles_cover_each_row_once_and_bound_the_wait() {
        for h in [1, 2399, 2400, 2401, 4600, 4601, 10000] {
            let mut next = 0;
            for (start, end, lo, hi) in prep::tiles(h) {
                assert_eq!(lo, next);
                assert!(start <= lo && end >= hi && end - start <= 2400);
                next = hi;
            }
            assert_eq!(next, h);
        }
        assert_eq!(limit(2400).as_secs(), 10);
        assert_eq!(limit(2401).as_secs(), 15);
        assert_eq!(limit(100_000).as_secs(), 60);
    }
}
