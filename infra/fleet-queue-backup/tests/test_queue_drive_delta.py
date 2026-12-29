#!/usr/bin/env python3
"""Synthetic backup/restore oracle; no Cloudflare or Drive credentials."""

import gzip
import hashlib
import json
import shutil
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bin"))

import fq_common
import queue_drive_delta as delta


class DeltaTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.drive = self.root / "drive"
        self.drive.mkdir()
        self.uploads = []
        self.addCleanup(patch.stopall)
        original = delta.chunks
        patch.object(delta, "chunks", lambda f: original(f, 1024, 150000)).start()
        patch.object(delta, "rclone", self.rclone).start()

    def rclone(self, verb, *args, **kwargs):
        if verb == "lsf":
            directory = Path(args[-1])
            return (
                "".join(
                    f"{p.name};{p.stat().st_size}\n"
                    for p in sorted(directory.iterdir())
                    if p.is_file()
                ).encode()
                if directory.exists()
                else b""
            )
        if verb == "copy":
            src, dst = map(Path, args[-2:])
            for name in (
                Path(args[args.index("--files-from-raw") + 1]).read_text().splitlines()
            ):
                self.rclone("copyto", str(src / name), str(dst / name))
            return b""
        if verb == "copyto":
            src, dst = map(Path, args[-2:])
            if dst.exists():
                if src.read_bytes() != dst.read_bytes():
                    raise AssertionError("attempted mutation")
            else:
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(src, dst)
                if dst.is_relative_to(self.drive):
                    self.uploads.append(dst)
            return b""
        if verb == "cat":
            data = Path(args[-1]).read_bytes()
            return data[: int(args[-2])] if len(args) > 1 else data
        raise AssertionError(verb)

    def snapshot(self, filename, ts="2026-12-27T12:00:00Z", changed=False):
        d = self.root / filename
        d.mkdir()
        counts = {"tasks": 9999 if changed else 10000, "leases": 0, "events": 0}
        out = [
            "CREATE TABLE tasks (id INTEGER PRIMARY KEY, value TEXT);",
            "CREATE TABLE leases (id INTEGER PRIMARY KEY);",
            "CREATE TABLE events (id INTEGER PRIMARY KEY);",
        ]
        for i in range(10000):
            if changed and i == 5200:
                continue
            value = hashlib.sha256(str(i).encode()).hexdigest()
            if changed and i == 5100:
                value = "updated"
            out.append(f"INSERT INTO tasks VALUES ({i},'{value}');")
        out.extend(
            [
                f'CREATE TABLE "{fq_common.META_TABLE}" (key TEXT PRIMARY KEY, value TEXT);',
                f"INSERT INTO \"{fq_common.META_TABLE}\" VALUES ('export', "
                f"""'{json.dumps({"exported_at": ts, "counts": counts})}');""",
            ]
        )
        raw = "\n".join(out).encode()
        archive = d / "queue.sql.gz"
        archive.write_bytes(gzip.compress(raw))
        (d / delta.MANIFEST).write_text(
            json.dumps(
                {
                    "format": 1,
                    "source": "fleet-queue",
                    "exported_at": ts,
                    "tables": counts,
                    "sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
                }
            )
        )
        return d, raw

    def read_manifest(self, key):
        return json.loads((self.drive / key / delta.MANIFEST).read_text())

    def test_noop_and_changed_deleted_rows_restore(self):
        one, raw_one = self.snapshot("one")
        delta.publish(one, str(self.drive), "1-1")
        first = self.read_manifest("1-1")
        self.assertGreater(len(first["chunks"]), 5)
        self.uploads.clear()
        delta.publish(one, str(self.drive), "2-1")
        self.assertEqual([p.name for p in self.uploads], [delta.MANIFEST])
        self.assertEqual(self.read_manifest("2-1"), first)
        self.uploads.clear()
        third, raw_third = self.snapshot("third", "2026-12-28T12:00:00Z", changed=True)
        delta.publish(third, str(self.drive), "3-1")
        third_manifest = self.read_manifest("3-1")
        self.assertGreater(len(self.uploads), 1)
        self.assertLess(len(self.uploads), len(third_manifest["chunks"]) // 2)
        for manifest, raw in [(first, raw_one), (third_manifest, raw_third)]:
            a = self.root / f"restored-{manifest['tables']['tasks']}.gz"
            delta.check_available(str(self.drive), manifest)
            delta.assemble(str(self.drive), manifest, a)
            self.assertEqual(gzip.decompress(a.read_bytes()), raw)
        out = self.root / "restored-9999.gz"
        with sqlite3.connect(":memory:") as db:
            db.executescript(gzip.open(out, "rt").read())
            self.assertIsNone(
                db.execute("SELECT id FROM tasks WHERE id=5200").fetchone()
            )
            self.assertEqual(
                db.execute("SELECT value FROM tasks WHERE id=5100").fetchone(),
                ("updated",),
            )

    def test_missing_or_corrupt_chunk_does_not_publish(self):
        one, _ = self.snapshot("one")
        delta.publish(one, str(self.drive), "1-1")
        first = self.read_manifest("1-1")
        p = self.drive / delta.CHUNK_DIR / delta.chunk_name(first["chunks"][0])
        data = p.read_bytes()
        p.unlink()
        with self.assertRaises(RuntimeError):
            delta.check_available(str(self.drive), first)
        p.write_bytes(bytes([data[0] ^ 1]) + data[1:])
        with self.assertRaises(RuntimeError):
            delta.publish(one, str(self.drive), "2-1")
        self.assertFalse((self.drive / "2-1" / delta.MANIFEST).exists())

    def test_refuse_path_traversal_manifest(self):
        one, _ = self.snapshot("one")
        delta.publish(one, str(self.drive), "1-1")
        first = self.read_manifest("1-1")
        first["chunks"][0]["sha256"] = "../token"
        with self.assertRaises(ValueError):
            delta.check_available(str(self.drive), first)


if __name__ == "__main__":
    unittest.main()
