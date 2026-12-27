"""Usage: catalog.py --write | --check. Derive the catalog from packaged ID manifests."""

import argparse
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

GENRE_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
MAX_SLUG_LEN = 32
RESERVED_PROTO_SLUGS = frozenset(
    {
        "__proto__",
        "constructor",
        "prototype",
        "tostring",
        "valueof",
        "hasownproperty",
    }
)
HOST_NOISE_TAGS = frozenset(
    {
        "cli",
        "wasm",
        "world",
        "html",
        "gopher",
        "gemini",
        "telnet",
        "ssh",
        "terminal-text",
        "semantic-ui",
        "canvas-screen",
        "roc-stdio",
        "roc-web-wasm",
        "roc-world",
        "roc-html",
        "roc-gopher",
        "roc-gemini",
        "roc-telnet",
        "roc-ssh",
    }
)
METADATA_FIELDS = (
    "category",
    "primaryGenre",
    "genres",
    "topics",
    "hosts",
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


def _is_valid_slug(slug: object) -> bool:
    return (
        isinstance(slug, str)
        and 1 <= len(slug) <= MAX_SLUG_LEN
        and bool(GENRE_SLUG_RE.fullmatch(slug))
        and slug.lower() not in RESERVED_PROTO_SLUGS
    )


def validate_store_asset_path(
    app_id: str, field: str, raw: object, store_dir: Path
) -> None:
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
    if len(genres) > 8:
        raise ValueError(f"too many genres ({len(genres)}) for {app_id}")
    seen: set[str] = set()
    for slug in genres:
        if not _is_valid_slug(slug):
            raise ValueError(f"invalid genre slug {slug!r} for {app_id}")
        if slug in seen:
            raise ValueError(f"duplicate genre slug {slug!r} for {app_id}")
        seen.add(slug)
    primary = meta.get("primaryGenre")
    if not _is_valid_slug(primary):
        raise ValueError(f"missing or invalid primaryGenre {primary!r} for {app_id}")
    if primary != genres[0]:
        raise ValueError(
            f"primaryGenre {primary!r} != genres[0] {genres[0]!r} for {app_id}"
        )
    for field, max_items in (
        ("topics", 8),
        ("hosts", 16),
        ("tags", 32),
        ("mechanics", 16),
    ):
        if field in meta and meta[field] is not None:
            values = meta[field]
            if not isinstance(values, list):
                raise ValueError(f"invalid {field} list for {app_id}")
            if len(values) > max_items:
                raise ValueError(f"too many {field} ({len(values)}) for {app_id}")
            seen_vals: set[str] = set()
            for slug in values:
                if not _is_valid_slug(slug):
                    raise ValueError(f"invalid {field} slug {slug!r} for {app_id}")
                if slug in seen_vals:
                    raise ValueError(f"duplicate {field} slug {slug!r} for {app_id}")
                if field in ("tags", "mechanics") and slug in HOST_NOISE_TAGS:
                    raise ValueError(
                        f"host noise slug {slug!r} not allowed in {field} for {app_id}"
                    )
                seen_vals.add(slug)
    if meta.get("category") in ("utility", "tool"):
        topics = meta.get("topics")
        if not isinstance(topics, list) or not topics:
            raise ValueError(
                f"utility/tool entry must declare at least one topic for {app_id}"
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


def run_support(id_root: Path) -> dict:
    """Derive replay, purity and command facts from app sources with the shared matrix.

    Oracle: `roc-kit.py matrix`, the same source test/store-discovery.test.mjs
    compares against, so a new challenge seed or command cannot leave a stale copy behind.
    """
    out = subprocess.run(
        [sys.executable, "-I", str(id_root / "scripts/roc-kit.py"), "matrix", "--json"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    matrix = json.loads(out)
    if matrix["errors"]:
        raise ValueError(f"roc-kit matrix errors: {matrix['errors']}")
    apps = sorted(matrix["apps"], key=lambda row: row["id"])

    def having(field: str) -> list[str]:
        return [a["id"] for a in apps if a["run_replay_support"][field]]

    kinds: dict[str, list[str]] = {}
    for a in apps:
        support = a["run_replay_support"]
        if support["has_app_result"]:
            kinds.setdefault(support["result_kind"], []).append(a["id"])
    if None in kinds:
        raise ValueError(f"app_result without a result_kind: {kinds[None]}")
    return {
        "hasSeed": having("has_seed"),
        "hasSettings": having("has_settings"),
        "hasPauseNextTick": having("has_pause_next_tick"),
        "impure": [a["id"] for a in apps if a["hosts"]["world"]["purity"] == "impure"],
        "unsetPurity": [a["id"] for a in apps if a["hosts"]["world"]["purity"] is None],
        "resultKind": dict(sorted(kinds.items())),
        "lineModeOff": [
            a["id"] for a in apps if a["hosts"]["stdio"]["line_mode"] is False
        ],
        "cliCommands": {
            a["id"]: a["hosts"]["stdio"]["cli_commands"]
            for a in apps
            if a["hosts"]["stdio"]["cli_commands"]
        },
    }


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
    support = run_support(root.parent / "id")
    support_out = root / "src/run-support.json"
    out = root / "src/packaged.json"
    result = json.dumps(rows, ensure_ascii=False, indent=2) + "\n"
    if args.write:
        out.write_text(result)
        support_out.write_text(json.dumps(support, indent=2) + "\n")
    elif json.loads(out.read_text(encoding="utf-8")) != rows:
        raise SystemExit("Regenerate packaged.json with python3 catalog.py --write")
    elif json.loads(support_out.read_text(encoding="utf-8")) != support:
        # Every build and release runs --write first, so this copy never ships stale.
        print(
            "note: run-support.json is behind the app sources; refresh it with "
            "python3 catalog.py --write",
            file=sys.stderr,
        )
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
