// SPDX-License-Identifier: Apache-2.0
//! Kakitashi のローカル検査スクリプト（PLAN-v2 3.1「G3 の前に許すもの」、5.4、5.5）。依存を持たない。
//!
//! 使い方（kakitashi/ で）:
//!   cargo xtask notices --set <spikes|main|workspace>        第三者表示を生成する
//!   cargo xtask check-notices --set <spikes|main|workspace>  鮮度を検査する
//!   cargo xtask check-supplements                  追補ファイルと台帳の `supplement:` が1対1か
//!   cargo xtask check-assets                       リポジトリへの資産の持ち込み走査（5.5-1）
//!   cargo xtask check --set <spikes|main|workspace>          上の検査をまとめて行う
//!
//! workspace は配布用。spikes と main は従来の候補集合専用。

mod sha256;
#[cfg(test)]
mod release_notices;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const SUPPLEMENT_DIR: &str = "provenance/notices-supplement";
const LEDGER: &str = "provenance/ledger.toml";
const ALLOWLIST: &str = "assets/allowlist.toml";
const ASSET_EXT: &[&str] = &["ttf", "otf", "ttc", "woff", "woff2", "ico", "cur", "svg", "png", "jpg", "jpeg", "bmp", "gif", "webp"];

fn parse_list(v: &str) -> Vec<String> {
    let v = v.split("  #").next().unwrap_or(v);
    v.trim().trim_start_matches('[').trim_end_matches(']').split(',').map(unquote).filter(|s| !s.is_empty()).collect()
}

/// 台帳から読む最小限の項目（行単位で読む。build_ledger.py が1行1キーで書く前提）。
#[derive(Default, Debug, Clone)]
struct Entry {
    kind: String,
    name: String,
    version: String,
    notice: String,
    targets: String,
    sets: Vec<String>,
    target_sets: Option<Vec<String>>,
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    let v = v.split("  #").next().unwrap_or(v).trim();
    v.trim_matches('"').to_string()
}

fn read_ledger(root: &Path) -> Result<Vec<Entry>, String> {
    let text = fs::read_to_string(root.join(LEDGER)).map_err(|e| format!("{LEDGER} を読めない: {e}"))?;
    let mut out = Vec::new();
    let mut cur: Option<Entry> = None;
    for line in text.lines() {
        let l = line.trim();
        if l == "[[entry]]" {
            if let Some(e) = cur.take() {
                out.push(e);
            }
            cur = Some(Entry::default());
            continue;
        }
        let Some(e) = cur.as_mut() else { continue };
        let Some((k, v)) = l.split_once(" = ") else { continue };
        match k {
            "kind" => e.kind = unquote(v),
            "name" => e.name = unquote(v),
            "version" => e.version = unquote(v),
            "notice" => e.notice = unquote(v),
            "targets" => e.targets = unquote(v),
            "target_sets" => e.target_sets = Some(parse_list(v)),
            "sets" => {
                e.sets = v
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(unquote)
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            _ => {}
        }
    }
    if let Some(e) = cur.take() {
        out.push(e);
    }
    Ok(out)
}

/// `notice` の値から追補ファイル名を取り出す（`supplement:<f>` または `cargo-about+supplement:<f>`）。
fn supplement_of(notice: &str) -> Option<&str> {
    notice.split_once("supplement:").map(|(_, f)| f.trim())
}

/// その候補集合の表示に載せる追補ファイル（名前順）。
fn supplements_for_set(entries: &[Entry], set: &str) -> BTreeSet<String> {
    entries
        .iter()
        .filter(|e| e.targets == "yes" && e.target_sets.as_ref().unwrap_or(&e.sets).iter().any(|s| s == set))
        .filter_map(|e| supplement_of(&e.notice).map(str::to_string))
        .collect()
}

fn read_bytes(p: &Path) -> Result<Vec<u8>, String> {
    fs::read(p).map_err(|e| format!("{} を読めない: {e}", p.display()))
}

struct Freshness {
    lock_sha: String,
    supplements: Vec<(String, String)>,
    supplements_sha: String,
}

fn freshness(root: &Path, set: &str, entries: &[Entry]) -> Result<Freshness, String> {
    let lock = root.join("provenance/candidates").join(set).join("Cargo.lock");
    let lock_sha = sha256::hex(&read_bytes(&lock)?);
    let mut supplements = Vec::new();
    let mut listing = String::new();
    for name in supplements_for_set(entries, set) {
        let sha = sha256::hex(&read_bytes(&root.join(SUPPLEMENT_DIR).join(&name))?);
        listing.push_str(&format!("{sha}  {name}\n"));
        supplements.push((name, sha));
    }
    let supplements_sha = sha256::hex(listing.as_bytes());
    Ok(Freshness { lock_sha, supplements, supplements_sha })
}

fn notices_path(root: &Path, set: &str) -> PathBuf {
    root.join("provenance/candidates").join(set).join("THIRD-PARTY-NOTICES.txt")
}

fn cmd_notices(root: &Path, set: &str) -> Result<(), String> {
    if set == "workspace" {
        return workspace_notices(root, false);
    }
    let entries = read_ledger(root)?;
    let f = freshness(root, set, &entries)?;
    let about_path = root.join("provenance/candidates").join(set).join("about-output.txt");
    let about = read_bytes(&about_path)?;
    let about_sha = sha256::hex(&about);
    let mut out = String::new();
    out.push_str("# Kakitashi THIRD-PARTY NOTICES（`cargo xtask notices` で生成。手で編集しない）\n");
    out.push_str(&format!("# set: {set}\n"));
    out.push_str("# target: x86_64-pc-windows-msvc\n");
    out.push_str(&format!("# cargo-lock-sha256: {}\n", f.lock_sha));
    out.push_str(&format!("# supplements-sha256: {}\n", f.supplements_sha));
    out.push_str(&format!("# about-output-sha256: {about_sha}\n"));
    out.push_str("# supplements:\n");
    for (n, s) in &f.supplements {
        out.push_str(&format!("#   {s}  {n}\n"));
    }
    out.push_str("#\n# 自作分は Apache-2.0。この成果物には第三者のソフトウェアが含まれ、それぞれのライセンスに従う。\n");
    out.push_str("\n######## Part 1: cargo about generate の出力 ########\n");
    out.push_str(&String::from_utf8_lossy(&about).replace("\r\n", "\n"));
    out.push_str("\n######## Part 2: 追補（provenance/notices-supplement/） ########\n");
    for (n, _) in &f.supplements {
        let t = fs::read_to_string(root.join(SUPPLEMENT_DIR).join(n)).map_err(|e| format!("{n}: {e}"))?;
        out.push_str(&format!("\n================================================================================\n[supplement] {n}\n--------------------------------------------------------------------------------\n"));
        out.push_str(&t.replace("\r\n", "\n"));
    }
    let dst = notices_path(root, set);
    fs::write(&dst, out).map_err(|e| format!("{} に書けない: {e}", dst.display()))?;
    println!("notices: {} を書いた（追補 {} 件）", dst.display(), f.supplements.len());
    Ok(())
}

fn header_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().take(64).find_map(|l| l.strip_prefix(&format!("# {key}: ")))
}

fn workspace_notices(root: &Path, check: bool) -> Result<(), String> {
    let mut tool = std::process::Command::new("python");
    tool.current_dir(root)
        .args(["-I", "-B", "-X", "utf8", "provenance/tools/workspace_notices.py"]);
    if check {
        tool.arg("--check");
    }
    let status = tool.status().map_err(|e| format!("Python 3.11+ が必要です: {e}"))?;
    if !status.success() {
        return Err(format!("配布用の第三者表示の{}に失敗", if check { "検査" } else { "生成" }));
    }
    Ok(())
}

fn cmd_check_notices(root: &Path, set: &str) -> Result<(), String> {
    if set == "workspace" {
        return workspace_notices(root, true);
    }
    let entries = read_ledger(root)?;
    let f = freshness(root, set, &entries)?;
    let path = notices_path(root, set);
    let text = fs::read_to_string(&path).map_err(|e| format!("{} を読めない（先に notices を実行）: {e}", path.display()))?;
    let mut errs = Vec::new();
    if header_value(&text, "cargo-lock-sha256") != Some(f.lock_sha.as_str()) {
        errs.push(format!("Cargo.lock が生成時と違う（現在 {}）", f.lock_sha));
    }
    if header_value(&text, "supplements-sha256") != Some(f.supplements_sha.as_str()) {
        errs.push(format!("追補一覧が生成時と違う（現在 {}）", f.supplements_sha));
    }
    let about = read_bytes(&root.join("provenance/candidates").join(set).join("about-output.txt"))?;
    if header_value(&text, "about-output-sha256") != Some(sha256::hex(&about).as_str()) {
        errs.push("cargo about の出力が生成時と違う".to_string());
    }
    if errs.is_empty() {
        println!("check-notices[{set}]: ok（鮮度一致）");
        Ok(())
    } else {
        Err(format!("check-notices[{set}]: 古い第三者表示: {}", errs.join("; ")))
    }
}

fn cmd_check_supplements(root: &Path) -> Result<(), String> {
    let entries = read_ledger(root)?;
    let mut referenced: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for e in &entries {
        if let Some(f) = supplement_of(&e.notice) {
            referenced.entry(f.to_string()).or_default().push(format!("{} {} ({})", e.name, e.version, e.kind));
        }
    }
    let mut on_disk = BTreeSet::new();
    for d in fs::read_dir(root.join(SUPPLEMENT_DIR)).map_err(|e| format!("{SUPPLEMENT_DIR}: {e}"))? {
        let d = d.map_err(|e| e.to_string())?;
        if d.file_type().map(|t| t.is_file()).unwrap_or(false) {
            on_disk.insert(d.file_name().to_string_lossy().to_string());
        }
    }
    let mut errs = Vec::new();
    for f in referenced.keys() {
        if !on_disk.contains(f) {
            errs.push(format!("台帳が参照する追補ファイルが無い: {f}"));
        }
    }
    for f in &on_disk {
        if !referenced.contains_key(f) {
            errs.push(format!("台帳に対応の無い追補ファイル: {f}"));
        }
    }
    for (f, who) in &referenced {
        if who.len() > 1 {
            errs.push(format!("1つの追補ファイルを複数の台帳項目が参照している: {f} ← {}", who.join(", ")));
        }
    }
    if errs.is_empty() {
        println!("check-supplements: ok（{} 件が1対1）", on_disk.len());
        Ok(())
    } else {
        Err(errs.join("\n"))
    }
}

fn read_allowlist(root: &Path) -> BTreeMap<String, String> {
    // [[asset]] path = "..." / sha256 = "..." の組を行単位で読む。
    let mut out = BTreeMap::new();
    let Ok(text) = fs::read_to_string(root.join(ALLOWLIST)) else { return out };
    let mut path: Option<String> = None;
    for l in text.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("path = ") {
            path = Some(unquote(v));
        } else if let Some(v) = l.strip_prefix("sha256 = ")
            && let Some(p) = path.take()
        {
            out.insert(p, unquote(v));
        }
    }
    out
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for d in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let d = d.map_err(|e| e.to_string())?;
        let p = d.path();
        let name = d.file_name().to_string_lossy().to_string();
        if d.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            if name == ".git" || name == "target" {
                continue;
            }
            walk(&p, root, out)?;
        } else {
            out.push(p.strip_prefix(root).unwrap_or(&p).to_path_buf());
        }
    }
    Ok(())
}

fn cmd_check_assets(root: &Path) -> Result<(), String> {
    let allow = read_allowlist(root);
    let mut files = Vec::new();
    walk(root, root, &mut files)?;
    let mut errs = Vec::new();
    let mut allowed = 0;
    for rel in files {
        let ext = rel.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if !ASSET_EXT.contains(&ext.as_str()) {
            continue;
        }
        let key = rel.to_string_lossy().replace('\\', "/");
        let sha = sha256::hex(&read_bytes(&root.join(&rel))?);
        match allow.get(&key) {
            Some(s) if *s == sha => allowed += 1,
            Some(_) => errs.push(format!("許可一覧と SHA-256 が違う: {key}")),
            None => errs.push(format!("許可一覧に無い資産ファイル: {key}")),
        }
    }
    if errs.is_empty() {
        println!("check-assets: ok（許可一覧に載った資産 {allowed} 件、ほかは無し）");
        Ok(())
    } else {
        Err(errs.join("\n"))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default();
    let set = args.iter().position(|a| a == "--set").and_then(|i| args.get(i + 1)).cloned();
    let need_set = || set.clone().filter(|s| matches!(s.as_str(), "spikes" | "main" | "workspace"))
        .ok_or_else(|| "--set <spikes|main|workspace> が要る".to_string());
    let r = match args.first().map(String::as_str) {
        Some("notices") => need_set().and_then(|s| cmd_notices(&root, &s)),
        Some("check-notices") => need_set().and_then(|s| cmd_check_notices(&root, &s)),
        Some("check-supplements") => cmd_check_supplements(&root),
        Some("check-assets") => cmd_check_assets(&root),
        Some("check") => need_set().and_then(|s| {
            let mut errs = Vec::new();
            for r in [cmd_check_supplements(&root), cmd_check_notices(&root, &s), cmd_check_assets(&root)] {
                if let Err(e) = r {
                    errs.push(e);
                }
            }
            if errs.is_empty() { Ok(()) } else { Err(errs.join("\n")) }
        }),
        _ => Err("使い方: cargo xtask <notices|check-notices|check-supplements|check-assets|check> [--set <spikes|main|workspace>]".to_string()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
