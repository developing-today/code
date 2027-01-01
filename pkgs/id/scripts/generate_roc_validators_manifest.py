#!/usr/bin/env python3
"""Generate and verify pkgs/id-explorer/src/roc-validators-manifest.json.

Argument contract (#3352):
  Every argument is declared and parsed strictly before any file read/write.
  Supported options:
    --write   Generate and write pkgs/id-explorer/src/roc-validators-manifest.json
    --check   Verify on-disk manifest matches freshly scanned repo sources
    --json    Emit machine-readable JSON summary to stdout
    --help    Show usage and exit 0
  Any unknown flag, stray positional, unexpected --flag=value, or conflicting/missing
  mode exits immediately with exit code 2 before doing work.
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import re
import sys
import tomllib
from pathlib import Path
from typing import Any

SCHEMA_VERSION = "id.roc-validators-manifest/v1"
GENERATED_BY = "pkgs/id/scripts/generate_roc_validators_manifest.py"
DEFAULT_MAX_SCORE = 1_000_000_000
TIME_TRIAL_MAX_MS = 3_600_000

REPO_ROOT = Path(__file__).resolve().parents[3]
APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
NOTES_WALL_MANIFEST = (
    REPO_ROOT / "pkgs" / "id" / "examples" / "tutorials" / "notes-wall" / "app.toml"
)
OUT_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "roc-validators-manifest.json"

RICH_METRIC_KEYS: tuple[str, ...] = (
    "accuracy_bps",
    "assists",
    "best_lap_ms",
    "checkpoints",
    "deaths",
    "difficulty",
    "draws",
    "elo_delta",
    "goods",
    "grade",
    "grazes",
    "greats",
    "hints",
    "kills",
    "lap",
    "laps",
    "laps_total",
    "level",
    "levels_cleared",
    "losses",
    "max_combo",
    "misses",
    "mode",
    "moves",
    "opponent_elo",
    "par_moves",
    "parries",
    "perfects",
    "round",
    "rounds_lost",
    "rounds_won",
    "score_blue",
    "score_ew",
    "score_ns",
    "score_red",
    "splits_ms",
    "stage",
    "streak",
    "ticks",
    "time_ms",
    "total_time_ms",
    "tricks_ew",
    "tricks_ns",
    "turns",
    "undos",
    "wave",
    "wins",
)

KNOWN_TERMINAL_OUTCOMES: tuple[str, ...] = (
    "attackers_wins",
    "black_wins",
    "blue_wins",
    "bust",
    "cleared",
    "completed",
    "defeated",
    "defenders_wins",
    "draw",
    "escaped",
    "ew_wins",
    "failed",
    "finished",
    "forfeited",
    "game_over",
    "lost",
    "ns_wins",
    "o_wins",
    "p1_wins",
    "p2_wins",
    "red_wins",
    "retired",
    "solved",
    "white_wins",
    "won",
    "x_wins",
)

DEFAULT_TERMINAL_OUTCOMES_BY_KIND: dict[str, list[str]] = {
    "score": ["completed", "game_over", "lost", "won"],
    "scored": ["completed", "game_over", "lost", "won"],
    "completion": ["completed", "lost", "won"],
    "match": ["draw", "lost", "won"],
    "puzzle": ["completed", "solved", "won"],
    "time_trial": ["completed", "retired"],
    "sandbox": ["completed", "lost", "won"],
    "solo": ["completed", "lost", "won"],
}

_RESULT_KIND_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r'key:\s*"result_kind",\s*value:\s*RocJson\.String\("([a-z_]+)"\)', re.S),
    re.compile(r'\\"result_kind\\":\\"([a-z_]+)\\"'),
    re.compile(r'"result_kind":"([a-z_]+)"'),
    re.compile(
        r'key:\s*"result_kind",\s*value:\s*RocJson\.String\(\s*if\b[^)]*\{\s*"([a-z_]+)"\s*\}\s*else\s*\{\s*"progress"\s*\}\s*\)',
        re.S,
    ),
)

_APP_RESULT_RE = re.compile(
    r'(?:key:\s*"app_result"|\\"app_result\\":|"app_result":|RunEnvelope\.encode_run_records)'
)

_METRIC_ALT = "|".join(re.escape(k) for k in RICH_METRIC_KEYS)
_RICH_METRIC_SCAN_RE = re.compile(
    rf'(?:key:\s*"({_METRIC_ALT})"|\\"({_METRIC_ALT})\\":|"({_METRIC_ALT})":)'
)

_SCORE_RE = re.compile(r'(?:key:\s*"score"|\\"score\\":|"score":)')
_OUTCOME_RE = re.compile(r'(?:key:\s*"outcome"|\\"outcome\\":|"outcome":)')
_ELIGIBLE_RE = re.compile(
    r'(?:key:\s*"leaderboard_eligible"|\\"leaderboard_eligible\\":|"leaderboard_eligible":)'
)

_OUTCOME_ALT = "|".join(re.escape(o) for o in KNOWN_TERMINAL_OUTCOMES)
_OUTCOME_LITERAL_SCAN_RE = re.compile(
    rf'(?<!\\)"({_OUTCOME_ALT})"|\\"({_OUTCOME_ALT})\\"'
)


def _load_enrich_module() -> Any:
    script_path = Path(__file__).resolve().parent / "enrich_app_metadata.py"
    spec = importlib.util.spec_from_file_location("_id_enrich_app_metadata", script_path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load enrich_app_metadata.py from {script_path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _collect_roc_sources(app_dir: Path, program: dict[str, Any]) -> list[Path]:
    sources: list[Path] = []
    for folder in (app_dir / "core", app_dir / "game"):
        if folder.is_dir():
            sources.extend(sorted(folder.glob("*.roc")))
    if not sources and isinstance(program.get("source"), str):
        candidate = app_dir / program["source"]
        if candidate.is_dir():
            sources.extend(sorted(candidate.glob("*.roc")))
        elif candidate.is_file() and candidate.suffix == ".roc":
            sources.append(candidate)
    return sources


def _extract_result_kind(blob: str, has_app_result: bool, midway_completion: bool) -> str | None:
    if not has_app_result:
        return None
    if midway_completion:
        return "completion"
    for pat in _RESULT_KIND_PATTERNS:
        m = pat.search(blob)
        if m:
            return m.group(1)
    if "RunEnvelope.encode_run_records" in blob:
        if "result_kind: Score(" in blob or "RunEnvelope.solo_points(" in blob:
            return "score"
        if "result_kind: Match" in blob:
            return "match"
        if "result_kind: Completion" in blob:
            return "completion"
    return None


def _extract_terminal_outcomes(blob: str, result_kind: str | None) -> list[str]:
    found = {
        m.group(1) or m.group(2)
        for m in _OUTCOME_LITERAL_SCAN_RE.finditer(blob)
    }
    if found:
        return sorted(found)
    if result_kind and result_kind in DEFAULT_TERMINAL_OUTCOMES_BY_KIND:
        return list(DEFAULT_TERMINAL_OUTCOMES_BY_KIND[result_kind])
    return ["completed", "lost", "won"]


def _inspect_app(app_dir: Path, manifest: dict[str, Any], category: str) -> dict[str, Any]:
    app_id = manifest["app"]["id"]
    program = manifest.get("program") if isinstance(manifest.get("program"), dict) else {}
    sources = _collect_roc_sources(app_dir, program)
    blob = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in sources)

    midway_completion = (
        "packages/id-midway-kit/package.roc" in blob
        and "import kit.Record" in blob
        and "Record.completion(" in blob
    )
    uses_run_envelope = "RunEnvelope.encode_run_records" in blob
    has_app_result = midway_completion or bool(_APP_RESULT_RE.search(blob))
    result_kind = _extract_result_kind(blob, has_app_result, midway_completion)

    has_score = bool(
        has_app_result
        and (_SCORE_RE.search(blob) or midway_completion or uses_run_envelope)
    )
    has_outcome = bool(
        has_app_result
        and (_OUTCOME_RE.search(blob) or midway_completion or uses_run_envelope)
    )
    has_leaderboard_eligible = bool(
        has_app_result and (_ELIGIBLE_RE.search(blob) or uses_run_envelope)
    )

    if category == "game" and not has_app_result:
        raise ValueError(
            f"Game app {app_id!r} is missing canonical app_result emission"
        )
    if has_app_result and result_kind is None:
        raise ValueError(
            f"App {app_id!r} emits app_result without a detectable result_kind"
        )

    scoring = (category == "game") or (category == "simulation" and has_app_result)

    if scoring:
        rich_metrics = sorted(
            {
                m.group(1) or m.group(2) or m.group(3)
                for m in _RICH_METRIC_SCAN_RE.finditer(blob)
            }
        )
        if result_kind == "time_trial" and "best_lap_ms" in rich_metrics:
            metric = "best_lap_ms"
            direction = "lower_is_better"
            max_score = TIME_TRIAL_MAX_MS
        elif result_kind == "time_trial" and "total_time_ms" in rich_metrics:
            metric = "total_time_ms"
            direction = "lower_is_better"
            max_score = TIME_TRIAL_MAX_MS
        else:
            metric = "score"
            direction = "higher_is_better"
            max_score = DEFAULT_MAX_SCORE
        terminal_outcomes = _extract_terminal_outcomes(blob, result_kind)
    else:
        rich_metrics = []
        metric = None
        direction = None
        max_score = None
        terminal_outcomes = []

    return {
        "appId": app_id,
        "category": category,
        "scoring": scoring,
        "hasAppResult": has_app_result,
        "hasScore": has_score,
        "hasOutcome": has_outcome,
        "hasLeaderboardEligible": has_leaderboard_eligible,
        "resultKind": result_kind,
        "metric": metric,
        "direction": direction,
        "maxScore": max_score,
        "terminalOutcomes": terminal_outcomes,
        "richMetrics": rich_metrics,
    }


def build_manifest(repo_root: Path = REPO_ROOT) -> dict[str, Any]:
    apps_dir = repo_root / "pkgs" / "id" / "apps"
    notes_wall = (
        repo_root / "pkgs" / "id" / "examples" / "tutorials" / "notes-wall" / "app.toml"
    )
    enrich = _load_enrich_module()

    manifests = list(apps_dir.glob("*/app.toml"))
    if notes_wall.is_file():
        manifests.append(notes_wall)

    entries_by_id: dict[str, dict[str, Any]] = {}
    for manifest_path in sorted(manifests, key=lambda p: p.parent.name):
        manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        app_tbl = manifest["app"]
        app_id = app_tbl["id"]
        if app_id != manifest_path.parent.name:
            raise ValueError(
                f"Manifest app.id {app_id!r} != directory name {manifest_path.parent.name!r}"
            )
        if app_id in entries_by_id:
            raise ValueError(f"Duplicate appId {app_id!r}")
        service = manifest["program"]["kind"] == "local-service"
        if not service and "web" not in manifest.get("interfaces", {}):
            continue
        meta = enrich.classify_app(app_id, manifest, None)
        category = str(meta["category"])
        entries_by_id[app_id] = _inspect_app(manifest_path.parent, manifest, category)

    sorted_apps = dict(sorted(entries_by_id.items()))
    total_apps = len(sorted_apps)
    scoring_apps = sum(1 for row in sorted_apps.values() if row["scoring"])
    non_scoring_apps = total_apps - scoring_apps
    games_total = sum(1 for row in sorted_apps.values() if row["category"] == "game")
    games_with_app_result = sum(
        1
        for row in sorted_apps.values()
        if row["category"] == "game" and row["hasAppResult"]
    )
    scored_simulations = sum(
        1
        for row in sorted_apps.values()
        if row["category"] == "simulation" and row["scoring"]
    )

    if games_with_app_result != games_total:
        raise ValueError(
            f"Incomplete game app_result coverage: {games_with_app_result}/{games_total}"
        )

    return {
        "schema": SCHEMA_VERSION,
        "generatedBy": GENERATED_BY,
        "summary": {
            "totalApps": total_apps,
            "scoringApps": scoring_apps,
            "nonScoringApps": non_scoring_apps,
            "gamesTotal": games_total,
            "gamesWithAppResult": games_with_app_result,
            "scoredSimulations": scored_simulations,
        },
        "apps": sorted_apps,
    }


def _parse_args(argv: list[str] | None) -> argparse.Namespace:
    """Strict operator argument parser (#3352): rejects any unknown flag, stray positional, or unexpected value with exit 2."""
    raw = list(sys.argv[1:] if argv is None else argv)
    parser = argparse.ArgumentParser(
        prog="generate_roc_validators_manifest.py",
        description="Generate or verify pkgs/id-explorer/src/roc-validators-manifest.json.",
        allow_abbrev=False,
        add_help=False,
    )
    parser.add_argument(
        "-h",
        "--help",
        action="store_true",
        help="show this help message and exit",
    )
    mode = parser.add_mutually_exclusive_group(required=False)
    mode.add_argument(
        "--write",
        action="store_true",
        help="Write pkgs/id-explorer/src/roc-validators-manifest.json",
    )
    mode.add_argument(
        "--check",
        action="store_true",
        help="Verify on-disk manifest matches live repo sources",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON status and summary",
    )
    for tok in raw:
        if tok == "--":
            break
        if (tok.startswith("--") or tok.startswith("-h=")) and "=" in tok:
            parser.error(f"unexpected option value syntax: {tok}")
    args, unknown = parser.parse_known_args(raw)
    if unknown:
        parser.error(f"unrecognized arguments: {' '.join(unknown)}")
    if "--" in raw:
        parser.error("unrecognized arguments: --")
    if args.help:
        parser.print_help()
        raise SystemExit(0)
    if not (args.write or args.check):
        parser.error("one of the arguments --write --check is required")
    return args


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    manifest = build_manifest(REPO_ROOT)
    serialized = json.dumps(manifest, ensure_ascii=False, indent=2) + "\n"

    if args.write:
        OUT_PATH.write_text(serialized, encoding="utf-8")
        if args.json:
            print(
                json.dumps(
                    {
                        "ok": True,
                        "mode": "write",
                        "path": str(OUT_PATH.relative_to(REPO_ROOT)),
                        "summary": manifest["summary"],
                    },
                    indent=2,
                )
            )
        else:
            s = manifest["summary"]
            print(
                f"ROC_VALIDATORS_MANIFEST_WROTE total={s['totalApps']} "
                f"scoring={s['scoringApps']} nonScoring={s['nonScoringApps']} "
                f"games={s['gamesWithAppResult']}/{s['gamesTotal']} "
                f"scoredSimulations={s['scoredSimulations']}"
            )
        return 0

    if not OUT_PATH.is_file():
        msg = f"Missing {OUT_PATH.relative_to(REPO_ROOT)}; run --write"
        if args.json:
            print(json.dumps({"ok": False, "mode": "check", "error": msg}, indent=2))
        else:
            sys.stderr.write(f"error: {msg}\n")
        return 1

    on_disk = json.loads(OUT_PATH.read_text(encoding="utf-8"))
    if on_disk != manifest:
        msg = (
            f"{OUT_PATH.relative_to(REPO_ROOT)} is out of sync; "
            "run python3 -I pkgs/id/scripts/generate_roc_validators_manifest.py --write"
        )
        if args.json:
            print(json.dumps({"ok": False, "mode": "check", "error": msg}, indent=2))
        else:
            sys.stderr.write(f"error: {msg}\n")
        return 1

    if args.json:
        print(
            json.dumps(
                {
                    "ok": True,
                    "mode": "check",
                    "path": str(OUT_PATH.relative_to(REPO_ROOT)),
                    "summary": manifest["summary"],
                },
                indent=2,
            )
        )
    else:
        s = manifest["summary"]
        print(
            f"ROC_VALIDATORS_MANIFEST_OK total={s['totalApps']} "
            f"scoring={s['scoringApps']} nonScoring={s['nonScoringApps']} "
            f"games={s['gamesWithAppResult']}/{s['gamesTotal']} "
            f"scoredSimulations={s['scoredSimulations']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
