from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import browser_receipt_build as producer
from roc_wasm_provenance import digest, read_receipt


class Producer(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "id"
        self.out = Path(temp.name) / "roc-output"
        self.receipts = Path(temp.name) / "roc-receipt-output"
        self.stage = self.root / "examples/roc-web-wasm/web/apps"
        self.stage.mkdir(parents=True)
        self.names = ["alpha", "beta"]
        self.roc = Path(temp.name) / "roc"
        self.roc.write_bytes(b"compiler")
        self.identity = {"version": "pin", "entrypoint_sha256": digest(self.roc)}
        for name in self.names:
            web = self.root / "apps" / name / "web"
            web.mkdir(parents=True)
            (web / "main.roc").write_text("# " + name)
            (web / "build.sh").write_text("# recipe")

    def runner(self, env):
        self.assertEqual(env["ROC"], str(self.roc))
        self.out.mkdir()
        for name in self.names:
            file = name + "-web.wasm"
            data = b"\x00asm\x01\x00\x00\x00" + name.encode()
            for directory in (self.out, self.stage, self.root / "apps" / name / "web"):
                (directory / file).write_bytes(data)

    def produce(self, run=None):
        return producer.observe_build(
            self.root,
            self.names,
            self.out,
            self.receipts,
            self.roc,
            "pin",
            run or self.runner,
        )

    def test_fresh_final_bytes_emit_exact_receipts_without_touching_wasm(self):
        with patch.object(producer, "compiler_identity", return_value=self.identity):
            records = self.produce()
        self.assertEqual(set(records), set(self.names))
        self.assertEqual(
            set(p.name for p in self.receipts.iterdir()),
            {n + producer.SUFFIX for n in self.names},
        )
        for name in self.names:
            record = read_receipt(self.receipts / (name + producer.SUFFIX))
            self.assertEqual(
                record["artifact"]["sha256"], digest(self.out / (name + "-web.wasm"))
            )
            self.assertEqual(record["compiler"], self.identity)

    def test_old_output_refuses_even_without_receipts(self):
        self.out.mkdir()
        with (
            patch.object(producer, "compiler_identity", return_value=self.identity),
            self.assertRaisesRegex(ValueError, "existing shard output"),
        ):
            self.produce()
        self.assertFalse(self.receipts.exists())

    def test_old_local_or_staged_module_refuses(self):
        (self.stage / "alpha-web.wasm").write_bytes(b"old")
        with (
            patch.object(producer, "compiler_identity", return_value=self.identity),
            self.assertRaisesRegex(ValueError, "pre-existing Wasm"),
        ):
            self.produce()
        self.assertFalse(self.out.exists())

    def test_mismatched_final_copy_or_mutated_source_refuses(self):
        def mismatch(env):
            self.runner(env)
            (self.stage / "alpha-web.wasm").write_bytes(
                b"\x00asm\x01\x00\x00\x00changed"
            )

        with (
            patch.object(producer, "compiler_identity", return_value=self.identity),
            self.assertRaisesRegex(ValueError, "final output copies differ"),
        ):
            self.produce(mismatch)
        self.assertFalse(self.receipts.exists())

    def test_source_drift_refuses(self):
        def drift(env):
            self.runner(env)
            (self.root / "apps/alpha/web/main.roc").write_text("# changed")

        with (
            patch.object(producer, "compiler_identity", return_value=self.identity),
            self.assertRaisesRegex(ValueError, "source or recipe changed"),
        ):
            self.produce(drift)
        self.assertFalse(self.receipts.exists())

    def test_compiler_drift_refuses(self):
        altered = {**self.identity, "entrypoint_sha256": "b" * 64}
        with (
            patch.object(
                producer, "compiler_identity", side_effect=[self.identity, altered]
            ),
            self.assertRaisesRegex(ValueError, "compiler identity changed"),
        ):
            self.produce()
        self.assertFalse(self.receipts.exists())


if __name__ == "__main__":
    unittest.main()
