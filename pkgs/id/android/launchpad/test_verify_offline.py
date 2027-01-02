import hashlib
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import verify_offline as vo

VALID_WASM = b"\x00asm\x01\x00\x00\x00"


def make_bundle(
    root,
    *,
    roster=None,
    worker_catalog=None,
    apk_catalog=None,
    worker_modules=None,
    apk_modules=None,
    overrides=None,
):
    if roster is None:
        roster = [
            {"id": "asteroids", "title": "Asteroids"},
            {"id": "hosted-store", "title": "Store", "service": True},
            {"id": "notebook", "title": "Notebook"},
        ]
    if worker_modules is None:
        worker_modules = {
            "asteroids": VALID_WASM + b"a",
            "notebook": VALID_WASM + b"n",
        }
    if apk_modules is None:
        apk_modules = {}
    if worker_catalog is None:
        worker_catalog = [
            dict(app, wasmSha256=hashlib.sha256(worker_modules[app["id"]]).hexdigest())
            for app in roster
            if isinstance(app, dict) and not app.get("service")
        ]
    if apk_catalog is None:
        apk_catalog = worker_catalog

    player = root / "player"
    (player / "apps").mkdir(parents=True, exist_ok=True)
    (player / "catalog.json").write_text(json.dumps(worker_catalog), encoding="utf-8")
    for app_id, payload in worker_modules.items():
        (player / "apps" / f"{app_id}-web.wasm").write_bytes(payload)

    apk_path = root / "launchpad-release-unsigned.apk"
    with zipfile.ZipFile(apk_path, "w") as zf:
        zf.write(vo.MACHINE_INDEX, "assets/cartridge-assets.txt")
        for path in vo.machine_assets():
            if overrides and path in overrides:
                if overrides[path] is not None:
                    zf.writestr("assets/try/" + path, overrides[path])
            else:
                zf.write(vo.EXPLORER / path, "assets/try/" + path)
        zf.writestr("assets/packaged.json", json.dumps(roster))
        zf.writestr("assets/try/player/catalog.json", json.dumps(apk_catalog))
        for app_id, payload in apk_modules.items():
            zf.writestr(f"assets/try/player/apps/{app_id}-web.wasm", payload)
    return apk_path, player


class VerifyOfflineTest(unittest.TestCase):
    def test_valid_private_bundle_skips_service_entries_and_returns_offline_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(Path(tmp))
            self.assertEqual(vo.verify(apk, player), 2)

    def test_missing_runtime_and_changed_attribution_fail_verification(self):
        # Oracle: each APK byte must match the reviewed source at build time.
        for path, payload in [
            ("platforms/wasm-interpreter.mjs", None),
            ("platforms/fixtures/chip8/core/chip8_core.wasm", b"truncated"),
            ("platforms/notices/THIRD_PARTY_NOTICES.md", b"stale"),
            ("platforms/notices/gb.json", None),
            ("platforms/ram-watch/descriptors-vendored-generated.mjs", None),
            ("platforms/ram-watch/descriptors-vendored-generated.mjs", b"stale descriptor content"),
        ]:
            with self.subTest(path=path), tempfile.TemporaryDirectory() as tmp:
                apk, player = make_bundle(Path(tmp), overrides={path: payload})
                with self.assertRaisesRegex(ValueError, "Missing APK entry|Cartridge asset mismatch"):
                    vo.verify(apk, player)

    def test_machine_inventory_covers_registry_and_permitted_chip8_archive(self):
        paths = set(vo.machine_assets())
        self.assertIn("platforms/ram-watch/descriptors-vendored-generated.mjs", paths)
        registry = (vo.EXPLORER / "platforms/system-registry.mjs").read_text(encoding="utf-8")
        # The registry owns the IDs and path mappings. Some systems share cores.
        import re
        ids = set(re.findall(r'^\s+systemId: "([a-z0-9-]+)",', registry, re.M))
        self.assertEqual(len(ids), 25)
        for path in re.findall(r'(?:adapterModule|noticesPath): "pkgs/id-explorer/([^"]+)"', registry):
            self.assertIn(path, paths)
        for path in re.findall(r'url: "/try/(platforms/fixtures/[^"]+)"',
                               (vo.EXPLORER / "system/system.mjs").read_text(encoding="utf-8")):
            self.assertIn(path, paths)
        archive = json.loads((vo.EXPLORER / "platforms/notices/chip8-archive.json").read_bytes())
        for cart in archive["cartridges"]:
            path = "platforms/fixtures/chip8/roms/" + cart["upstreamUrl"].split("/")[-1]
            self.assertIn(path, paths)
            self.assertEqual(hashlib.sha256((vo.EXPLORER / path).read_bytes()).hexdigest(), cart["sha256"])

    def test_rejects_empty_offline_roster(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(
                Path(tmp),
                roster=[{"id": "hosted-store", "service": True}],
                worker_catalog=[],
                worker_modules={},
                apk_modules={},
            )
            with self.assertRaisesRegex(ValueError, "catalog sizes disagree"):
                vo.verify(apk, player)

    def test_rejects_non_list_packaged_roster(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(
                Path(tmp),
                roster={"id": "asteroids"},
                worker_catalog=[],
                worker_modules={},
                apk_modules={},
            )
            with self.assertRaisesRegex(ValueError, "JSON list"):
                vo.verify(apk, player)

    def test_rejects_apk_vs_worker_catalog_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(Path(tmp), apk_catalog=[{"id": "other"}])
            with self.assertRaisesRegex(ValueError, "Worker catalog"):
                vo.verify(apk, player)

    def test_rejects_invalid_wasm_magic_header(self):
        with tempfile.TemporaryDirectory() as tmp:
            bad = b"not-wasm"
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_modules={"asteroids": bad},
                apk_modules={"asteroids": bad},
            )
            with self.assertRaisesRegex(ValueError, "Missing or invalid Worker offline module"):
                vo.verify(apk, player)

    def test_rejects_immutable_apk_module_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_modules={"asteroids": VALID_WASM + b"1"},
                apk_modules={"asteroids": VALID_WASM + b"1"},
            )
            with self.assertRaisesRegex(ValueError, "must not bundle offline modules"):
                vo.verify(apk, player)

    def test_rejects_catalog_digest_mismatch(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            catalog = [{"id": "asteroids", "title": "Asteroids", "wasmSha256": "0" * 64}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_catalog=catalog,
                apk_catalog=catalog,
                worker_modules={"asteroids": VALID_WASM},
                apk_modules={"asteroids": VALID_WASM},
            )
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                vo.verify(apk, player)

    def test_rejects_path_traversal_app_id(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [{"id": "../escape", "title": "Bad"}]
            catalog = [{"id": "../escape", "title": "Bad", "wasmSha256": "0" * 64}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_catalog=catalog,
                apk_catalog=catalog,
                worker_modules={},
                apk_modules={},
            )
            with self.assertRaisesRegex(ValueError, "Invalid offline app id"):
                vo.verify(apk, player)

    def test_rejects_duplicate_app_id(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [
                {"id": "asteroids", "title": "Asteroids"},
                {"id": "asteroids", "title": "Asteroids"},
            ]
            digest = hashlib.sha256(VALID_WASM).hexdigest()
            catalog = [
                {"id": "asteroids", "title": "Asteroids", "wasmSha256": digest},
                {"id": "asteroids", "title": "Asteroids", "wasmSha256": digest},
            ]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_catalog=catalog,
                apk_catalog=catalog,
                worker_modules={"asteroids": VALID_WASM},
                apk_modules={"asteroids": VALID_WASM},
            )
            with self.assertRaisesRegex(ValueError, "Duplicate offline app id"):
                vo.verify(apk, player)


    def test_rejects_non_object_roster_entry_and_non_bool_service(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(
                Path(tmp),
                roster=["not-an-object", {"id": "asteroids", "title": "Asteroids"}],
                worker_modules={"asteroids": VALID_WASM},
                apk_modules={"asteroids": VALID_WASM},
            )
            with self.assertRaisesRegex(ValueError, "JSON objects"):
                vo.verify(apk, player)

        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(
                Path(tmp),
                roster=[{"id": "asteroids", "title": "Asteroids", "service": "yes"}],
                worker_catalog=[],
                worker_modules={},
                apk_modules={},
            )
            with self.assertRaisesRegex(ValueError, "boolean"):
                vo.verify(apk, player)

    def test_rejects_any_stray_wasm_module_in_apk(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_modules={"asteroids": VALID_WASM},
                apk_modules={"asteroids": VALID_WASM, "rogue": VALID_WASM},
            )
            with self.assertRaisesRegex(ValueError, "must not bundle offline modules"):
                vo.verify(apk, player)

    def test_rejects_truncated_wasm_version_header(self):
        with tempfile.TemporaryDirectory() as tmp:
            truncated = b"\x00asm\x01\x00"
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_modules={"asteroids": truncated},
                apk_modules={"asteroids": truncated},
            )
            with self.assertRaisesRegex(ValueError, "Missing or invalid Worker offline module"):
                vo.verify(apk, player)

    def test_reports_missing_worker_module_as_value_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_modules={"asteroids": VALID_WASM},
                apk_modules={"asteroids": VALID_WASM},
            )
            (player / "apps" / "asteroids-web.wasm").unlink()
            with self.assertRaisesRegex(ValueError, "Missing Worker file"):
                vo.verify(apk, player)

    def test_rejects_duplicate_zip_entries_for_offline_assets(self):
        with tempfile.TemporaryDirectory() as tmp:
            roster = [{"id": "asteroids", "title": "Asteroids"}]
            apk, player = make_bundle(
                Path(tmp),
                roster=roster,
                worker_modules={"asteroids": VALID_WASM + b"1"},
                apk_modules={"asteroids": VALID_WASM + b"1"},
            )
            with zipfile.ZipFile(apk, "a") as zf:
                zf.writestr("assets/try/player/apps/asteroids-web.wasm", VALID_WASM + b"1")
            with self.assertRaisesRegex(ValueError, "Duplicate APK entry"):
                vo.verify(apk, player)

    def test_reports_malformed_json_as_value_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(Path(tmp))
            (player / "catalog.json").write_text("{not-json", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Invalid JSON in Worker catalog.json"):
                vo.verify(apk, player)

        with tempfile.TemporaryDirectory() as tmp:
            apk, player = make_bundle(Path(tmp))
            with zipfile.ZipFile(apk, "w") as zf:
                zf.writestr("assets/packaged.json", "{broken")
            with self.assertRaisesRegex(ValueError, "Invalid JSON in APK assets/packaged.json"):
                vo.verify(apk, player)

if __name__ == "__main__":
    unittest.main()
