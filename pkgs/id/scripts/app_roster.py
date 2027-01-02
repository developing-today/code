#!/usr/bin/env python3
"""Generate or check the manifest-derived packaged app roster.

Usage: python3 -I pkgs/id/scripts/app_roster.py (--write | --check | --find | --matrix | --coverage)

The roster mirrors the immediate-child app.toml discovery rule in
crates/id-cli/src/app_manifest.rs. Its host values are declarations only,
not execution receipts or compatibility claims. Arguments are parsed
strictly before git or filesystem work.
"""

from __future__ import annotations

import argparse
import difflib
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tomllib


ID_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[3]
APPS_ROOT = ID_ROOT / "apps"
ROSTER_PATH = ID_ROOT / "book/reference/app-roster.md"
RECEIPTS_PATH = ID_ROOT / "book/reference/app-receipts.toml"
APP_ID = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
HOST = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
MODULE_HASH = re.compile(r"^[0-9a-fA-F]{32,128}$")
REVISION = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:/+-]*$")


class RosterError(ValueError):
    """A tracked app manifest cannot be represented safely in the roster."""


def _path(value: object, name: str) -> Path:
    if not isinstance(value, (str, os.PathLike)):
        raise RosterError(f"expected a {name} path")
    text = os.fspath(value)
    if not isinstance(text, str) or not text or "\x00" in text:
        raise RosterError(f"expected a non-empty {name} path")
    try:
        text.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise RosterError(f"expected a UTF-8 {name} path") from exc
    return Path(text)


def _require_regular_file(path: Path, name: str) -> None:
    # Boundary (#23667): read_bytes/read_text on a FIFO blocks forever;
    # a manifest/receipts path must be a regular file (symlinks to one
    # stay allowed) so a misshapen tree fails closed with RosterError.
    try:
        mode = path.stat().st_mode
    except OSError as exc:
        raise RosterError(f"{path}: cannot read {name}: {exc}") from exc
    if not stat.S_ISREG(mode):
        raise RosterError(f"{path}: {name} is not a regular file")


def tracked_manifest_paths(repo_root: Path) -> list[Path]:
    """Return tracked immediate-child app manifests in stable path order."""
    repo_root = _path(repo_root, "repository root")
    # Boundary (#23965): ambient GIT_* variables (GIT_DIR,
    # GIT_WORK_TREE, GIT_INDEX_FILE, GIT_CONFIG_*, ...) must not
    # redirect ls-files to another repository or inject config;
    # the roster must certify exactly repo_root's tracked tree.
    env = {key: value for key, value in os.environ.items()
           if not key.startswith("GIT_")}
    try:
        result = subprocess.run(
            ["git", "-C", str(repo_root), "ls-files", "-z", "--", "pkgs/id/apps"],
            check=False,
            capture_output=True,
            env=env,
            timeout=60,
        )
    except subprocess.TimeoutExpired as exc:
        # Boundary (#24153): a hung git (fsmonitor/index-lock stall)
        # must fail closed as RosterError, not block forever or leak
        # a TimeoutExpired traceback.
        raise RosterError("git ls-files timed out after 60s") from exc
    except OSError as exc:
        raise RosterError(f"git ls-files failed: {exc}") from exc
    if result.returncode != 0:
        detail = " ".join(
            result.stderr.decode("utf-8", errors="replace").split()
        )
        raise RosterError(f"git ls-files failed: {detail}")

    paths = []
    for raw in result.stdout.split(b"\0"):
        if not raw:
            continue
        try:
            relative = Path(raw.decode("utf-8"))
        except UnicodeDecodeError as exc:
            raise RosterError("tracked path under pkgs/id/apps is not UTF-8") from exc
        if (
            relative.parts[:3] == ("pkgs", "id", "apps")
            and len(relative.parts) == 5
            and relative.name == "app.toml"
        ):
            paths.append(repo_root / relative)
    return sorted(paths, key=lambda path: path.as_posix())


def scan_manifests(manifest_paths: list[Path], apps_root: Path) -> tuple[list[dict[str, object]], str]:
    """Return the rows and a revision for exactly the manifest inputs read."""
    apps_root = _path(apps_root, "apps root")
    if not isinstance(manifest_paths, (list, tuple)):
        raise RosterError("expected a list of manifest paths")
    manifest_paths = [_path(path, "manifest") for path in manifest_paths]
    if not apps_root.is_dir():
        raise RosterError(f"apps root is not an existing directory: {apps_root}")
    root = apps_root.resolve()
    rows: list[dict[str, object]] = []
    seen: dict[str, Path] = {}
    digest = hashlib.sha256()

    for manifest_path in sorted(manifest_paths, key=lambda path: path.as_posix()):
        folder = manifest_path.parent
        resolved_folder = folder.resolve()
        # Boundary (#23915): the roster mirrors immediate-child
        # app.toml discovery; a nested or differently named manifest
        # is not a packaged app declaration.
        if manifest_path.name != "app.toml" or resolved_folder.parent != root:
            raise RosterError(
                f"{manifest_path}: manifest is not an immediate-child app.toml under {apps_root}"
            )
        if not resolved_folder.is_relative_to(root):
            raise RosterError(f"{manifest_path}: app folder resolves outside {apps_root}")
        if not manifest_path.resolve().is_relative_to(root):
            raise RosterError(f"{manifest_path}: manifest resolves outside {apps_root}")

        _require_regular_file(manifest_path, "app.toml")
        try:
            contents = manifest_path.read_bytes()
            manifest = tomllib.loads(contents.decode("utf-8"))
        except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
            raise RosterError(f"{manifest_path}: cannot read app.toml: {exc}") from exc

        # NUL terminates the path; the following blob digest is always 32 bytes.
        try:
            relative = manifest_path.relative_to(apps_root)
        except ValueError:
            relative = resolved_folder.relative_to(root) / manifest_path.name
        digest.update(relative.as_posix().encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(contents).digest())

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
        if program is not None and not isinstance(program, dict):
            raise RosterError(f"{manifest_path}: program must be a table")
        if isinstance(program, dict) and "source" in program:
            source = program["source"]
            if (
                not isinstance(source, str)
                or not source.strip()
                or source != source.strip()
                or not source.isprintable()
            ):
                raise RosterError(f"{manifest_path}: program.source must be a printable string")
        elif isinstance(program, dict) and "module_hash" in program:
            module_hash = program["module_hash"]
            if not isinstance(module_hash, str) or not MODULE_HASH.fullmatch(module_hash):
                raise RosterError(f"{manifest_path}: program.module_hash must be a hex digest")
            source = f"module hash `{module_hash}`"
        else:
            source = "not declared"

        platforms = manifest.get("platforms")
        if platforms is not None and not isinstance(platforms, dict):
            raise RosterError(f"{manifest_path}: platforms must be a table")
        supported = platforms.get("supported", []) if isinstance(platforms, dict) else []
        if (
            not isinstance(supported, list)
            or not all(isinstance(host, str) and HOST.fullmatch(host) for host in supported)
            or len(set(supported)) != len(supported)
        ):
            raise RosterError(
                f"{manifest_path}: platforms.supported must be unique host names"
            )

        interfaces = manifest.get("interfaces", {})
        if (
            not isinstance(interfaces, dict)
            or not all(isinstance(spec, dict) for spec in interfaces.values())
            or not all(HOST.fullmatch(name) for name in interfaces)
        ):
            raise RosterError(
                f"{manifest_path}: expected a table per interface, named as a host-style token"
            )

        rows.append(
            {
                "id": app_id,
                "source": source,
                "hosts": supported,
                "interfaces": sorted(interfaces),
            }
        )

    return rows, digest.hexdigest()


def scan_apps(apps_root: Path) -> tuple[list[dict[str, object]], str]:
    """Scan immediate child folders; useful for isolated fixture tests."""
    apps_root = _path(apps_root, "apps root")
    return scan_manifests(list(apps_root.glob("*/app.toml")), apps_root)


def _cell(value: str) -> str:
    # A cell value must not break out of its table cell or code span, or
    # inject raw HTML into the generated roster.
    return (
        value.replace("\r", " ")
        .replace("\n", " ")
        .replace("`", "\\`")
        .replace("|", "\\|")
        .replace("<", "&lt;")
        .strip()
    )


def _revision(revision: object) -> str:
    if not isinstance(revision, str) or not REVISION.fullmatch(revision):
        raise RosterError("expected a revision token")
    return revision


def _str_list(value: object, name: str) -> list[str]:
    if not isinstance(value, list) or not all(
        isinstance(item, str) and item and item == item.strip()
        for item in value
    ):
        raise RosterError(f"expected a list of non-empty strings for {name}")
    return value


def _rows(rows: object, fields: tuple[str, ...]) -> list[dict[str, object]]:
    if not isinstance(rows, list):
        raise RosterError("expected a list of app rows")
    seen: set[str] = set()
    for row in rows:
        if not isinstance(row, dict) or not isinstance(row.get("id"), str) or not row["id"]:
            raise RosterError("expected app rows with a non-empty string id")
        if row["id"] in seen:
            raise RosterError(f"duplicate app row id {row['id']!r}")
        seen.add(row["id"])
        for field in fields:
            _str_list(row.get(field), field)
    return rows


# Keep the reference section in the generator so --write can reproduce it
# from scratch and --check still detects edits anywhere in the roster.
_SPECIFICATIONS = """## Canonical living specifications and CI

- **Plaza Host ABI v1 (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) defines `16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`), and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), implemented in [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig) and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`) & native stdio (`roc-stdio`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) plus linear `memory`, `web_abi_version() -> 1`, and the same `8` `roc_*` guest callbacks ([`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig)). The native `x64musl` and `arm64musl` stdio platform [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) binds `3` pure callbacks (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest capability `wants` declarations, ceilings, and provider side-contracts.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
"""


def render_roster(rows: list[dict[str, object]], revision: str) -> str:
    """Render one deterministic Markdown reference from the manifest rows."""
    _rows(rows, ("hosts",))
    _revision(revision)
    if not all(isinstance(row.get("source"), str) for row in rows):
        raise RosterError("expected row sources")
    lines = [
        "# Current packaged app roster",
        "",
        f"Manifest input revision (SHA-256): `{revision}` (sorted paths and manifest contents).",
        "",
        f"Tracked app manifests: **{len(rows)}**.",
        "",
        "The rows mirror the immediate-child `app.toml` discovery rule. The source and host values below are manifest declarations; they do not establish an execution receipt or surface compatibility.",
        "",
        "<!-- prettier-ignore -->",
        "| App ID | Program source | Declared hosts |",
        "| --- | --- | --- |",
    ]
    for row in sorted(rows, key=lambda item: str(item["id"])):
        hosts = row["hosts"]
        hosts_text = ", ".join(str(host) for host in hosts) if hosts else "none declared"
        lines.append(
            f"| `{_cell(str(row['id']))}` | `{_cell(str(row['source']))}` | {_cell(hosts_text)} |"
        )
    return "\n".join(lines) + "\n\n" + _SPECIFICATIONS


def diff_rosters(expected: str, actual: str) -> str:
    """Return a row-specific unified diff when the checked-in roster is stale."""
    if not isinstance(expected, str) or not isinstance(actual, str):
        raise RosterError("expected roster text")
    return "\n".join(
        difflib.unified_diff(
            actual.splitlines(),
            expected.splitlines(),
            fromfile="checked-in app-roster.md",
            tofile="manifest-derived app-roster.md",
            lineterm="",
        )
    )


def find_apps(rows, revision: str, hosts: list[str], interfaces: list[str], *, apps=None) -> dict:
    """Intersect exact declarations. Neither interface names nor hosts imply each other."""
    _rows(rows, ("hosts", "interfaces"))
    _revision(revision)
    required_hosts = set(_str_list(hosts, "hosts"))
    required_interfaces = set(_str_list(interfaces, "interfaces"))
    if not all(HOST.fullmatch(name) for name in required_hosts | required_interfaces):
        raise RosterError("expected host/interface filters to be host-style tokens")
    requested = set(_str_list([] if apps is None else apps, "app IDs"))
    if not all(APP_ID.fullmatch(name) for name in requested):
        raise RosterError("invalid app ID")
    known = {row["id"] for row in rows}
    matches = [
        {"id": row["id"], "hosts": row["hosts"], "interfaces": row["interfaces"]}
        for row in rows
        if (not requested or row["id"] in requested)
        and required_hosts.issubset(row["hosts"])
        and required_interfaces.issubset(row["interfaces"])
    ]
    result = {
        "schema": "id.app-declarations/1",
        "manifest_sha256": revision,
        "requires": {"hosts": sorted(required_hosts), "interfaces": sorted(required_interfaces)},
        "apps": sorted(matches, key=lambda app: app["id"]),
    }
    if requested:
        result["requires"]["app_ids"] = sorted(requested)
        result["unknown_app_ids"] = sorted(requested - known)
        result["filtered_out_app_ids"] = sorted((requested & known) - {row["id"] for row in matches})
    return result


def load_receipts(path: Path) -> dict:
    """Load historical observations. Never infer a pass for the current build."""
    path = _path(path, "receipts")
    _require_regular_file(path, "receipts")
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        raise RosterError(f"{path}: cannot read receipts: {exc}") from exc
    if set(data) != {"receipt"} or not isinstance(data["receipt"], list):
        raise RosterError(f"{path}: expected a receipt array")

    index = {}
    seen = set()
    for number, record in enumerate(data["receipt"], start=1):
        if (
            not isinstance(record, dict)
            or set(record) != {"app", "surface", "task", "revision", "run"}
            or not all(isinstance(v, str) and v.strip() for v in record.values())
            or not APP_ID.fullmatch(record["app"])
            or not re.fullmatch(r"(host|interface):[^:\s]+", record["surface"])
            or not re.fullmatch(r"[0-9a-f]{40}", record["revision"])
            or not re.fullmatch(r"https://github[.]com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/actions/runs/[1-9][0-9]*", record["run"])
        ):
            raise RosterError(f"{path}: invalid receipt {number}")
        key = (record["app"], record["surface"])
        # Use the full validated receipt identity, not a partial match on run or task.
        identity = (*key, record["task"], record["revision"], record["run"])
        if identity in seen:
            raise RosterError(f"{path}: duplicate receipt {number}")
        seen.add(identity)
        index.setdefault(key, []).append(record)
    return index


def execution_matrix(result: dict, index: dict) -> dict:
    """Keep host and interface evidence separate even when their names coincide."""
    if not isinstance(result, dict) or not isinstance(index, dict):
        raise RosterError("expected a result and receipt index mapping")
    _rows(result.get("apps"), ("hosts", "interfaces"))
    apps = []
    for app in result["apps"]:
        surfaces = []
        for kind, names in (("host", app["hosts"]), ("interface", app["interfaces"])):
            for name in sorted(set(names)):
                key = f"{kind}:{name}"
                receipts = index.get((app["id"], key), [])
                if not isinstance(receipts, list) or not all(
                    isinstance(receipt, dict) for receipt in receipts
                ):
                    raise RosterError("expected receipt lists of objects in the index")
                surfaces.append({
                    "surface": key,
                    "status": "historical-receipt" if receipts else "unverified",
                    "receipts": receipts,
                })
        apps.append({"id": app["id"], "surfaces": surfaces})
    return {**result, "schema": "id.app-evidence/1", "apps": apps}


def coverage(result: dict, index: dict, *, apps=(), revision=None) -> dict:
    """Count distinct declared app/surface pairs with recorded observations."""
    requested = sorted(set(apps))
    matrix = execution_matrix(result, index)
    required = matrix["requires"]
    scopes = {"host:" + host for host in required["hosts"]}
    scopes.update("interface:" + interface for interface in required["interfaces"])
    selected = {app["id"]: app["surfaces"] for app in matrix["apps"]
                if not requested or app["id"] in requested}
    unmatched = sorted(set(requested) - set(selected))
    empty = []
    by_surface = {}
    for app_id, surfaces in sorted(selected.items()):
        if not surfaces:
            empty.append(app_id)
        for row in surfaces:
            name = row["surface"]
            if scopes and name not in scopes:
                continue
            counts = by_surface.setdefault(name, {
                "declared": 0, "recorded": 0, "missing": [], "other_revision": [],
            })
            counts["declared"] += 1
            receipts = row["receipts"]
            if not receipts:
                counts["missing"].append(app_id)
            elif revision and not any(r["revision"] == revision for r in receipts):
                counts["other_revision"].append(app_id)
            else:
                counts["recorded"] += 1
    declared = sum(x["declared"] for x in by_surface.values())
    recorded = sum(x["recorded"] for x in by_surface.values())
    return {
        "schema": "id.app-coverage/1", "manifest_sha256": result["manifest_sha256"],
        "requires": required, "apps_requested": requested, "apps_matched": len(selected),
        "receipt_revision": revision, "unmatched_apps": unmatched, "no_surfaces": empty,
        "declared_pairs": declared, "recorded_pairs": recorded, "by_surface": by_surface,
        "all_pairs_recorded": bool(declared and recorded == declared and not empty and not unmatched),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="write the generated roster")
    mode.add_argument("--check", action="store_true", help="fail with a row diff if stale")
    mode.add_argument("--find", action="store_true", help="list matching declarations as JSON")
    mode.add_argument("--matrix", action="store_true", help="join declarations to historical task receipts")
    mode.add_argument("--coverage", action="store_true", help="count recorded app/surface pairs and list gaps")
    parser.add_argument("--app", action="append", default=[], help="filter exact app IDs in --find or --matrix, or require them in --coverage (repeatable)")
    parser.add_argument("--at-revision", help="count only receipts for this full commit SHA")
    parser.add_argument("--require-complete", action="store_true", help="exit 1 on missing pairs at a specified revision")
    parser.add_argument("--host", action="append", default=[], help="require this supported host (repeatable)")
    parser.add_argument("--interface", action="append", default=[], help="require this interface table (repeatable)")
    args = parser.parse_args(argv)
    if args.app and not (args.find or args.matrix or args.coverage):
        parser.error("--app needs --find, --matrix or --coverage")
    if (args.at_revision is not None or args.require_complete) and not args.coverage:
        parser.error("receipt requirements need --coverage")
    if args.at_revision is not None and not re.fullmatch(r"[0-9a-f]{40}", args.at_revision):
        parser.error("--at-revision requires a lowercase 40-digit SHA")
    if args.require_complete and (not args.at_revision or not args.app):
        parser.error("--require-complete requires --at-revision and at least one --app")
    if any(not APP_ID.fullmatch(name) for name in args.app):
        parser.error("invalid app ID")
    if (args.host or args.interface) and not (args.find or args.matrix or args.coverage):
        parser.error("--host and --interface require --find, --matrix or --coverage")
    if any(not value.strip() for value in args.host + args.interface):
        parser.error("filters must be nonempty")

    try:
        rows, revision = scan_manifests(tracked_manifest_paths(REPO_ROOT), APPS_ROOT)
        if args.find or args.matrix or args.coverage:
            selection = find_apps(rows, revision, args.host, args.interface, apps=args.app)
            result = selection
            if args.coverage:
                result = coverage(selection, load_receipts(RECEIPTS_PATH),
                                  apps=args.app, revision=args.at_revision)
                if args.app:
                    result["unknown_app_ids"] = selection["unknown_app_ids"]
                    result["filtered_out_app_ids"] = selection["filtered_out_app_ids"]
            elif args.matrix:
                result = execution_matrix(result, load_receipts(RECEIPTS_PATH))
            print(json.dumps(result, sort_keys=True, indent=2))
            if args.require_complete and not result["all_pairs_recorded"]:
                return 1
            return 0
        if args.check:
            load_receipts(RECEIPTS_PATH)
        rendered = render_roster(rows, revision)
        # Boundary (#23965): roster read/write must fail closed
        # inside RosterError handling -- a FIFO roster blocks
        # write_text forever, and unreadable/invalid-UTF-8/directory
        # rosters must return 1, not traceback outside the try.
        try:
            display = ROSTER_PATH.relative_to(REPO_ROOT)
        except ValueError:
            display = ROSTER_PATH
        if args.write:
            if ROSTER_PATH.exists() or ROSTER_PATH.is_symlink():
                _require_regular_file(ROSTER_PATH, "roster")
            try:
                ROSTER_PATH.write_text(rendered, encoding="utf-8")
            except OSError as exc:
                raise RosterError(f"{ROSTER_PATH}: cannot write roster: {exc}") from exc
            print(f"wrote {display}: {len(rows)} manifests at {revision[:12]}")
            return 0
        if not ROSTER_PATH.exists() and not ROSTER_PATH.is_symlink():
            print(f"app roster is missing: {display}", file=sys.stderr)
            return 1
        _require_regular_file(ROSTER_PATH, "roster")
        try:
            actual = ROSTER_PATH.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            raise RosterError(f"{ROSTER_PATH}: cannot read roster: {exc}") from exc
    except RosterError as exc:
        print(f"app roster: {exc}", file=sys.stderr)
        return 1

    if actual != rendered:
        print("app roster is stale:\n" + diff_rosters(rendered, actual), file=sys.stderr)
        return 1
    print(f"app roster is current: {len(rows)} manifests at {revision[:12]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
