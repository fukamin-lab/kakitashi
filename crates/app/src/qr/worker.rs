// SPDX-License-Identifier: Apache-2.0
//! A detector call can outlive the three-second budget indefinitely. Isolate
//! the decoder in a disposable copy of this GUI binary. Only anonymous pipes
//! carry pixels and payloads. Neither goes in arguments, files or diagnostics.
use super::{LIMIT, Payload, Plane, Point, Rect, Results, decode};
use std::{
    io::{self, Read, Write},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::Instant,
};

pub const ARG: &str = "--qr-worker";
const MAX_PIXELS: usize = 128 * 1024 * 1024;
const MAX_CODES: usize = 4096;
const MAX_TEXT: usize = 32 * 1024;
fn int(r: &mut impl Read) -> io::Result<i32> {
    let mut buf = [0; 4];
    r.read_exact(&mut buf)?;
    Ok(i32::from_le_bytes(buf))
}
fn count(r: &mut impl Read, max: usize) -> io::Result<usize> {
    let n = int(r)? as usize;
    if n > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(n)
}
fn rect(r: &mut impl Read) -> io::Result<Rect> {
    let area = Rect {
        x: int(r)?,
        y: int(r)?,
        w: int(r)?,
        h: int(r)?,
    };
    if ![area.x, area.y, area.w, area.h]
        .into_iter()
        .all(|v| (0..=1_000_000).contains(&v))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(area)
}
fn send_rect(w: &mut impl Write, r: Rect) -> io::Result<()> {
    for n in [r.x, r.y, r.w, r.h] {
        w.write_all(&n.to_le_bytes())?;
    }
    Ok(())
}
fn request(w: &mut impl Write, planes: &[Plane], region: Option<Rect>) -> io::Result<()> {
    send_rect(w, region.unwrap_or_default())?;
    w.write_all(&(planes.len() as i32).to_le_bytes())?;
    for p in planes {
        send_rect(w, p.bounds)?;
        w.write_all(&p.pixels)?;
    }
    w.flush()
}
fn respond(w: &mut impl Write, results: Results) -> io::Result<()> {
    w.write_all(&i32::from(results.unreadable).to_le_bytes())?;
    w.write_all(&(results.codes.len() as i32).to_le_bytes())?;
    for code in results.codes {
        w.write_all(&code.center.0.to_le_bytes())?;
        w.write_all(&code.center.1.to_le_bytes())?;
        let n = match &code.data {
            Payload::Text(s) => s.len() as i32,
            Payload::Empty => 0,
            Payload::Binary(n) => -(*n as i32),
        };
        w.write_all(&n.to_le_bytes())?;
        if let Payload::Text(s) = code.data {
            w.write_all(s.as_bytes())?;
        }
    }
    w.flush()
}
fn response(r: &mut impl Read) -> io::Result<Results> {
    let unreadable = count(r, 1)? != 0;
    let mut codes = vec![];
    for _ in 0..count(r, MAX_CODES)? {
        let center = Point(int(r)?, int(r)?);
        let n = int(r)?;
        if n.unsigned_abs() as usize > MAX_TEXT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let data = if n < 0 {
            Payload::Binary((-n) as usize)
        } else if n == 0 {
            Payload::Empty
        } else {
            let mut bytes = vec![0; n as usize];
            r.read_exact(&mut bytes)?;
            Payload::Text(String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?)
        };
        codes.push(decode::Code { center, data });
    }
    Ok(Results { codes, unreadable })
}

fn process(r: &mut impl Read, w: &mut impl Write) -> io::Result<()> {
    let start = Instant::now();
    let area = rect(r)?;
    let region = (area != Rect::default()).then_some(area);
    let mut planes = vec![];
    let mut budget = MAX_PIXELS;
    for _ in 0..count(r, 128)? {
        let bounds = rect(r)?;
        let n = bounds.w as usize * bounds.h as usize;
        budget = budget.checked_sub(n).ok_or(io::ErrorKind::InvalidData)?;
        let mut pixels = vec![0; n];
        r.read_exact(&mut pixels)?;
        planes.push(Plane { bounds, pixels });
    }
    let results = decode::read(&planes, region, || start.elapsed() >= LIMIT)
        .ok_or(io::ErrorKind::TimedOut)?;
    respond(w, results)
}
pub fn main() {
    let _ = std::panic::catch_unwind(|| process(&mut io::stdin().lock(), &mut io::stdout().lock()));
}

// Never hold this lock across process creation, blocking pipe I/O or wait.
// Cancellation can race creation, including before the child is installed.
#[derive(Default)]
pub(super) struct Slot(Mutex<(bool, Option<Child>)>);
impl Slot {
    pub fn cancel(&self) {
        let mut state = self.0.lock().unwrap();
        state.0 = true;
        if let Some(mut child) = state.1.take() {
            let _ = child.kill();
        }
    }
    pub fn run(&self, planes: &[Plane], region: Option<Rect>) -> io::Result<Results> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        {
            let mut state = self.0.lock().unwrap();
            if state.0 {
                let _ = child.kill();
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.1 = Some(child);
        }
        request(&mut input, planes, region)?;
        drop(input);
        let result = response(&mut io::BufReader::new(output))?;
        // A complete reply is the last thing the child writes. Let it exit
        // normally. Keep cancellation available until the last byte arrived.
        self.0.lock().unwrap().1.take();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn payload_roundtrip_including_empty_and_binary() {
        let mut out = vec![];
        let codes = [
            Payload::Text("日本\n語".into()),
            Payload::Empty,
            Payload::Binary(45),
        ]
        .into_iter()
        .map(|data| decode::Code {
            center: Point(456, 123),
            data,
        })
        .collect();
        respond(
            &mut out,
            Results {
                codes,
                unreadable: true,
            },
        )
        .unwrap();
        let result = response(&mut out.as_slice()).unwrap();
        assert!(result.unreadable && result.codes[0].data == Payload::Text("日本\n語".into()));
        assert!(
            result.codes[1].data == Payload::Empty && result.codes[2].data == Payload::Binary(45)
        );
        assert!(response(&mut &out[..out.len() - 1]).is_err());
    }
    #[test]
    fn roundtrip_blank_crop() {
        let bounds = Rect {
            x: 40,
            y: 45,
            w: 80,
            h: 80,
        };
        let mut input = vec![];
        request(
            &mut input,
            &[Plane {
                bounds,
                pixels: vec![255; 6400],
            }],
            Some(bounds),
        )
        .unwrap();
        let mut output = vec![];
        process(&mut input.as_slice(), &mut output).unwrap();
        assert!(response(&mut output.as_slice()).unwrap().codes.is_empty());
    }
}
