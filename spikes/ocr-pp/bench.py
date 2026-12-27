"""Synthetic inputs only. Run at workspace root, after cargo xtask ocr-pack."""
import ctypes as c
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import time

version = hashlib.sha256(Path("crates/ocr-pp/pack.txt").read_bytes()).hexdigest()[:12]
exe = Path("target/release/ocr-pp") / version / "kakitashi-ocr-pp.exe"
env = {k:v for k,v in os.environ.items() if not k.upper().startswith("RTEN_")}


class Counters(c.Structure):
    _fields_ = [("cb", c.c_uint32), ("faults", c.c_uint32)] + [
        (name, c.c_size_t) for name in ("peak_ws", "ws", "peak_paged", "paged",
                                        "peak_nonpaged", "nonpaged", "pagefile", "peak_commit")]


def run(image):
    start = last = time.perf_counter()
    delay = 0
    with subprocess.Popen([exe], stdin=-1, stdout=-1, stderr=subprocess.DEVNULL,
                          env=env, creationflags=subprocess.CREATE_NO_WINDOW) as p:
        p.stdin.write(b"KPP1" + version.encode() + image)
        p.stdin.flush()
        total = 0
        while True:
            event = p.stdout.read(1)
            now = time.perf_counter()
            delay = max(delay, now-last)
            last = now
            if event == b"R":
                assert p.stdout.read(12) == version.encode()
            elif event == b"P":
                done, total = struct.unpack("<II", p.stdout.read(8))
            elif event == b"T":
                length, = struct.unpack("<I", p.stdout.read(4))
                text = p.stdout.read(length).decode()
                assert p.wait(timeout=3) == 0
                break
            else:
                raise ValueError((event, p.stdout.read(1), time.perf_counter()-start))
        elapsed = time.perf_counter()-start
        m = Counters()
        m.cb = c.sizeof(m)
        if not c.windll.psapi.GetProcessMemoryInfo(c.c_void_p(int(p._handle)), c.byref(m), m.cb):
            raise OSError("GetProcessMemoryInfo")
        return text, (round(elapsed,3), round(m.peak_commit/2**20,2), round(delay,3), total)


def cases():
    data = Path("target/ocr-o1/w1/code-Consolas-14px-light.0.gray").read_bytes()
    w,h = struct.unpack_from("<II", data)
    for count in (3,10,20,60):
        height = 48 + count*((h-48)//60)
        yield str(count), struct.pack("<II", w,height) + data[8:8+w*(height-24)] + bytes([255])*(24*w)
    for width,height in ((1920,1080),(3840,2160)):
        pixels = bytearray([255])*(width*height)
        for y in range(height):
            offset = 8+(y%h)*w
            for col in range(width//w):
                x = (width%w)//2 + col*w
                pixels[y*width+x:y*width+x+w] = data[offset:offset+w]
        yield str(width), struct.pack("<II",width,height)+pixels


if __name__ == "__main__":
    print(version,"seconds peak_commit_MiB max_progress_gap_s boxes lines",flush=True)
    for name,image in cases():
        if sys.argv[1:] and name not in sys.argv[1:]:
            continue
        for i in range(5):
            try:
                text, measures = run(image)
                print(name,i,*measures,len(text.splitlines()),flush=True)
            except (ValueError, OSError) as e:
                print(name,i,"failed",e,flush=True)
