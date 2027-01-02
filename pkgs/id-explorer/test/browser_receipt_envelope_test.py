import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import browser_receipt_envelope as env
from roc_wasm_provenance import artifact_identity, source_identity


class Envelopes(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.rows = [
            {"schema": 1, "shard": 0, "input_hash": "a" * 32, "members": ["alpha"]},
            {"schema": 1, "shard": 1, "input_hash": "b" * 32, "members": ["beta"]},
        ]
        self.src = self.root / "input"
        self.src.mkdir()
        self.apps = self.root / "apps"
        self.wasm = self.root / "wasm"
        self.wasm.mkdir()
        self.out = self.root / "verified"
        self.receipts = self.root / "producer"
        self.receipts.mkdir()
        entry = self.apps / "alpha/web/main.roc"
        entry.parent.mkdir(parents=True)
        entry.write_text("# fresh")
        module = self.wasm / "alpha-web.wasm"
        module.write_bytes(b"\x00asm\x01\x00\x00\x00")
        (self.receipts / "alpha-web.provenance.json").write_text(
            json.dumps(
                {
                    "schema": 2,
                    "compiler": {"version": "pin", "entrypoint_sha256": "c" * 64},
                    "source": source_identity(entry),
                    "artifact": artifact_identity(module),
                }
            )
        )

    def envelopes(self):
        env.stage(self.rows[0], "complete", self.receipts, self.src / "roc-receipts-0")
        env.stage(
            self.rows[1], "legacy", self.root / "absent", self.src / "roc-receipts-1"
        )

    def collect(self):
        return env.collect_envelopes(
            self.rows, self.src, self.wasm, self.out, self.apps, "pin"
        )

    def test_complete_and_legacy_coverage(self):
        self.envelopes()
        report = self.collect()
        self.assertEqual(report["verifiedApps"], ["alpha"])
        self.assertEqual(report["missingApps"], ["beta"])
        self.assertEqual(len(list(self.out.iterdir())), 1)

    def test_missing_shard_not_treated_as_legacy(self):
        env.stage(self.rows[0], "complete", self.receipts, self.src / "roc-receipts-0")
        with self.assertRaisesRegex(ValueError, "missing or extra"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_status_identity_mismatch_refused(self):
        self.envelopes()
        path = self.src / "roc-receipts-1/status.json"
        value = json.loads(path.read_text())
        value["input_hash"] = "d" * 32
        path.write_text(json.dumps(value))
        with self.assertRaisesRegex(ValueError, "wrong receipt envelope identity"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_legacy_cannot_hide_receipt_dir(self):
        with self.assertRaisesRegex(ValueError, "legacy shard unexpectedly"):
            env.stage(
                self.rows[0], "legacy", self.receipts, self.src / "roc-receipts-0"
            )
        self.envelopes()
        (self.src / "roc-receipts-1/receipts").mkdir()
        with self.assertRaisesRegex(ValueError, "extra or missing"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_complete_shard_cannot_hide_missing_file(self):
        self.envelopes()
        (self.src / "roc-receipts-0/receipts/alpha-web.provenance.json").unlink()
        with self.assertRaisesRegex(ValueError, "incomplete receipt-member"):
            self.collect()
        self.assertFalse(self.out.exists())

    def test_workflow_preserves_existing_module_cache_key_and_separate_receipts(self):
        root = Path(__file__).resolve().parents[3]
        wf = (root / ".github/workflows/id-explorer-deploy.yml").read_text()
        self.assertIn(
            "key: roc-web-wasm-v2-shard-${{ matrix.shard }}-${{ steps.shard-hash.outputs.hash }}",
            wf,
        )
        self.assertIn("python3 browser_receipt_build.py", wf)
        self.assertIn("pattern: roc-receipts-*", wf)
        self.assertIn("--receipt-dir pkgs/id-explorer/roc-verified-receipts", wf)
        self.assertIn(
            'if [[ "$WASM_HIT" == true && "$RECEIPT_HIT" != true ]]; then state=legacy; fi',
            wf,
        )


if __name__ == "__main__":
    unittest.main()
