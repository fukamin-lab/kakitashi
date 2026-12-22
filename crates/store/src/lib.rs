// SPDX-License-Identifier: Apache-2.0

mod brush;
pub use brush::Brush;

use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};

pub const DEFAULT: &str = "[hotkeys]\ncapture_region = \"Win+Alt+S\"\n";

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u32,
}
pub fn parse(s: &str) -> Option<Hotkey> {
    let table = s
        .trim_start_matches('\u{feff}')
        .parse::<toml::Table>()
        .ok()?;
    let key = table
        .get("hotkeys")?
        .get("capture_region")?
        .as_str()?
        .to_ascii_uppercase();
    let mut parts = key.split('+').map(str::trim);
    let main = parts.next_back()?;
    let mut modifiers = 0;
    for part in parts {
        let bit = match part {
            "ALT" => 1,
            "CTRL" => 2,
            "SHIFT" => 4,
            "WIN" => 8,
            _ => return None,
        };
        if modifiers & bit != 0 {
            return None;
        }
        modifiers |= bit;
    }
    let vk = match main {
        "PRTSC" => 44,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() && modifiers != 0 => {
            s.as_bytes()[0] as u32
        }
        s => {
            let n = s.strip_prefix('F')?.parse::<u32>().ok()?;
            if !(1..=24).contains(&n) {
                return None;
            }
            111 + n
        }
    };
    Some(Hotkey { modifiers, vk })
}
fn prepare(dir: &Path, portable: bool) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join("settings.toml");
    match fs::File::create_new(&path) {
        Ok(mut f) => f.write_all(DEFAULT.as_bytes())?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            OpenOptions::new().read(true).write(portable).open(&path)?;
        }
        Err(e) => return Err(e),
    }
    Ok(path)
}
pub fn settings() -> io::Result<(PathBuf, bool)> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or(io::ErrorKind::NotFound)?;
    let portable = dir.join("portable.flag").is_file();
    if portable && let Ok(path) = prepare(&dir.join("data"), true) {
        return Ok((path, false));
    }
    let roaming = app_data(&FOLDERID_RoamingAppData)?;
    Ok((prepare(&roaming.join("kakitashi"), false)?, portable))
}

pub fn diagnostic_path(settings: Option<&Path>) -> io::Result<PathBuf> {
    let portable = std::env::current_exe()?
        .parent()
        .ok_or(io::ErrorKind::NotFound)?
        .join("data");
    let dir = if settings.and_then(Path::parent) == Some(portable.as_path()) {
        portable
    } else {
        app_data(&FOLDERID_LocalAppData)?.join("kakitashi")
    };
    fs::create_dir_all(&dir)?;
    Ok(dir.join("d13.log"))
}

fn app_data(folder: &windows_sys::core::GUID) -> io::Result<PathBuf> {
    unsafe {
        let mut raw = null_mut();
        let hr = SHGetKnownFolderPath(folder, 0, null_mut(), &mut raw);
        if hr < 0 || raw.is_null() {
            CoTaskMemFree(raw.cast());
            return Err(io::Error::other("AppData"));
        }
        let mut n = 0;
        while *raw.add(n) != 0 {
            n += 1
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(raw, n));
        CoTaskMemFree(raw.cast());
        Ok(PathBuf::from(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_accept_valid_only() {
        assert_eq!(
            parse(DEFAULT),
            Some(Hotkey {
                modifiers: 9,
                vk: 83
            })
        );
        for bad in [
            "Ctrl+Ctrl+A",
            "A",
            "Win++A",
            "F25",
            "Ctrl+",
            "Win+Ctrl+日本",
        ] {
            assert!(parse(&DEFAULT.replace("Win+Alt+S", bad)).is_none());
        }
        assert_eq!(
            parse("[hotkeys]\ncapture_region='Ctrl+Shift+F14' # alternate")
                .unwrap()
                .vk,
            125
        );
        assert!(parse("invalid").is_none());
    }
}
