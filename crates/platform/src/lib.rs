// SPDX-License-Identifier: Apache-2.0

pub mod clipboard;
pub mod gfx;
pub mod host;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub mod image;
