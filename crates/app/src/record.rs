// SPDX-License-Identifier: Apache-2.0
//! Only the worker touches Media Foundation. Paths stay local to the job;
//! the pipes contain commands and fixed-size counters, never samples.
use kakitashi_doc::Rect;
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Foundation::{RECT, SYSTEMTIME};
pub mod result;
pub mod ui;
pub const ARG: &str = "--record-worker";
unsafe extern "C" {
    fn record_encode(rect: RECT, folder: *const u16, scratch: *const u16, part: *const u16) -> i32;
    fn record_remux(part: *const u16, out: *const u16) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, fail_if_exists: i32) -> i32;
    fn GetLocalTime(t: *mut SYSTEMTIME);
    fn GetDiskFreeSpaceExW(
        path: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
fn stamp() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "Kakitashi {:04}-{:02}-{:02} {:02}{:02}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}
fn room(dir: &Path) -> bool {
    let mut space = 0;
    unsafe {
        GetDiskFreeSpaceExW(
            wide(dir).as_ptr(),
            &mut space,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0
            && space >= 2_000_000_000
    }
}
pub fn root() -> io::Result<PathBuf> {
    Ok(kakitashi_store::diagnostic_path(None)?.with_file_name("recording"))
}
fn unique() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

#[derive(Clone)]
pub struct Job {
    pub dir: PathBuf,
    pub folder: PathBuf,
}
impl Job {
    pub fn new(folder: PathBuf) -> io::Result<Self> {
        let root = root()?;
        fs::create_dir_all(&root)?;
        fs::create_dir_all(&folder)?;
        if !room(&folder) || !room(&root) {
            return Err(io::Error::other("space"));
        }
        let dir = root.join(format!("job-{}", unique()));
        fs::create_dir(&dir)?;
        let probe = folder.join(format!(".kakitashi-{}.tmp", unique()));
        drop(fs::File::create_new(&probe)?);
        fs::remove_file(probe)?;
        fs::write(
            dir.join("folder"),
            folder.to_str().ok_or_else(|| io::Error::other("path"))?,
        )?;
        Ok(Self { dir, folder })
    }
    pub fn part(&self) -> PathBuf {
        self.dir.join("part.mp4")
    }
    pub fn receipt(&self) -> PathBuf {
        self.dir.join("saved")
    }
    fn lock(&self) -> io::Result<fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(0)
            .open(self.dir.join("active"))
    }
    pub fn pending() -> Vec<Self> {
        let Ok(entries) = root().and_then(fs::read_dir) else {
            return vec![];
        };
        entries
            .flatten()
            .filter_map(|entry| {
                if !entry.file_type().ok()?.is_dir() {
                    return None;
                }
                let dir = entry.path();
                entry
                    .file_name()
                    .to_str()?
                    .strip_prefix("job-")?
                    .parse::<u128>()
                    .ok()?;
                if !dir.join("start").is_file() || dir.join("seen").exists() {
                    return None;
                }
                let folder = PathBuf::from(fs::read_to_string(dir.join("folder")).ok()?);
                if !folder.is_absolute() {
                    return None;
                }
                let job = Self { dir, folder };
                (job.part().is_file() || job.receipt().is_file()).then_some(job)
            })
            .collect()
    }
    pub fn cleanup(&self) {
        if self.part().is_file() {
            return;
        }
        for file in ["saved", "start", "folder", "duration", "active"] {
            let _ = fs::remove_file(self.dir.join(file));
        }
        let _ = fs::remove_dir(&self.dir);
    }
    pub fn saved(&self) -> Option<PathBuf> {
        let name = fs::read_to_string(self.receipt()).ok()?;
        if !valid_name(&name) {
            return None;
        }
        let file = self.folder.join(name);
        file.is_file().then_some(file)
    }
    fn publish(&self, src: &Path, copy: bool) -> io::Result<PathBuf> {
        let base = fs::read_to_string(self.dir.join("start")).unwrap_or_else(|_| stamp());
        if !valid_name(&format!("{base}.mp4")) {
            return Err(io::Error::other("name"));
        }
        for i in 1..=9999 {
            let name = if i == 1 {
                format!("{base}.mp4")
            } else {
                format!("{base} ({i}).mp4")
            };
            let path = self.folder.join(&name);
            // Windows rename through std::fs may replace a destination. Both
            // operations here atomically reject existing names.
            let from = wide(src);
            let to = wide(&path);
            let ok = unsafe {
                if copy {
                    CopyFileW(from.as_ptr(), to.as_ptr(), 1)
                } else {
                    MoveFileW(from.as_ptr(), to.as_ptr())
                }
            };
            if ok != 0 {
                fs::write(self.receipt(), name)?;
                return Ok(path);
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::AlreadyExists {
                return Err(err);
            }
        }
        Err(io::Error::other("name collision"))
    }
    fn save(&self) -> io::Result<i32> {
        let part = self.part();
        if fs::metadata(&part)?.len() == 0 {
            return Err(io::Error::other("empty"));
        }
        let temp = self.folder.join(format!(".kakitashi-{}.mp4", unique()));
        let duration = unsafe { record_remux(wide(&part).as_ptr(), wide(&temp).as_ptr()) };
        if duration >= 0 {
            let _ = fs::write(self.dir.join("duration"), duration.to_string());
            self.publish(&temp, false)?;
            // The native routine verified both tracks after writing.
            let _ = fs::remove_file(part);
            Ok(0)
        } else {
            self.publish(&part, true)?;
            Ok(9)
        }
    }
}
fn valid_name(s: &str) -> bool {
    s.starts_with("Kakitashi ")
        && s.ends_with(".mp4")
        && s[10..s.len() - 4]
            .bytes()
            .all(|b| b.is_ascii_digit() || b" -()".contains(&b))
}
pub fn worker() -> i32 {
    let Some(dir) = std::env::var_os("KAKITASHI_JOB").map(PathBuf::from) else {
        return 8;
    };
    let Some(folder) = std::env::var_os("KAKITASHI_DEST").map(PathBuf::from) else {
        return 8;
    };
    if !dir.is_absolute() || !folder.is_absolute() {
        return 8;
    }
    if !dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.starts_with("job-") && s[4..].parse::<u128>().is_ok())
        || dir.parent() != root().ok().as_deref()
    {
        return 8;
    }
    let job = Job { dir, folder };
    // A disconnected worker may still be finalising while a restarted
    // resident discovers this job. Never remux it concurrently.
    let Ok(_lock) = job.lock() else { return 11 };
    if job.receipt().exists() {
        return 0;
    }
    let mut request = [0u8; 17];
    if io::stdin().read_exact(&mut request).is_err() {
        return 8;
    }
    let mut reason = 0;
    if request[0] == 1 {
        let get = |i: usize| i32::from_le_bytes(request[i..i + 4].try_into().unwrap());
        let r = RECT {
            left: get(1),
            top: get(5),
            right: get(9),
            bottom: get(13),
        };
        reason = unsafe {
            record_encode(
                r,
                wide(&job.folder).as_ptr(),
                wide(&job.dir).as_ptr(),
                wide(&job.part()).as_ptr(),
            )
        };
        if reason == 1 || reason == 8 || !job.part().is_file() {
            return reason;
        }
    } else if request[0] != 2 {
        return 8;
    }
    match job.save() {
        Ok(0) => reason,
        Ok(other) => other,
        Err(_) => 10,
    }
}
pub struct Worker {
    child: Child,
    pub job: Job,
    updates: mpsc::Receiver<[u32; 10]>,
    pub status: [u32; 10],
    last: Instant,
    recovering: bool,
}
impl Worker {
    pub fn launch(job: Job, rect: Option<Rect>) -> io::Result<Self> {
        let mut request = vec![if rect.is_some() { 1 } else { 2 }];
        let r = rect.unwrap_or(Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        });
        for n in [r.x, r.y, r.x + r.w, r.y + r.h] {
            request.extend(n.to_le_bytes())
        }
        let mut child = Command::new(std::env::current_exe()?)
            .arg(ARG)
            .env("KAKITASHI_JOB", &job.dir)
            .env("KAKITASHI_DEST", &job.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        child.stdin.as_mut().unwrap().write_all(&request)?;
        Ok(Self::attach(child, job, rect.is_none()))
    }
    fn attach(mut child: Child, job: Job, recovering: bool) -> Self {
        let mut stdout = child.stdout.take().unwrap();
        let (tx, updates) = mpsc::sync_channel(4);
        std::thread::spawn(move || {
            let mut buf = [0u8; 40];
            while stdout.read_exact(&mut buf).is_ok() {
                let event = std::array::from_fn(|i| {
                    u32::from_le_bytes(buf[4 * i..4 * i + 4].try_into().unwrap())
                });
                if tx.send(event).is_err() {
                    break;
                }
            }
        });
        let mut status = [0; 10];
        if recovering {
            status[0] = 4;
        }
        Self {
            child,
            job,
            updates,
            status,
            last: Instant::now(),
            recovering,
        }
    }
    pub fn send(&mut self, cmd: u8) -> io::Result<()> {
        if cmd == b'B' {
            fs::write(self.job.dir.join("start"), stamp())?;
        }
        self.child
            .stdin
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(&[cmd])
    }
    pub fn disconnect(&mut self) {
        self.child.stdin.take();
    }
    pub fn pump(&mut self) -> Option<i32> {
        while let Ok(v) = self.updates.try_recv() {
            self.status = v;
            self.last = Instant::now();
        }
        let timeout = if self.status[0] == 4 { 120 } else { 10 };
        let code = match self.child.try_wait() {
            Ok(Some(exit)) => exit.code().unwrap_or(10),
            Ok(None) if self.last.elapsed() < Duration::from_secs(timeout) => return None,
            _ => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                10
            }
        };
        if !self.recovering
            && self.job.saved().is_none()
            && self.job.part().is_file()
            && self.job.dir.join("start").is_file()
            && code != 8
            && let Ok(recovery) = Self::launch(self.job.clone(), None)
        {
            *self = recovery;
            return None;
        }
        Some(if self.recovering && code == 0 {
            6
        } else {
            code
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires the synthetic worker built by scripts/test-recording.ps1"]
    fn ten_isolated_recordings() {
        use std::thread::sleep;
        let dir = PathBuf::from(std::env::var_os("KAKITASHI_TEST_DIR").unwrap());
        assert!(dir.is_absolute());
        println!("test parent {}", std::process::id());
        sleep(Duration::from_secs(2));
        for i in 0..10 {
            let job = Job {
                dir: dir.join(format!("cycle-{i}")),
                folder: dir.clone(),
            };
            fs::create_dir(&job.dir).unwrap();
            let name = format!("Kakitashi 2026-12-26 00000{i}.mp4");
            let output = dir.join(&name);
            fs::write(job.receipt(), name).unwrap();
            let child = Command::new(dir.join("worker.exe"))
                .arg(job.part())
                .arg(&output)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut worker = Worker::attach(child, job, false);
            while worker.status[0] != 1 {
                assert!(worker.pump().is_none());
                sleep(Duration::from_millis(25));
            }
            worker.send(b'B').unwrap();
            let wait = |w: &mut Worker, phase| {
                while w.status[0] != phase {
                    assert!(w.pump().is_none());
                    sleep(Duration::from_millis(25));
                }
            };
            wait(&mut worker, 2);
            sleep(Duration::from_millis(400));
            worker.send(b'P').unwrap();
            wait(&mut worker, 3);
            sleep(Duration::from_millis(150));
            worker.send(b'P').unwrap();
            wait(&mut worker, 2);
            sleep(Duration::from_millis(700));
            worker.send(b'S').unwrap();
            loop {
                if let Some(code) = worker.pump() {
                    assert_eq!(code, 0);
                    break;
                }
                sleep(Duration::from_millis(25));
            }
            assert!(output.metadata().unwrap().len() > 1000);
            println!("cycle {} done", i + 1);
        }
        sleep(Duration::from_secs(2));
    }
    #[test]
    fn publish_never_overwrites_or_escapes_the_destination() {
        let dir = std::env::temp_dir().join(format!("kakitashi-{}", unique()));
        fs::create_dir(&dir).unwrap();
        let job = Job {
            dir: dir.clone(),
            folder: dir.clone(),
        };
        fs::write(job.part(), b"test").unwrap();
        fs::write(dir.join("start"), "Kakitashi 2026-12-26 143012").unwrap();
        let a = job.publish(&job.part(), true).unwrap();
        fs::write(job.part(), b"new").unwrap();
        let b = job.publish(&job.part(), true).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"test");
        assert_eq!(
            b.file_name().unwrap(),
            "Kakitashi 2026-12-26 143012 (2).mp4"
        );
        assert_eq!(job.saved(), Some(b.clone()));
        assert!(!valid_name("Kakitashi ../../x.mp4"));
        for p in [a, b, job.part()] {
            fs::remove_file(p).unwrap();
        }
        job.cleanup();
    }
}
