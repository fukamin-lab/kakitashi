// SPDX-License-Identifier: Apache-2.0
//! PP is opt-in. Verification and all blocking pipe work run in the reader thread.
use super::{Plane, Status, slot::Slot};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[path = "../../../../xtask/src/sha256.rs"]
mod sha256;
const ID: &str = env!("PACK_ID");
const NAME: &str = "kakitashi-ocr-pp.exe";
pub(super) const MAX: Duration = Duration::from_secs(180);
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Stage {
    #[default]
    Preparing,
    Detecting,
    Reading(u32, u32),
}
#[derive(Clone)]
pub(super) struct Progress(Arc<Mutex<(Stage, Instant)>>);
impl Default for Progress {
    fn default() -> Self {
        Self(Arc::new(Mutex::new((Stage::Preparing, Instant::now()))))
    }
}
impl Progress {
    fn set(&self, stage: Stage) {
        *self.0.lock().unwrap() = (stage, Instant::now())
    }
    pub fn get(&self) -> Stage {
        self.0.lock().unwrap().0
    }
    pub fn expired(&self, start: Instant) -> bool {
        start.elapsed() >= MAX || self.0.lock().unwrap().1.elapsed() >= Duration::from_secs(30)
    }
    pub fn phase(&self) -> &'static str {
        match self.get() {
            Stage::Preparing => "prepare",
            Stage::Detecting => "detect",
            Stage::Reading(..) => "recognize",
        }
    }
}
#[derive(Default)]
pub(super) struct State {
    pub running: bool,
    pub original_message: &'static str,
    pub progress: Progress,
    pub shown: Stage,
    pub result: Option<String>,
    pub active: bool,
    pub disabled: bool,
}
fn checked_exe(base: &Path) -> Option<PathBuf> {
    let dir = base.join("ocr-pp").join(ID);
    let mut index = String::new();
    fs::File::open(dir.join("files.txt"))
        .ok()?
        .take(8192)
        .read_to_string(&mut index)
        .ok()?;
    let mut entries = index
        .lines()
        .filter(|s| s.split_whitespace().next() == Some(NAME));
    let mut fields = entries.next()?.split_whitespace().skip(1);
    let len = fields.next()?.parse::<u64>().ok()?;
    let hash = fields.next()?;
    if entries.next().is_some() || fields.next().is_some() || len == 0 || len > 64 * 1024 * 1024 {
        return None;
    }
    let path = dir.join(NAME);
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .ok()?
        .take(len + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 == len && sha256::hex(&bytes) == hash).then_some(path)
}
fn read<const N: usize>(stream: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    stream.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn response(stream: &mut impl Read, progress: &Progress) -> io::Result<Result<String, Status>> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    loop {
        match read::<1>(stream)?[0] {
            b'R' if progress.get() == Stage::Preparing => {
                if read::<12>(stream)? != ID.as_bytes() {
                    return Ok(Err(Status::Pack));
                }
                progress.set(Stage::Detecting);
            }
            b'P' => {
                let done = u32::from_le_bytes(read(stream)?);
                let total = u32::from_le_bytes(read(stream)?);
                if total == 0 || total > 3000 || done > total {
                    return Err(invalid());
                }
                match progress.get() {
                    Stage::Detecting if done == 0 => (),
                    Stage::Reading(n, m) if m == total && done > n && done == (n + 6).min(m) => (),
                    _ => return Err(invalid()),
                }
                progress.set(Stage::Reading(done, total));
            }
            b'T' => {
                let len = u32::from_le_bytes(read(stream)?) as usize;
                if len > crate::ocr::MAX_TEXT {
                    return Err(invalid());
                }
                match progress.get() {
                    Stage::Detecting if len == 0 => (),
                    Stage::Reading(n, m) if n == m => (),
                    _ => return Err(invalid()),
                }
                let mut data = vec![0; len];
                stream.read_exact(&mut data)?;
                let text = String::from_utf8(data).map_err(|_| invalid())?;
                return Ok(Ok(text));
            }
            b'E' => {
                return Ok(Err(match read::<1>(stream)?[0] {
                    1 => Status::Pack,
                    2 => Status::TooLarge,
                    _ => Status::Error,
                }));
            }
            _ => return Err(invalid()),
        }
    }
}
impl Slot {
    pub(super) fn pp(&self, p: &Plane, progress: &Progress) -> Result<String, Status> {
        if p.pixels.len() > 3840 * 2160 || p.bounds.w.max(p.bounds.h) > 8192 {
            return Err(Status::TooLarge);
        }
        let exe = std::env::current_exe()
            .ok()
            .and_then(|path| checked_exe(path.parent()?))
            .ok_or(Status::Pack)?;
        self.exchange_with(
            &exe,
            None,
            true,
            |w| {
                w.write_all(b"KPP1")?;
                w.write_all(ID.as_bytes())?;
                w.write_all(&p.bounds.w.to_le_bytes())?;
                w.write_all(&p.bounds.h.to_le_bytes())?;
                w.write_all(&p.pixels)
            },
            |r| response(r, progress),
        )
        .map_err(|_| Status::Error)?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(bytes: &[u8]) -> Result<String, Status> {
        response(&mut &bytes[..], &Progress::default()).unwrap_or(Err(Status::Error))
    }
    #[test]
    fn strict_reply() {
        let mut data = [b"R".as_slice(), ID.as_bytes()].concat();
        let update =
            |n: u32, m: u32| [b"P".as_slice(), &n.to_le_bytes(), &m.to_le_bytes()].concat();
        let result = b"T\x02\0\0\0ok";
        assert_eq!(run(b"R000000000000"), Err(Status::Pack));
        assert_eq!(run(b"E\x02"), Err(Status::TooLarge));
        assert!(run(result).is_err());
        data.extend(update(0, 9));
        for bad in [
            update(0, 9),
            update(6, 8),
            update(10, 9),
            update(9, 9),
            result.to_vec(),
        ] {
            assert!(run(&[data.clone(), bad].concat()).is_err());
        }
        data.extend(update(6, 9));
        data.extend(update(9, 9));
        data.extend(result);
        for n in 0..data.len() {
            assert!(run(&data[..n]).is_err())
        }
        assert_eq!(run(&data).unwrap(), "ok")
    }
    #[test]
    fn deadlines_are_independent() {
        let p = Progress::default();
        let now = Instant::now();
        assert!(p.expired(now - MAX));
        p.0.lock().unwrap().1 = now - Duration::from_secs(30);
        assert!(p.expired(now));
        p.set(Stage::Detecting);
        assert!(!p.expired(now))
    }
}

#[cfg(test)]
mod live {
    use super::*;
    use std::thread;
    #[test]
    #[ignore = "requires the local release PP pack; synthetic pixels only"]
    fn release_phases_and_retry() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/release")
            .canonicalize()
            .unwrap();
        let exe = checked_exe(&base).unwrap();
        let source = fs::read(base.join("../ocr-o1/w1/code-Consolas-14px-light.0.gray")).unwrap();
        for phase in 0..4 {
            let slot = Arc::new(Slot::default());
            let progress = Progress::default();
            let data = source.clone();
            let task = slot.clone();
            let updates = progress.clone();
            let exe = exe.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let handle = thread::spawn(move || {
                task.exchange_with(
                    &exe,
                    None,
                    true,
                    |w| {
                        tx.send(()).unwrap();
                        w.write_all(b"KPP1")?;
                        w.write_all(ID.as_bytes())?;
                        w.write_all(&data)
                    },
                    |r| response(r, &updates),
                )
            });
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
            if phase == 3 {
                assert!(!handle.join().unwrap().unwrap().unwrap().is_empty());
                break;
            }
            let started = Instant::now();
            while !matches!(
                (phase, progress.get()),
                (0, Stage::Preparing) | (1, Stage::Detecting) | (2, Stage::Reading(..))
            ) {
                assert!(started.elapsed() < Duration::from_secs(30));
                thread::sleep(Duration::from_millis(2));
            }
            let at = Instant::now();
            slot.cancel();
            assert!(handle.join().unwrap().is_err());
            println!("cancel {phase} {:?}", at.elapsed());
            assert!(at.elapsed() < Duration::from_secs(1));
        }
    }
}
