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
    let spec = include_bytes!("../ocr-pp/pack.txt");
    println!("cargo::rerun-if-changed=../ocr-pp/pack.txt");
    println!("cargo::rustc-env=PACK_ID={}", &sha256::hex(spec)[..12]);
    recording();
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
    println!("cargo::rerun-if-changed=app.manifest");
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

// Compile against the installed Windows SDK; no downloaded bindings or codecs.
fn recording() {
    println!("cargo::rerun-if-changed=record");
    let arm = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64");
    let native = env::var("HOST").unwrap().starts_with("aarch64");
    let (component, vcvars) = match (arm, native) {
        (true, true) => ("Microsoft.VisualStudio.Component.VC.Tools.ARM64", "vcvarsarm64.bat"),
        (true, false) => ("Microsoft.VisualStudio.Component.VC.Tools.ARM64", "vcvarsamd64_arm64.bat"),
        (false, _) => ("Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "vcvars64.bat"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let vswhere = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap())
        .join("Microsoft Visual Studio/Installer/vswhere.exe");
    let result = Command::new(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            component,
            "-property",
            "installationPath",
        ])
        .output()
        .expect("Visual Studio Build Tools");
    let vc = PathBuf::from(String::from_utf8_lossy(&result.stdout).trim())
        .join("VC/Auxiliary/Build").join(vcvars);
    assert!(vc.is_file(), "MSVC {component} required");
    let obj = out.join("record.obj");
    let status = Command::new("cmd.exe")
        .args(["/d", "/c", "record\\compile.cmd"])
        .env("KAKITASHI_VC", vc)
        .env("KAKITASHI_OBJ", &obj)
        .status()
        .unwrap();
    assert!(status.success(), "recording SDK compilation failed");
    println!("cargo::rustc-link-arg={}", obj.display());
    println!("cargo::rustc-link-lib=delayimp");
    for dll in ["mf", "mfplat", "mfreadwrite", "d3d11"] {
        println!("cargo::rustc-link-arg=/DELAYLOAD:{dll}.dll");
    }
}
