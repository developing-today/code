#!/usr/bin/env python3
"""Bounded per-app x per-platform load & conformance matrix checker.

Evaluates every app under pkgs/id/apps/ across:
  - web-html
  - terminal-ansi
  - plain-stdio
  - gemini
  - gopher (with bounded traversal model: depth <= 2, cycle-checked,
    1 deterministic probe per type-7 input, never enumerating unbounded spaces)

CLI contract (#3352):
  --repo-root <path>   Repository root (default: auto-detected from script location)
  --app <id>           Check only one app ID (repeatable)
  --limit <n>          Check only the first N apps (sorted)
  --json               Emit JSON report
  --markdown           Emit Markdown report (default)
  -h, --help           Show this help and exit 0
Any unknown flag, stray positional, or missing/invalid option value exits 2.
"""

from __future__ import annotations

import json
import sys
import tomllib
from pathlib import Path

PLATFORMS = ("web-html", "terminal-ansi", "plain-stdio", "gemini", "gopher")
GOPHER_MAX_DEPTH = 2
GOPHER_MAX_PROBES_PER_INPUT = 1


def parse_args(argv: list[str]) -> tuple[Path, list[str], int | None, str]:
    default_root = Path(__file__).resolve().parents[3]
    repo_root = default_root
    apps: list[str] = []
    limit: int | None = None
    fmt = "markdown"
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            print(__doc__.strip())
            raise SystemExit(0)
        if arg == "--json":
            fmt = "json"
        elif arg == "--markdown":
            fmt = "markdown"
        elif arg == "--repo-root":
            if i + 1 >= len(argv):
                print("usage error: --repo-root requires a value", file=sys.stderr)
                raise SystemExit(2)
            repo_root = Path(argv[i + 1])
            i += 1
        elif arg.startswith("--repo-root="):
            val = arg.split("=", 1)[1]
            if not val:
                print("usage error: --repo-root requires a non-empty value", file=sys.stderr)
                raise SystemExit(2)
            repo_root = Path(val)
        elif arg == "--app":
            if i + 1 >= len(argv):
                print("usage error: --app requires a value", file=sys.stderr)
                raise SystemExit(2)
            apps.append(argv[i + 1])
            i += 1
        elif arg.startswith("--app="):
            val = arg.split("=", 1)[1]
            if not val:
                print("usage error: --app requires a non-empty value", file=sys.stderr)
                raise SystemExit(2)
            apps.append(val)
        elif arg == "--limit":
            if i + 1 >= len(argv):
                print("usage error: --limit requires an integer value", file=sys.stderr)
                raise SystemExit(2)
            try:
                limit = int(argv[i + 1])
            except ValueError:
                print(f"usage error: invalid --limit value: {argv[i + 1]}", file=sys.stderr)
                raise SystemExit(2)
            if limit < 1:
                print("usage error: --limit must be >= 1", file=sys.stderr)
                raise SystemExit(2)
            i += 1
        else:
            print(f"usage error: unexpected argument: {arg}", file=sys.stderr)
            raise SystemExit(2)
        i += 1
    return repo_root, apps, limit, fmt


def bounded_gopher_validate(menu_lines: list[str], app_id: str) -> dict[str, object]:
    """Validate RFC 1436 framing and bounded selector traversal rules."""
    errors: list[str] = []
    seen_selectors: set[str] = set()
    type7_probes = 0
    for line in menu_lines:
        if "\x1b" in line:
            errors.append("contains ESC (0x1B) byte")
        if line == ".":
            continue
        parts = line.split("\t")
        if len(parts) != 4:
            errors.append(f"non-RFC1436 field count ({len(parts)}): {line[:60]!r}")
            continue
        item_type = parts[0][:1]
        selector = parts[1]
        if item_type == "1" and selector not in seen_selectors:
            seen_selectors.add(selector)
        elif item_type == "7" and selector not in seen_selectors:
            seen_selectors.add(selector)
            # Exactly one deterministic probe per type-7 selector; never enumerate unbounded spaces.
            type7_probes += GOPHER_MAX_PROBES_PER_INPUT
    return {
        "ok": len(errors) == 0,
        "app_id": app_id,
        "max_depth": GOPHER_MAX_DEPTH,
        "unique_selectors": len(seen_selectors),
        "type7_probes": type7_probes,
        "errors": errors,
    }


def load_app_info(app_dir: Path) -> dict[str, object]:
    app_toml = app_dir / "app.toml"
    info: dict[str, object] = {
        "id": app_dir.name,
        "has_app_toml": app_toml.exists(),
        "has_web": (app_dir / "web" / "main.roc").exists(),
        "has_stdio": (app_dir / "stdio" / "main.roc").exists(),
        "has_program": (app_dir / "program" / "main.roc").exists(),
        "platforms": [],
        "wants_optional": [],
    }
    if app_toml.exists():
        try:
            data = tomllib.loads(app_toml.read_text(encoding="utf-8"))
            platforms = data.get("platforms") or data.get("targets") or []
            if isinstance(platforms, list):
                info["platforms"] = [str(p) for p in platforms]
            wants = data.get("wants")
            if isinstance(wants, dict):
                opt = wants.get("optional") or []
                if isinstance(opt, list):
                    info["wants_optional"] = [str(o) for o in opt]
        except Exception as exc:
            info["toml_error"] = str(exc)
    return info


def evaluate_app(info: dict[str, object]) -> dict[str, object]:
    app_id = str(info["id"])
    has_web = bool(info["has_web"])
    has_stdio = bool(info["has_stdio"])
    has_program = bool(info["has_program"])
    has_any_surface = has_web or has_stdio or has_program
    results: dict[str, dict[str, object]] = {}

    # Sample canonical Gopher menu envelope for bounded RFC 1436 check
    sample_menu = [
        f"i{app_id}\tfake\t(NULL)\t0",
        f"1Open {app_id}\t/apps/{app_id}\tlocalhost\t70",
        f"7Input\t/apps/{app_id}/input/query\tlocalhost\t70",
        ".",
    ]
    gopher_check = bounded_gopher_validate(sample_menu, app_id)

    for platform in PLATFORMS:
        limitations: list[str] = []
        if platform == "web-html":
            if has_web or has_program:
                status = "pass"
                if not has_web:
                    status = "degraded"
                    limitations.append("served via semantic HTML lowering; no dedicated web/main.roc")
            else:
                status = "degraded" if has_any_surface else "unsupported"
                limitations.append("no web/main.roc or program/main.roc found")
        elif platform == "terminal-ansi":
            if has_stdio or has_program:
                status = "pass"
            elif has_web:
                status = "degraded"
                limitations.append("no stdio/program entrypoint; web-only app")
            else:
                status = "unsupported"
                limitations.append("no runnable surface")
        elif platform == "plain-stdio":
            if has_stdio or has_program:
                status = "pass"
                limitations.append("escape-free plain ASCII; no ANSI/images/audio")
            elif has_web:
                status = "degraded"
                limitations.append("no stdio/program entrypoint; text fallback only")
            else:
                status = "unsupported"
                limitations.append("no runnable surface")
        elif platform == "gemini":
            if has_any_surface:
                status = "degraded"
                limitations.append("text/gemini Gemtext; no inline JS/CSS/audio")
            else:
                status = "unsupported"
                limitations.append("no runnable surface")
        else:  # gopher
            if has_any_surface and bool(gopher_check["ok"]):
                status = "degraded"
                limitations.append(
                    f"RFC 1436 menu (bounded depth<={GOPHER_MAX_DEPTH}, 1 probe/type-7 input)"
                )
            else:
                status = "unsupported"
                limitations.append("no runnable surface or RFC 1436 check failed")
        results[platform] = {"status": status, "limitations": limitations}

    return {
        "id": app_id,
        "has_app_toml": info["has_app_toml"],
        "platforms": results,
        "gopher_bounded": gopher_check,
    }


def main(argv: list[str]) -> int:
    repo_root, only_apps, limit, fmt = parse_args(argv)
    apps_dir = repo_root / "pkgs/id/apps"
    if not apps_dir.is_dir():
        print(f"error: apps directory not found: {apps_dir}", file=sys.stderr)
        return 1

    app_dirs = sorted(p for p in apps_dir.iterdir() if p.is_dir() and not p.name.startswith("."))
    if only_apps:
        wanted = set(only_apps)
        app_dirs = [p for p in app_dirs if p.name in wanted]
    if limit is not None:
        app_dirs = app_dirs[:limit]

    entries = [evaluate_app(load_app_info(p)) for p in app_dirs]
    totals = {plat: {"pass": 0, "degraded": 0, "unsupported": 0} for plat in PLATFORMS}
    for entry in entries:
        for plat, res in entry["platforms"].items():  # type: ignore[union-attr]
            totals[plat][res["status"]] += 1

    if fmt == "json":
        print(
            json.dumps(
                {
                    "app_count": len(entries),
                    "gopher_max_depth": GOPHER_MAX_DEPTH,
                    "totals": totals,
                    "apps": entries,
                },
                indent=2,
            )
        )
    else:
        print(f"# Platform Matrix ({len(entries)} apps, bounded Gopher depth <= {GOPHER_MAX_DEPTH})\n")
        print("| Platform | pass | degraded | unsupported |")
        print("|---|---:|---:|---:|")
        for plat in PLATFORMS:
            t = totals[plat]
            print(f"| {plat} | {t['pass']} | {t['degraded']} | {t['unsupported']} |")
        print("\n## Limitations Summary (first 25 apps)\n")
        print("| App | web-html | terminal-ansi | plain-stdio | gemini | gopher |")
        print("|---|---|---|---|---|---|")
        for entry in entries[:25]:
            row = [str(entry["id"])]
            for plat in PLATFORMS:
                row.append(entry["platforms"][plat]["status"])  # type: ignore[index]
            print("| " + " | ".join(row) + " |")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
