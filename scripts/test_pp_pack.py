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
            with self.assertRaises(ValueError):
                pack.publish(root, "v1", files)
            self.assertEqual((result / "b").read_bytes(), b"c")


if __name__ == "__main__":
    unittest.main()
