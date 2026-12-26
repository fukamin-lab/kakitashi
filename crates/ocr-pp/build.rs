#[path = "../../xtask/src/sha256.rs"]
mod sha256;
use std::{fs, process::Command};

fn main() {
    let spec = include_str!("pack.txt");
    let lock = include_str!("../../Cargo.lock");
    let rust = Command::new(std::env::var_os("RUSTC").unwrap())
        .arg("--version")
        .output()
        .unwrap();
    let rust = String::from_utf8(rust.stdout).unwrap();
    let mut crates = 0;
    println!("cargo:rerun-if-changed=src");
    for line in spec.lines() {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["rust", v] => assert_eq!(rust.split_whitespace().nth(1), Some(*v)),
            ["source", path, hash] => {
                let p = format!("../../{path}");
                println!("cargo:rerun-if-changed={p}");
                assert_eq!(
                    sha256::hex(&fs::read(&p).unwrap()),
                    *hash,
                    "refresh pack.txt for {path}"
                );
            }
            ["crate", n, v, hash] => {
                crates += 1;
                assert!(
                    lock.split("[[package]]").any(|s| s
                        .contains(&format!("name = \"{n}\"\nversion = \"{v}\""))
                        && s.contains(&format!("checksum = \"{hash}\""))),
                    "unapproved {n}"
                );
            }
            ["model", ..] => (),
            _ => panic!("invalid pack line"),
        }
    }
    assert_eq!(crates, 19);
    for f in fs::read_dir("src").unwrap() {
        let f = f.unwrap().file_name();
        assert!(spec.contains(&format!(
            "source crates/ocr-pp/src/{} ",
            f.to_str().unwrap()
        )));
    }
    println!(
        "cargo:rustc-env=PACK_ID={}",
        &sha256::hex(spec.as_bytes())[..12]
    );
}
