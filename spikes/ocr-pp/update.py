"""Exercise the pack updater against the actual Windows sharing semantics."""
from bench import exe, Path, subprocess, env
import sys
import tempfile

sys.path.insert(0, "scripts")
import pp_pack

payload = {str(p.relative_to(exe.parent).as_posix()):p.read_bytes()
           for p in exe.parent.rglob("*") if p.is_file() and p.name!="files.txt"}
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    old = pp_pack.publish(root, "old", payload)
    assert not (root/"new").exists()
    with subprocess.Popen([old/exe.name], stdin=-1, stdout=-1, stderr=-3, env=env,
                          creationflags=subprocess.CREATE_NO_WINDOW) as child:
        try:
            new = pp_pack.publish(root, "new", payload)
            assert pp_pack.publish(root, "old", payload)==old
            assert child.poll() is None
            (old/"files.txt").write_bytes(b"incomplete")
            try:
                pp_pack.publish(root, "old", payload)
            except PermissionError:
                assert (old/"files.txt").read_bytes()==b"incomplete"
            else:
                raise AssertionError("in-use helper replaced")
        finally:
            child.communicate(b"", timeout=5)
    assert pp_pack.publish(root, "old", payload)==old
    assert (old/"files.txt").read_bytes()==(new/"files.txt").read_bytes()
    assert len(list(root.glob("old.damaged-*")))==1
    print("coexistence, in-use rejection, rollback and repair ok")
