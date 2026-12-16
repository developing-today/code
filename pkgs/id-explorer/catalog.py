"""Usage: catalog.py --write | --check. Derive the catalog from packaged ID manifests."""

import argparse
import json
import re
import tomllib
from pathlib import Path

root = Path(__file__).resolve().parent
parser = argparse.ArgumentParser(allow_abbrev=False)
mode = parser.add_mutually_exclusive_group(required=True)
mode.add_argument("--write", action="store_true")
mode.add_argument("--check", action="store_true")
args = parser.parse_args()

rows = []
manifests = list((root.parent / "id/apps").glob("*/app.toml"))
manifests.append(root.parent / "id/examples/tutorials/notes-wall/app.toml")
for path in sorted(manifests, key=lambda p: p.parent.name):
    manifest = tomllib.loads(path.read_text())
    app = manifest["app"]
    key = app["id"]
    if key != path.parent.name or not re.fullmatch(r"[a-z0-9-]+", key):
        raise ValueError(f"unexpected app ID in {path}")
    if any(row["id"] == key for row in rows):
        raise ValueError(f"duplicate app ID {key}")
    service = manifest["program"]["kind"] == "local-service"
    surface = manifest.get("platforms", {}).get("default_surface", "html")
    target = (
        root / "services" / key / "index.html"
        if service
        else path.parent / "web/build.sh"
    )
    if not target.is_file():
        # Screen and text apps are available through their native Roc
        # interfaces and are not entries in the browser catalog. Keep the
        # target check strict for apps that advertise HTML as their default.
        if surface in {"screen", "text"}:
            continue
        raise ValueError(f"missing browser target for {key}")
    p = manifest.get("platforms", {})
    rows.append(
        dict(
            id=key,
            title=app["name"],
            version=app["version"],
            description=app["description"],
            service=service,
            permissions=p.get("permissions", []),
            platforms=["Web", *p.get("supported", [])],
            surface=surface,
        )
    )
if not rows:
    raise ValueError("No packaged apps found")
out = root / "src/packaged.json"
result = json.dumps(rows, ensure_ascii=False, indent=2) + "\n"
if args.write:
    out.write_text(result)
elif result != out.read_text():
    raise SystemExit("Regenerate packaged.json with python3 catalog.py --write")
print(f"Found {len(rows)} ID apps ({sum(not r['service'] for r in rows)} Roc modules)")
