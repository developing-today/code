"""Check the release APK against the Worker build before signing."""

import hashlib
import json
from pathlib import Path
import re
import sys
import zipfile

APP_ID_PATTERN = re.compile(r"^[a-z0-9][a-z0-9-]{0,63}$")
WASM_HEADER = b"\x00asm\x01\x00\x00\x00"


def _validate_app_id(value):
    if not isinstance(value, str) or not APP_ID_PATTERN.fullmatch(value):
        raise ValueError(f"Invalid offline app id: {value!r}")
    return value


def _read_apk_member(apk, member):
    try:
        return apk.read(member)
    except KeyError as exc:
        raise ValueError(f"Missing APK entry {member}") from exc


def _read_player_file(player, rel_path):
    try:
        return (player / rel_path).read_bytes()
    except OSError as exc:
        raise ValueError(f"Missing Worker file {rel_path}") from exc


def _parse_json(raw, source):
    try:
        return json.loads(raw)
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ValueError(f"Invalid JSON in {source}") from exc


def _check_duplicate_apk_entries(apk):
    seen = set()
    duplicates = set()
    for name in apk.namelist():
        relevant = (
            name in ("assets/packaged.json", "assets/try/player/catalog.json")
            or (name.startswith("assets/try/player/apps/") and name.endswith("-web.wasm"))
        )
        if not relevant:
            continue
        if name in seen:
            duplicates.add(name)
        seen.add(name)
    if duplicates:
        raise ValueError("Duplicate APK entry(s): " + ", ".join(sorted(duplicates)))


def verify(apk_path, player):
    with zipfile.ZipFile(apk_path) as apk:
        _check_duplicate_apk_entries(apk)
        roster = _parse_json(_read_apk_member(apk, "assets/packaged.json"), "APK assets/packaged.json")
        if not isinstance(roster, list):
            raise ValueError("APK packaged roster must be a JSON list")
        apps = []
        for entry in roster:
            if not isinstance(entry, dict):
                raise ValueError("APK packaged roster entries must be JSON objects")
            service = entry.get("service", False)
            if not isinstance(service, bool):
                raise ValueError("APK packaged roster 'service' flag must be a boolean")
            if not service:
                apps.append(entry)
        catalog = _parse_json(_read_player_file(player, "catalog.json"), "Worker catalog.json")
        if not isinstance(catalog, list) or not apps or len(catalog) != len(apps):
            raise ValueError("Android and Worker catalog sizes disagree")
        apk_catalog = _parse_json(
            _read_apk_member(apk, "assets/try/player/catalog.json"),
            "APK assets/try/player/catalog.json",
        )
        if apk_catalog != catalog:
            raise ValueError("APK does not contain the Worker catalog")
        seen_ids = set()
        for app, entry in zip(apps, catalog):
            app_id = _validate_app_id(app.get("id"))
            if app_id in seen_ids:
                raise ValueError("Duplicate offline app id " + app_id)
            seen_ids.add(app_id)
            path = "apps/" + app_id + "-web.wasm"
            data = _read_player_file(player, path)
            apk_data = _read_apk_member(apk, "assets/try/player/" + path)
            if not data.startswith(WASM_HEADER) or apk_data != data:
                raise ValueError("Missing or different offline module " + path)
            # build-starter.sh adds this field after compiling each browser module.
            expected = dict(app, wasmSha256=hashlib.sha256(data).hexdigest())
            if entry != expected:
                raise ValueError("Catalog metadata or module digest mismatch for " + app_id)
        expected_apk_modules = {f"assets/try/player/apps/{app_id}-web.wasm" for app_id in seen_ids}
        actual_apk_modules = {
            name for name in apk.namelist()
            if name.startswith("assets/try/player/apps/") and name.endswith("-web.wasm")
        }
        extra_modules = sorted(actual_apk_modules - expected_apk_modules)
        if extra_modules:
            raise ValueError("Unexpected offline module(s) in APK: " + ", ".join(extra_modules))
        return len(apps)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: verify_offline.py APK PLAYER_DIRECTORY")
    count = verify(Path(sys.argv[1]), Path(sys.argv[2]))
    print(f"Verified {count} offline apps against the Worker build.")
