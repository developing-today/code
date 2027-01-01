import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, main
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import browser_shards as shards


class Catalog(TestCase):
    def test_cache_tracks_compiler_and_selected_sources_but_not_outputs(self):
        # Oracle: changes to each shared input invalidate the shard even when
        # the app-local build wrapper and all selected Roc sources are unchanged.
        with TemporaryDirectory() as directory:
            root = Path(directory) / "pkgs/id"

            def digest():
                return shards.input_hash(root, ["guildhall-frontier"])

            def write(name, value):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(value, encoding="utf-8")

            for path in [
                "scripts/build-midway.sh",
                "examples/roc-toolchain.sh",
                "examples/wasm-size-budgets.txt",
                "examples/roc-web-wasm/host/build.zig",
                "nix/roc-version",
                "packages/shared/Game.roc",
                "apps/guildhall-frontier/web/build.sh",
                "apps/guildhall-frontier/game/Game.roc",
            ]:
                with self.subTest(path=path):
                    write(path, "before")
                    before = digest()
                    write(path, "after")
                    self.assertNotEqual(before, digest())
            expected = digest()
            write("apps/unselected/web/build.sh", "unrelated")
            write("apps/guildhall-frontier/web/guildhall-frontier-web.wasm", "output")
            write("examples/roc-web-wasm/web/apps/other-web.wasm", "output")
            self.assertEqual(expected, digest())

    def test_partition(self):
        parts = shards.groups(shards.ROOT)
        expected = {
            p.parent.parent.name for p in (shards.ROOT / "apps").glob("*/web/build.sh")
        }
        self.assertEqual(sorted(sum(parts, [])), sorted(expected))
        self.assertEqual(len(parts), 8)
        for i, heavy in enumerate(shards.HEAVY):
            self.assertIn(heavy, parts[i])

    def test_tail_isolation_and_anchor_removal(self):
        # Model oracle: every source exactly once, no idle matrix jobs, and
        # no regular app queued behind either long-running compilation.
        with TemporaryDirectory() as directory:
            root = Path(directory)
            names = set(shards.HEAVY) | {f"simple-{i}" for i in range(41)}
            for name in names:
                path = root / "apps" / name / "web" / "build.sh"
                path.parent.mkdir(parents=True)
                path.touch()
            for removed in [None, *reversed(shards.HEAVY)]:
                if removed:
                    (root / "apps" / removed / "web" / "build.sh").unlink()
                    names.remove(removed)
                parts = shards.groups(root)
                self.assertEqual(len(parts), 8)
                self.assertTrue(all(parts))
                self.assertEqual(sorted(sum(parts, [])), sorted(names))
                self.assertEqual(parts, shards.groups(root))
                for i, heavy in enumerate(shards.HEAVY[:2]):
                    if heavy in names:
                        self.assertEqual(parts[i], [heavy])

    @patch("browser_shards.subprocess.run")
    def test_save_failure_stops_shard_before_artifact_copy(self, run):
        with TemporaryDirectory() as directory:
            root = Path(directory) / "id"
            web = root / "examples/roc-web-wasm"
            apps = ["dice-notation-lab", "laundry-symbols"]
            run.side_effect = [None, RuntimeError("restore failed")]
            with (
                patch.object(shards, "ROOT", root),
                patch.object(shards, "WEB", web),
                patch.object(shards, "groups", return_value=[apps]),
                self.assertRaisesRegex(RuntimeError, "restore failed"),
            ):
                shards.main(["build", "0"])
            self.assertEqual(
                run.call_args_list[0].args[0], ["bash", web / "build-apps.sh", *apps]
            )
            run.assert_called_with(
                [
                    "node",
                    root.parent / "id-explorer/test/checkpoint-replays.mjs",
                    web / "web/apps",
                    *apps,
                ],
                check=True,
                timeout=90,
            )
            self.assertFalse((root.parent / "id-explorer/roc-output").exists())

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
