//! Offline measurements on synthetic Gray8 fixtures only.
use kakitashi_ocr_pp::{Engine, Error, Image};
use std::{fs, path::PathBuf};
fn main() -> Result<(), Error> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let dir = args.next().unwrap();
    let src = args.next().unwrap();
    let out = args.next().unwrap();
    fs::create_dir_all(&out)?;
    let e = Engine::new(
        fs::read(dir.join("det.onnx"))?,
        fs::read(dir.join("rec.onnx"))?,
        &fs::read_to_string(dir.join("rec.yml"))?,
    )?;
    let mut paths = fs::read_dir(src)?
        .map(|p| p.unwrap().path())
        .filter(|p| p.extension().is_some_and(|s| s == "gray"))
        .collect::<Vec<_>>();
    paths.sort();
    for path in paths {
        let to = out.join(path.file_name().unwrap()).with_extension("txt");
        let data = fs::read(&path)?;
        let w = u32::from_le_bytes(data[..4].try_into()?) as usize;
        let h = u32::from_le_bytes(data[4..8].try_into()?) as usize;
        assert_eq!(w * h, data.len() - 8);
        let now = std::time::Instant::now();
        let text = e.read(&Image {
            w,
            h,
            pixels: data[8..].to_vec(),
        })?;
        fs::write(&to, text)?;
        println!(
            "{} {}",
            path.file_stem().unwrap().to_string_lossy(),
            now.elapsed().as_millis()
        );
    }
    Ok(())
}
