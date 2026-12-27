"""Developer-only pack operations. Run at workspace root with Python 3.11+."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import urllib.request
import uuid

ROOT = Path("crates/ocr-pp")
PACK = ROOT / "pack.txt"
EXE = "kakitashi-ocr-pp.exe"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def refresh():
    # Update source identities only. Never bless new model or dependency bytes.
    lines = [s for s in PACK.read_text().splitlines() if not s.startswith("source ")]
    for path in sorted([ROOT / "Cargo.toml", ROOT / "build.rs", *ROOT.glob("src/*.rs"),
                        Path("xtask/src/sha256.rs")]):
        lines.append(f"source {path.as_posix()} {sha(path.read_bytes())}")
    PACK.write_text("\n".join(lines) + "\n", newline="\n")


def models(directory, fetch=False):
    result = {}
    for line in PACK.read_text().splitlines():
        if not line.startswith("model "):
            continue
        _, name, size, digest, url = line.split()
        path = directory / name
        if fetch and not path.exists():
            directory.mkdir(parents=True, exist_ok=True)
            with urllib.request.urlopen(url, timeout=120) as response:
                data = response.read(int(size) + 1)
            if sha(data) != digest:
                raise ValueError(name)
            with path.open("xb") as out:
                out.write(data)
        data = path.read_bytes()
        if len(data) != int(size) or sha(data) != digest:
            raise ValueError(name)
        result[name] = data
    if set(result) != {"det.yml", "det.onnx", "rec.yml", "rec.onnx"}:
        raise ValueError("incomplete manifest")
    return result


def publish(root, version, files):
    index = "".join(f"{name} {len(data)} {sha(data)}\n"
                    for name, data in sorted(files.items())).encode()
    items = dict(files, **{"files.txt": index})
    final = root / version
    root.mkdir(parents=True, exist_ok=True)
    def intact(folder):
        names = {p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()}
        return names == items.keys() and all(
            (folder / name).read_bytes() == data for name, data in items.items()
        )

    if final.exists() and intact(final):
        return final
    stage = Path(tempfile.mkdtemp(prefix=version+".tmp-", dir=root))
    for name, data in items.items():
        dst = stage / name
        dst.parent.mkdir(exist_ok=True)
        dst.write_bytes(data)
    if not intact(stage):
        raise ValueError("incomplete staging folder")
    backup = None
    if final.exists():
        # Preserve a damaged version. Never replace an in-use executable.
        exe = final / EXE
        if exe.is_file() and os.name == "nt":
            import ctypes
            kernel = ctypes.windll.kernel32
            create = kernel.CreateFileW
            create.restype = ctypes.c_void_p
            handle = create(str(exe), 0x40000000, 0, None, 3, 0, None)
            if handle == ctypes.c_void_p(-1).value:
                raise PermissionError("PP helper is in use or read-only")
            kernel.CloseHandle(ctypes.c_void_p(handle))
        backup = root / (version + ".damaged-" + uuid.uuid4().hex)
        final.rename(backup)
    try:
        stage.rename(final)
    except OSError:
        if backup is not None and not final.exists():
            backup.rename(final)
        raise
    return final


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["refresh", "fetch", "assemble"])
    parser.add_argument("--models", type=Path, default=Path("target/pp-models"))
    parser.add_argument("--target", type=Path, default=Path("target"))
    args = parser.parse_args()
    if args.action == "refresh":
        refresh()
    elif args.action == "fetch":
        models(args.models, True)
    else:
        payload = models(args.models)
        subprocess.run(["cargo", "xtask", "check", "--set", "workspace"], check=True)
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "kakitashi-ocr-pp",
                        "--target-dir", str(args.target / "pp-build"), "--offline"], check=True,
                       env=dict(os.environ, RUSTFLAGS="-C target-feature=+crt-static"))
        release = args.target / "release"
        payload[EXE] = (args.target / "pp-build" / "release" / EXE).read_bytes()
        for name in ["LICENSE", "THIRD-PARTY-NOTICES.txt"]:
            payload["LICENSES/" + name] = Path(name).read_bytes()
        payload["LICENSES/models.txt"] = PACK.read_bytes()
        print(publish(release / "ocr-pp", sha(PACK.read_bytes())[:12], payload))

