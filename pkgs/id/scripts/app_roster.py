#!/usr/bin/env python3
"""Generate or check the manifest-derived packaged app roster.

Usage: python3 -I pkgs/id/scripts/app_roster.py (--write | --check)

The roster mirrors the immediate-child app.toml discovery rule in
crates/id-cli/src/app_manifest.rs. Its host values are declarations only,
not execution receipts or compatibility claims. Arguments are parsed
strictly before git or filesystem work.
"""

from __future__ import annotations

import argparse
import difflib
from pathlib import Path
import re
import subprocess
import sys
import tomllib


ID_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[3]
APPS_ROOT = ID_ROOT / "apps"
ROSTER_PATH = ID_ROOT / "book/reference/app-roster.md"
APP_ID = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")


class RosterError(ValueError):
    """A tracked app manifest cannot be represented safely in the roster."""


def tracked_manifest_paths(repo_root: Path) -> list[Path]:
    """Return tracked immediate-child app manifests in stable path order."""
    result = subprocess.run(
        ["git", "-C", str(repo_root), "ls-files", "-z", "--", "pkgs/id/apps"],
        check=False,
        capture_output=True,
    )
    if result.returncode != 0:
        detail = result.stderr.decode("utf-8", errors="replace").strip()
        raise RosterError(f"git ls-files failed: {detail}")

    paths = []
    for raw in result.stdout.split(b"\0"):
        if not raw:
            continue
        relative = Path(raw.decode("utf-8"))
        if (
            relative.parts[:3] == ("pkgs", "id", "apps")
            and len(relative.parts) == 5
            and relative.name == "app.toml"
        ):
            paths.append(repo_root / relative)
    return sorted(paths, key=lambda path: path.as_posix())


def scan_manifests(manifest_paths: list[Path], apps_root: Path) -> list[dict[str, object]]:
    """Read roster fields, enforcing the ID/folder and unique-ID rules."""
    root = apps_root.resolve()
    rows: list[dict[str, object]] = []
    seen: dict[str, Path] = {}

    for manifest_path in sorted(manifest_paths, key=lambda path: path.as_posix()):
        folder = manifest_path.parent
        resolved_folder = folder.resolve()
        if not resolved_folder.is_relative_to(root):
            raise RosterError(f"{manifest_path}: app folder resolves outside {apps_root}")

        try:
            manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError) as exc:
            raise RosterError(f"{manifest_path}: cannot read app.toml: {exc}") from exc

        app = manifest.get("app")
        app_id = app.get("id") if isinstance(app, dict) else None
        if not isinstance(app_id, str) or not APP_ID.fullmatch(app_id):
            raise RosterError(f"{manifest_path}: app.id must be a kebab-case string")
        if app_id in seen:
            raise RosterError(
                f"duplicate app.id {app_id!r}: {seen[app_id]} and {manifest_path}"
            )
        if app_id != folder.name:
            raise RosterError(
                f"{manifest_path}: app.id {app_id!r} does not match folder {folder.name!r}"
            )
        seen[app_id] = manifest_path

        program = manifest.get("program")
        if isinstance(program, dict) and isinstance(program.get("source"), str):
            source = program["source"]
        elif isinstance(program, dict) and isinstance(program.get("module_hash"), str):
            source = f"module hash `{program['module_hash']}`"
        else:
            source = "not declared"

        platforms = manifest.get("platforms")
        supported = platforms.get("supported", []) if isinstance(platforms, dict) else []
        if not isinstance(supported, list) or not all(
            isinstance(host, str) and host for host in supported
        ):
            raise RosterError(f"{manifest_path}: platforms.supported must be a list of strings")

        rows.append(
            {
                "id": app_id,
                "source": source,
                "hosts": supported,
            }
        )

    return rows


def scan_apps(apps_root: Path) -> list[dict[str, object]]:
    """Scan immediate child folders; useful for isolated fixture tests."""
    return scan_manifests(list(apps_root.glob("*/app.toml")), apps_root)


def source_revision(repo_root: Path) -> str:
    """Name the latest commit touching the packaged app source tree."""
    result = subprocess.run(
        ["git", "-C", str(repo_root), "log", "-1", "--format=%H", "--", "pkgs/id/apps"],
        check=False,
        capture_output=True,
        text=True,
    )
    revision = result.stdout.strip()
    if result.returncode != 0 or not revision:
        detail = result.stderr.strip() or "no commit found for pkgs/id/apps"
        raise RosterError(f"cannot determine app source revision: {detail}")
    return revision


def _cell(value: str) -> str:
    return value.replace("|", "\\|").replace("\n", " ").strip()


def render_roster(rows: list[dict[str, object]], revision: str) -> str:
    """Render one deterministic Markdown reference from the manifest rows."""
    lines = [
        "# Current packaged app roster",
        "",
        f"Source revision: [`{revision[:12]}`](https://github.com/developing-today/code/tree/{revision}/pkgs/id/apps), the latest commit touching the packaged app tree.",
        "",
        f"Tracked app manifests: **{len(rows)}**.",
        "",
        "The rows mirror the immediate-child `app.toml` discovery rule. The source and host values below are manifest declarations; they do not establish an execution receipt or surface compatibility.",
        "",
        "| App ID | Program source | Declared hosts |",
        "| --- | --- | --- |",
    ]
    for row in sorted(rows, key=lambda item: str(item["id"])):
        hosts = row["hosts"]
        hosts_text = ", ".join(str(host) for host in hosts) if hosts else "none declared"
        lines.append(
            f"| `{_cell(str(row['id']))}` | `{_cell(str(row['source']))}` | {_cell(hosts_text)} |"
        )
    return "\n".join(lines) + "\n"


def diff_rosters(expected: str, actual: str) -> str:
    """Return a row-specific unified diff when the checked-in roster is stale."""
    return "\n".join(
        difflib.unified_diff(
            actual.splitlines(),
            expected.splitlines(),
            fromfile="checked-in app-roster.md",
            tofile="manifest-derived app-roster.md",
            lineterm="",
        )
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="write the generated roster")
    mode.add_argument("--check", action="store_true", help="fail with a row diff if stale")
    args = parser.parse_args(argv)

    try:
        rows = scan_manifests(tracked_manifest_paths(REPO_ROOT), APPS_ROOT)
        revision = source_revision(REPO_ROOT)
        rendered = render_roster(rows, revision)
    except RosterError as exc:
        print(f"app roster: {exc}", file=sys.stderr)
        return 1

    if args.write:
        ROSTER_PATH.write_text(rendered, encoding="utf-8")
        print(f"wrote {ROSTER_PATH.relative_to(REPO_ROOT)}: {len(rows)} manifests at {revision[:12]}")
        return 0

    if not ROSTER_PATH.is_file():
        print(f"app roster is missing: {ROSTER_PATH.relative_to(REPO_ROOT)}", file=sys.stderr)
        return 1
    actual = ROSTER_PATH.read_text(encoding="utf-8")
    if actual != rendered:
        print("app roster is stale:\n" + diff_rosters(rendered, actual), file=sys.stderr)
        return 1
    print(f"app roster is current: {len(rows)} manifests at {revision[:12]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
