"""Tests for generate_app_media.py (strict #3352 CLI, real view rendering, PyAV H.264 MP4, GIF, icon tiers)."""

from __future__ import annotations

import base64
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import av
from PIL import Image, ImageDraw

SCRIPT = Path(__file__).resolve().parent / "generate_app_media.py"


def _make_sample_png_b64(color: tuple[int, int, int], label: str) -> str:
    im = Image.new("RGB", (640, 400), color)
    draw = ImageDraw.Draw(im)
    draw.rectangle([20, 20, 620, 380], outline=(240, 240, 250), width=3)
    draw.text((40, 40), label, fill=(255, 255, 255))
    buf = io.BytesIO()
    im.save(buf, format="PNG")
    return base64.b64encode(buf.getvalue()).decode("ascii")


def _write_sample_captures(captures_dir: Path) -> None:
    captures_dir.mkdir(parents=True, exist_ok=True)

    # 1. screen/1 capture (real cell grid + xterm-256 styles)
    screen_cap = {
        "schema": "id.live-capture/v1",
        "id": "sample-screen",
        "kind": "roc-wasm",
        "surface": "screen",
        "distinct_count": 4,
        "frames": [
            {
                "label": f"Step {i}",
                "input": f"key-{i}",
                "raw_sha256": f"s{i}",
                "parsed": {
                    "kind": "screen",
                    "version": 1,
                    "width": 32,
                    "height": 8,
                    "rows": [
                        f"ASTEROIDS S:{i * 10} L:3 W1/5       ",
                        "+------------------------------+",
                        "|     *         ^              |",
                        f"|        {' ' * i}O                     |",
                        "|                              |",
                        "|   [SPACE] FIRE   [WASD] MOVE |",
                        "+------------------------------+",
                        "READY                           ",
                    ],
                    "styles": [
                        [{"x": 0, "length": 25, "fg": 226, "bg": 0, "bold": True}],
                        [],
                        [{"x": 16, "length": 1, "fg": 51, "bg": 0, "bold": True}],
                        [],
                        [],
                        [],
                        [],
                        [],
                    ],
                    "tokens": [],
                },
            }
            for i in range(4)
        ],
    }
    (captures_dir / "sample-screen.json").write_text(json.dumps(screen_cap), encoding="utf-8")

    # 2. semantic/1 capture
    semantic_cap = {
        "schema": "id.live-capture/v1",
        "id": "sample-semantic",
        "kind": "roc-wasm",
        "surface": "semantic",
        "distinct_count": 4,
        "frames": [
            {
                "label": f"Calc {i}",
                "input": f"eval {i}+2",
                "raw_sha256": f"m{i}",
                "parsed": {
                    "kind": "semantic",
                    "version": 1,
                    "title": "Calculator",
                    "actions": [
                        {"id": "eval", "action": "eval 2+2", "label": "Evaluate"},
                        {"id": "clear", "action": "clear", "label": "Clear"},
                    ],
                    "root": {
                        "kind": "document",
                        "children": [
                            {
                                "kind": "page",
                                "children": [
                                    {"kind": "heading", "text": "Calculator"},
                                    {"kind": "text", "text": f"Display: {i + 2}"},
                                    {
                                        "kind": "list",
                                        "children": [{"kind": "item", "text": f"{i} + 2 = {i + 2}"}],
                                    },
                                ],
                            }
                        ],
                    },
                },
            }
            for i in range(4)
        ],
    }
    (captures_dir / "sample-semantic.json").write_text(json.dumps(semantic_cap), encoding="utf-8")

    # 3. text/1 capture
    text_cap = {
        "schema": "id.live-capture/v1",
        "id": "sample-text",
        "kind": "roc-wasm",
        "surface": "text",
        "distinct_count": 4,
        "frames": [
            {
                "label": f"Turn {i}",
                "input": f"step {i}",
                "raw_sha256": f"t{i}",
                "parsed": {
                    "kind": "text",
                    "version": 1,
                    "width": 60,
                    "lines": [
                        "SAMPLE TEXT TERMINAL",
                        f"Turn: {i + 1}",
                        "Command: explore north",
                        "Status: OK",
                    ],
                    "text": f"SAMPLE TEXT TERMINAL\nTurn: {i + 1}\nStatus: OK",
                },
            }
            for i in range(4)
        ],
    }
    (captures_dir / "sample-text.json").write_text(json.dumps(text_cap), encoding="utf-8")

    # 4. html-png capture
    html_cap = {
        "schema": "id.live-capture/v1",
        "id": "sample-html",
        "kind": "html-service",
        "surface": "html-png",
        "distinct_count": 4,
        "frames": [
            {
                "label": f"View {i}",
                "input": f"click-{i}",
                "raw_sha256": f"h{i}",
                "width": 640,
                "height": 400,
                "png_base64": _make_sample_png_b64((20 + i * 25, 40, 70), f"HTML View {i}"),
            }
            for i in range(4)
        ],
    }
    (captures_dir / "sample-html.json").write_text(json.dumps(html_cap), encoding="utf-8")


class GenerateAppMediaTests(unittest.TestCase):
    def run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), *args],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_no_synthetic_mockup_strings_in_generator(self) -> None:
        src = SCRIPT.read_text(encoding="utf-8")
        for forbidden in ("PRESS START", "DEMO 1/3", "SCORE 150", "_draw_scene"):
            self.assertNotIn(forbidden, src)

    def test_strict_cli_rejects_bad_args_with_exit_2(self) -> None:
        bad_cases = [
            (),
            ("--write", "--check"),
            ("--unknown-flag",),
            ("--write", "stray-positional"),
            ("--write", "--limit"),
            ("--write", "--limit=0"),
            ("--write", "--limit=abc"),
            ("--write", "--jobs=0"),
            ("--write", "--jobs=abc"),
            ("--write", "--app"),
            ("--write", "--apps-dir="),
            ("--write", "--captures-dir="),
        ]
        for args in bad_cases:
            with self.subTest(args=args):
                res = self.run_cli(*args)
                self.assertEqual(res.returncode, 2, f"args={args} stdout={res.stdout} stderr={res.stderr}")

    def test_write_and_check_all_surface_types_including_mp4_and_icon_tiers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            store_dir = root / "store"
            captures_dir = root / "captures"
            app_ids = ("sample-screen", "sample-semantic", "sample-text", "sample-html")
            for aid in app_ids:
                d = apps_dir / aid
                d.mkdir(parents=True)
                (d / "app.toml").write_text(
                    f'[app]\nid = "{aid}"\nname = "{aid.title()}"\n',
                    encoding="utf-8",
                )
            _write_sample_captures(captures_dir)

            write_res = self.run_cli(
                "--write",
                "--apps-dir", str(apps_dir),
                "--store-dir", str(store_dir),
                "--captures-dir", str(captures_dir),
                "--jobs", "2",
            )
            self.assertEqual(write_res.returncode, 0, write_res.stderr)

            for aid in app_ids:
                shot_path = store_dir / "screenshots" / f"{aid}.png"
                gif_path = store_dir / "demos" / f"{aid}.gif"
                mp4_path = store_dir / "demos" / f"{aid}.mp4"
                self.assertTrue(shot_path.is_file(), aid)
                self.assertTrue(gif_path.is_file(), aid)
                self.assertTrue(mp4_path.is_file(), aid)

                with Image.open(shot_path) as im:
                    self.assertEqual(im.format, "PNG")
                    self.assertEqual(im.size, (320, 200))

                with Image.open(gif_path) as im:
                    self.assertEqual(im.format, "GIF")
                    self.assertEqual(im.size, (160, 100))
                    self.assertGreaterEqual(getattr(im, "n_frames", 1), 4)

                with av.open(str(mp4_path)) as container:
                    vs = [s for s in container.streams if s.type == "video"][0]
                    self.assertEqual(vs.codec_context.name, "h264")
                    self.assertEqual(vs.codec_context.pix_fmt, "yuv420p")
                    self.assertEqual((vs.width, vs.height), (160, 100))
                    decoded = sum(1 for _ in container.decode(video=0))
                    self.assertGreaterEqual(decoded, 4)

                # Verify +faststart: moov atom must precede mdat atom.
                sys.path.insert(0, str(SCRIPT.parent))
                import generate_app_media as gam
                atoms = gam._mp4_top_level_atoms(mp4_path.read_bytes())
                self.assertIn("moov", atoms, f"{aid}: missing moov in {atoms}")
                self.assertIn("mdat", atoms, f"{aid}: missing mdat in {atoms}")
                self.assertLess(atoms.index("moov"), atoms.index("mdat"), f"{aid}: moov not before mdat ({atoms})")

                for idx in (1, 2, 3):
                    frame_path = store_dir / "demos" / aid / f"frame-{idx:02d}.png"
                    self.assertTrue(frame_path.is_file())
                    with Image.open(frame_path) as im:
                        self.assertEqual(im.format, "PNG")
                        self.assertEqual(im.size, (160, 100))

                for tier in (32, 64, 128):
                    icon_path = store_dir / "cabinet-icons" / f"{aid}-{tier}.png"
                    self.assertTrue(icon_path.is_file())
                    with Image.open(icon_path) as im:
                        self.assertEqual(im.format, "PNG")
                        self.assertEqual(im.size, (tier, tier))

            check_res = self.run_cli(
                "--check",
                "--apps-dir", str(apps_dir),
                "--store-dir", str(store_dir),
                "--jobs", "2",
            )
            self.assertEqual(check_res.returncode, 0, check_res.stderr)

            # Replacing an MP4 with a valid H.264 MP4 lacking +faststart (mdat before moov) must fail --check with exit 1.
            non_faststart_buf = io.BytesIO()
            with av.open(non_faststart_buf, mode="w", format="mp4") as container:
                stream = container.add_stream("libx264", rate=2)
                stream.width = 160
                stream.height = 100
                stream.pix_fmt = "yuv420p"
                stream.options = {"crf": "28", "preset": "ultrafast"}
                for i in range(4):
                    vf = av.VideoFrame.from_image(Image.new("RGB", (160, 100), (20 + i * 30, 30, 50)))
                    for _ in range(2):
                        for pkt in stream.encode(vf):
                            container.mux(pkt)
                for pkt in stream.encode():
                    container.mux(pkt)
            non_faststart_bytes = non_faststart_buf.getvalue()
            nf_atoms = gam._mp4_top_level_atoms(non_faststart_bytes)
            self.assertGreater(nf_atoms.index("moov"), nf_atoms.index("mdat"), f"expected non-faststart test fixture: {nf_atoms}")
            (store_dir / "demos" / "sample-semantic.mp4").write_bytes(non_faststart_bytes)
            nf_res = self.run_cli(
                "--check",
                "--apps-dir", str(apps_dir),
                "--store-dir", str(store_dir),
            )
            self.assertEqual(nf_res.returncode, 1)
            self.assertIn("faststart", nf_res.stderr)

            # Corrupting an MP4 must make --check fail with exit 1.
            (store_dir / "demos" / "sample-screen.mp4").write_bytes(b"not-an-mp4")
            drift_res = self.run_cli(
                "--check",
                "--apps-dir", str(apps_dir),
                "--store-dir", str(store_dir),
            )
            self.assertEqual(drift_res.returncode, 1)

    def test_text_frame_with_embedded_semantic_json_renders_via_semantic_renderer(self) -> None:
        sys.path.insert(0, str(SCRIPT.parent))
        import generate_app_media as gam

        sem_obj_0 = {
            "kind": "semantic",
            "version": 1,
            "title": "Subnet Calculator",
            "actions": [{"id": "example", "label": "Example"}],
            "root": {
                "kind": "document",
                "children": [
                    {
                        "kind": "page",
                        "children": [
                            {"kind": "heading", "text": "Subnet Calculator"},
                            {"kind": "text", "text": "Enter a network such as 192.168.1.0/26."},
                        ],
                    }
                ],
            },
        }
        sem_obj_1 = {
            "kind": "semantic",
            "version": 1,
            "title": "Subnet Calculator",
            "actions": [{"id": "example", "label": "Example"}],
            "root": {
                "kind": "document",
                "children": [
                    {
                        "kind": "page",
                        "children": [
                            {"kind": "heading", "text": "Subnet Calculator"},
                            {"kind": "text", "text": "500 hosts need a /23"},
                            {"kind": "text", "text": "Netmask: 255.255.254.0"},
                            {"kind": "text", "text": "Addresses: 512, 510 usable hosts"},
                        ],
                    }
                ],
            },
        }
        frame_0 = {
            "label": "Launch",
            "parsed": {
                "kind": "text",
                "text": json.dumps(sem_obj_0, separators=(",", ":"))
                + "\nGOAL: size the network cleanly.\nButtons: [example] [next] [challenge] [reset]",
            },
        }
        frame_1 = {
            "label": "Hosts",
            "parsed": {
                "kind": "text",
                "text": json.dumps(sem_obj_1, separators=(",", ":"))
                + "\nGOAL: size the network cleanly.\nButtons: [example] [next] [challenge] [reset]",
            },
        }

        img_0 = gam.render_captured_frame(frame_0, "Subnet Calculator")
        img_1 = gam.render_captured_frame(frame_1, "Subnet Calculator")
        raw_text_img = gam._render_text_view(frame_0["parsed"], "Subnet Calculator", "Launch")

        # Must NOT match raw text renderer (which would draw raw JSON on green-on-black).
        self.assertNotEqual(img_0.tobytes(), raw_text_img.tobytes())
        # Body area (below 30px header bar) must differ visually across frames.
        body_0 = img_0.crop((0, 32, 640, 400)).tobytes()
        body_1 = img_1.crop((0, 32, 640, 400)).tobytes()
        self.assertNotEqual(body_0, body_1)
        # Background pixel in semantic panel must match semantic renderer theme, not DOS/TEXT green-black.
        self.assertEqual(img_0.getpixel((4, 36)), (14, 20, 32))

    def test_unknown_app_id_mixed_with_valid_exits_2(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            store_dir = root / "store"
            (apps_dir / "valid-app").mkdir(parents=True)
            (apps_dir / "valid-app" / "app.toml").write_text(
                '[app]\nid = "valid-app"\nname = "Valid"\n',
                encoding="utf-8",
            )
            res = self.run_cli(
                "--check",
                "--apps-dir", str(apps_dir),
                "--store-dir", str(store_dir),
                "--app", "valid-app",
                "--app", "unknown_id",
            )
            self.assertEqual(res.returncode, 2, f"stdout={res.stdout} stderr={res.stderr}")
            self.assertIn("unknown_id", res.stderr)

    def test_missing_capture_fails_without_synthetic_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            store_dir = root / "store"
            captures_dir = root / "empty-captures"
            captures_dir.mkdir()
            (apps_dir / "uncaptured-app").mkdir(parents=True)
            (apps_dir / "uncaptured-app" / "app.toml").write_text(
                '[app]\nid = "uncaptured-app"\nname = "Uncaptured"\n',
                encoding="utf-8",
            )
            res = self.run_cli(
                "--write",
                "--apps-dir", str(apps_dir),
                "--store-dir", str(store_dir),
                "--captures-dir", str(captures_dir),
            )
            self.assertEqual(res.returncode, 1)
            self.assertFalse((store_dir / "screenshots" / "uncaptured-app.png").exists())


if __name__ == "__main__":
    unittest.main()
