"""Tests for generate_app_media.py (strict #3352 CLI, determinism, GIF/PNG validity)."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image

SCRIPT = Path(__file__).resolve().parent / "generate_app_media.py"


class GenerateAppMediaTests(unittest.TestCase):
    def run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), *args],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_strict_cli_rejects_bad_args_with_exit_2(self) -> None:
        bad_cases = [
            (),
            ("--write", "--check"),
            ("--unknown-flag",),
            ("--write", "stray-positional"),
            ("--write", "--limit"),
            ("--write", "--limit=0"),
            ("--write", "--limit=abc"),
            ("--write", "--app"),
            ("--write", "--apps-dir="),
        ]
        for args in bad_cases:
            with self.subTest(args=args):
                res = self.run_cli(*args)
                self.assertEqual(res.returncode, 2, f"args={args} stdout={res.stdout} stderr={res.stderr}")

    def test_write_and_check_produce_valid_png_and_animated_gif(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            store_dir = root / "store"
            sample = apps_dir / "sample-arcade"
            (sample / "game").mkdir(parents=True)
            (sample / "app.toml").write_text(
                '[app]\nid = "sample-arcade"\nname = "Sample Arcade"\nprimary_genre = "arcade"\n'
                'genres = ["arcade"]\n[platforms]\nsupported = ["roc-world", "roc-web-wasm", "roc-stdio"]\n',
                encoding="utf-8",
            )
            (sample / "game" / "Game.roc").write_text(
                'cmd = "fire"\n',
                encoding="utf-8",
            )

            write_res = self.run_cli("--write", "--apps-dir", str(apps_dir), "--store-dir", str(store_dir))
            self.assertEqual(write_res.returncode, 0, write_res.stderr)

            shot_path = store_dir / "screenshots" / "sample-arcade.png"
            gif_path = store_dir / "demos" / "sample-arcade.gif"
            self.assertTrue(shot_path.is_file())
            self.assertTrue(gif_path.is_file())
            with Image.open(shot_path) as im:
                self.assertEqual(im.format, "PNG")
                self.assertEqual(im.size, (320, 200))
            with Image.open(gif_path) as im:
                self.assertEqual(im.format, "GIF")
                self.assertEqual(im.size, (160, 100))
                self.assertGreaterEqual(getattr(im, "n_frames", 1), 4)
            for idx in (1, 2, 3):
                frame_path = store_dir / "demos" / "sample-arcade" / f"frame-{idx:02d}.png"
                self.assertTrue(frame_path.is_file())
                with Image.open(frame_path) as im:
                    self.assertEqual(im.format, "PNG")
                    self.assertEqual(im.size, (160, 100))

            check_res = self.run_cli("--check", "--apps-dir", str(apps_dir), "--store-dir", str(store_dir))
            self.assertEqual(check_res.returncode, 0, check_res.stderr)

            # Mutating an asset must make --check fail with exit 1.
            shot_path.write_bytes(b"corrupt")
            drift_res = self.run_cli("--check", "--apps-dir", str(apps_dir), "--store-dir", str(store_dir))
            self.assertEqual(drift_res.returncode, 1)


if __name__ == "__main__":
    unittest.main()
