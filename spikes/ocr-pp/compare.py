"""Replay the reference tensors on the same synthetic page in both runtimes.
Run inside target/ocr-accuracy, passing an absolute path to the replay example.
"""
import subprocess
import sys
from pathlib import Path

program = Path("../../spikes/ocr-pp/pp.py").read_text(encoding="utf8")
exec(program.split("dest=Path(")[0])
child = subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE)


class Pair:
    def __init__(self, engine, kind):
        self.engine = engine
        self.kind = kind
        self.count = self.errors = 0
        self.peak = 0

    def run(self, _, feed):
        tensor = feed["x"]
        original = ref = self.engine.run(None, feed)[0]
        child.stdin.write(struct.pack("<5I", self.kind, *tensor.shape))
        child.stdin.write(tensor.tobytes())
        child.stdin.flush()
        if self.kind:
            ref = ref.argmax(-1).astype("<u4")
        got = np.frombuffer(child.stdout.read(ref.nbytes), dtype=ref.dtype).reshape(ref.shape)
        self.count += ref.size
        self.errors += int(np.count_nonzero((got != ref) if self.kind else ((got > .2) != (ref > .2))))
        self.peak = max(self.peak, float(np.max(np.abs(got.astype(float) - ref))))
        return [original]


det = Pair(det, 0)
rec = Pair(rec, 1)
try:
    for page in sys.argv[2:]:
        data = Path("../ocr-o1/w1", page + ".gray").read_bytes()
        width, height = struct.unpack("<II", data[:8])
        image = np.frombuffer(data, "uint8", offset=8).reshape(height, width)
        result = recognize(detect(image))
        assert result == Path("results/pp", page + ".txt").read_text(encoding="utf8")
        print(page, "det n/flips/max", det.count, det.errors, det.peak,
              "rec n/different", rec.count, rec.errors, flush=True)
finally:
    child.stdin.close()
    assert child.wait() == 0
