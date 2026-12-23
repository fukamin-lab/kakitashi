# SPDX-License-Identifier: Apache-2.0
"""Check the saved timings and print Markdown rows. No display access."""
from pathlib import Path
import math
import statistics
import sys

base = Path(sys.argv[1]) if len(sys.argv)>1 else Path(__file__).parent / "samples"


def field(text, key):
    return float(text.split(key+'=', 1)[1].split()[0])


def stats(text, key):
    parts = text.split(key+'_n=')[1]
    return int(parts.split()[0]), field(parts, "mean"), field(parts, "p95")


def pair(s):
    return f"{s[1]:.2f} / {s[2]:.2f}"


def rows(data):
    measures = []
    costs = []
    for label, folder, prefix in data:
        for method in ("gdi", "cap", "dxgi", "wgc", "off"):
            text = (folder / f"{prefix}-{method}.txt").read_text()
            assert text.startswith(f"kind={method}\n")
            t = sorted(map(float, text.split("latencies=")[1].strip().strip(",").split(",")))
            times = list(map(int, text.split("send_ms=")[1].splitlines()[0].strip(",").split(",")))
            assert len(times) == 24
            frame = stats(text, "frame")
            assert frame[0] == len(t)
            assert abs(frame[1] - statistics.mean(t)) <= 0.0011
            assert frame[2] == t[math.ceil(0.95*len(t))-1]
            assert "affinity=1" in text and "mismatch=0/5600" in text
            if "rings=" in text:
                assert "control=5600" in text
            delivery = stats(text, "delivery")
            update = stats(text, "update")
            assert delivery[0] == len(t)-1
            assert stats(text, 'gpu_pc')[0] > 0
            key = f"| {label} | {method} |"
            measures.append(f"{key} {len(t)} | {pair(frame)} | {pair(delivery)} | {update[0]+1} | {pair(update)} |")
            first, transfer, copy = [stats(text, k)[1] for k in ("first", "transfer", "copy")]
            sys, own = field(text, "cpu_pc"), field(text, "cpu_proc")
            gpu, proc = stats(text, "gpu_pc")[1], stats(text, "gpu_proc")[1]
            costs.append(f"{key} {field(text,'setup'):.2f} | {first:.3f} | {transfer:.3f} | {copy:.3f} | {sys:.2f} / {own:.2f} | {gpu:.2f} / {proc:.2f} |")
    print("\n".join(measures))
    print()
    print("\n".join(costs))


if __name__ == "__main__":
    rows([("Edge 1", base / "first", "edge"), ("Edge 2", base, "edge"), ("Word", base, "word")])
