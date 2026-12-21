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
skipped = []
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
    if not service and "web" not in manifest.get("interfaces", {}):
        # ID apps without a web interface remain valid world/program apps,
        # but are not browser catalogue entries or Launchpad assets.
        continue
    target = (
        root / "services" / key / "index.html"
        if service
        else path.parent / "web/build.sh"
    )
    if not target.is_file():
        p = manifest.get("platforms", {})
        if (
            service
            or "web" in manifest.get("interfaces", {})
            or "roc-web-wasm" in p.get("supported", [])
        ):
            raise ValueError(
                f"missing browser target for {key}: it declares a browser route or roc-web-wasm, "
                f"so add {target.relative_to(root.parent)} or drop that declaration"
            )
        # A Roc world app with no web adapter and no browser route has no
        # page to list; it still ships on its own surfaces.
        skipped.append(key)
        continue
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
            surface=p.get("default_surface", "html"),
        )
    )
metadata_path = root / "src/app-metadata.json"
metadata = {}
if metadata_path.is_file():
    metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
    icon_dir = root / "store/cabinet-icons"
    for row in rows:
        meta = metadata.get(row["id"])
        if not meta:
            raise ValueError(f"missing app-metadata.json entry for {row['id']}")
        icon_file = icon_dir / f"{row['id']}.svg"
        if icon_dir.is_dir() and not icon_file.is_file():
            raise ValueError(f"missing cabinet icon SVG for {row['id']}: {icon_file}")
        for field in (
            "category",
            "genres",
            "tags",
            "playStyle",
            "era",
            "players",
            "mechanics",
            "hasReplayOverlay",
            "hasProgression",
            "graphIntegrated",
            "qualityTier",
            "qualityScore",
            "cabinetIcon",
            "screenshot",
        ):
            if field in meta:
                row[field] = meta[field]
if not rows:
    raise ValueError("No packaged apps found")
out = root / "src/packaged.json"
result = json.dumps(rows, ensure_ascii=False, indent=2) + "\n"
if args.write:
    out.write_text(result)
elif result != out.read_text():
    raise SystemExit("Regenerate packaged.json with python3 catalog.py --write")
print(f"Found {len(rows)} ID apps ({sum(not r['service'] for r in rows)} Roc modules)")
if skipped:
    print(f"Skipped {len(skipped)} apps with no browser surface: {', '.join(skipped)}")
