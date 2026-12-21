// SPDX-License-Identifier: Apache-2.0

use super::{gfx::Surface, wide};
use std::ptr::copy_nonoverlapping;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{DataExchange::*, Memory::*},
};

fn dib(w: i32, h: i32, data: &[u8], v5: bool) -> Vec<u8> {
    let header = if v5 { 124 } else { 40 };
    let mut out = Vec::with_capacity(header + data.len());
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
    out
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
pub enum Attempt {
    Done,
    Busy(Clipboard),
    Failed,
}
impl Clipboard {
    pub fn prepare(surface: &Surface) -> Option<Self> {
        let (w, h) = surface.size();
        let data = surface.pixels();
        let format = |name: &str| unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
        // Only request cloud exclusion. Actual cross-device synchronization
        // behavior remains unverified (D15). Leave local history policy alone.
        let exclude = Block::new(format("CanUploadToCloudClipboard"), &0u32.to_le_bytes())?;
        let v5 = Block::new(17, &dib(w, h, &data, true))?;
        let legacy = Block::new(8, &dib(w, h, &data, false))?;
        let png = Block::new(format("PNG"), &encode(w, h, data)?)?;
        Some(Self(vec![exclude, png, v5, legacy]))
    }
    /// # Safety
    /// owner is the live, hidden top-level window on the UI thread.
    pub unsafe fn publish(self, owner: HWND) -> Attempt {
        unsafe {
            if owner.is_null() {
                return Attempt::Failed;
            }
            if OpenClipboard(owner) == 0 {
                return Attempt::Busy(self);
            }
            let mut ok = EmptyClipboard() != 0;
            if ok {
                for block in self.0 {
                    if SetClipboardData(block.0, block.1).is_null() {
                        EmptyClipboard();
                        ok = false;
                        break;
                    }
                    std::mem::forget(block); // the OS now owns the allocation
                }
            }
            if CloseClipboard() != 0 && ok {
                Attempt::Done
            } else {
                Attempt::Failed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bottom_up_dib_and_png_channels() {
        let data = vec![3, 2, 1, 255, 6, 5, 4, 255];
        for (v5, size) in [(false, 40), (true, 124)] {
            let d = dib(1, 2, &data, v5);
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
