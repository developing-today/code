import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, main
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import browser_shards as shards


class Catalog(TestCase):
    def test_partition(self):
        parts = shards.groups(shards.ROOT)
        expected = {
            p.parent.parent.name for p in (shards.ROOT / "apps").glob("*/web/build.sh")
        }
        self.assertEqual(sorted(sum(parts, [])), sorted(expected))
        self.assertEqual(len(parts), 8)
        for i, heavy in enumerate(shards.HEAVY):
            self.assertIn(heavy, parts[i])

    @patch("browser_shards.subprocess.run")
    def test_collect(self, validate):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            dest = root / "apps"
            src = root / "inputs"
            apps = root / "sources"
            parts = [["a"], ["b"]]
            for i, name in enumerate("ab"):
                (apps / name / "web").mkdir(parents=True)
                folder = src / f"roc-web-{i}"
                folder.mkdir(parents=True)
                (folder / f"{name}-web.wasm").write_bytes(b"wasm")
            b = folder / "b-web.wasm"
            b.rename(folder / "wrong.wasm")
            with self.assertRaises(ValueError):
                shards.collect(parts, src, dest, apps)
            (folder / "wrong.wasm").rename(b)
            validate.side_effect = RuntimeError
            with self.assertRaises(RuntimeError):
                shards.collect(parts, src, dest, apps)
            self.assertFalse(dest.exists())
            self.assertFalse(list(apps.rglob("*.wasm")))
            validate.reset_mock(side_effect=True)
            shards.collect(parts, src, dest, apps)
            self.assertEqual(validate.call_count, 2)
            for name in "ab":
                local = apps / name / "web" / f"{name}-web.wasm"
                self.assertEqual(local.read_bytes(), (dest / local.name).read_bytes())
            self.assertEqual({p.name for p in dest.iterdir()}, shards.outputs("ab"))


if __name__ == "__main__":
    main()
