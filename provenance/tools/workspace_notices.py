# SPDX-License-Identifier: Apache-2.0
"""Generate the Windows release notices from the workspace and audited local evidence.

Only the authoring/checking tool needs Python 3.11+. The release build verifies
the recorded inputs without invoking Python or running Cargo recursively.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[2]
NOTICE = ROOT / "THIRD-PARTY-NOTICES.txt"
TARGET = "x86_64-pc-windows-msvc"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def cargo(*args):
    return subprocess.check_output(
        [os.environ.get("CARGO", "cargo"), *args, "--frozen"], cwd=ROOT, encoding="utf-8"
    )


def dependencies():
    """Use Cargo's feature resolution, excluding dev and inactive target edges."""
    manifest = json.loads(cargo("metadata", "--no-deps", "--format-version", "1"))
    members = {(p["name"], p["version"]) for p in manifest["packages"]}
    tree = cargo("tree", "--workspace", "--target", TARGET, "--edges", "normal,build",
                 "--prefix", "none", "--format", "{p}", "--color", "never")
    selected = set()
    for line in tree.splitlines():
        if not line.strip():  # Cargo separates workspace roots by blank lines.
            continue
        name, version, *_ = line.split()
        if not version.startswith("v"):
            raise ValueError(f"unexpected cargo tree output: {line}")
        selected.add((name, version[1:]))
    return members, selected - members, [
        Path(p["manifest_path"]).relative_to(ROOT).as_posix() for p in manifest["packages"]
    ]


def generate():
    inputs = {}

    def source(name):
        path = ROOT / name
        if not path.resolve().is_relative_to(ROOT):
            raise ValueError(f"invalid evidence path: {name}")
        data = path.read_bytes()
        inputs[name] = digest(data)
        return data

    members, selected, manifests = dependencies()
    for path in ["Cargo.toml", *manifests, "provenance/tools/workspace_notices.py"]:
        source(path)
    locked = {}
    for package in tomllib.loads(source("Cargo.lock").decode())["package"]:
        key = package["name"], package["version"]
        if key in members and "source" not in package:
            continue
        if key in locked or package.get("source") != REGISTRY:
            raise ValueError(f"unreviewed source or duplicate package: {key}")
        locked[key] = package["checksum"]
    if not selected or selected - locked.keys():
        raise ValueError(f"Cargo tree and lock disagree: {selected - locked.keys()}")

    ledger = tomllib.loads(source("provenance/ledger.toml").decode())["entry"]
    entries = {(e["name"], e["version"], e["revision"]): e for e in ledger
               if e["kind"] == "crate" and e["verdict"] == "allow"}
    groups = {}
    supplements = {}
    inventory = []
    # Include the full lock inventory, but distinguish packages that Cargo
    # did not enable for this build. No unrelated candidate sets are used.
    for title, keys in [("Windows normal + build", selected),
                        ("Lock only (inactive in this build)", locked.keys() - selected)]:
        inventory.append(f"\n{title} ({len(keys)})\n")
        for key in sorted(keys):
            name, version = key
            label = f"{name} {version}"
            entry = entries.get((*key, locked[key]))
            if not entry:
                raise ValueError(f"no matching allow entry: {label}")
            inventory.append(f"  - {label} | {entry['license_spdx']}\n")
            evidence = {}
            for item in entry["license_files"]:
                path = item["path"]
                data = source(path)
                if not data.strip() or digest(data) != item["sha256"]:
                    raise ValueError(f"missing or altered license: {path}")
                evidence[Path(path).name] = data
                groups.setdefault(data, []).append(f"{label} / {Path(path).name}")
            if name == "rqrr" and "LICENSE-ISC" not in evidence:
                raise ValueError("missing mandatory rqrr LICENSE-ISC")
            _, marker, filename = entry["notice"].partition("supplement:")
            if marker:
                path = f"provenance/notices-supplement/{filename}"
                data = source(path)
                if not data.strip():
                    raise ValueError(f"empty supplement: {path}")
                supplements[filename] = data
                groups.setdefault(data, []).append(f"{label} / supplement: {filename}")
            if not evidence and not marker:
                raise ValueError(f"no license evidence: {label}")
            if key in selected and entry["notice"] == "none":
                raise ValueError(f"review newly enabled package: {label}")

    pack = source("crates/ocr-pp/pack.txt").decode().splitlines()
    fixed = {(name, version): checksum for kind, name, version, checksum in
             (line.split() for line in pack if line.startswith("crate "))}
    tree = cargo("tree", "-p", "kakitashi-ocr-pp", "--target", TARGET,
                 "--edges", "normal,build", "--prefix", "none")
    actual = {(name, v[1:]) for name, v, *_ in
              (line.split() for line in tree.splitlines() if line.strip())
              if name != "kakitashi-ocr-pp"}
    if len(fixed) != 19 or actual != fixed.keys() or any(locked[k] != fixed[k] for k in fixed):
        raise ValueError("review helper dependency change and repeat the 104-page gate")
    for model in ("det", "rec"):
        entry, = [e for e in ledger if e["kind"] == "model" and
                  e["name"] == f"PP-OCRv6_small_{model}_onnx" and e["verdict"] == "allow"]
        filename = entry["notice"].removeprefix("supplement:")
        data = source(f"provenance/notices-supplement/{filename}")
        if entry["revision"].encode() not in data:
            raise ValueError("model notice version mismatch")
        supplements[filename] = data
        groups.setdefault(data, []).append(entry["name"])

    groups.setdefault(source("LICENSE"), []).append("Kakitashi / LICENSE")
    if (ROOT / "NOTICE").is_file():
        groups.setdefault(source("NOTICE"), []).append("Kakitashi / NOTICE")
    body = bytearray("".join(inventory).lstrip("\n").encode())
    for text, uses in groups.items():
        body.extend(("\n" + "=" * 78 + "\n" + "\n".join(uses) + "\n\n").encode())
        body.extend(text)  # Verbatim, including original line endings.
        body.extend(b"\n")
    listing = "".join(f"{digest(data)}  {name}\n" for name, data in sorted(supplements.items()))
    header = [
        "# Kakitashi THIRD-PARTY NOTICES | cargo xtask notices --set workspace\n",
        "# set: workspace\n", f"# target: {TARGET}\n",
        f"# cargo-lock-sha256: {inputs['Cargo.lock']}\n",
        f"# supplements-sha256: {digest(listing.encode())}\n",
        f"# body-sha256: {digest(body)}\n",
    ]
    header.extend(f"# input: {sha}  {name}\n" for name, sha in sorted(inputs.items()))
    return "".join(header).encode() + b"\n" + body


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    expected = generate()
    if args.check:
        if not NOTICE.is_file() or NOTICE.read_bytes() != expected:
            raise SystemExit("stale THIRD-PARTY-NOTICES.txt: cargo xtask notices --set workspace")
        print("check-notices[workspace]: ok (complete file matches)")
    else:
        NOTICE.write_bytes(expected)
        print(f"notices[workspace]: {NOTICE.name} ({len(expected)} bytes)")


if __name__ == "__main__":
    main()
