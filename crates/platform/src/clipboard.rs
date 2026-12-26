// SPDX-License-Identifier: Apache-2.0

use super::{gfx::Surface, wide};
use std::ptr::copy_nonoverlapping;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{DataExchange::*, Memory::*},
};

fn dib(w: i32, h: i32, data: &[u8], v5: bool) -> Option<Vec<u8>> {
    let header = if v5 { 124 } else { 40 };
    let mut out = Vec::new();
    out.try_reserve_exact(header + data.len()).ok()?;
    out.resize(header, 0);
    let mut field =
        |offset: usize, value: u32| out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    field(0, header as u32);
    field(4, w as _);
    field(8, h as _);
    field(12, 1 | (32 << 16));
    field(20, data.len() as _);
    if v5 {
        field(16, 3); // BI_BITFIELDS
        field(40, 0xff0000);
        field(44, 0xff00);
        field(48, 0xff);
        field(52, 0xff000000);
        field(56, 0x73524742); // LCS_sRGB
        field(108, 4); // LCS_GM_IMAGES
    }
    for row in data.chunks_exact(w as usize * 4).rev() {
        out.extend_from_slice(row)
    }
    Some(out)
}
fn encode(w: i32, h: i32, mut data: Vec<u8>) -> Option<Vec<u8>> {
    for px in data.as_chunks_mut::<4>().0 {
        px.swap(0, 2)
    }
    let mut out = vec![];
    let mut e = png::Encoder::new(&mut out, w as _, h as _);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Fast);
    let mut writer = e.write_header().ok()?;
    writer.write_image_data(&data).ok()?;
    writer.finish().ok()?;
    Some(out)
}

struct Block(u32, HGLOBAL);
impl Block {
    fn new(id: u32, bytes: &[u8]) -> Option<Self> {
        if id == 0 {
            return None;
        }
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if mem.is_null() {
                return None;
            }
            let block = Self(id, mem);
            let ptr = GlobalLock(mem);
            if ptr.is_null() {
                return None;
            }
            copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
            GlobalUnlock(mem);
            Some(block)
        }
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        unsafe {
            GlobalFree(self.1);
        }
    }
}

pub struct Clipboard(Vec<Block>);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteFailure {
    InvalidOwner,
    EmptyFailed,
    WriteCleared,
    WritePartial,
    CloseFailed,
}
pub enum Attempt {
    Done,
    Busy(Clipboard),
    Failed(WriteFailure),
}

// All formats are prepared before opening. Never read or stash the user's clipboard.
// A successful transfer passes ownership to Windows, even if a later format fails.
fn write_open<T>(
    blocks: impl IntoIterator<Item = T>,
    mut empty: impl FnMut() -> bool,
    mut transfer: impl FnMut(T) -> bool,
    mut close: impl FnMut() -> bool,
) -> Result<(), WriteFailure> {
    let result = if !empty() {
        Err(WriteFailure::EmptyFailed)
    } else if !blocks.into_iter().all(&mut transfer) {
        // While still holding the clipboard, remove any formats already published.
        Err(if empty() {
            WriteFailure::WriteCleared
        } else {
            WriteFailure::WritePartial
        })
    } else {
        Ok(())
    };
    if !close() {
        // Best effort to release the open clipboard. Do not empty it after closing.
        close();
        return result.and(Err(WriteFailure::CloseFailed));
    }
    result
}
fn file_drop(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::os::windows::ffi::OsStrExt;
    if !path.is_absolute() {
        return None;
    }
    let mut data = vec![0u8; 20]; // DROPFILES, pFiles=20 and fWide=TRUE
    data[0] = 20;
    data[16] = 1;
    for unit in path.as_os_str().encode_wide() {
        if unit == 0 {
            return None;
        }
        data.extend(unit.to_le_bytes());
    }
    data.extend([0; 4]);
    Some(data)
}
#[test]
fn drop_file_is_a_double_terminated_utf16_list() {
    let data = file_drop(std::path::Path::new(r"C:\ビデオ\movie.mp4")).unwrap();
    assert_eq!(data[0], 20);
    assert_eq!(data[16], 1);
    assert_eq!(&data[data.len() - 4..], &[0; 4]);
    assert!(file_drop(std::path::Path::new("relative.mp4")).is_none());
}
impl Clipboard {
    pub fn file(path: &std::path::Path) -> Option<Self> {
        let bytes = file_drop(path)?;
        let id = unsafe { RegisterClipboardFormatW(wide("CanUploadToCloudClipboard").as_ptr()) };
        Some(Self(vec![
            Block::new(id, &0u32.to_le_bytes())?,
            Block::new(15, &bytes)?,
        ]))
    }
    pub fn text(text: &str) -> Option<Self> {
        if text.is_empty() || text.contains('\0') {
            return None;
        }
        let bytes: Vec<_> = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
        let id = unsafe { RegisterClipboardFormatW(wide("CanUploadToCloudClipboard").as_ptr()) };
        Some(Self(vec![
            Block::new(id, &0u32.to_le_bytes())?,
            Block::new(13, &bytes)?,
        ])) // CF_UNICODETEXT
    }
    /// Preserve the original PNG. Only sequential publication opts out of Win+V.
    pub fn sequential(bytes: &[u8]) -> Option<Self> {
        let image = crate::image::Image::decode(bytes)?;
        let (w, h) = (image.w, image.h);
        let format = |name: &str| unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
        Some(Self(vec![
            Block::new(format("CanUploadToCloudClipboard"), &0u32.to_le_bytes())?,
            Block::new(format("CanIncludeInClipboardHistory"), &0u32.to_le_bytes())?,
            Block::new(format("PNG"), bytes)?,
            Block::new(17, &dib(w, h, &image.pixels, true)?)?,
            Block::new(8, &dib(w, h, &image.pixels, false)?)?,
        ]))
    }
    pub fn prepare(surface: &Surface) -> Option<Self> {
        Self::image(surface).map(|p| p.0)
    }
    pub fn image(surface: &Surface) -> Option<(Self, Vec<u8>)> {
        let (w, h) = surface.size();
        let data = surface.try_pixels()?;
        let format = |name: &str| unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
        // Only request cloud exclusion. Actual cross-device synchronization
        // behavior remains unverified (D15). Leave local history policy alone.
        let exclude = Block::new(format("CanUploadToCloudClipboard"), &0u32.to_le_bytes())?;
        let v5 = Block::new(17, &dib(w, h, &data, true)?)?;
        let legacy = Block::new(8, &dib(w, h, &data, false)?)?;
        let bytes = encode(w, h, data)?;
        let png = Block::new(format("PNG"), &bytes)?;
        Some((Self(vec![exclude, png, v5, legacy]), bytes))
    }
    /// # Safety
    /// owner is the live, hidden top-level window on the UI thread.
    pub unsafe fn publish(self, owner: HWND) -> Attempt {
        unsafe {
            if owner.is_null() {
                return Attempt::Failed(WriteFailure::InvalidOwner);
            }
            if OpenClipboard(owner) == 0 {
                return Attempt::Busy(self);
            }
            match write_open(
                self.0,
                || EmptyClipboard() != 0,
                |block| {
                    if SetClipboardData(block.0, block.1).is_null() {
                        return false;
                    }
                    std::mem::forget(block);
                    true
                },
                || CloseClipboard() != 0,
            ) {
                Ok(()) => Attempt::Done,
                Err(reason) => Attempt::Failed(reason),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_writes_are_cleared_before_closing_without_touching_the_desktop() {
        use std::cell::RefCell;
        for cleanup_ok in [true, false] {
            let calls = RefCell::new(Vec::new());
            let result = write_open(
                [1, 2, 3, 4],
                || {
                    let mut calls = calls.borrow_mut();
                    calls.push(0);
                    calls.len() == 1 || cleanup_ok
                },
                |format| {
                    calls.borrow_mut().push(format);
                    format != 3
                },
                || {
                    calls.borrow_mut().push(5);
                    true
                },
            );
            assert_eq!(*calls.borrow(), [0, 1, 2, 3, 0, 5]);
            assert_eq!(
                result,
                Err(if cleanup_ok {
                    WriteFailure::WriteCleared
                } else {
                    WriteFailure::WritePartial
                })
            );
        }
        let mut closes = 0;
        assert_eq!(
            write_open(
                [1],
                || false,
                |_| panic!(),
                || {
                    closes += 1;
                    true
                }
            ),
            Err(WriteFailure::EmptyFailed)
        );
        assert_eq!(closes, 1);
        assert_eq!(
            write_open(
                [1],
                || true,
                |_| true,
                || {
                    closes += 1;
                    false
                }
            ),
            Err(WriteFailure::CloseFailed)
        );
        assert_eq!(closes, 3);
        assert_eq!(write_open([1, 2], || true, |_| true, || true), Ok(()));
    }
    #[test]
    fn bottom_up_dib_and_png_channels() {
        let data = vec![3, 2, 1, 255, 6, 5, 4, 255];
        for (v5, size) in [(false, 40), (true, 124)] {
            let d = dib(1, 2, &data, v5).unwrap();
            assert_eq!(d[0] as usize, size);
            assert_eq!(&d[size..], &[6, 5, 4, 255, 3, 2, 1, 255]);
        }
        let png = encode(1, 2, data).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut out = [0; 8];
        reader.next_frame(&mut out).unwrap();
        assert_eq!(out, [1, 2, 3, 255, 4, 5, 6, 255]);
    }
}
