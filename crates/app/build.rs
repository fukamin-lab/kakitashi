// SPDX-License-Identifier: Apache-2.0

use std::{env, fs, path::PathBuf, process::Command};

#[path = "../../xtask/src/release_notices.rs"]
mod release_notices;
#[path = "../../xtask/src/sha256.rs"]
mod sha256;

fn check_release_notices() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let watch = |name: &str| {
        let file = root.join(name);
        println!("cargo::rerun-if-changed={}", file.display());
        file
    };
    let text = fs::read_to_string(watch(release_notices::FILE)).map_err(|e| e.to_string())?;
    release_notices::verify(&text, |path| {
        fs::read(watch(path)).map_err(|e| format!("{path}: {e}"))
    })
}

// Cargo can run outside a Visual Studio developer shell, without rc.exe on PATH.
fn sdk_rc() -> Option<PathBuf> {
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .or_else(|| {
            Some(PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10"))
        })?;
    fs::read_dir(sdk.join("bin"))
        .ok()?
        .flatten()
        .filter_map(|dir| {
            let version = dir
                .file_name()
                .to_str()?
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            let rc = dir.path().join("x64/rc.exe");
            rc.is_file().then_some((version, rc))
        })
        .max()
        .map(|(_, rc)| rc)
}

fn main() {
    if env::var("PROFILE").as_deref() == Ok("release")
        && let Err(e) = check_release_notices()
    {
        panic!("THIRD-PARTY-NOTICES.txt: {e}. Run cargo xtask notices --set workspace");
    }
    // Local releases share a package version. Stamp the build, not the
    // installed file: copying the same exe must not trigger a handover.
    for path in ["..", "../../Cargo.toml", "../../Cargo.lock"] {
        println!("cargo::rerun-if-changed={path}");
    }
    let build = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    println!("cargo::rustc-env=KAKITASHI_BUILD={build}");
    println!("cargo::rerun-if-changed=app.rc");
    println!("cargo::rerun-if-changed=../../assets/kakitashi.ico");
    println!("cargo::rerun-if-env-changed=WindowsSdkDir");
    println!("cargo::rerun-if-env-changed=RC");
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(sdk_rc)
        .unwrap_or_else(|| "rc.exe".into());
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.res");
    let status = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("app.rc")
        .status()
        .unwrap_or_else(|e| panic!("Cannot run {} (Windows SDK): {e}", rc.display()));
    assert!(status.success(), "Failed to compile app.rc: {status}");
    println!("cargo::rustc-link-arg-bin=kakitashi={}", res.display());
}
