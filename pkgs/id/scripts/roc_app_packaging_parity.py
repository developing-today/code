#!/usr/bin/env python3
"""Packaging parity gate for Roc apps (#23089).

Every app under pkgs/id/apps declares in app.toml which platforms it runs on.
This check ties each declaration to the folder layout, so a declared surface
always has an entry point and an entry point is never left undeclared:

- roc-web-wasm <-> web/main.roc, with web/build.sh, [interfaces.web] and
  platforms.wasm_bundle = "web/<id>-web.wasm";
- roc-stdio <-> stdio/main.roc, with stdio/build.sh;
- roc-world <-> program/main.roc, with program/build.sh;
- a line or page surface (roc-html, roc-gopher, roc-gemini, roc-telnet,
  roc-ssh) is served from the world program, so it needs roc-world;
- a pure app that needs neither a clock nor other players and runs as a
  world program has nothing that rules the line and page surfaces out, so it
  declares all five, like the rest of the catalog.

Apps without any roc-* platform (Python and other non-Roc apps) are skipped.

Usage: roc_app_packaging_parity.py [--apps-dir DIR] [--json]
Exit 0 when every app is consistent, 1 when any is not, 2 on bad arguments.
"""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from pathlib import Path

APPS_DIR = Path(__file__).resolve().parents[1] / "apps"

ADAPTERS = {"roc-web-wasm": "web", "roc-stdio": "stdio", "roc-world": "program"}
LINE_SURFACES = ("roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh")
LIVE_PERMISSIONS = ("time.tick", "players")


def app_errors(app_dir: Path) -> list[str]:
    """Return the parity problems of one app folder, each naming the app."""
    manifest = app_dir / "app.toml"
    app_id = app_dir.name
    try:
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        return [f"{app_id}: app.toml does not parse ({exc})"]
    platforms = data.get("platforms") if isinstance(data.get("platforms"), dict) else {}
    supported = platforms.get("supported") if isinstance(platforms.get("supported"), list) else []
    if not any(isinstance(item, str) and item.startswith("roc-") for item in supported):
        return []

    errors = []
    for platform, folder in ADAPTERS.items():
        entry = app_dir / folder / "main.roc"
        if platform in supported and not entry.is_file():
            errors.append(f"{app_id}: declares {platform} but has no {folder}/main.roc")
        elif platform not in supported and entry.is_file():
            errors.append(f"{app_id}: has {folder}/main.roc but does not declare {platform}")

    if "roc-web-wasm" in supported:
        if not (app_dir / "web" / "build.sh").is_file():
            errors.append(f"{app_id}: declares roc-web-wasm but has no web/build.sh")
        interfaces = data.get("interfaces") if isinstance(data.get("interfaces"), dict) else {}
        if "web" not in interfaces:
            errors.append(f"{app_id}: declares roc-web-wasm but has no [interfaces.web]")
        expected = f"web/{app_id}-web.wasm"
        if platforms.get("wasm_bundle") != expected:
            errors.append(f"{app_id}: platforms.wasm_bundle should be {expected!r}, "
                          f"not {platforms.get('wasm_bundle')!r}")

    # A declared stdio or world target is only real once it can be built:
    # the nightly world contract and the stdio smokes build through these.
    # UNBUILT names the few targets the pinned compiler cannot build yet.
    for platform, folder in (("roc-stdio", "stdio"), ("roc-world", "program")):
        has_entry = (app_dir / folder / "main.roc").is_file()
        known = (app_id, folder) in UNBUILT
        if platform in supported and has_entry and not known and not (app_dir / folder / "build.sh").is_file():
            errors.append(f"{app_id}: declares {platform} but has no {folder}/build.sh")

    line = [surface for surface in LINE_SURFACES if surface in supported]
    if line and "roc-world" not in supported:
        errors.append(f"{app_id}: declares {', '.join(line)} without roc-world, which serves them")

    permissions = platforms.get("permissions") if isinstance(platforms.get("permissions"), list) else []
    live = [p for p in permissions if isinstance(p, str) and p.split(":", 1)[0] in LIVE_PERMISSIONS]
    if platforms.get("purity") == "pure" and not live and "roc-world" in supported:
        missing = [surface for surface in LINE_SURFACES if surface not in supported]
        if missing:
            errors.append(f"{app_id}: pure world app is missing {', '.join(missing)}")
    return errors


# Targets the pinned Roc nightly cannot build yet (#32247): the compiler
# crashes on bloodline-ascent and has not finished the others in over an
# hour. Each keeps its entry point; take it off this list with its build.sh.
UNBUILT = {
    ("abyss-ledger", "program"),
    ("abyss-ledger", "stdio"),
    ("bloodline-ascent", "program"),
    ("bloodline-ascent", "stdio"),
    ("guildhall-frontier", "program"),
    ("star-sector-bbs", "program"),
    ("star-sector-bbs", "stdio"),
}


def check(apps_dir: Path) -> tuple[int, list[str]]:
    """Check every app folder with an app.toml; return (apps checked, errors)."""
    folders = sorted(path.parent for path in apps_dir.glob("*/app.toml"))
    errors = [error for folder in folders for error in app_errors(folder)]
    return len(folders), errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0], allow_abbrev=False)
    parser.add_argument("--apps-dir", type=Path, default=APPS_DIR)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)
    if not args.apps_dir.is_dir():
        print(f"roc_app_packaging_parity: no apps directory at {args.apps_dir}", file=sys.stderr)
        return 2
    count, errors = check(args.apps_dir)
    if args.json:
        print(json.dumps({"apps": count, "errors": errors}, indent=2))
    else:
        for error in errors:
            print(f"packaging parity: {error}", file=sys.stderr)
        print(f"packaging parity: {count} apps checked, {len(errors)} problems")
    if count == 0:
        print("roc_app_packaging_parity: no apps found", file=sys.stderr)
        return 1
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
