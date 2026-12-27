import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import pp_pack as pack


class PackTest(unittest.TestCase):
    def test_missing_or_modified_model(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            with self.assertRaises(FileNotFoundError):
                pack.models(root)
            # The first pinned file must fail even if the size matches.
            line = next(s for s in pack.PACK.read_text().splitlines() if s.startswith("model "))
            _, name, size, *_ = line.split()
            (root / name).write_bytes(bytes(int(size)))
            with self.assertRaises(ValueError):
                pack.models(root)

    def test_unfinished_then_intact_then_corrupt(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            files = {"a": b"a", "b": b"b"}
            with patch.object(Path, "rename", side_effect=InterruptedError):
                with self.assertRaises(InterruptedError):
                    pack.publish(root, "v1", files)
            self.assertFalse((root / "v1").exists())
            result = pack.publish(root, "v1", files)
            self.assertEqual(pack.publish(root, "v1", files), result)
            (result / "b").write_bytes(b"c")
            pack.publish(root, "v1", files)
            self.assertEqual((result / "b").read_bytes(), b"b")
            saved, = root.glob("v1.damaged-*")
            self.assertEqual((saved / "b").read_bytes(), b"c")

    def test_install_update_rollback_and_failed_repair(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            one = pack.publish(root, "one", {"exe": b"old"})
            stamp = (one / "exe").stat().st_mtime_ns
            self.assertFalse((root / "two").exists())
            two = pack.publish(root, "two", {"exe": b"new"})
            self.assertEqual((two / "exe").read_bytes(), b"new")
            pack.publish(root, "one", {"exe": b"old"})
            self.assertEqual((one / "exe").stat().st_mtime_ns, stamp)
            (two / "exe").write_bytes(b"bad")
            with patch.object(Path, "rename", side_effect=PermissionError):
                with self.assertRaises(PermissionError):
                    pack.publish(root, "two", {"exe": b"new"})
            self.assertEqual((two / "exe").read_bytes(), b"bad")
            self.assertEqual((one / "exe").read_bytes(), b"old")



if __name__ == "__main__":
    unittest.main()
