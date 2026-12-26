"""Exercise the release worker only on generated O1 fixtures."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import sys

exe, root = sys.argv[1], Path(sys.argv[2])


def check(p):
    r = subprocess.run([exe, "--ocr-worker"],input=p.read_bytes(),capture_output=True,timeout=20)
    assert r.returncode == 0 and r.stdout[:1]==b"\0", (p.name,r.returncode,r.stdout[:1])
    text = r.stdout[5:]
    assert int.from_bytes(r.stdout[1:5],"little")==len(text)
    p.with_suffix(".worker").write_bytes(text)
    return text==p.with_suffix(".txt").read_bytes()


# An interrupted pipe or a killed child must not prevent a fresh request.
with subprocess.Popen([exe, "--ocr-worker"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
    try:
        child.wait(timeout=0.15)
        raise AssertionError("worker ended before the request")
    except subprocess.TimeoutExpired:
        child.kill()
        assert child.wait(timeout=5) != 0
assert subprocess.run([exe, "--ocr-worker"], input=b"", capture_output=True, timeout=5).stdout == b"\3"
print("timeout, abnormal exit, truncated input handled", flush=True)

pages = sorted(root.glob("*.gray"))
assert pages
assert check(pages[0])
print("First page matches", flush=True)
with ThreadPoolExecutor(max_workers=4) as pool:
    hits=sum(pool.map(check,pages))
    print("exact pages",hits,len(pages))
    assert hits==len(pages)
