// SPDX-License-Identifier: Apache-2.0
//! Minimal WinRT ABI for the disposable OCR process. See provenance/manual/ocr.md.
//! Every object and string returned through an out parameter owns one reference.
use super::{
    Error,
    prep::{self, Line},
};
use std::{
    ffi::c_void,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::core::GUID;
type Ptr = *mut c_void;
type Result<T> = std::result::Result<T, Error>;
#[link(name = "runtimeobject")]
unsafe extern "system" {
    fn RoInitialize(mode: u32) -> i32;
    fn RoUninitialize();
    fn RoGetActivationFactory(name: Ptr, iid: *const GUID, out: *mut Ptr) -> i32;
    fn RoActivateInstance(name: Ptr, out: *mut Ptr) -> i32;
    fn WindowsCreateString(src: *const u16, len: u32, out: *mut Ptr) -> i32;
    fn WindowsDeleteString(s: Ptr) -> i32;
    fn WindowsGetStringRawBuffer(s: Ptr, n: *mut u32) -> *const u16;
}
fn check(hr: i32) -> Result<()> {
    if hr < 0 { Err(Error::Failed) } else { Ok(()) }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
struct StringRef(Ptr);
impl StringRef {
    fn new(s: &str) -> Result<Self> {
        let v: Vec<_> = s.encode_utf16().collect();
        let mut out = null_mut();
        unsafe {
            check(WindowsCreateString(v.as_ptr(), v.len() as u32, &mut out))?;
        }
        Ok(Self(out))
    }
    fn text(&self) -> String {
        let mut n = 0;
        unsafe {
            let p = WindowsGetStringRawBuffer(self.0, &mut n);
            if n == 0 {
                return String::new();
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n as usize))
        }
    }
}
impl Drop for StringRef {
    fn drop(&mut self) {
        unsafe {
            WindowsDeleteString(self.0);
        }
    }
}
struct Object(Ptr);
// The six leading slots are IUnknown + IInspectable. Call sites supply
// the method index and the precise ABI types for that interface.
macro_rules! call{
    ($obj:expr,$slot:expr,$($arg:expr => $ty:ty),*)=>{{
        let p=$obj.0;
        let table=*p.cast::<*const Ptr>();
        let f:unsafe extern "system" fn(Ptr,$($ty),*)->i32=std::mem::transmute(*table.add($slot));
        check(f(p,$($arg),*))
    }}
}
impl Object {
    fn take(p: Ptr) -> Result<Self> {
        if p.is_null() {
            Err(Error::Failed)
        } else {
            Ok(Self(p))
        }
    }
    fn factory(name: &str, id: u128) -> Result<Self> {
        let mut p = null_mut();
        unsafe {
            check(RoGetActivationFactory(
                StringRef::new(name)?.0,
                &GUID::from_u128(id),
                &mut p,
            ))?;
        }
        Self::take(p)
    }
    unsafe fn get(&self, index: usize) -> Result<Self> {
        let mut p = null_mut();
        unsafe {
            call!(self,index,&mut p=>*mut Ptr)?;
        }
        Self::take(p)
    }
    unsafe fn number(&self, index: usize) -> Result<u32> {
        let mut v = 0;
        unsafe {
            call!(self,index,&mut v=>*mut u32)?;
        }
        Ok(v)
    }
    // IVectorView of interface pointers.
    unsafe fn items(&self) -> Result<impl Iterator<Item = Result<Self>> + '_> {
        let n = unsafe { self.number(7)? };
        Ok((0..n).map(|i| {
            let mut p = null_mut();
            unsafe {
                call!(self,6,i=>u32,&mut p=>*mut Ptr)?;
            }
            Self::take(p)
        }))
    }
}
impl Drop for Object {
    fn drop(&mut self) {
        unsafe {
            let table = *self.0.cast::<*const Ptr>();
            let release: unsafe extern "system" fn(Ptr) -> u32 = std::mem::transmute(*table.add(2));
            release(self.0);
        }
    }
}
fn bitmap(a: &[u8], w: usize, h: usize) -> Result<Object> {
    let mut p = null_mut();
    unsafe {
        check(RoActivateInstance(
            StringRef::new("Windows.Storage.Streams.DataWriter")?.0,
            &mut p,
        ))?;
        let writer = Object::take(p)?;
        call!(writer,12,a.len() as u32=>u32,a.as_ptr()=>*const u8)?;
        let buffer = writer.get(31)?; // IDataWriter.DetachBuffer
        let factory = Object::factory(
            "Windows.Graphics.Imaging.SoftwareBitmap",
            0xdf0385db_672f_4a9d_806e_c2442f343e86,
        )?;
        call!(factory,9,buffer.0=>Ptr,62=>i32,w as i32=>i32,h as i32=>i32,&mut p=>*mut Ptr)?;
    }
    Object::take(p)
}
fn engine() -> Result<(Object, usize)> {
    let factory = Object::factory(
        "Windows.Media.Ocr.OcrEngine",
        0x5bffa85a_3384_3540_9940_699120d428a8,
    )?;
    let language = Object::factory(
        "Windows.Globalization.Language",
        0x9b0252ac_0c27_44f8_b792_9793fb66c63e,
    )?;
    let mut p = null_mut();
    unsafe {
        let max = factory.number(6)?.min(9800) as usize;
        call!(language,6,StringRef::new("ja")?.0=>Ptr,&mut p=>*mut Ptr)?;
        let ja = Object::take(p)?;
        call!(factory,9,ja.0=>Ptr,&mut p=>*mut Ptr)?;
        if p.is_null() {
            call!(factory,10,&mut p=>*mut Ptr)?;
        }
        resolve(p, max)
    }
}
fn recognize(
    engine: &Object,
    image: &Object,
    deadline: Instant,
    offset: usize,
) -> Result<Vec<Line>> {
    let mut p = null_mut();
    let mut lines = vec![];
    unsafe {
        call!(engine,6,image.0=>Ptr,&mut p=>*mut Ptr)?;
        let operation = Object::take(p)?;
        let info = GUID::from_u128(0x00000036_0000_0000_c000_000000000046);
        call!(operation,0,&info=>*const GUID,&mut p=>*mut Ptr)?;
        let state = Object::take(p)?;
        while state.number(7)? == 0 {
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let result = operation.get(8)?; // IAsyncOperation.GetResults
        for line in result.get(6)?.items()? {
            let mut row = Line::default();
            for word in line?.get(6)?.items()? {
                let word = word?;
                let mut rect = [0f32; 4];
                call!(word,6,&mut rect=>*mut [f32;4])?;
                call!(word,7,&mut p=>*mut Ptr)?;
                let s = StringRef(p).text();
                row.push(rect[0], rect[1] + offset as f32, rect[2], rect[3], &s);
            }
            if !row.text.is_empty() {
                lines.push(row);
            }
        }
    }
    Ok(lines)
}
pub(super) fn read(gray: &[u8], w: usize, h: usize, deadline: Instant) -> Result<String> {
    unsafe {
        check(RoInitialize(1))?;
    }
    let _apt = Apartment;
    if Instant::now() >= deadline {
        return Err(Error::Timeout);
    }
    let (engine, max) = engine()?;
    let mut lines = vec![];
    for (y, end, lo, hi) in prep::tiles(h) {
        let src = &gray[y * w..end * w];
        let size = w.max(end - y) + 2 * prep::PAD;
        let scale = if size * 2 <= max { 2 } else { 1 };
        let (a, width, height) = if size > max {
            let span = max
                .checked_sub(2 * prep::PAD)
                .filter(|n| *n > 0)
                .ok_or(Error::Failed)?;
            let dim = size - 2 * prep::PAD;
            let nw = (w * span / dim).max(1);
            let nh = ((end - y) * span / dim).max(1);
            let mut tmp = Vec::with_capacity(nw * nh);
            for j in 0..nh {
                for i in 0..nw {
                    tmp.push(src[(j * (end - y) / nh) * w + i * w / nw]);
                }
            }
            prep::resize(&tmp, nw, nh, 1, false)
        } else {
            prep::resize(src, w, end - y, scale, false)
        };
        let image = bitmap(&a, width, height)?;
        let ratio = (height - 2 * prep::PAD * scale) as f32 / (end - y) as f32;
        for mut row in recognize(&engine, &image, deadline, 0)? {
            row.y = (row.y - (prep::PAD * scale) as f32) / ratio + y as f32;
            row.height /= ratio;
            row.x /= ratio;
            let center = row.y + row.height / 2.;
            if (lo == 0 || center >= lo as f32) && (hi == h || center < hi as f32) {
                lines.push(row);
            }
        }
    }
    Ok(prep::arrange(lines))
}
fn resolve(p: Ptr, max: usize) -> Result<(Object, usize)> {
    if p.is_null() {
        return Err(Error::Language);
    }
    Ok((Object(p), max))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_factories_returned_no_engine() {
        assert!(matches!(resolve(null_mut(), 10000), Err(Error::Language)));
    }
    #[test]
    fn expired_job_never_delivers_partial_text() {
        assert_eq!(read(&[255; 64], 8, 8, Instant::now()), Err(Error::Timeout));
    }
}
