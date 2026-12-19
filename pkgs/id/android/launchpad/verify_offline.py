"""Check the release APK against the Worker build before signing."""

import hashlib
import json
from pathlib import Path
import re
import sys
import zipfile

APP_ID_PATTERN = re.compile(r"^[a-z0-9][a-z0-9-]{0,63}$")


def _validate_app_id(value):
    if not isinstance(value, str) or not APP_ID_PATTERN.fullmatch(value):
        raise ValueError(f"Invalid offline app id: {value!r}")
    return value


def verify(apk_path, player):
    with zipfile.ZipFile(apk_path) as apk:
        roster = json.loads(apk.read("assets/packaged.json"))
        if not isinstance(roster, list):
            raise ValueError("APK packaged roster must be a JSON list")
        apps = [app for app in roster if isinstance(app, dict) and not app.get("service")]
        catalog = json.loads((player / "catalog.json").read_bytes())
        if not isinstance(catalog, list) or not apps or len(catalog) != len(apps):
            raise ValueError("Android and Worker catalog sizes disagree")
        if json.loads(apk.read("assets/try/player/catalog.json")) != catalog:
            raise ValueError("APK does not contain the Worker catalog")
        seen_ids = set()
        for app, entry in zip(apps, catalog):
            app_id = _validate_app_id(app.get("id"))
            if app_id in seen_ids:
                raise ValueError("Duplicate offline app id " + app_id)
            seen_ids.add(app_id)
            path = "apps/" + app_id + "-web.wasm"
            data = (player / path).read_bytes()
            if not data.startswith(b"\0asm") or apk.read("assets/try/player/" + path) != data:
                raise ValueError("Missing or different offline module " + path)
            # build-starter.sh adds this field after compiling each browser module.
            expected = dict(app, wasmSha256=hashlib.sha256(data).hexdigest())
            if entry != expected:
                raise ValueError("Catalog metadata or module digest mismatch for " + app_id)
        return len(apps)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: verify_offline.py APK PLAYER_DIRECTORY")
    count = verify(Path(sys.argv[1]), Path(sys.argv[2]))
    print(f"Verified {count} offline apps against the Worker build.")
