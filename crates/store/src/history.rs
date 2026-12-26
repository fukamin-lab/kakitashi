// SPDX-License-Identifier: Apache-2.0
//! Only a strictly named, completed PNG is a history item. No sidecar or index.
use std::{
    fs::{self, File},
    hash::{BuildHasher, RandomState},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    Storage::FileSystem::*,
    System::{SystemInformation::GetLocalTime, Time::SystemTimeToFileTime},
};
const DAY: u64 = 86_400_000;
#[derive(Clone, Copy)]
pub struct Limits {
    count: usize,
    days: u64,
    bytes: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            count: 100,
            days: 30,
            bytes: 1_000_000_000,
        }
    }
}
impl Limits {
    pub fn parse(s: &str) -> Self {
        let cfg = s
            .trim_start_matches('\u{feff}')
            .parse::<toml::Table>()
            .unwrap_or_default();
        let limit = |key: &str, default: u64| {
            cfg.get("history")
                .and_then(|t| t.get(key))
                .and_then(|v| v.as_integer())
                .filter(|v| *v > 0)
                .map_or(default, |v| (v as u64).min(default))
        };
        let d = Self::default();
        Self {
            count: limit("max_items", d.count as u64) as usize,
            days: limit("max_days", d.days),
            bytes: limit("max_bytes", d.bytes),
        }
    }
}
fn now() -> SYSTEMTIME {
    let mut t = SYSTEMTIME::default();
    unsafe {
        GetLocalTime(&mut t);
    }
    t
}
fn millis(t: &SYSTEMTIME) -> Option<u64> {
    let mut ft = FILETIME::default();
    (unsafe { SystemTimeToFileTime(t, &mut ft) } != 0)
        .then(|| ((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)) / 10000)
}
fn stamp(t: &SYSTEMTIME) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}
fn parse(name: &str) -> Option<(u64, bool)> {
    if !name.is_ascii() || name.len() != 28 {
        return None;
    }
    let temp = match &name[24..] {
        ".tmp" => true,
        ".png" => false,
        _ => return None,
    };
    if !name[19..].starts_with('-')
        || !name[20..24]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let t = SYSTEMTIME {
        wYear: name[..4].parse().ok()?,
        wMonth: name[4..6].parse().ok()?,
        wDay: name[6..8].parse().ok()?,
        wHour: name[9..11].parse().ok()?,
        wMinute: name[11..13].parse().ok()?,
        wSecond: name[13..15].parse().ok()?,
        wMilliseconds: name[16..19].parse().ok()?,
        ..Default::default()
    };
    if stamp(&t) != name[..19] {
        return None;
    }
    Some((millis(&t)?, temp))
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn plain(p: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(p)?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(m)
}
fn directory(p: &Path) -> io::Result<()> {
    for path in p.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if !plain(path)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
    }
    Ok(())
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    path: PathBuf,
    time: u64,
    pub bytes: u64,
    temp: bool,
}
impl Entry {
    pub fn name(&self) -> &str {
        self.path.file_name().unwrap().to_str().unwrap()
    }
    pub fn path(&self) -> io::Result<&Path> {
        directory(self.path.parent().unwrap())?;
        let m = plain(&self.path)?;
        if !m.is_file() || m.len() != self.bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(&self.path)
    }
    pub fn read(&self) -> io::Result<Vec<u8>> {
        if self.bytes > 256 * 1024 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let f = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path()?)?;
        let mut data = vec![];
        f.take(self.bytes + 1).read_to_end(&mut data)?;
        if data.len() as u64 != self.bytes {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(data)
    }
    pub fn remove(&self) -> io::Result<()> {
        fs::remove_file(self.path()?)
    }
    pub fn day(&self) -> String {
        let date = &self.name()[..8];
        let today = now();
        if date == &stamp(&today)[..8] {
            "今日".into()
        } else if millis(&today).unwrap_or_default() / DAY == self.time / DAY + 1 {
            "昨日".into()
        } else {
            format!("{}/{}/{}", &date[..4], &date[4..6], &date[6..])
        }
    }
}
#[derive(Clone)]
pub struct Vault {
    root: PathBuf,
    limits: Limits,
}
impl Vault {
    pub fn new(base: &Path, limits: Limits) -> Self {
        Self {
            root: base.join("captures"),
            limits,
        }
    }
    fn ensure(&self) -> io::Result<()> {
        directory(self.root.parent().unwrap())?;
        if let Err(e) = fs::create_dir(&self.root)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        directory(&self.root)?;
        let attrs = plain(&self.root)?.file_attributes();
        if unsafe {
            SetFileAttributesW(
                wide(&self.root).as_ptr(),
                attrs | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn scan(&self) -> io::Result<Vec<Entry>> {
        directory(self.root.parent().unwrap())?;
        if let Err(e) = directory(&self.root) {
            return if e.kind() == io::ErrorKind::NotFound {
                Ok(vec![])
            } else {
                Err(e)
            };
        }
        let mut files = vec![];
        for item in fs::read_dir(&self.root)? {
            let item = item?;
            let Some((time, temp)) = item.file_name().to_str().and_then(parse) else {
                continue;
            };
            let path = item.path();
            let m = plain(&path)?;
            if m.is_file() {
                files.push(Entry {
                    path,
                    time,
                    temp,
                    bytes: m.len(),
                });
            }
        }
        files.sort_by(|a, b| b.path.cmp(&a.path));
        Ok(files)
    }
    pub fn list(&self) -> io::Result<Vec<Entry>> {
        Ok(self.scan()?.into_iter().filter(|e| !e.temp).collect())
    }
    pub fn clean(&self) -> io::Result<()> {
        let files = self.scan()?;
        let now = millis(&now()).ok_or(io::ErrorKind::InvalidData)?;
        for item in expired(&files, now, self.limits).into_iter().rev() {
            item.remove()?;
        }
        Ok(())
    }
    pub fn save(&self, png: &[u8]) -> io::Result<()> {
        self.save_entry(png).map(drop)
    }
    pub fn save_entry(&self, png: &[u8]) -> io::Result<Entry> {
        self.ensure()?;
        // Refuse a linked entry before writing any new image data.
        self.scan()?;
        let time = stamp(&now());
        for _ in 0..16 {
            let id = RandomState::new().hash_one(&time) as u16;
            let tmp = self.root.join(format!("{time}-{id:04x}.tmp"));
            let dest = tmp.with_extension("png");
            if dest.try_exists()? {
                continue;
            }
            let mut f = match File::create_new(&tmp) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                other => other?,
            };
            f.write_all(png)?;
            f.sync_all()?;
            drop(f);
            directory(&self.root)?;
            plain(&tmp)?;
            if unsafe {
                MoveFileExW(
                    wide(&tmp).as_ptr(),
                    wide(&dest).as_ptr(),
                    MOVEFILE_WRITE_THROUGH,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            self.clean()?;
            return self
                .list()?
                .into_iter()
                .find(|e| e.path == dest)
                .ok_or(io::ErrorKind::NotFound.into());
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}
fn expired(files: &[Entry], now: u64, limit: Limits) -> Vec<&Entry> {
    let mut n = 0;
    let mut bytes = 0u64;
    let mut out = vec![];
    for item in files {
        let Some(age) = now.checked_sub(item.time) else {
            continue;
        };
        if item.temp {
            if age >= 600_000 {
                out.push(item)
            }
            continue;
        }
        n += 1;
        bytes = bytes.saturating_add(item.bytes);
        if age >= DAY * limit.days || n > limit.count || bytes > limit.bytes {
            out.push(item)
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_calendar_and_name_only() {
        assert!(parse("20240229-143012-417-9f3a.png").is_some());
        for n in [
            "20260229-143012-417-9f3a.png",
            "20261226-243012-417-9f3a.png",
            "20261226-143012-417-9f3a.jpg",
            "20261226-143012-417-9f3z.png",
            "別の写真.png",
        ] {
            assert_eq!(parse(n), None)
        }
    }
    #[test]
    fn incomplete_and_unrelated_files_never_listed() {
        let dir = std::env::temp_dir().join(format!(
            "kakitashi-test-{:x}",
            RandomState::new().hash_one(5)
        ));
        fs::create_dir(&dir).unwrap();
        let v = Vault::new(&dir, Limits::default());
        assert!(v.list().unwrap().is_empty() && !v.root.exists());
        v.ensure().unwrap();
        assert_ne!(
            plain(&v.root).unwrap().file_attributes() & FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
            0
        );
        fs::write(v.root.join("photo.png"), b"other").unwrap();
        let pending = v.root.join(format!("{}-0000.tmp", stamp(&now())));
        fs::write(&pending, b"unfinished").unwrap();
        assert!(v.list().unwrap().is_empty());
        v.save(b"example").unwrap();
        let files = v.list().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].read().unwrap(), b"example");
        assert!(pending.exists() && v.root.join("photo.png").exists());
    }
    #[test]
    fn oldest_first_preserves_future_and_fresh_temp() {
        let now = 50 * DAY;
        let record = |time, temp| Entry {
            time,
            path: PathBuf::new(),
            temp,
            bytes: 10,
        };
        let files = [
            record(now + 1, false),
            record(now, false),
            record(now - 1, false),
            record(now - 31 * DAY, false),
            record(now - 600_000, true),
            record(now - 1, true),
        ];
        for limits in [
            Limits {
                count: 1,
                ..Default::default()
            },
            Limits {
                bytes: 12,
                ..Default::default()
            },
        ] {
            assert_eq!(
                expired(&files, now, limits),
                [&files[2], &files[3], &files[4]]
            );
        }
        assert_eq!(
            expired(&files, now, Limits::default()),
            [&files[3], &files[4]]
        );
    }
}

impl Vault {
    pub fn portable(settings: Option<&Path>) -> bool {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| p.join("data")))
            .is_some_and(|data| settings.and_then(Path::parent) == Some(&data))
    }
    pub fn configured(settings: Option<&Path>, input: &str) -> io::Result<Self> {
        let dir = super::diagnostic_path(settings)?;
        Ok(Self::new(dir.parent().unwrap(), Limits::parse(input)))
    }
    pub fn state(&self) -> (bool, bool) {
        let file = self.root.with_file_name("state.toml");
        if directory(file.parent().unwrap()).is_err() || plain(&file).is_err() {
            return (false, false);
        }
        match fs::read_to_string(file).ok().as_deref() {
            Some("history_confirmed = true\nhistory_enabled = true\n") => (true, true),
            Some("history_confirmed = true\nhistory_enabled = false\n") => (false, true),
            _ => (false, false),
        }
    }
    pub fn enable(&self, on: bool) -> io::Result<()> {
        let file = self.root.with_file_name("state.toml");
        directory(file.parent().unwrap())?;
        if file.try_exists()? {
            plain(&file)?;
        }
        let tmp = file.with_extension(format!("{:016x}.tmp", RandomState::new().hash_one(on)));
        let mut f = File::create_new(&tmp)?;
        write!(f, "history_confirmed = true\nhistory_enabled = {on}\n")?;
        f.sync_all()?;
        drop(f);
        if unsafe {
            MoveFileExW(
                wide(&tmp).as_ptr(),
                wide(&file).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
#[test]
fn opt_in_is_explicit_and_invalid_state_fails_closed() {
    let dir = std::env::temp_dir().join(format!(
        "kakitashi-state-{:x}",
        RandomState::new().hash_one(9)
    ));
    fs::create_dir(&dir).unwrap();
    let v = Vault::new(&dir, Limits::default());
    assert_eq!(v.state(), (false, false));
    v.clean().unwrap();
    assert!(!v.root.exists());
    v.enable(true).unwrap();
    assert_eq!(v.state(), (true, true));
    v.enable(false).unwrap();
    assert_eq!(v.state(), (false, true));
    fs::write(dir.join("state.toml"), "history_enabled = true\n").unwrap();
    assert_eq!(v.state(), (false, false));
}
