// SPDX-License-Identifier: Apache-2.0

use std::{
    fs,
    io::{self, Write},
    path::Path,
};

// RGB in toolbar order. Persist the values, so reordering presets is harmless.
const COLORS: [u32; 4] = [0xf44933, 0x1c67ed, 0x000000, 0xffffff];
const WIDTHS: [i32; 3] = [2, 5, 9];
const COLOR: &str = "annotation_color";
const WIDTH: &str = "annotation_line_width";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Brush {
    color: usize,
    width: usize,
}

impl Brush {
    pub const PALETTE: [u32; 4] = COLORS;

    pub fn select_color(&mut self, rgb: u32) {
        if let Some(index) = COLORS.iter().position(|&color| color == rgb) {
            self.color = index;
        }
    }

    pub fn rgb(self) -> u32 {
        COLORS[self.color]
    }

    pub fn width(self) -> i32 {
        WIDTHS[self.width]
    }

    pub fn next_width(&mut self) {
        self.width = (self.width + 1) % WIDTHS.len();
    }

    pub fn parse(input: &str) -> Self {
        let Ok(table) = input.trim_start_matches('\u{feff}').parse::<toml::Table>() else {
            return Self::default();
        };
        let color = table
            .get(COLOR)
            .and_then(|v| v.as_str())
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .and_then(|rgb| COLORS.iter().position(|&c| c == rgb));
        let width = table
            .get(WIDTH)
            .and_then(|v| v.as_integer())
            .and_then(|px| WIDTHS.iter().position(|&w| i64::from(w) == px));
        Self {
            color: color.unwrap_or_default(),
            width: width.unwrap_or_default(),
        }
    }

    // Edit only the two root values, retaining comments, key bindings and other tables.
    fn update(self, input: &str) -> io::Result<String> {
        let body = input.trim_start_matches('\u{feff}');
        let table = toml::de::DeTable::parse(body).map_err(|_| io::ErrorKind::InvalidData)?;
        let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
        let mut prefix = input[..input.len() - body.len()].to_owned();
        let mut edits = Vec::new();
        for (key, value) in [
            (COLOR, format!("\"#{:06X}\"", self.rgb())),
            (WIDTH, self.width().to_string()),
        ] {
            if let Some(old) = table.get_ref().get(key) {
                // A table can span unrelated sections. Never overwrite it as a scalar.
                if old.get_ref().is_table() || old.get_ref().is_array() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                edits.push((old.span(), value));
            } else {
                prefix.push_str(&format!("{key} = {value}{newline}"));
            }
        }
        // Later offsets must be applied first, since a replacement may change length.
        edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
        let mut updated = body.to_owned();
        for (span, value) in edits {
            updated.replace_range(span, &value);
        }
        prefix.push_str(&updated);
        Ok(prefix)
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        let updated = self.update(&fs::read_to_string(path)?)?;
        let tmp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(updated.as_bytes());
        drop(file);
        let result = result.and_then(|_| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_contrast_against_white_and_black() {
        fn linear(byte: u8) -> f64 {
            let c = f64::from(byte) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        let mut brush = Brush::default();
        for (index, rgb) in COLORS.into_iter().enumerate() {
            brush.select_color(rgb);
            assert_eq!(brush.rgb(), rgb);
            assert!(!COLORS[..index].contains(&rgb));
            let [_, r, g, b] = rgb.to_be_bytes();
            let y = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
            let white = 1.05 / (y + 0.05);
            let black = (y + 0.05) / 0.05;
            println!("#{rgb:06X} white {white:.2} black {black:.2}");
            match rgb {
                0 => assert_eq!((white, black), (21.0, 1.0)),
                0xffffff => assert!((white - 1.0).abs() < 1e-6 && (black - 21.0).abs() < 1e-6),
                _ => assert!(white >= 3.0 && black >= 3.0),
            }
        }
    }

    #[test]
    fn missing_or_invalid_presets_fall_back_independently() {
        for text in [
            "",
            crate::DEFAULT,
            "[malformed",
            "annotation_color = 42\nannotation_line_width = '9'",
        ] {
            assert_eq!(Brush::parse(text), Brush::default());
        }
        let b = Brush::parse("annotation_color = '#E56600'\nannotation_line_width = 9");
        assert_eq!((b.rgb(), b.width()), (0xf44933, 9));
        let b = Brush::parse("annotation_color = '#1c67ed'\nannotation_line_width = -1");
        assert_eq!((b.rgb(), b.width()), (0x1c67ed, 2));
        assert!(b.update("[annotation_color]\ncustom = true").is_err());
        let updated = b
            .update("annotation_line_width = 'bad' # px\n[hotkeys]\nannotation_color = 'other'")
            .unwrap();
        assert_eq!(Brush::parse(&updated), b);
        assert!(updated.ends_with("2 # px\n[hotkeys]\nannotation_color = 'other'"));
    }

    #[test]
    fn saving_brush_preserves_explicit_win_alt_s() {
        let input = "[hotkeys]\r\ncapture_region = \"Win+Alt+S\" # keep\r\n";
        let saved = Brush::default().update(input).unwrap();
        assert!(saved.ends_with(input));
        assert_eq!(
            crate::parse(&saved),
            Some(crate::Hotkey {
                modifiers: 9,
                vk: 83
            })
        );
    }

    #[test]
    fn settings_file_round_trip_preserves_hotkey_and_comments() {
        let path = std::env::current_exe()
            .unwrap()
            .with_file_name(format!("brush-{}.toml", std::process::id()));
        let hotkey = "[hotkeys]\r\ncapture_region = 'Ctrl+F14' # custom\r\n";
        let input = format!("\u{feff}# 設定\r\n{hotkey}");
        fs::File::create_new(&path)
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let mut brush = Brush::default();
        for rgb in COLORS {
            brush.select_color(rgb);
            for _ in WIDTHS {
                brush.next_width();
                brush.save(&path).unwrap();
                let saved = fs::read_to_string(&path).unwrap();
                assert_eq!(Brush::parse(&saved), brush);
                assert_eq!(crate::parse(&saved), crate::parse(hotkey));
                assert!(saved.starts_with('\u{feff}'));
                assert!(saved.ends_with(&input[3..]));
            }
        }
        assert_eq!(brush.width(), Brush::default().width());
        fs::write(&path, "[broken").unwrap();
        assert!(brush.save(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[broken");
        fs::remove_file(path).unwrap();
    }
}
