"""Usage: catalog.py --write | --check. Derive the catalog from packaged ID manifests."""

import argparse
import json
import re
import tomllib
from pathlib import Path

GENRE_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
METADATA_FIELDS = (
    "category",
    "primaryGenre",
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
)


def validate_store_asset_path(app_id: str, field: str, raw: object, store_dir: Path) -> None:
    if not isinstance(raw, str) or not raw:
        raise ValueError(f"invalid {field} for {app_id}: {raw!r}")
    if not raw.startswith("/try/store/") or re.search(r"[\s?#\0\\]", raw):
        raise ValueError(f"unsafe {field} path for {app_id}: {raw!r}")
    parts = raw.split("/")[1:]
    if any(not seg or seg in (".", "..") for seg in parts):
        raise ValueError(f"unsafe {field} path segment for {app_id}: {raw!r}")
    rel = raw[len("/try/store/") :]
    target = store_dir / rel
    if not target.is_file() or target.stat().st_size == 0:
        raise ValueError(f"missing or empty {field} asset for {app_id}: {target}")


def validate_catalog_metadata(
    app_id: str, meta: dict, icon_dir: Path, store_dir: Path | None = None
) -> None:
    if not meta:
        raise ValueError(f"missing app-metadata.json entry for {app_id}")
    genres = meta.get("genres")
    if not isinstance(genres, list) or not genres:
        raise ValueError(f"missing or empty genres for {app_id}")
    seen: set[str] = set()
    for slug in genres:
        if not isinstance(slug, str) or not GENRE_SLUG_RE.fullmatch(slug):
            raise ValueError(f"invalid genre slug {slug!r} for {app_id}")
        if slug in seen:
            raise ValueError(f"duplicate genre slug {slug!r} for {app_id}")
        seen.add(slug)
    primary = meta.get("primaryGenre")
    if not isinstance(primary, str) or not GENRE_SLUG_RE.fullmatch(primary):
        raise ValueError(f"missing or invalid primaryGenre {primary!r} for {app_id}")
    if primary != genres[0]:
        raise ValueError(
            f"primaryGenre {primary!r} != genres[0] {genres[0]!r} for {app_id}"
        )
    icon_file = icon_dir / f"{app_id}.svg"
    if icon_dir.is_dir() and not icon_file.is_file():
        raise ValueError(f"missing cabinet icon SVG for {app_id}: {icon_file}")
    genre_icon_file = icon_dir / "genres" / f"{primary}.svg"
    if icon_dir.is_dir() and not genre_icon_file.is_file():
        raise ValueError(
            f"missing genre fallback SVG for {app_id} ({primary}): {genre_icon_file}"
        )
    resolved_store_dir = store_dir if store_dir is not None else icon_dir.parent
    if resolved_store_dir.is_dir():
        for field in ("cabinetIcon", "screenshot", "image"):
            val = meta.get(field)
            if val is None or val == "":
                continue
            if isinstance(val, str) and val.startswith("/try/store/"):
                validate_store_asset_path(app_id, field, val, resolved_store_dir)
            elif field != "image":
                validate_store_asset_path(app_id, field, val, resolved_store_dir)


def main(argv: list[str] | None = None) -> int:
    root = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true")
    mode.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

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
    if metadata_path.is_file():
        metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
        icon_dir = root / "store/cabinet-icons"
        for row in rows:
            meta = metadata.get(row["id"])
            validate_catalog_metadata(row["id"], meta, icon_dir)
            for field in METADATA_FIELDS:
                if field in meta:
                    row[field] = meta[field]
    if not rows:
        raise ValueError("No packaged apps found")
    out = root / "src/packaged.json"
    result = json.dumps(rows, ensure_ascii=False, indent=2) + "\n"
    if args.write:
        out.write_text(result)
    elif json.loads(out.read_text(encoding="utf-8")) != rows:
        raise SystemExit("Regenerate packaged.json with python3 catalog.py --write")
    print(
        f"Found {len(rows)} ID apps ({sum(not r['service'] for r in rows)} Roc modules)"
    )
    if skipped:
        print(
            f"Skipped {len(skipped)} apps with no browser surface: {', '.join(skipped)}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
