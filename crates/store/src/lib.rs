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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MAPVK_VSC_TO_VK_EX, MOD_SHIFT, MapVirtualKeyW, VK_CAPITAL, VK_DBE_ALPHANUMERIC,
};
use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};

pub const DEFAULT: &str = "[hotkeys]\ncapture_region = \"CapsLock\"\n";

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u32,
}
pub fn parse(s: &str) -> Option<Hotkey> {
    parse_with_layout(s, || unsafe { MapVirtualKeyW(0x3a, MAPVK_VSC_TO_VK_EX) })
}

fn parse_with_layout(s: &str, caps_position: impl Fn() -> u32) -> Option<Hotkey> {
    parse_field(s, "capture_region", caps_position)
}
pub fn paste_key(s: &str) -> Option<Hotkey> {
    let cfg = s
        .trim_start_matches('\u{feff}')
        .parse::<toml::Table>()
        .ok()?;
    if cfg
        .get("hotkeys")
        .and_then(|v| v.get("paste_next"))
        .is_none()
    {
        return Some(Hotkey {
            modifiers: 9,
            vk: b'V' as _,
        });
    }
    let k = parse_field(s, "paste_next", || 0)?;
    // Never intercept Ctrl+V, including our own SendInput sequence.
    (k != Hotkey {
        modifiers: 2,
        vk: b'V' as _,
    })
    .then_some(k)
}
fn parse_field(s: &str, field: &str, caps_position: impl Fn() -> u32) -> Option<Hotkey> {
    let table = s
        .trim_start_matches('\u{feff}')
        .parse::<toml::Table>()
        .ok()?;
    let key = table
        .get("hotkeys")?
        .get(field)?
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
        // JIS Eisu is VK_CAPITAL only with Shift alone. Do not silently
        // capture another key on a layout we have not tested.
        "CAPSLOCK" | "CAPS LOCK" if caps_position() == u32::from(VK_DBE_ALPHANUMERIC) => {
            match modifiers {
                MOD_SHIFT => u32::from(VK_CAPITAL),
                0 | 1 | 2 | 6 | 8 => u32::from(VK_DBE_ALPHANUMERIC),
                _ => return None,
            }
        }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub audio_system: bool,
    pub audio_mic: bool,
    pub folder: Option<PathBuf>,
}
impl Recording {
    // D23 provisional defaults, not persisted when buttons are toggled.
    const AUDIO: (bool, bool) = (true, false);
    pub fn parse(s: &str) -> Self {
        let table = s
            .trim_start_matches('\u{feff}')
            .parse::<toml::Table>()
            .unwrap_or_default();
        let item = |name: &str| table.get("record")?.get(name);
        Self {
            audio_system: item("audio_system")
                .and_then(toml::Value::as_bool)
                .unwrap_or(Self::AUDIO.0),
            audio_mic: item("audio_mic")
                .and_then(toml::Value::as_bool)
                .unwrap_or(Self::AUDIO.1),
            folder: item("folder")
                .and_then(toml::Value::as_str)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from),
        }
    }
    pub fn default_dir() -> io::Result<PathBuf> {
        Ok(app_data(&FOLDERID_Videos)?.join("Kakitashi"))
    }
}
#[test]
fn record_settings_are_independent_and_do_not_retain_session_toggles() {
    let settings =
        Recording::parse("[record]\naudio_system=false\naudio_mic=true\nfolder='D:\\video'");
    assert!(!settings.audio_system && settings.audio_mic && settings.folder.is_some());
    assert_eq!(
        Recording::parse(DEFAULT),
        Recording::parse("[record]\naudio_mic='bad'")
    );
    assert_eq!(Recording::parse("invalid"), Recording::parse(DEFAULT));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caps_follows_the_tested_jis_scan_code_mapping() {
        for (key, modifiers, vk) in [
            ("CapsLock", 0, 0xf0),
            ("Alt+CapsLock", 1, 0xf0),
            ("Ctrl+CapsLock", 2, 0xf0),
            ("Shift+CapsLock", 4, 0x14),
            ("ctrl + SHIFT + caps lock", 6, 0xf0),
            ("Win+CapsLock", 8, 0xf0),
        ] {
            let input = DEFAULT.replace("CapsLock", key);
            assert_eq!(
                parse_with_layout(&input, || 0xf0),
                Some(Hotkey { modifiers, vk })
            );
            assert_eq!(parse_with_layout(&input, || 0x14), None);
        }
        for key in [
            "Alt+Shift+CapsLock",
            "Ctrl+Ctrl+CapsLock",
            "Caps",
            "CapsLock+A",
        ] {
            assert_eq!(
                parse_with_layout(&DEFAULT.replace("CapsLock", key), || 0xf0),
                None
            );
        }
    }
    #[test]
    fn default_is_unmodified_jis_eisu_and_legacy_setting_still_loads() {
        assert_eq!(
            parse_with_layout(DEFAULT, || 0xf0),
            Some(Hotkey {
                modifiers: 0,
                vk: 0xf0
            })
        );
        assert_eq!(parse_with_layout(DEFAULT, || 0x14), None);
        assert_eq!(
            parse("[hotkeys]\ncapture_region='Win+Alt+S'"),
            Some(Hotkey {
                modifiers: 9,
                vk: 83
            })
        );
    }
    #[test]
    fn settings_accept_valid_only() {
        for bad in [
            "Ctrl+Ctrl+A",
            "A",
            "Win++A",
            "F25",
            "Ctrl+",
            "Win+Ctrl+日本",
        ] {
            assert!(parse(&DEFAULT.replace("CapsLock", bad)).is_none());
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

pub mod history;
