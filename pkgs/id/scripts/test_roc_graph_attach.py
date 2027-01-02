"""Unit tests for roc_graph_attach.py (ID provenance graph attachment for repo-generated Roc apps)."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import roc_graph_attach as tool


def write_fixture_app(apps_dir: Path, app_id: str, *, with_wasm: bool = True,
                      with_source: bool = True, with_schema3: bool = False) -> Path:
    app_dir = apps_dir / app_id
    app_dir.mkdir(parents=True)
    (app_dir / "app.toml").write_text(
        f'[app]\nid = "{app_id}"\nname = "{app_id.title()}"\nversion = "0.1.0"\n',
        encoding="utf-8",
    )
    if with_source:
        (app_dir / "web").mkdir(exist_ok=True)
        (app_dir / "web" / "main.roc").write_text("# roc fixture\n", encoding="utf-8")
    if with_wasm:
        (app_dir / "web").mkdir(exist_ok=True)
        (app_dir / "web" / f"{app_id}-web.wasm").write_bytes(b"\x00asm\x01\x00\x00\x00" + app_id.encode())
    if with_schema3:
        (app_dir / "web" / "provenance.json").write_text(json.dumps({
            "schema": 3,
            "compiler": {"version": "0.0.1-test", "entrypoint_sha256": "a" * 64},
            "source": {"name": "main.roc", "sha256": tool.sha256_file(app_dir / "web/main.roc")},
            "raw_artifact": {"name": "module.wasm", "sha256": "c" * 64},
            "post_process": {"tool": "wasm-opt", "version": "119", "flags": ["-Os"]},
            "artifact": {"name": "module.wasm", "sha256": tool.sha256_file(app_dir / "web" / f"{app_id}-web.wasm")},
        }), encoding="utf-8")
    return app_dir


class RocGraphAttachTests(unittest.TestCase):
    def test_emits_all_five_relations_and_rebases_refs_across_apps(self):
        # Oracle: combined operations envelope contains valid $N references in bounds
        # and all five required link relations (manifest-for, built-from, sbom-for,
        # attests, published-as) for both wasm and non-wasm apps.
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            write_fixture_app(apps_dir, "alpha", with_wasm=True, with_schema3=True)
            write_fixture_app(apps_dir, "beta", with_wasm=False, with_source=True)
            out_ops = root / "out" / "ops.json"
            out_cat = root / "out" / "packaged-provenance.json"
            with redirect_stdout(StringIO()):
                rc = tool.main([
                    "--apps-dir", str(apps_dir),
                    "--out-ops", str(out_ops),
                    "--out-catalog", str(out_cat),
                    "--compiler-pin", "0.0.1-test",
                ])
            self.assertEqual(rc, 0)
            ops_doc = json.loads(out_ops.read_text(encoding="utf-8"))
            ops = ops_doc["operations"]
            self.assertEqual(ops_doc["schema"], "id.roc.graph-ops/v1")
            relations = {op["relation"] for op in ops if op["op"] == "link"}
            self.assertEqual(
                relations,
                {"manifest-for", "built-from", "sbom-for", "attests", "published-as"},
            )
            for idx, op in enumerate(ops):
                for field in ("from", "to", "subject"):
                    val = op.get(field)
                    if isinstance(val, str) and val.startswith("$"):
                        target = int(val[1:])
                        self.assertGreaterEqual(target, 0)
                        self.assertLess(target, idx)

            cat = json.loads(out_cat.read_text(encoding="utf-8"))
            self.assertEqual(cat["count"], 2)
            self.assertIsNotNone(cat["apps"]["alpha"]["wasm"])
            self.assertIsNone(cat["apps"]["beta"]["wasm"])
            self.assertTrue(cat["apps"]["alpha"]["provenanceGraphId"].startswith("content/raw-blake3-256."))
            self.assertIn("rawArtifact", cat["apps"]["alpha"]["record"])
            self.assertIn("postProcess", cat["apps"]["alpha"]["record"])
            self.assertEqual(cat["apps"]["alpha"]["record"]["compilerEntrypointSha256"], "a" * 64)
            self.assertEqual(cat["apps"]["alpha"]["record"]["receiptCompilerVersion"], "0.0.1-test")
            self.assertIsNone(cat["apps"]["beta"]["record"]["receiptSchema"])
            self.assertNotIn("compilerEntrypointSha256", cat["apps"]["beta"]["record"])


    def test_receipt_must_bind_selected_release_bytes(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            app = write_fixture_app(root / "apps", "alpha", with_schema3=True)
            release = root / "release"
            release.mkdir()
            staged = release / "alpha-web.wasm"
            staged.write_bytes((app / "web/alpha-web.wasm").read_bytes())
            receipt = app / "web/provenance.json"
            initial = json.loads(receipt.read_text())
            for field, key, value, reason in (
                ("compiler", "version", "wrong", "compiler version"),
                ("source", "sha256", "e" * 64, "source entry"),
                ("artifact", "sha256", "e" * 64, "selected Wasm"),
            ):
                with self.subTest(field=field):
                    changed = json.loads(json.dumps(initial))
                    changed[field][key] = value
                    receipt.write_text(json.dumps(changed))
                    with self.assertRaisesRegex(ValueError, reason):
                        tool.scan_app(app, release, None, "0.0.1-test", None)
            receipt.write_text(json.dumps(initial))
            staged.write_bytes(b"\x00asm\x01\x00\x00\x00modified")
            with self.assertRaisesRegex(ValueError, "selected Wasm"):
                tool.scan_app(app, release, None, "0.0.1-test", None)
            staged.write_bytes((app / "web/alpha-web.wasm").read_bytes())
            receipt.write_text('{"schema":3,"schema":3}')
            with self.assertRaisesRegex(ValueError, "duplicate field"):
                tool.scan_app(app, release, None, "0.0.1-test", None)
            receipt.unlink()
            receipt.mkdir()
            with self.assertRaisesRegex(ValueError, "regular file"):
                tool.scan_app(app, release, None, "0.0.1-test", None)

    def test_explicit_staged_receipt_intake_and_ambiguity(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps = root / "apps"
            app = write_fixture_app(apps, "alpha", with_schema3=True)
            write_fixture_app(apps, "beta")
            wasm = root / "wasm"
            wasm.mkdir()
            receipts = root / "receipts"
            receipts.mkdir()
            local = app / "web/provenance.json"
            staged = receipts / "alpha-web.provenance.json"
            local.rename(staged)
            original = staged.read_text()
            module = wasm / "alpha-web.wasm"
            module.write_bytes((app / "web/alpha-web.wasm").read_bytes())
            out_ops, out_cat = root / "ops.json", root / "catalog.json"
            args = ["--apps-dir", str(apps), "--wasm-dir", str(wasm),
                    "--receipt-dir", str(receipts), "--compiler-pin", "0.0.1-test",
                    "--out-ops", str(out_ops), "--out-catalog", str(out_cat)]
            with redirect_stdout(StringIO()):
                self.assertEqual(tool.main(args), 0)
            catalog = json.loads(out_cat.read_text())["apps"]
            self.assertEqual(catalog["alpha"]["record"]["compilerEntrypointSha256"], "a" * 64)
            self.assertIsNone(catalog["beta"]["record"]["receiptSchema"])
            published = out_cat.read_bytes()
            # An ambiguity, absent exact staged Wasm, legacy receipt, unknown
            # app or symlink must not replace a previously exported catalog.
            def reject(reason):
                with redirect_stderr(StringIO()) as err:
                    self.assertEqual(tool.main(args), 1)
                self.assertIn(reason, err.getvalue())
                self.assertEqual(out_cat.read_bytes(), published)
            local.write_text(original)
            reject("ambiguous")
            local.unlink()
            module.unlink()
            reject("selected staged Wasm")
            module.write_bytes((app / "web/alpha-web.wasm").read_bytes())
            data = json.loads(original)
            staged.write_text(json.dumps({key: data[key] for key in ("compiler", "artifact")} | {"schema": 1}))
            reject("source-bound")
            staged.write_text(original)
            unexpected = receipts / "unknown-web.provenance.json"
            unexpected.write_text(original)
            reject("unknown apps")
            unexpected.unlink()
            staged.unlink()
            staged.symlink_to(app / "web/main.roc")
            reject("invalid staged provenance entry")

    def test_strict_3352_argument_contract(self):
        # Oracle: unknown flags and empty paths exit 2 before touching files.
        for bad in (
            ["--unknown"],
            ["--apps-dir", "", "--out-ops", "a.json", "--out-catalog", "b.json"],
            ["--apps-dir", "apps", "--out-ops", "  ", "--out-catalog", "b.json"],
        ):
            with self.subTest(bad=bad), redirect_stderr(StringIO()), self.assertRaises(SystemExit) as ctx:
                tool.main(bad)
            self.assertEqual(ctx.exception.code, 2)

    def test_source_date_epoch_determinism(self):
        # Oracle: SOURCE_DATE_EPOCH produces deterministic UTC ISO timestamp and byte-identical outputs.
        import os
        import tempfile
        from unittest import mock
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            app = apps_dir / "alpha"
            app.mkdir(parents=True)
            (app / "app.toml").write_text('[app]\nid = "alpha"\nversion = "1.0.0"\n', encoding="utf-8")
            ops1, cat1 = root / "ops1.json", root / "cat1.json"
            ops2, cat2 = root / "ops2.json", root / "cat2.json"
            with mock.patch.dict(os.environ, {"SOURCE_DATE_EPOCH": "1700000000"}):
                with redirect_stdout(StringIO()):
                    self.assertEqual(tool.main(["--apps-dir", str(apps_dir), "--out-ops", str(ops1), "--out-catalog", str(cat1), "--compiler-pin", "0.0.1-test"]), 0)
                    self.assertEqual(tool.main(["--apps-dir", str(apps_dir), "--out-ops", str(ops2), "--out-catalog", str(cat2), "--compiler-pin", "0.0.1-test"]), 0)
            self.assertEqual(ops1.read_bytes(), ops2.read_bytes())
            self.assertEqual(cat1.read_bytes(), cat2.read_bytes())
            cat = json.loads(cat1.read_text(encoding="utf-8"))
            self.assertEqual(cat["apps"]["alpha"]["record"]["at"], "2023-11-14T22:13:20Z")

    def test_out_sbom_dir_writes_canonical_cyclonedx_matching_digests(self):
        # Oracle: --out-sbom-dir writes <app_id>.cdx.json for every scanned app (both synthetic
        # and pre-existing --sbom-dir) whose SHA-256 equals packaged-provenance.json sbomSha256
        # and the sbom-for ref hash in roc-provenance-graph-ops.json.
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            apps_dir = root / "apps"
            write_fixture_app(apps_dir, "alpha", with_wasm=True)
            write_fixture_app(apps_dir, "beta", with_wasm=False)
            in_sbom_dir = root / "in-sboms"
            in_sbom_dir.mkdir()
            preexisting = json.dumps({
                "bomFormat": "CycloneDX",
                "specVersion": "1.5",
                "version": 1,
                "metadata": {"component": {"type": "application", "name": "beta", "version": "0.1.0"}},
                "components": [],
            }, sort_keys=True).encode("utf-8") + b"\n"
            (in_sbom_dir / "beta.cdx.json").write_bytes(preexisting)

            out_ops = root / "out" / "ops.json"
            out_cat = root / "out" / "packaged-provenance.json"
            out_sboms = root / "out" / "roc-sboms"
            with redirect_stdout(StringIO()):
                rc = tool.main([
                    "--apps-dir", str(apps_dir),
                    "--sbom-dir", str(in_sbom_dir),
                    "--out-ops", str(out_ops),
                    "--out-catalog", str(out_cat),
                    "--out-sbom-dir", str(out_sboms),
                    "--compiler-pin", "0.0.1-test",
                ])
            self.assertEqual(rc, 0)
            cat = json.loads(out_cat.read_text(encoding="utf-8"))
            ops = json.loads(out_ops.read_text(encoding="utf-8"))["operations"]
            sbom_refs = {
                op["label"]: op["hash"]
                for op in ops
                if op.get("op") == "ref" and str(op.get("label", "")).endswith(".cdx.json")
            }
            for app_id in ("alpha", "beta"):
                sbom_file = out_sboms / f"{app_id}.cdx.json"
                self.assertTrue(sbom_file.is_file(), f"missing {sbom_file}")
                doc = json.loads(sbom_file.read_text(encoding="utf-8"))
                self.assertEqual(doc["bomFormat"], "CycloneDX")
                self.assertEqual(doc["specVersion"], "1.5")
                digest = tool.sha256_file(sbom_file)
                self.assertEqual(digest, cat["apps"][app_id]["sbomSha256"])
                self.assertEqual(digest, sbom_refs[f"{app_id}.cdx.json"])
            self.assertEqual((out_sboms / "beta.cdx.json").read_bytes(), preexisting)

    def test_ed25519_key_file_signs_and_verifies_with_openssl(self):
        # Oracle: real `openssl genpkey -algorithm ED25519` signs canonical id.roc.build/v1
        # record bytes and `openssl pkeyutl -verify -rawin` verifies the emitted signature.
        import base64
        import subprocess
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            priv_pem = root / "ed25519.pem"
            pub_pem = root / "ed25519.pub.pem"
            subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", str(priv_pem)], check=True)
            subprocess.run(["openssl", "pkey", "-in", str(priv_pem), "-pubout", "-out", str(pub_pem)], check=True)

            apps_dir = root / "apps"
            write_fixture_app(apps_dir, "alpha", with_wasm=True)
            out_ops = root / "ops.json"
            out_cat = root / "cat.json"
            with redirect_stdout(StringIO()):
                rc = tool.main([
                    "--apps-dir", str(apps_dir),
                    "--out-ops", str(out_ops),
                    "--out-catalog", str(out_cat),
                    "--compiler-pin", "0.0.1-test",
                    "--ed25519-key-file", str(priv_pem),
                    "--timestamp", "2027-01-02T00:00:00Z",
                ])
            self.assertEqual(rc, 0)
            cat = json.loads(out_cat.read_text(encoding="utf-8"))
            record = dict(cat["apps"]["alpha"]["record"])
            sig_obj = record.pop("signature")
            self.assertEqual(sig_obj["algorithm"], "Ed25519")
            self.assertEqual(sig_obj["keyRef"], "ed25519.pem")

            unsigned_path = root / "unsigned.json"
            sig_path = root / "record.sig"
            unsigned_path.write_bytes(tool.canonical_json_bytes(record))
            sig_path.write_bytes(base64.b64decode(sig_obj["signature"]))
            verify = subprocess.run(
                [
                    "openssl", "pkeyutl", "-verify", "-pubin",
                    "-inkey", str(pub_pem), "-rawin",
                    "-in", str(unsigned_path), "-sigfile", str(sig_path),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(verify.returncode, 0, verify.stderr or verify.stdout)


if __name__ == "__main__":
    unittest.main()
