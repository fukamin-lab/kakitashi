// SPDX-License-Identifier: Apache-2.0
//! A release build cannot run another Cargo resolver under the build lock.
//! Recheck the inputs recorded by xtask and the complete license body instead.
//! The separate xtask check also re-resolves the graph and compares every byte.
use crate::sha256;
use std::path::{Component, Path};

pub const FILE: &str = "THIRD-PARTY-NOTICES.txt";

pub fn verify(
    text: &str,
    mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let (header, body) = text.split_once("\n\n").ok_or("missing notice header")?;
    let field = |prefix: &str| header.lines().find_map(|line| line.strip_prefix(prefix));
    if field("# set: ") != Some("workspace")
        || field("# target: ") != Some("x86_64-pc-windows-msvc")
    {
        return Err("unexpected notice set or target".into());
    }
    if field("# body-sha256: ") != Some(sha256::hex(body.as_bytes()).as_str()) {
        return Err("changed notice body".into());
    }
    let mut lock = false;
    let mut ledger = false;
    for input in header
        .lines()
        .filter_map(|line| line.strip_prefix("# input: "))
    {
        let (expected, path) = input.split_once("  ").ok_or("invalid notice input")?;
        if !Path::new(path)
            .components()
            .all(|p| matches!(p, Component::Normal(_)))
        {
            return Err("invalid notice path".into());
        }
        if sha256::hex(&read(path)?) != expected {
            return Err(format!("stale notice input: {path}"));
        }
        if path == "Cargo.lock" {
            lock = field("# cargo-lock-sha256: ") == Some(expected);
        }
        ledger |= path == "provenance/ledger.toml";
    }
    if !lock || !ledger {
        return Err("missing workspace lock or ledger".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribution_includes_verbatim_isc_and_rejects_stale_sources_and_body() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = std::fs::read_to_string(root.join(FILE)).unwrap();
        let read = |path: &str| std::fs::read(root.join(path)).map_err(|e| e.to_string());
        verify(&text, read).unwrap();
        let isc=std::fs::read_to_string(root.join("provenance/evidence/rqrr/8d084c50c5cfa397a081850da329566c8667b0b6c4e81da16abff1fef27de93b/LICENSE-ISC")).unwrap();
        assert!(text.contains("rqrr 0.11.0 / LICENSE-ISC"));
        assert!(text.contains(&isc));
        assert!(verify(&text.replace(&isc, ""), read).is_err());
        for path in [
            "Cargo.lock",
            "crates/features/Cargo.toml",
            "provenance/notices-supplement/windows-link-0.2.1.txt",
        ] {
            let result = verify(&text, |p| if p == path { Ok(vec![]) } else { read(p) });
            assert!(result.unwrap_err().contains(path));
        }
    }
}
