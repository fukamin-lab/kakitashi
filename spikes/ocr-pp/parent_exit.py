"""Abrupt exit of an isolated test parent, not the resident. Synthetic pixels only."""
import ctypes as c
import struct
import sys
from bench import exe, version, env, subprocess, time

if sys.argv[1:]:
    p = subprocess.Popen([exe], stdin=-1, stdout=-1, stderr=-3, env=env,
                         creationflags=subprocess.CREATE_NO_WINDOW)
    p.stdin.write(b"KPP1"+version.encode()+struct.pack("<II",1920,1080)+bytes(1920*1080))
    p.stdin.flush()
    assert p.stdout.read(13)==b"R"+version.encode()
    print(p.pid,flush=True)
    p.wait(timeout=180)
else:
    k = c.windll.kernel32
    k.OpenProcess.restype = c.c_void_p
    with subprocess.Popen([sys.executable,"-B",__file__,"parent"],stdout=-1,
                          creationflags=subprocess.CREATE_NO_WINDOW) as parent:
        child = c.c_void_p(k.OpenProcess(0x100000, False, int(parent.stdout.readline())))
        assert child.value
        try:
            assert k.WaitForSingleObject(child,0)==258
            start = time.perf_counter()
            parent.kill()
            assert k.WaitForSingleObject(child,2000)==0
            print("parent killed to helper exit",time.perf_counter()-start)
        finally:
            k.CloseHandle(child)
