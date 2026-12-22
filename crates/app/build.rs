// SPDX-License-Identifier: Apache-2.0

use std::{env, fs, path::PathBuf, process::Command};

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
