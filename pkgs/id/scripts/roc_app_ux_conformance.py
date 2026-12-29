#!/usr/bin/env python3
"""Baseline-ratcheted UX conformance gate for Roc apps under pkgs/id/apps/.

Scans every immediate-child app folder with an app.toml under
<repo-root>/pkgs/id/apps/ and enforces three UX invariants with a
checked-in ratchet baseline so existing gaps can only shrink:

1. Real-time games (time.tick in app.toml permissions OR in non-comment,
   non-expect substantive .roc code) expose player-togglable pause and a
   visible controls legend.
2. Non-game interactive Roc apps expose help and reset/clear/new (directly
   or via id-app-kit / id-utility-kit adoption).
3. Zero regressions against pkgs/id/scripts/roc_app_ux_baseline.json.

Thin wrapper folders (web/, stdio/, program/), comments, and Roc expect
blocks/lines are excluded from behavioral detection so expect-only tick
mentions (e.g. chess, checkers) do not trigger false positives.

Operator script argument contract (#3352):
- Declares the full CLI: [--check | --write-baseline] [--json]
  [--repo-root DIR] [--baseline FILE]
- Uses allow_abbrev=False and validates every argument strictly before any
  filesystem scan or write.
- Unknown flags, stray positionals, abbreviations, empty values, missing
  option values, and conflicting mode flags exit 2 naming the offender.
- --opt=value works identically to --opt value.
- Exit codes: 0 on pass/write, 1 on regression or invalid/missing baseline,
  2 on usage error.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from pathlib import Path
from typing import Any

SCHEMA = "id.roc-app-ux-baseline/1"
DEFAULT_REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_BASELINE_NAME = "roc_app_ux_baseline.json"
WRAPPER_DIRS = frozenset({"web", "stdio", "program", "tests", "test"})

GAP_BUCKETS = (
    "realtime_missing_pause",
    "realtime_missing_legend",
    "non_game_missing_help",
    "non_game_missing_reset",
)

KIT_MARKER_RE = re.compile(r"(?:^|/)(?:id-app-kit|id-utility-kit)(?:/|$)")
KIT_HEADER_START_RE = re.compile(
    r"\A\s*(?:"
    r"(?:app|package|module)\s+\[[^\]]*\]"
    r'|platform\s+(?:"[^"]*"|[A-Za-z_][A-Za-z0-9_]*)[^{]*?\bpackages'
    r"|packages"
    r")\s*\{"
)
KIT_PACKAGE_ENTRY_RE = re.compile(
    r'\b[A-Za-z_][A-Za-z0-9_]*\s*:\s*(?:platform\s+)?"([^"]+)"'
)
KIT_IMPORT_RE = re.compile(r'^import\s+(?:"([^"]+)"|([A-Za-z0-9_.-]+))')
TIME_TICK_CODE_RE = re.compile(r'"time\.tick(?::[^"]*)?"')
PAUSE_RE = re.compile(
    r"(?:"
    r"\bpaused\s*:\s*Bool\b"
    r'|==\s*"pause"'
    r'|"pause"\s*=>'
    r'|\bheld\s*==\s*"pause"'
    r'|\bphase\s*==\s*"paused"'
    r"|\bPause\s*=>"
    r"|\btoggle_pause\b"
    r"|\bpause_game\b"
    r")"
)
LEGEND_RE = re.compile(
    r"(?:"
    r"(?i:\b(?:controls|keys|legend|commands|usage)\s*:)"
    r"|\[(?:P|R|H|FIRE|Pause|Reset|Help|New|Restart|Turn|Drop|Quit|Play)\]"
    r"|\bhelp\s*=\s*(?:if\s|\")"
    r"|\bp/pause\b"
    r"|\bWASD\b"
    r"|\bArrows\b"
    r")"
)
HELP_RE = re.compile(
    r"(?i:"
    r'"help"\s*(?:\|\s*"[^"]+"\s*)*=>'
    r'|"usage"\s*(?:\|\s*"[^"]+"\s*)*=>'
    r'|"\?"\s*(?:\|\s*"[^"]+"\s*)*=>'
    r'|==\s*"help"'
    r'|==\s*"usage"'
    r"|\b(?:help_text|usage_text)\b"
    r'|\bUi\.action\(\s*"help"'
    r")"
)
RESET_RE = re.compile(
    r"(?i:"
    r'"(?:reset|clear|new|restart)"\s*(?:\|\s*"[^"]+"\s*)*=>'
    r'|==\s*"(?:reset|clear|new|restart)"'
    r'|\bUi\.action\(\s*"(?:reset|clear|new|restart)"'
    r")"
)
EXPECT_START_RE = re.compile(r"^\s*expect(?:\s|$|\{)")


class StrictArgumentParser(argparse.ArgumentParser):
    """argparse parser that always exits 2 on invalid input."""

    def error(self, message: str) -> None:  # noqa: D401
        self.print_usage(sys.stderr)
        print(f"roc_app_ux_conformance: error: {message}", file=sys.stderr)
        raise SystemExit(2)


def strip_roc_comment(line: str) -> str:
    """Remove a trailing Roc `#` comment outside double-quoted strings."""
    in_str = False
    escaped = False
    for idx, ch in enumerate(line):
        if escaped:
            escaped = False
            continue
        if in_str:
            if ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "#":
                return line[:idx]
    return line


def brace_delta(code_line: str) -> int:
    """Return net `{` minus `}` count outside double-quoted strings."""
    in_str = False
    escaped = False
    delta = 0
    for ch in code_line:
        if escaped:
            escaped = False
            continue
        if in_str:
            if ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "{":
                delta += 1
            elif ch == "}":
                delta -= 1
    return delta


def strip_comments_and_expects(source: str) -> str:
    """Return Roc source with `#` comments and `expect` lines/blocks removed."""
    kept: list[str] = []
    expect_depth = 0
    waiting_open_brace = False
    for raw_line in source.splitlines():
        line = strip_roc_comment(raw_line)
        if expect_depth > 0:
            expect_depth += brace_delta(line)
            if expect_depth <= 0:
                expect_depth = 0
            continue
        if waiting_open_brace:
            waiting_open_brace = False
            stripped = line.lstrip()
            if stripped.startswith("{"):
                expect_depth = brace_delta(line)
                continue
        if EXPECT_START_RE.match(line):
            delta = brace_delta(line)
            if delta > 0:
                expect_depth = delta
            elif line.rstrip().endswith("expect"):
                waiting_open_brace = True
            continue
        if line.strip():
            kept.append(line)
    return "\n".join(kept)


def load_metadata(repo_root: Path) -> dict[str, dict[str, Any]]:
    """Load app-metadata.json if present; return empty dict if absent."""
    meta_path = repo_root / "pkgs" / "id-explorer" / "src" / "app-metadata.json"
    if not meta_path.is_file():
        return {}
    try:
        data = json.loads(meta_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return {}
    return data if isinstance(data, dict) else {}


def _is_roc_app(data: dict[str, Any]) -> bool:
    platforms = data.get("platforms")
    if not isinstance(platforms, dict):
        return False
    supported = platforms.get("supported")
    if not isinstance(supported, list):
        return False
    return any(isinstance(item, str) and item.startswith("roc-") for item in supported)


def _has_manifest_tick(data: dict[str, Any]) -> bool:
    platforms = data.get("platforms")
    if not isinstance(platforms, dict):
        return False
    permissions = platforms.get("permissions")
    if not isinstance(permissions, list):
        return False
    return any(
        isinstance(item, str) and item.split(":", 1)[0] == "time.tick"
        for item in permissions
    )


def _category_of(app_id: str, data: dict[str, Any], metadata: dict[str, dict[str, Any]]) -> str:
    meta_entry = metadata.get(app_id)
    if isinstance(meta_entry, dict) and isinstance(meta_entry.get("category"), str):
        return meta_entry["category"]
    app_table = data.get("app")
    if isinstance(app_table, dict):
        for key in ("category", "kind"):
            val = app_table.get(key)
            if isinstance(val, str) and val:
                return val
    return "unknown"


def _iter_roc_files(app_dir: Path) -> tuple[list[Path], list[Path]]:
    """Return (substantive_files, kit_manifest_files) for one app folder."""
    substantive: list[Path] = []
    kit_files: list[Path] = []
    for roc_path in sorted(app_dir.rglob("*.roc")):
        rel = roc_path.relative_to(app_dir)
        parts = rel.parts
        if any(part in WRAPPER_DIRS for part in parts[:-1]):
            continue
        if rel.name == "main.roc" and len(parts) == 2 and parts[0] == "core":
            kit_files.append(roc_path)
            continue
        substantive.append(roc_path)
        kit_files.append(roc_path)
    return substantive, kit_files


def _find_matching_brace(text: str, open_idx: int) -> int | None:
    """Return index of the `}` matching `{` at open_idx, ignoring quoted strings."""
    depth = 0
    in_str = False
    escaped = False
    for idx in range(open_idx, len(text)):
        ch = text[idx]
        if escaped:
            escaped = False
            continue
        if in_str:
            if ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    return idx
    return None


def _bracket_delta(code_line: str) -> int:
    """Return net `[` minus `]` count outside double-quoted strings."""
    in_str = False
    escaped = False
    delta = 0
    for ch in code_line:
        if escaped:
            escaped = False
            continue
        if in_str:
            if ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "[":
                delta += 1
            elif ch == "]":
                delta -= 1
    return delta


def declares_kit(uncommented: str) -> bool:
    """Return True iff comment-stripped Roc source imports id-app-kit/id-utility-kit.

    Only genuine Roc header package mappings (app/package/module/platform/packages)
    and contiguous top-level import statements credit kit adoption; arbitrary string
    literals, record literals, or body text do not.
    """
    rest = uncommented
    header_match = KIT_HEADER_START_RE.match(uncommented)
    if header_match is not None:
        open_idx = header_match.end() - 1
        close_idx = _find_matching_brace(uncommented, open_idx)
        if close_idx is None:
            return False
        header_body = uncommented[open_idx + 1 : close_idx]
        for entry in KIT_PACKAGE_ENTRY_RE.finditer(header_body):
            if KIT_MARKER_RE.search(entry.group(1)):
                return True
        rest = uncommented[close_idx + 1 :]

    in_import = False
    bracket_depth = 0
    for line in rest.splitlines():
        if not line.strip():
            continue
        if in_import and (bracket_depth > 0 or line[0].isspace()):
            bracket_depth = max(0, bracket_depth + _bracket_delta(line))
            if bracket_depth == 0:
                in_import = False
            continue
        if line[0].isspace():
            break
        imp_match = KIT_IMPORT_RE.match(line)
        if imp_match is None:
            break
        quoted_path, module_name = imp_match.groups()
        if quoted_path is not None and KIT_MARKER_RE.search(quoted_path):
            return True
        if module_name is not None and module_name.split(".", 1)[0] in (
            "id-app-kit",
            "id-utility-kit",
        ):
            return True
        bracket_depth = max(0, _bracket_delta(line))
        in_import = bracket_depth > 0 or line.rstrip().endswith(("exposing", ","))
    return False


def analyze_app(app_dir: Path, metadata: dict[str, dict[str, Any]]) -> dict[str, Any]:
    """Analyze a single app directory and return its UX conformance facts."""
    app_id = app_dir.name
    manifest_path = app_dir / "app.toml"
    try:
        data = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        return {
            "id": app_id,
            "is_roc": False,
            "category": "invalid",
            "error": f"app.toml does not parse ({exc})",
        }

    if not _is_roc_app(data):
        return {"id": app_id, "is_roc": False, "category": "non_roc"}

    category = _category_of(app_id, data, metadata)
    substantive_files, kit_files = _iter_roc_files(app_dir)

    uses_kit = False
    for kf in kit_files:
        try:
            raw = kf.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        uncommented = "\n".join(strip_roc_comment(line) for line in raw.splitlines())
        if declares_kit(uncommented):
            uses_kit = True
            break

    stripped_parts: list[str] = []
    for sf in substantive_files:
        try:
            raw = sf.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        stripped_parts.append(strip_comments_and_expects(raw))
    code = "\n".join(stripped_parts)

    has_tick = _has_manifest_tick(data) or bool(TIME_TICK_CODE_RE.search(code))
    has_pause = bool(PAUSE_RE.search(code))
    has_legend = bool(LEGEND_RE.search(code))
    has_help = uses_kit or bool(HELP_RE.search(code))
    has_reset = uses_kit or bool(RESET_RE.search(code))

    return {
        "id": app_id,
        "is_roc": True,
        "category": category,
        "uses_kit": uses_kit,
        "has_tick": has_tick,
        "has_pause": has_pause,
        "has_legend": has_legend,
        "has_help": has_help,
        "has_reset": has_reset,
    }


def scan_repo(repo_root: Path) -> dict[str, Any]:
    """Scan all apps in <repo_root>/pkgs/id/apps/ and build a baseline payload."""
    apps_dir = repo_root / "pkgs" / "id" / "apps"
    metadata = load_metadata(repo_root)
    folders = sorted(path.parent for path in apps_dir.glob("*/app.toml"))

    gaps: dict[str, list[str]] = {bucket: [] for bucket in GAP_BUCKETS}
    parse_errors: list[str] = []
    roc_apps = 0
    skipped_non_roc = 0
    realtime_games = 0
    interactive_non_games = 0
    kit_credited_apps = 0

    for folder in folders:
        info = analyze_app(folder, metadata)
        if "error" in info:
            parse_errors.append(f"{info['id']}: {info['error']}")
            continue
        if not info["is_roc"]:
            skipped_non_roc += 1
            continue
        roc_apps += 1
        if info["uses_kit"]:
            kit_credited_apps += 1
        if info["category"] == "game":
            if info["has_tick"]:
                realtime_games += 1
                if not info["has_pause"]:
                    gaps["realtime_missing_pause"].append(info["id"])
                if not info["has_legend"]:
                    gaps["realtime_missing_legend"].append(info["id"])
        else:
            interactive_non_games += 1
            if not info["has_help"]:
                gaps["non_game_missing_help"].append(info["id"])
            if not info["has_reset"]:
                gaps["non_game_missing_reset"].append(info["id"])

    for bucket in GAP_BUCKETS:
        gaps[bucket].sort()

    payload: dict[str, Any] = {
        "schema": SCHEMA,
        "summary": {
            "total_apps": len(folders),
            "roc_apps": roc_apps,
            "skipped_non_roc": skipped_non_roc,
            "parse_errors": len(parse_errors),
            "realtime_games": realtime_games,
            "realtime_games_missing_pause": len(gaps["realtime_missing_pause"]),
            "realtime_games_missing_legend": len(gaps["realtime_missing_legend"]),
            "interactive_non_games": interactive_non_games,
            "non_games_missing_help": len(gaps["non_game_missing_help"]),
            "non_games_missing_reset": len(gaps["non_game_missing_reset"]),
            "kit_credited_apps": kit_credited_apps,
        },
        "gaps": gaps,
    }
    if parse_errors:
        payload["parse_errors"] = parse_errors
    return payload


def compare_with_baseline(
    current: dict[str, Any], baseline: dict[str, Any]
) -> dict[str, Any]:
    """Compare current scan gaps against baseline; return regressions and improvements."""
    if not isinstance(baseline, dict) or baseline.get("schema") != SCHEMA:
        raise ValueError(f"baseline must have schema {SCHEMA!r}")
    base_gaps = baseline.get("gaps")
    if not isinstance(base_gaps, dict):
        raise ValueError("baseline is missing 'gaps' mapping")

    regressions: dict[str, list[str]] = {}
    improvements: dict[str, list[str]] = {}
    for bucket in GAP_BUCKETS:
        base_list = base_gaps.get(bucket)
        if not isinstance(base_list, list) or not all(isinstance(x, str) for x in base_list):
            raise ValueError(f"baseline gaps.{bucket} must be a list of strings")
        cur_set = set(current["gaps"][bucket])
        base_set = set(base_list)
        reg = sorted(cur_set - base_set)
        imp = sorted(base_set - cur_set)
        if reg:
            regressions[bucket] = reg
        if imp:
            improvements[bucket] = imp

    return {
        "ok": not regressions and not current.get("parse_errors"),
        "summary": current["summary"],
        "regressions": regressions,
        "improvements": improvements,
        "parse_errors": current.get("parse_errors", []),
    }


class _UniqueStoreTrueAction(argparse.Action):
    """store_true action that rejects duplicate flags with exit 2 (#3352)."""

    def __init__(
        self,
        option_strings: list[str],
        dest: str,
        default: bool = False,
        help: str | None = None,
    ) -> None:
        super().__init__(
            option_strings=option_strings,
            dest=dest,
            nargs=0,
            default=default,
            help=help,
        )
        self._seen = False

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        if self._seen:
            parser.error(f"duplicate option: {option_string}")
        self._seen = True
        setattr(namespace, self.dest, True)


class _UniqueStoreAction(argparse.Action):
    """store action that rejects duplicate flags with exit 2 (#3352)."""

    def __init__(
        self,
        option_strings: list[str],
        dest: str,
        default: Any = None,
        help: str | None = None,
    ) -> None:
        super().__init__(
            option_strings=option_strings,
            dest=dest,
            nargs=None,
            default=default,
            help=help,
        )
        self._seen = False

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        if self._seen:
            parser.error(f"duplicate option: {option_string}")
        self._seen = True
        setattr(namespace, self.dest, values)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    """Strictly parse CLI args per #3352 before any I/O."""
    parser = StrictArgumentParser(
        description="Baseline-ratcheted UX conformance gate for Roc apps.",
        allow_abbrev=False,
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--check",
        action=_UniqueStoreTrueAction,
        help="verify zero regressions against the baseline JSON (default)",
    )
    mode.add_argument(
        "--write-baseline",
        action=_UniqueStoreTrueAction,
        help="write the current scan results as the baseline JSON",
    )
    parser.add_argument(
        "--json",
        action=_UniqueStoreTrueAction,
        help="emit structured JSON output",
    )
    parser.add_argument(
        "--repo-root",
        action=_UniqueStoreAction,
        default=None,
        help="repository root containing pkgs/id/apps (defaults to this repo)",
    )
    parser.add_argument(
        "--baseline",
        action=_UniqueStoreAction,
        default=None,
        help="path to baseline JSON file (defaults to <repo-root>/pkgs/id/scripts/roc_app_ux_baseline.json)",
    )
    args = parser.parse_args(argv)
    if args.repo_root is not None and not str(args.repo_root).strip():
        parser.error("--repo-root must not be empty")
    if args.baseline is not None and not str(args.baseline).strip():
        parser.error("--baseline must not be empty")
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    repo_root = Path(args.repo_root) if args.repo_root is not None else DEFAULT_REPO_ROOT
    apps_dir = repo_root / "pkgs" / "id" / "apps"
    if not apps_dir.is_dir():
        print(
            f"roc_app_ux_conformance: apps directory not found at {apps_dir}",
            file=sys.stderr,
        )
        return 2

    baseline_path = (
        Path(args.baseline)
        if args.baseline is not None
        else repo_root / "pkgs" / "id" / "scripts" / DEFAULT_BASELINE_NAME
    )

    current = scan_repo(repo_root)
    if args.write_baseline:
        if current.get("parse_errors"):
            for err in current["parse_errors"]:
                print(f"ux conformance parse error: {err}", file=sys.stderr)
            return 1
        baseline_path.parent.mkdir(parents=True, exist_ok=True)
        baseline_path.write_text(
            json.dumps(current, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
        )
        if args.json:
            print(json.dumps({"wrote": str(baseline_path), "summary": current["summary"]}, indent=2))
        else:
            s = current["summary"]
            print(
                f"wrote {baseline_path}: {s['total_apps']} apps "
                f"({s['roc_apps']} roc, {s['skipped_non_roc']} non-roc); "
                f"rt_games={s['realtime_games']} "
                f"(missing pause={s['realtime_games_missing_pause']}, legend={s['realtime_games_missing_legend']}); "
                f"non_games={s['interactive_non_games']} "
                f"(missing help={s['non_games_missing_help']}, reset={s['non_games_missing_reset']}, "
                f"kit_credited={s['kit_credited_apps']})"
            )
        return 0

    if not baseline_path.is_file():
        print(
            f"roc_app_ux_conformance: baseline file missing at {baseline_path} (run with --write-baseline)",
            file=sys.stderr,
        )
        return 1
    try:
        baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
        result = compare_with_baseline(current, baseline)
    except (OSError, UnicodeDecodeError, json.JSONDecodeError, ValueError) as exc:
        print(f"roc_app_ux_conformance: invalid baseline {baseline_path}: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        s = result["summary"]
        print(
            f"ux conformance: {s['total_apps']} apps ({s['roc_apps']} roc, {s['skipped_non_roc']} non-roc); "
            f"rt_games={s['realtime_games']} "
            f"(missing pause={s['realtime_games_missing_pause']}, legend={s['realtime_games_missing_legend']}); "
            f"non_games={s['interactive_non_games']} "
            f"(missing help={s['non_games_missing_help']}, reset={s['non_games_missing_reset']}, "
            f"kit_credited={s['kit_credited_apps']})"
        )
        for err in result["parse_errors"]:
            print(f"ux conformance parse error: {err}", file=sys.stderr)
        for bucket, apps in result["regressions"].items():
            print(
                f"ux conformance REGRESSION [{bucket}]: {', '.join(apps)}",
                file=sys.stderr,
            )
        for bucket, apps in result["improvements"].items():
            print(
                f"ux conformance improved [{bucket}] ({len(apps)}): {', '.join(apps)} "
                "(run --write-baseline to ratchet)"
            )
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
