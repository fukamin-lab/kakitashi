"""Synthetic process checks on the installed helper. No desktop or user input."""
from bench import exe, env, version, subprocess, Path, struct, time
import shutil
import tempfile


def process(path):
    return subprocess.Popen([path], stdin=-1, stdout=-1, stderr=-3, env=env,
                            creationflags=subprocess.CREATE_NO_WINDOW)


def request(w, h):
    return b"KPP1" + version.encode() + struct.pack("<II", w, h)


def check(data, response, path=exe):
    with process(path) as p:
        if path == exe:
            out,_ = p.communicate(data,timeout=5)
        else:
            # The real parent keeps stdin open until the final frame.
            p.stdin.write(data)
            p.stdin.flush()
            out = p.stdout.read(2)
            p.wait(timeout=5)
        assert out == response, out[:2]


check(b"KPP", b"E\3")
check(request(100,100)+b"x", b"E\3")
check(request(3841,2160), b"E\2")
check(b"KPP1"+b"invalid*****"+bytes(8), b"E\1")
with tempfile.TemporaryDirectory() as temp:
    copy = Path(temp)/exe.name
    shutil.copyfile(exe,copy)
    check(request(1,1)+b"x",b"E\1",copy)
    wrong = bytearray((exe.parent/"det.onnx").read_bytes())
    wrong[0] ^= 1
    (copy.parent/"det.onnx").write_bytes(wrong)
    check(request(1,1)+b"x",b"E\1",copy)

# EOF after ready is the parent death signal.
with process(exe) as p:
    p.stdin.write(request(1920,1080)+bytes(1920*1080))
    p.stdin.flush()
    assert p.stdout.read(13) == b"R"+version.encode()
    t=time.perf_counter()
    p.stdin.close()
    assert p.wait(timeout=2)==1
    print("protocol ok, EOF to exit (s)",time.perf_counter()-t)
