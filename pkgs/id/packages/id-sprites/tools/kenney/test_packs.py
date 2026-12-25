"""Offline pack tests. Run with python3 -m unittest discover -s tools/kenney."""
import contextlib
import hashlib
import io
import json
from pathlib import Path
import stat
import struct
import tempfile
import unittest
from unittest.mock import patch
import zipfile
import zlib

import packs


def archive(members):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as out:
        for key, value in members.items():
            out.writestr(key, value)
    return data.getvalue()


def png(w=32, h=16):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes((1 + 4 * w) * h))) + chunk(b"IEND", b""))


class CatalogTests(unittest.TestCase):
    def test_snapshot(self):
        entries = json.loads(packs.CATALOG.read_text(encoding="utf-8"))["packs"]
        self.assertGreaterEqual(len(entries), 200)
        self.assertEqual(len(entries), len({p["slug"] for p in entries}))
        for row in entries:
            self.assertRegex(row["slug"], "^" + packs.SLUG + "$")
            self.assertEqual(row["url"], packs.INDEX + "/" + row["slug"])
        with contextlib.redirect_stdout(io.StringIO()) as result:
            packs.main(["list", "Tiny Town"])
        self.assertIn("tiny-town\tTiny Town", result.getvalue())

    def test_discovery_and_duplicate_pages(self):
        pages = {
            packs.INDEX: b'<a href="/assets/tiny-town"><img></a>'
                         b'<a href="https://kenney.nl/assets/tiny-town">Tiny Town</a>'
                         b'<a href="/assets/page%3A2">2</a><a href="/assets/tag:town">tag</a>',
            packs.INDEX + "/page:2": b'<a href="/assets/space-kit">Space Kit</a>'
                                     b'<a href="https://invalid.example/assets/other">Other</a>',
        }
        out = packs.discover(pages.__getitem__, lambda _: None)
        self.assertEqual([x["title"] for x in out["packs"]], ["Space Kit", "Tiny Town"])
        with self.assertRaises(ValueError):
            packs.discover(lambda _: pages[packs.INDEX], lambda _: None)

    def test_cc0_and_origin(self):
        url = "https://kenney.nl/media/pages/assets/tiny-town/1234/town.zip"
        link = f'<a href="{url}">Download</a>'
        cc0 = '<a href="https://creativecommons.org/publicdomain/zero/1.0/">CC0</a>'
        self.assertEqual(packs.release("tiny-town", lambda _: (cc0 + link).encode()), url)
        for page in (link, cc0 + link.replace("kenney.nl", "other.example"),
                     cc0 + link.replace("tiny-town", "another")):
            with self.assertRaises(ValueError):
                packs.release("tiny-town", lambda _: page.encode())
        with self.assertRaises(ValueError):
            packs.official("https://kenney.nl@other.example/asset")

    def test_strict_arguments_before_effects(self):
        with patch.object(packs, "release") as release, contextlib.redirect_stderr(io.StringIO()):
            for extra in (["--sha"], ["--sha=ab"], ["--sha256"], ["--sha256="], ["stray"],
                          ["--grid=sheet.png=0,2"], ["--unknown"]):
                with self.assertRaises(SystemExit) as error:
                    packs.main(["fetch", "tiny-town", "pack"] + extra)
                self.assertEqual(error.exception.code, 2)
            release.assert_not_called()


class PackTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name) / "pack"

    def test_named_atlas_dedup_and_hashes(self):
        body = archive({
            "Sheets/My Art.png": png(), "Copy.png": png(), "Class.svg": b"<svg/>",
            "Sound.ogg": b"audio", "Mesh.obj": b"model",
            "Sheets/atlas.xml": b'<TextureAtlas imagePath="My Art.png">'
                                b'<SubTexture name="jump" x="16" y="0" width="16" height="16"/>'
                                b'</TextureAtlas>',
        })
        pin = hashlib.sha256(body).hexdigest()
        manifest = packs.import_pack("demo", body, self.out, pin)
        self.assertEqual(manifest, json.loads((self.out / "manifest.json").read_text()))
        self.assertEqual(manifest["pack"], {"local": True, "slug": "demo", "archiveSha256": pin})
        files = {a["source"]: a for a in manifest["assets"]}
        for entry in files.values():
            digest = hashlib.sha256((self.out / entry["path"]).read_bytes()).hexdigest()
            self.assertEqual(entry["sha256"], digest)
        self.assertTrue(files["Class.svg"]["path"].endswith(".bin"))
        self.assertEqual(files["Mesh.obj"]["kind"], "model")
        self.assertEqual(files["Sound.ogg"]["kind"], "audio")
        sheet = files["Sheets/My Art.png"]
        self.assertEqual(sheet["name"], "kenney/demo/sheets/my-art.png")
        self.assertEqual(sheet["path"], files["Copy.png"]["path"])
        self.assertEqual(sheet["frames"], [dict(name="jump", x=16, y=0, w=16, h=16)])

    def test_tsx_and_explicit_grid(self):
        body = archive({
            "art.png": png(35, 18),
            "maps/tiles.tsx": b'<tileset tilewidth="16" tileheight="16" spacing="1" margin="1" tilecount="2">'
                              b'<image source="../art.png"/></tileset>',
            "more.png": png(),
        })
        data = packs.import_pack("demo", body, self.out, grids=[packs.grid_arg("more.png=8,8")])
        files = {a["source"]: a for a in data["assets"]}
        self.assertEqual(files["art.png"]["grid"]["columns"], 2)
        self.assertEqual(files["art.png"]["frames"][1], dict(name="1", x=18, y=1, w=16, h=16))
        self.assertEqual(len(files["more.png"]["frames"]), 8)
        self.assertFalse(data["warnings"])

    def test_invalid_descriptors_skip_regions(self):
        body = archive({
            "art.png": png(),
            "a.xml": b'<TextureAtlas imagePath="art.png"><SubTexture name="bad" '
                     b'x="20" y="0" width="16" height="1"/></TextureAtlas>',
            "b.xml": b'<!DOCTYPE abc><TextureAtlas/>',
        })
        out = packs.import_pack("demo", body, self.out)
        self.assertEqual(len(out["warnings"]), 2)
        self.assertTrue(all("frames" not in item for item in out["assets"]))

    def test_real_tiny_town_sheet(self):
        sheet = (packs.CATALOG.parent / "tiny-town" / "town.png").read_bytes()
        info = "Tile size • 16px × 16px\nSpace between tiles • 1px × 1px\n" \
               "Total tiles (horizontal) • 12 tiles\nTotal tiles (vertical) • 11 tiles"
        body = archive({"Tilemap/tilemap_packed.png": sheet, "Tilesheet.txt": info})
        asset = packs.import_pack("tiny-town", body, self.out)["assets"][0]
        self.assertEqual(asset["sha256"], "3a54d99ecde790d4fdea207a3644cf130fc56fa838f1beb1507c185a95b8e902")
        self.assertEqual(len(asset["frames"]), 132)
        self.assertEqual(asset["frames"][37], dict(name="37", x=16, y=48, w=16, h=16))

    def test_rejects_bad_zip_members_and_partial_writes(self):
        symlink = zipfile.ZipInfo("link")
        symlink.external_attr = (stat.S_IFLNK | 0o777) << 16
        for key in ("../a", "/abs", "dir/../file", "c:\\file", "a//b", symlink, "FILE"):
            body = archive({"file": b"one", key: b"two"})
            with self.assertRaises(ValueError):
                packs.import_pack("demo", body, self.out)
            self.assertFalse(self.out.exists())
        with patch.object(packs, "MAX_TOTAL", 2), self.assertRaises(ValueError):
            packs.import_pack("demo", archive({"item": b"too large"}), self.out)
        self.assertFalse(self.out.exists())

    def test_pin_and_existing_output(self):
        body = archive({"file": b"item"})
        with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
            packs.import_pack("demo", body, self.out, "0" * 64)
        self.assertFalse(self.out.exists())
        self.out.mkdir()
        with self.assertRaisesRegex(ValueError, "already exists"):
            packs.import_pack("demo", body, self.out)
