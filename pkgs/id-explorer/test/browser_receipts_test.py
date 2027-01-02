import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import browser_receipts as receipts
from roc_wasm_provenance import artifact_identity, source_identity


class ReceiptCollection(unittest.TestCase):
    def setUp(self):
        self.tmp = TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.src = self.root / "input"
        self.wasm = self.root / "wasm"
        self.apps = self.root / "apps"
        self.out = self.root / "out"
        self.src.mkdir()
        self.wasm.mkdir()
        self.parts = [["alpha", "beta"], ["gamma"]]
        for name in ["alpha", "beta", "gamma"]:
            entry = self.apps / name / "web/main.roc"
            entry.parent.mkdir(parents=True)
            entry.write_text("# " + name)
            (self.wasm / (name + "-web.wasm")).write_bytes(
                b"\x00asm\x01\x00\x00\x00" + name.encode()
            )

    def receipt(self, name, shard):
        directory = self.src / f"roc-receipts-{shard}"
        directory.mkdir(exist_ok=True)
        path = directory / (name + receipts.SUFFIX)
        record = {
            "schema": 2,
            "compiler": {"version": "pin", "entrypoint_sha256": "a" * 64},
            "source": source_identity(self.apps / name / "web/main.roc"),
            "artifact": artifact_identity(self.wasm / (name + "-web.wasm")),
        }
        path.write_text(json.dumps(record))
        return path

    def collect(self):
        return receipts.collect(
            self.parts, self.src, self.wasm, self.out, self.apps, "pin"
        )

    def test_missing_legacy_shard_is_explicit_not_invented(self):
        a = self.receipt("alpha", 0)
        self.receipt("beta", 0)
        report = self.collect()
        self.assertEqual(
            report,
            {
                "verifiedApps": ["alpha", "beta"],
                "missingApps": ["gamma"],
                "verifiedShards": ["roc-receipts-0"],
                "missingShards": ["roc-receipts-1"],
            },
        )
        self.assertEqual((self.out / a.name).read_bytes(), a.read_bytes())
        self.assertFalse((self.out / ("gamma" + receipts.SUFFIX)).exists())
        with self.assertRaises(FileExistsError):
            self.collect()

    def test_present_shard_must_be_complete(self):
        self.receipt("alpha", 0)
        with self.assertRaisesRegex(ValueError, "missing or extra"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_wrong_shard_refused(self):
        self.receipt("gamma", 0)
        with self.assertRaisesRegex(ValueError, "missing or extra"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_bad_receipt_or_selected_module_refused(self):
        a = self.receipt("alpha", 0)
        self.receipt("beta", 0)
        original = json.loads(a.read_text())
        for key, field in [
            ("source", "sha256"),
            ("artifact", "sha256"),
            ("compiler", "version"),
        ]:
            record = json.loads(json.dumps(original))
            record[key][field] = "b" * 64
            a.write_text(json.dumps(record))
            with self.assertRaises(ValueError):
                self.collect()
            self.assertFalse(self.out.exists())
        a.write_text(json.dumps(original))
        (self.wasm / "alpha-web.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00changed")
        with self.assertRaisesRegex(ValueError, "staged Wasm"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_empty_legacy_cohort_has_no_receipts(self):
        report = self.collect()
        self.assertEqual(report["verifiedApps"], [])
        self.assertEqual(report["missingApps"], ["alpha", "beta", "gamma"])
        self.assertEqual(list(self.out.iterdir()), [])

    def test_unknown_shard_or_symlink_refused(self):
        (self.src / "roc-receipts-9").mkdir()
        with self.assertRaisesRegex(ValueError, "unknown receipt shard"):
            self.collect()
        (self.src / "roc-receipts-9").rmdir()
        a = self.receipt("alpha", 0)
        self.receipt("beta", 0)
        a.unlink()
        a.symlink_to(self.apps / "alpha/web/main.roc")
        with self.assertRaisesRegex(ValueError, "regular receipt"):
            self.collect()
        self.assertFalse(self.out.exists())


if __name__ == "__main__":
    unittest.main()
