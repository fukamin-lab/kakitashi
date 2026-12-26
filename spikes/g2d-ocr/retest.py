"""O1/O2: original G2(d) scoring, with duplicate render weights restored."""
import collections
import pathlib
import runpy
import sys

root = pathlib.Path(sys.argv[1])
score = runpy.run_path(str(pathlib.Path(__file__).with_name("score_cer.py")))
norm, raw, edit = (score[k] for k in ("norm", "raw", "edit_distance"))
suffix = sys.argv[2] if len(sys.argv)>2 else ".txt"


def read(path):
    return path.read_text(encoding="utf-8")


if root.name == "extra":
    for cat in ("url","mail","path","blank"):
        files = list(root.glob(cat + ".*.ref"))
        assert len(files) == dict(url=40, mail=40, path=20, blank=20)[cat]
        print(cat, sum(read(p)==read(p.with_suffix(suffix)) for p in files), len(files))
else:
    counts = collections.defaultdict(lambda: [0,0,0,0])
    rows = read(root/"manifest.tsv").splitlines()
    assert len(rows)==46
    for row in rows:
        cid, key, px = row.split("\t")
        cat = cid.split("-")[0]
        files = sorted(root.glob(key+".*.ref"))
        a = "".join(read(p) for p in files)
        b = "".join(read(p.with_suffix(suffix)) for p in files)
        assert len(norm(a))>=2000
        delta = (edit(norm(a), norm(b)),len(norm(a)),edit(raw(a),raw(b)),len(raw(a)))
        cats = [cat]
        if cat=="ui":
            cats.append("small" if int(px)<15 else "large")
        for label in cats:
            counts[label] = [x+y for x,y in zip(counts[label],delta)]
    for label,(d,n,dr,nr) in counts.items():
        print(label, d, n, f"{100*d/n:.4f}%", f"raw={100*dr/nr:.4f}%")
