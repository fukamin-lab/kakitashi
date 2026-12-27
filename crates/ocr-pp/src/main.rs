// SPDX-License-Identifier: Apache-2.0
//! One job, one process. All input and output except the pinned pack uses pipes.
#[path = "../../../xtask/src/sha256.rs"]
mod sha256;
use kakitashi_ocr_pp::{Engine, Image};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::Path,
    process, thread,
    time::Duration,
};

const ID: &[u8; 12] = env!("PACK_ID").as_bytes().first_chunk().unwrap();
const PACK: u8 = 1;
const SIZE: u8 = 2;
const OTHER: u8 = 3;

fn load(dir: &Path, name: &str) -> Result<Vec<u8>, u8> {
    let spec = include_str!("../pack.txt")
        .lines()
        .find(|s| s.starts_with(&format!("model {name} ")))
        .ok_or(PACK)?;
    let mut fields = spec.split_whitespace().skip(2);
    let size: usize = fields.next().unwrap().parse().unwrap();
    let mut b = Vec::with_capacity(size);
    fs::File::open(dir.join(name))
        .map_err(|_| PACK)?
        .take(size as u64 + 1)
        .read_to_end(&mut b)
        .map_err(|_| PACK)?;
    if b.len() != size || fields.next() != Some(sha256::hex(&b).as_str()) {
        return Err(PACK);
    }
    Ok(b)
}
fn header(r: &mut impl Read) -> Result<(usize, usize), u8> {
    let mut h = [0; 24];
    r.read_exact(&mut h).map_err(|_| OTHER)?;
    if &h[..4] != b"KPP1" || &h[4..16] != ID {
        return Err(PACK);
    }
    let w = u32::from_le_bytes(h[16..20].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(h[20..].try_into().unwrap()) as usize;
    if w == 0 || h == 0 || w.max(h) > 8192 || w * h > 3840 * 2160 {
        return Err(SIZE);
    }
    Ok((w, h))
}
fn send(bytes: &[u8]) -> Result<(), u8> {
    let mut out = io::stdout().lock();
    out.write_all(bytes)
        .and_then(|_| out.flush())
        .map_err(|_| OTHER)
}
fn run() -> Result<(), u8> {
    let mut r = io::stdin().lock();
    let (w, h) = header(&mut r)?;
    let mut pixels = vec![0; w * h];
    r.read_exact(&mut pixels).map_err(|_| OTHER)?;
    drop(r);
    thread::spawn(|| {
        let _ = io::stdin().read(&mut [0]);
        process::exit(1)
    });
    let exe = env::current_exe().map_err(|_| PACK)?;
    let dir = exe.parent().ok_or(PACK)?;
    let det = load(dir, "det.onnx")?;
    let rec = load(dir, "rec.onnx")?;
    load(dir, "det.yml")?;
    let dict = load(dir, "rec.yml")?;
    let engine =
        Engine::new(det, rec, std::str::from_utf8(&dict).map_err(|_| PACK)?).map_err(|_| PACK)?;
    send(&[b"R".as_slice(), ID].concat())?;
    let text = engine
        .read_progress(&Image { w, h, pixels }, |done, total| {
            send(
                &[
                    b"P".as_slice(),
                    &(done as u32).to_le_bytes(),
                    &(total as u32).to_le_bytes(),
                ]
                .concat(),
            )
            .is_ok()
        })
        .map_err(|_| OTHER)?;
    if text.len() > 8 * 1024 * 1024 {
        return Err(SIZE);
    }
    send(
        &[
            b"T".as_slice(),
            &(text.len() as u32).to_le_bytes(),
            text.as_bytes(),
        ]
        .concat(),
    )
}
fn main() {
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(180));
        process::exit(2)
    });
    if let Err(e) = run() {
        let _ = send(&[b'E', e]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_bounds() {
        let mut b = [
            b"KPP1".as_slice(),
            ID,
            &3840u32.to_le_bytes(),
            &2160u32.to_le_bytes(),
        ]
        .concat();
        assert_eq!(header(&mut &b[..]), Ok((3840, 2160)));
        assert_eq!(header(&mut &b[..23]), Err(OTHER));
        b[16] += 1;
        assert_eq!(header(&mut &b[..]), Err(SIZE));
        b[5] ^= 1;
        assert_eq!(header(&mut &b[..]), Err(PACK));
    }
    #[test]
    fn reject_wrong_bytes() {
        assert_eq!(load(Path::new("."), "det.onnx"), Err(PACK));
    }
}
