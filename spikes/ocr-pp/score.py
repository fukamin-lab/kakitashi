"""Score all 104 synthetic pages with O1 weights. Run from the workspace root."""
from pathlib import Path
import hashlib
import runpy
import sys

base = Path("target/ocr-o1/w1")
old = Path("target/ocr-accuracy/results/pp")
new = Path(sys.argv[1])
score = runpy.run_path("spikes/g2d-ocr/score_cer.py")
norm, edit = score["norm"], score["edit_distance"]


def read(p):
    return p.read_text(encoding="utf8")


def check_files(ext, digest):
    paths = sorted(base.glob("*." + ext))
    if len(paths) != 104 or hashlib.sha256(b"".join(p.read_bytes() for p in paths)).hexdigest() != digest:
        raise ValueError("not the O1 set: " + ext)
    return paths


check_files("gray", "df19d9b347ae5d11e6041cb9972832492a7a05716006d79848748b4e9991b37d")
refs = check_files("ref", "4b819a17c85c87fd162f1a792b8fd71f8a9672e4929911d3245aa63fe501e38e")
manifest = base / "manifest.tsv"
if hashlib.sha256(manifest.read_bytes()).hexdigest() != "f8d6a4196322918bd8120f411fd151e21c0ebe674cce3e7c54c31f0706512aed":
    raise ValueError("manifest")
limits = {"code": 15, "article": 5, "small": 55, "large": 50}  # per mille
for folder in (old, new):
    scores = {}
    for row in read(manifest).splitlines():
        name, key, px = row.split("\t")
        group = name.split("-")[0]
        if group == "ui":
            group = "large" if int(px) >= 15 else "small"
        paths = sorted(base.glob(key + ".*.ref"))
        truth = norm("".join(read(p) for p in paths))
        output = norm("".join(read(folder / (p.stem + ".txt")) for p in paths))
        d, n = scores.get(group, (0, 0))
        scores[group] = d + edit(truth, output), n + len(truth)
    print(folder)
    for group, (d, n) in scores.items():
        print(group, d, n, f"{100*d/n:.4f}%")
    if folder == old and [scores[k][0] for k in limits] != [292, 14, 1179, 5588]:
        raise ValueError("reference outputs differ from spike")

pairs = [(read(old / (p.stem + ".txt")), read(new / (p.stem + ".txt"))) for p in refs]
print("identical", sum(a == b for a,b in pairs), "normalized", sum(norm(a) == norm(b) for a,b in pairs))
failed = [g for g, lim in limits.items() if scores[g][0]*1000 > lim*scores[g][1]]
print("STOP" if failed else "PASS", *failed)
sys.exit(int(bool(failed)))
