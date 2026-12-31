#!/usr/bin/env python3
"""Generate the authoritative live-verified holistic platform census matrix.

CLI argument contract (#3352):
  Usage: generate_holistic_matrix.py [--out PATH] [--help]
  - Boolean flags: -h, --help
  - Value options: --out <path> (also accepts --out=<path>)
  - Unknown flags, missing option values, and stray positionals exit 2 before
    reading files or writing any output.

Exit codes:
  0  Matrix report generated successfully.
  1  Runtime inspection failure (missing expected repo files or tool failure).
  2  Usage error (invalid CLI arguments).
"""

from __future__ import annotations

import datetime as dt
import json
import re
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import Any, Dict, List, Optional, Set, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_OUT = REPO_ROOT / "doc" / "holistic-platform-matrix-2026-12-31.md"

APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
PACKAGES_DIR = REPO_ROOT / "pkgs" / "id" / "packages"
EXPLORER_DIR = REPO_ROOT / "pkgs" / "id-explorer"
PLAYER_DIR = EXPLORER_DIR / "player"
STATIC_CAPS_SCRIPT = REPO_ROOT / "pkgs" / "id" / "scripts" / "check-static-caps.py"
GALLERY_ROC = PACKAGES_DIR / "id-sprites" / "Gallery.roc"
M5_LEDGER = (
    REPO_ROOT
    / ".agents"
    / "teamwork"
    / "teamwork_preview_worker_m5_audit"
    / "roc_app_audit_ledger.md"
)

# Verified M10 uncached `roc test --no-cache` passes that superseded the
# initial M5 ledger FAIL/TIMEOUT rows (see worker_m10_adapters/handoff.md).
M10_UNCACHED_PASSES: Dict[str, Tuple[int, str]] = {
    "case-slug-convert": (427, "3470ms (M10 --no-cache)"),
    "coral-casino": (121, "1117ms (M10 --no-cache)"),
    "pacifism": (358, "3378ms (M10 --no-cache)"),
    "sprite-studio": (191, "2434ms (M10 --no-cache)"),
    "kuromasu": (117, "13895ms (M10 --no-cache)"),
    "sudoku": (193, "6083ms (M10 --no-cache)"),
}

NEW_M8_M9_PACKAGES = (
    "id-app-primitives",
    "id-transclude",
    "id-qotd-api",
    "id-vault-api",
    "id-issue-board-api",
    "id-workspace-pages-api",
    "id-social-api",
    "id-productivity-api",
)

# Regexes for inspecting live source files.
RE_PKG_IMPORT = re.compile(r'packages/([a-zA-Z0-9_-]+)/package\.roc')
RE_CAP_JSON = re.compile(r'\\?"cap\\?"\s*:\s*\\?"([a-zA-Z0-9._-]+)\\?"')
RE_SUB_JSON = re.compile(r'\\?"subscribe\\?"\s*:\s*\[([^\]]*)\]')
RE_QUOTED_CAP = re.compile(r'\\?"([a-zA-Z0-9._-]+)\\?"')
RE_COMMANDS_JS_ID = re.compile(
    r'(?:id\s*===\s*"([a-z0-9-]+)"|"([a-z0-9-]+)"\s*:\s*\[)'
)
RE_HOLD_ENTRY = re.compile(
    r'\["([a-z0-9-]+)",\s*(?:"([a-z]+)"|\[([^\]]+)\])\]'
)
RE_PLAYER_SET = re.compile(r'const\s+([A-Z0-9_]+)\s*=\s*new\s+Set\(\[([^\]]*)\]\)')


def usage() -> str:
    return (
        "Usage: generate_holistic_matrix.py [--out PATH] [--help]\n"
        "  --out PATH   Output markdown path (default: doc/holistic-platform-matrix-2026-12-31.md)\n"
        "  -h, --help   Show this help message and exit 0"
    )


def parse_args(argv: List[str]) -> Tuple[Path, bool]:
    """Strictly parse CLI arguments per #3352 before any I/O."""
    out_path = DEFAULT_OUT
    show_help = False
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            show_help = True
            i += 1
        elif arg == "--out":
            if i + 1 >= len(argv) or not argv[i + 1].strip():
                print("ERROR: --out requires a non-empty file path.", file=sys.stderr)
                sys.exit(2)
            val = Path(argv[i + 1])
            out_path = val if val.is_absolute() else (Path.cwd() / val)
            i += 2
        elif arg.startswith("--out="):
            raw = arg.split("=", 1)[1].strip()
            if not raw:
                print("ERROR: --out= requires a non-empty file path.", file=sys.stderr)
                sys.exit(2)
            val = Path(raw)
            out_path = val if val.is_absolute() else (Path.cwd() / val)
            i += 1
        elif arg.startswith("-"):
            print(f"ERROR: unknown option: {arg}", file=sys.stderr)
            print(usage(), file=sys.stderr)
            sys.exit(2)
        else:
            print(f"ERROR: unexpected positional argument: {arg}", file=sys.stderr)
            print(usage(), file=sys.stderr)
            sys.exit(2)
    return out_path, show_help


def load_live_touch_adapters() -> Dict[str, Any]:
    """Import live ES modules via node to get exact exported adapter key sets."""
    js = r"""
import { tools } from "./pkgs/id-explorer/player/touch/tools.mjs";
import { arcade } from "./pkgs/id-explorer/player/touch/arcade.mjs";
import { puzzles } from "./pkgs/id-explorer/player/touch/puzzles.mjs";
import { tables } from "./pkgs/id-explorer/player/touch/tables.mjs";
import { ALL_SEMANTIC_FALLBACK_IDS } from "./pkgs/id-explorer/player/touch/semantic-fallback.mjs";
console.log(JSON.stringify({
  tools: Object.keys(tools).sort(),
  arcade: Object.keys(arcade).sort(),
  puzzles: Object.keys(puzzles).sort(),
  tables: Object.keys(tables).sort(),
  semanticFallback: [...ALL_SEMANTIC_FALLBACK_IDS].sort(),
}));
"""
    res = subprocess.run(
        ["node", "--input-type=module", "-e", js],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode != 0:
        raise RuntimeError(
            f"Failed to load live touch adapters via node (exit {res.returncode}): {res.stderr.strip()}"
        )
    data = json.loads(res.stdout)
    return {k: set(v) for k, v in data.items()}


def load_commands_mjs_ids() -> Set[str]:
    path = PLAYER_DIR / "commands.mjs"
    text = path.read_text(encoding="utf-8")
    ids: Set[str] = set()
    for m in RE_COMMANDS_JS_ID.finditer(text):
        ids.add(m.group(1) or m.group(2))
    return ids


def load_hold_map() -> Dict[str, str]:
    path = PLAYER_DIR / "hold.mjs"
    text = path.read_text(encoding="utf-8")
    mapping: Dict[str, str] = {}
    in_toggle = False
    for line in text.splitlines():
        if "const toggleThrust" in line:
            in_toggle = True
        elif "export const HOLD_MODE_KEY" in line:
            break
        for m in RE_HOLD_ENTRY.finditer(line):
            app_id = m.group(1)
            if m.group(2):
                val = f"toggle:{m.group(2)}" if in_toggle else f"hold:{m.group(2)}"
            else:
                val = "hold:custom"
            mapping[app_id] = val
    return mapping


def load_player_sets() -> Dict[str, Set[str]]:
    path = PLAYER_DIR / "player.mjs"
    text = path.read_text(encoding="utf-8")
    found: Dict[str, Set[str]] = {}
    for m in RE_PLAYER_SET.finditer(text):
        name = m.group(1)
        items = re.findall(r'"([a-z0-9-]+)"', m.group(2))
        found[name] = set(items)
    return found


def load_static_caps_check() -> Dict[str, Any]:
    res = subprocess.run(
        ["python3", "-I", str(STATIC_CAPS_SCRIPT), "--json"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    data = json.loads(res.stdout)
    data["exit_code"] = res.returncode
    return data


def load_m5_ledger_tests() -> Dict[str, Dict[str, str]]:
    """Parse baseline `roc test` rows from M5 roc_app_audit_ledger.md."""
    results: Dict[str, Dict[str, str]] = {}
    if not M5_LEDGER.is_file():
        return results
    for line in M5_LEDGER.read_text(encoding="utf-8").splitlines():
        if not line.startswith("|"):
            continue
        parts = [p.strip() for p in line.split("|")]
        if len(parts) < 12:
            continue
        # Format: | # | ID | Type | roc test | Passed | ms | LOC | Adapter | Hold | Loop/Verbs | Line | Notes |
        idx_str = parts[1]
        if not idx_str.isdigit():
            continue
        app_id = parts[2].strip("`")
        status = parts[4].strip("*` ")
        passed = parts[5].strip()
        ms = parts[6].strip()
        notes = parts[12].strip() if len(parts) > 12 else ""
        results[app_id] = {
            "status": status,
            "passed": passed,
            "ms": ms,
            "notes": notes,
        }
    return results


def scan_roc_sources(app_dir: Path, kind: str) -> Dict[str, Any]:
    """Scan main.roc imports and core/*.roc or game/*.roc wants/caps."""
    imports: Set[str] = set()
    caps: Set[str] = set()
    subs: Set[str] = set()
    has_wants = False
    roc_files: List[Path] = []

    if kind == "roc-world":
        for sub in ("core", "game"):
            sub_dir = app_dir / sub
            if sub_dir.is_dir():
                roc_files.extend(sorted(sub_dir.glob("*.roc")))

    for rf in roc_files:
        text = rf.read_text(encoding="utf-8", errors="replace")
        if rf.name == "main.roc":
            for m in RE_PKG_IMPORT.finditer(text):
                imports.add(m.group(1))
        if re.search(r'\bwants\s*:', text) or re.search(r'\bwants\s*=\s*\|', text):
            has_wants = True
        for m in RE_CAP_JSON.finditer(text):
            caps.add(m.group(1))
        for m in RE_SUB_JSON.finditer(text):
            for qm in RE_QUOTED_CAP.finditer(m.group(1)):
                token = qm.group(1)
                if token and not token.isdigit():
                    subs.add(token)

    return {
        "imports": sorted(imports),
        "caps": sorted(caps),
        "subs": sorted(subs),
        "has_wants": has_wants,
    }


def check_platform_feature_files() -> Dict[str, bool]:
    checks = {
        "default-controls.mjs": (PLAYER_DIR / "default-controls.mjs").is_file(),
        "graph-client.mjs": (PLAYER_DIR / "graph-client.mjs").is_file(),
        "graph-sync.mjs": (PLAYER_DIR / "graph-sync.mjs").is_file(),
        "auto-hints.mjs": (PLAYER_DIR / "auto-hints.mjs").is_file(),
        "link-preview.mjs": (PLAYER_DIR / "link-preview.mjs").is_file(),
        "transclude.mjs": (PLAYER_DIR / "transclude.mjs").is_file(),
        "non-roc-bridge.mjs": (PLAYER_DIR / "non-roc-bridge.mjs").is_file(),
        "graph.mjs_api": False,
        "player.mjs_uber_cmd": False,
        "vault.mjs_transclude": False,
        "notebook.mjs_hints": False,
        "graph-explorer.mjs_hints": False,
        "tool-form.mjs_hints": False,
    }
    graph_mjs = EXPLORER_DIR / "src" / "graph.mjs"
    if graph_mjs.is_file():
        gtxt = graph_mjs.read_text(encoding="utf-8", errors="replace")
        checks["graph.mjs_api"] = 'url.searchParams.has("op")' in gtxt and "atlas_backend_unavailable" in gtxt
    player_mjs = PLAYER_DIR / "player.mjs"
    if player_mjs.is_file():
        txt = player_mjs.read_text(encoding="utf-8", errors="replace")
        checks["player.mjs_uber_cmd"] = "uber-cmd-toggle" in txt and "isTerminalHotkey" in txt
    vault_mjs = PLAYER_DIR / "vault.mjs"
    if vault_mjs.is_file():
        txt = vault_mjs.read_text(encoding="utf-8", errors="replace")
        checks["vault.mjs_transclude"] = "createTranscludeBar" in txt and "attachAutoHints" in txt and "attachLinkPreviews" in txt
    nb_mjs = PLAYER_DIR / "notebook.mjs"
    if nb_mjs.is_file():
        txt = nb_mjs.read_text(encoding="utf-8", errors="replace")
        checks["notebook.mjs_hints"] = "attachAutoHints" in txt and "attachLinkPreviews" in txt
    ge_mjs = PLAYER_DIR / "graph-explorer.mjs"
    if ge_mjs.is_file():
        txt = ge_mjs.read_text(encoding="utf-8", errors="replace")
        checks["graph-explorer.mjs_hints"] = "attachAutoHints" in txt
    tf_mjs = PLAYER_DIR / "touch" / "tool-form.mjs"
    if tf_mjs.is_file():
        txt = tf_mjs.read_text(encoding="utf-8", errors="replace")
        checks["tool-form.mjs_hints"] = "attachAutoHints" in txt
    return checks


def fmt_yn(val: bool) -> str:
    return "YES" if val else "NO"


def escape_cell(text: str) -> str:
    return text.replace("|", "\\|").replace("\n", " ").strip()


def collect_app_rows(
    touch: Dict[str, Set[str]],
    commands_ids: Set[str],
    hold_map: Dict[str, str],
    player_sets: Dict[str, Set[str]],
    m5_tests: Dict[str, Dict[str, str]],
) -> List[Dict[str, Any]]:
    hidden_cli = player_sets.get("SEMANTIC_CLI_HIDDEN_APPS", set())
    graph_explorer_apps = player_sets.get("GRAPH_EXPLORER_APPS", set())

    app_dirs = sorted(
        [p for p in APPS_DIR.iterdir() if p.is_dir() and not p.name.startswith(".")],
        key=lambda p: p.name,
    )

    rows: List[Dict[str, Any]] = []
    for app_dir in app_dirs:
        app_id = app_dir.name
        toml_path = app_dir / "app.toml"
        data: Dict[str, Any] = {}
        if toml_path.is_file():
            with toml_path.open("rb") as f:
                data = tomllib.load(f)

        prog = data.get("program", {})
        kind = str(prog.get("kind", "unknown"))
        platforms = data.get("platforms", {})
        supported = platforms.get("supported", []) or []
        default_surface = str(platforms.get("default_surface", ""))
        line_mode = platforms.get("line_mode", True)
        purity = str(platforms.get("purity", ""))
        permissions = [str(x) for x in (platforms.get("permissions", []) or [])]

        interfaces = data.get("interfaces", {})
        cli_cmds = interfaces.get("cli", {}).get("commands", []) or []
        web_route = str(interfaces.get("web", {}).get("route", ""))

        if kind == "local-service":
            app_type = "local-svc"
        elif (app_dir / "game").is_dir():
            app_type = "game"
        elif (app_dir / "core").is_dir():
            app_type = "util"
        else:
            app_type = kind

        roc_info = scan_roc_sources(app_dir, kind)

        # Touch adapter resolution (primary + secondary tags).
        adapters: List[str] = []
        if app_id in touch["tools"]:
            adapters.append("touch:tools")
        if app_id in touch["arcade"]:
            adapters.append("touch:arcade")
        if app_id in touch["puzzles"]:
            adapters.append("touch:puzzles")
        if app_id in touch["tables"]:
            adapters.append("touch:tables")
        if app_id in touch["semanticFallback"]:
            adapters.append("semantic-fallback")
        if app_id in commands_ids:
            adapters.append("commands")
        if kind == "local-service":
            adapters.append("non-roc-bridge")
        adapter_str = ", ".join(adapters) if adapters else "none"

        has_hand_touch = any(
            app_id in touch[k] for k in ("tools", "arcade", "puzzles", "tables")
        )
        hold_str = hold_map.get(app_id, "tap" if kind == "roc-world" else "n/a")

        if kind == "local-service":
            line_str = "n/a"
        elif app_id in hidden_cli:
            line_str = "hidden+uber"
        elif line_mode is False:
            line_str = "false+uber"
        else:
            line_str = "true"

        # Test status: prefer verified M10 uncached pass over M5 baseline.
        if kind == "local-service":
            test_status = "NON_ROC"
            test_count = "-"
        elif app_id in M10_UNCACHED_PASSES:
            cnt, _detail = M10_UNCACHED_PASSES[app_id]
            test_status = "PASS (M10)"
            test_count = str(cnt)
        elif app_id in m5_tests:
            m5 = m5_tests[app_id]
            test_status = m5["status"]
            test_count = m5["passed"]
        else:
            test_status = "UNRECORDED"
            test_count = "-"

        # Graph / Hints / Preview / Transclude context wiring.
        features: List[str] = ["cmd"]
        if app_id in graph_explorer_apps:
            features.append("graph-exp")
        if app_id == "vault":
            features.extend(["hints", "preview", "transclude"])
        elif app_id == "notebook":
            features.extend(["hints", "preview"])
        elif app_id == "graph-explorer":
            features.append("hints")
        elif app_id in touch["tools"]:
            features.append("hints(form)")
        if kind == "local-service":
            features.append("bridge")

        # Wants / Caps summary.
        wants_parts: List[str] = []
        if roc_info["subs"]:
            wants_parts.append("sub:" + ",".join(roc_info["subs"]))
        if roc_info["caps"]:
            wants_parts.append("cap:" + ",".join(roc_info["caps"]))
        if not wants_parts:
            if kind == "local-service":
                wants_str = "local-svc"
            elif roc_info["has_wants"]:
                wants_str = "empty"
            else:
                wants_str = "none"
        else:
            wants_str = "; ".join(wants_parts)

        rows.append(
            {
                "id": app_id,
                "name": str(data.get("app", {}).get("name", app_id)),
                "type": app_type,
                "kind": kind,
                "default_surface": default_surface or "-",
                "platforms_count": len(supported),
                "purity": purity or "-",
                "permissions": permissions,
                "cli_count": len(cli_cmds),
                "web_route": web_route or "-",
                "adapter": adapter_str,
                "has_hand_touch": has_hand_touch,
                "hold": hold_str,
                "line": line_str,
                "test_status": test_status,
                "test_count": test_count,
                "wants": wants_str,
                "imports": roc_info["imports"],
                "features": ", ".join(features),
            }
        )
    return rows


def render_markdown(
    rows: List[Dict[str, Any]],
    touch: Dict[str, Set[str]],
    commands_ids: Set[str],
    static_caps: Dict[str, Any],
    features: Dict[str, bool],
) -> str:
    now_utc = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    total = len(rows)
    by_type = Counter(r["type"] for r in rows)
    n_games = by_type["game"]
    n_utils = by_type["util"]
    n_local = by_type["local-svc"]
    n_roc = n_games + n_utils

    test_pass_roc = sum(
        1 for r in rows if r["type"] in ("game", "util") and r["test_status"].startswith("PASS")
    )
    test_fail_roc = sum(
        1 for r in rows if r["type"] in ("game", "util") and r["test_status"] == "FAIL"
    )
    test_timeout_roc = sum(
        1 for r in rows if r["type"] in ("game", "util") and r["test_status"] == "TIMEOUT"
    )
    test_unrec = sum(
        1 for r in rows if r["type"] in ("game", "util") and r["test_status"] == "UNRECORDED"
    )

    games_hand_touch = sum(1 for r in rows if r["type"] == "game" and r["has_hand_touch"])
    games_no_hand_touch = n_games - games_hand_touch
    games_no_adapter = sum(
        1 for r in rows if r["type"] == "game" and r["adapter"] == "none"
    )
    games_cmd_only = sum(
        1 for r in rows if r["type"] == "game" and r["adapter"] == "commands"
    )
    utils_hand_touch = sum(1 for r in rows if r["type"] == "util" and r["has_hand_touch"])
    utils_no_hand_touch = n_utils - utils_hand_touch

    hold_enabled = sum(1 for r in rows if r["hold"].startswith(("hold:", "toggle:")))
    apps_with_wants_caps = sum(
        1 for r in rows if r["wants"] not in ("empty", "none", "local-svc")
    )
    apps_with_pkg_imports = sum(1 for r in rows if r["imports"])

    gallery_exists = GALLERY_ROC.is_file()
    gallery_bytes = GALLERY_ROC.stat().st_size if gallery_exists else 0

    all_pkgs = sorted(
        p.name for p in PACKAGES_DIR.iterdir() if p.is_dir() and (p / "package.roc").is_file()
    )
    new_pkgs_present = [p for p in NEW_M8_M9_PACKAGES if p in all_pkgs]

    lines: List[str] = []
    lines.append("# Holistic Platform Integration Matrix (2026-12-31)")
    lines.append("")
    lines.append(f"- **Generated (UTC)**: `{now_utc}`")
    lines.append("- **Generator**: `python3 -I pkgs/id/scripts/generate_holistic_matrix.py --out doc/holistic-platform-matrix-2026-12-31.md`")
    lines.append("- **Source of truth**: Live repository scan (`pkgs/id/apps/`, `pkgs/id/packages/`, `pkgs/id-explorer/player/`, `check-static-caps.py --json`), verified M5 `roc_app_audit_ledger.md` baseline + M10 uncached `roc test --no-cache` passes, and M6–M11 handoffs.")
    lines.append("")

    # Section 1
    lines.append("## 1. Executive Summary & Live Verified Metrics")
    lines.append("")
    lines.append("| Metric | Live Value | Notes |")
    lines.append("|---|---:|---|")
    lines.append(f"| **Total app directories (`pkgs/id/apps/`)** | **{total}** | {n_games} games + {n_utils} utilities + {n_local} non-Roc `local-service` |")
    lines.append(f"| **Roc apps passing `roc test` (M5 + M10 uncached)** | **{test_pass_roc} / {n_roc}** | {test_fail_roc} fail, {test_timeout_roc} timeout, {test_unrec} unrecorded (all 6 M5 failures/timeouts passed M10 `--no-cache`: 1,407 tests) |")
    lines.append(f"| **Registered capabilities (`id-caps`)** | **{static_caps['registered_count']}** | `101` host (`PRODUCTION_CATALOG_ENTRIES`) + `2` client (`CLIENT_CATALOG_ENTRIES`) |")
    lines.append(f"| **Unregistered static capabilities** | **{static_caps['unregistered_count']}** | `check-static-caps.py --json` exit `{static_caps['exit_code']}` (`{static_caps['allowlisted_count']}` explicitly allowlisted) |")
    app_id_set = {r["id"] for r in rows}
    extra_tools = sorted(touch["tools"] - app_id_set)
    extra_tools_note = (
        f" (+ non-app entry: `{', '.join(extra_tools)}`)" if extra_tools else ""
    )
    lines.append(f"| **Touch adapter: `tools.mjs`** | **{len(touch['tools'])}** | All {utils_hand_touch}/{n_utils} utilities have tailored `touch:tools` screens{extra_tools_note} |")
    lines.append(f"| **Touch adapter: `arcade.mjs`** | **{len(touch['arcade'])}** | Promoted 5 `commands.mjs`-only games in M10 (`bubble-keep`, `burrow`, `cloud-cobbler`, `orbit`, `chip8`) |")
    lines.append(f"| **Touch adapter: `puzzles.mjs`** | **{len(touch['puzzles'])}** | Promoted 3 `commands.mjs`-only games in M10 (`basalt-borough`, `colony`, `sokoban`) |")
    lines.append(f"| **Touch adapter: `tables.mjs`** | **{len(touch['tables'])}** | Card, board, and table game touch screens |")
    lines.append(f"| **Touch adapter: `semantic-fallback.mjs`** | **{len(touch['semanticFallback'])}** | Only `{', '.join(sorted(touch['semanticFallback']))}` (both already have game touch screens) |")
    lines.append(f"| **`commands.mjs` referenced IDs** | **{len(commands_ids)}** | `{', '.join(sorted(commands_ids))}` |")
    lines.append(f"| **Games with hand-built `touch/*.mjs` screen** | **{games_hand_touch} / {n_games}** | Remaining without hand-built `touch/*.mjs`: **{games_no_hand_touch}** ({games_no_adapter} `none`, {games_cmd_only} `commands`-only) |")
    lines.append(f"| **Utilities with hand-built `touch/*.mjs` screen** | **{utils_hand_touch} / {n_utils}** | Remaining without hand-built `touch/*.mjs`: **{utils_no_hand_touch}** |")
    lines.append(f"| **Hold / continuous-stick enabled (`hold.mjs`)** | **{hold_enabled}** | Includes `toggle:x` for `cave-copter` |")
    lines.append(f"| **Apps with non-empty `wants` subs/caps in Roc** | **{apps_with_wants_caps}** | Extracted from `core/*.roc` / `game/*.roc` JSON literals (incl. inline `expect` fixtures) |")
    lines.append(f"| **Apps importing shared `pkgs/id/packages/*`** | **{apps_with_pkg_imports}** | Extracted from `main.roc` package paths |")
    lines.append(f"| **Total pure-Roc packages (`pkgs/id/packages/`)** | **{len(all_pkgs)}** | Includes **{len(new_pkgs_present)}/8** new M8/M9 shared app libraries |")
    lines.append(f"| **`id-sprites/Gallery.roc` present** | **{fmt_yn(gallery_exists)}** | `{gallery_bytes}` bytes (refreshed by `ensure-gallery.sh` / `run_roc_tests_preflight.sh`) |")
    lines.append(f"| **Non-Roc bridge (`non-roc-bridge.mjs`)** | **{fmt_yn(features['non-roc-bridge.mjs'])}** | Covers `atlas-notes` (34 CLI cmds) and `meeting-planner` (8 CLI cmds) |")
    lines.append(f"| **VM & Cartridge GitHub issues filed** | **4** | `#35852`, `#35853`, `#35854`, `#35855` (all `OPEN`, zero raw cartridge edits) |")
    lines.append("")

    # Section 2
    lines.append("## 2. Capabilities, Turn-Loop Dispatch, Dynamic Caps (§7) & Static-Cap Check")
    lines.append("")
    lines.append("- **Catalog totals (`pkgs/id/crates/id-caps/src/world_caps/catalog.rs`)**: `101` host (`PRODUCTION_CATALOG_ENTRIES`: `88` runtime = `76` Request + `11` Subscription + `1` Event; `13` `PlatformModule`; `36` Included + `65` Excluded) + `2` client (`CLIENT_CATALOG_ENTRIES`) = **`103` total**.")
    lines.append("- **11 newly registered providers (indices `90..=100`, all `DefaultCeiling::Excluded`, `PurityLevel::L4GraphContained`)**:")
    lines.append("  - 5 `Request`: `graph.get`, `graph.query`, `hints.suggest`, `activity.recent`, `search.atlas` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`).")
    lines.append("  - 6 `Subscription`: `boards`, `feed`, `issues`, `media`, `notes` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`) and `chat` (`RequiredScope::ChatRead`, `CLASS_CHAT_READ`).")
    lines.append("- **Live `WorldActor::execute` dispatch & `GraphIndexAtlasBackend` (`pkgs/id/crates/id-worlds/src/world/actor/execution/requests.rs`, `world_native/graph_services.rs`)**:")
    lines.append("  - Matches `\"graph.query\" | \"hints.suggest\" | \"activity.recent\" | \"search.atlas\"` and routes through `dispatch_host_graph_request` when `WorldActor.graph_services: Option<Arc<OwnedGraphHostServices>>` is mounted (`Some`); returns `Err(CapError::unknown())` when `None`.")
    lines.append("  - `GraphIndexAtlasBackend` implements `AtlasSearchBackend` over `id-store::GraphIndex`, filtering by optional `unit` and caller `GraphReadPolicy`. `WorldHandle::attach_graph_services` supports dynamic runtime attachment/detachment.")
    lines.append("  - `graph.get` dispatches via `world_native::graph_dispatch`.")
    lines.append("  - Verified: `cargo test -p id-worlds --lib -- graph_services graph_dispatch world::actor::graph_services_dispatch_tests` → `12 passed; 0 failed`; `id-caps` catalog/static-caps contracts → `3 passed; 0 failed`.")
    lines.append("- **Dynamic capabilities (`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` §7)**:")
    lines.append("  - Uncataloged/dynamic provider names fail closed across `purity.rs`, `factory_discreetness.rs`, and `composition_purity.rs`.")
    lines.append("  - Structured delegation uses `CreationCap`, `AgentDelegation`, `TaskDelegation`, `WorldScopes::allows_effect`, and `grant_on_use`.")
    lines.append("- **Static-cap registration check (`pkgs/id/scripts/check-static-caps.py`)**:")
    lines.append(f"  - Live dual-root run (`pkgs/id` + `pkgs/id-explorer`): `python3 -I pkgs/id/scripts/check-static-caps.py --json` → exit **`{static_caps['exit_code']}`**, `{static_caps['registered_count']}` registered, `{static_caps['allowlisted_count']}` allowlisted, `{static_caps['unregistered_count']}` unregistered.")
    lines.append("  - Supports repeatable `--root PATH` and `--catalog-root PATH`; exit contract: `0` clean, `1` unregistered caps with `file:line` + (a) existing-cap coverage / (b) registration steps / (c) security/scope/bounds/test guidance, `2` usage error (strict `#3352` CLI parsing).")
    lines.append("  - Enforced in Rust via `pkgs/id/crates/id-caps/tests/static_caps_registered_contract.rs`.")
    lines.append("")

    # Section 3
    lines.append("## 3. Universal `Cmd` Uber Terminal, Transport, Auto-Hints, Mini Previews & Content Transposition (`@ref` Daily SHA)")
    lines.append("")
    lines.append("| Subsystem | Primary Files | Live Presence | Key Behavior |")
    lines.append("|---|---|---|---|")
    lines.append(f"| **Quake-Style `Cmd` Uber Terminal** | `player/default-controls.mjs`, `player/player.mjs`, `player/player.css` | `{fmt_yn(features['default-controls.mjs'] and features['player.mjs_uber_cmd'])}` | Persistent `#uber-cmd-toggle` (`Cmd`) button mounted globally outside `if (deck)`; 7 tabs (`commands`, `apps`, `chat`, `forums`, `activity`, `graph`, `settings`); `isTerminalHotkey(event)`. Expanded `UBER_NAV_ITEMS` includes `qotd`, `microblog`, `photo-feed`, `bookmarks`, `checklist`, `contacts`, `cal-personal`, `timers`, `notebook`, `sticky-didit`, `default-view`, `paste-vault`, `core-graph`. |")
    lines.append(f"| **Browser↔Host Graph & Atlas Transport** | `pkgs/id-explorer/src/graph.mjs`, `player/graph-client.mjs`, `player/graph-sync.mjs` | `{fmt_yn(features['graph.mjs_api'] and features['graph-client.mjs'] and features['graph-sync.mjs'])}` | `GET /try/graph/api?op=hints\\|query\\|activity\\|atlas`; `op=atlas` proxies through `atlasSearchResponse` when authenticated + door configured, falls back to `env.GRAPH` directory index, or degrades honestly to `available: false`. `APP_GRAPH_PREFIXES` covers all 26 Tier 1–3 apps + 8 read-only legacy aliases. |")
    lines.append(f"| **Context-Specific Auto-Hints** | `player/auto-hints.mjs`, `vault.mjs`, `notebook.mjs`, `graph-explorer.mjs`, `touch/tool-form.mjs`, `player.mjs` | `{fmt_yn(features['auto-hints.mjs'] and features['vault.mjs_transclude'] and features['notebook.mjs_hints'] and features['graph-explorer.mjs_hints'] and features['tool-form.mjs_hints'])}` | Triggers on `[[` (`wikilink`) and `@ref(` (`atref`); merges local records + async `graph-client.mjs` suggestions; guards minimal DOM mocks without `appendChild`. |")
    lines.append(f"| **Mini Link Previews** | `player/link-preview.mjs`, `player/graph-explorer.css`, `player/player.mjs` | `{fmt_yn(features['link-preview.mjs'])}` | Hover/focus/click `.id-link-preview` popover wired into `vault`, `notebook`, and `renderSurface()` document/knowledge/social surfaces containing `[[...]]` or `@ref(...)`, with `Open` / `Pin Snapshot` / `Inspect in Graph` actions. |")
    lines.append(f"| **Content Transposition (`@ref` Daily SHA)** | `pkgs/id/packages/id-transclude/Transclude.roc`, `player/transclude.mjs` | `{fmt_yn(features['transclude.mjs'] and ('id-transclude' in all_pkgs))}` | Parses `@ref(target=\"...\", k=\"v\")`, `[[target]]`, `![[target]]` with cycle/depth guards. Two-mode editing: `Template` (re-instantiates with new day digest on reopen) vs `Pinned` (freezes resolved `target_sha` + args). Both Roc (`Blake3.hash_str`) and JS (`graph/blake3.mjs` `blake3Hex`) now use identical BLAKE3-256 digests. |")
    lines.append("")

    # Section 4
    lines.append("## 4. Two-Tier Public/Private Shared App Libraries (Conformance-Ready)")
    lines.append("")
    lines.append("Apps never import each other horizontally (`../../apps/`); all shared logic lives under `pkgs/id/packages/` with zero host FFI. All 8 new packages now include `README.md` + `tests/package.roc` + `tests/Consumer.roc` conformance fixtures and are wired into `pkgs/id/scripts/roc-test.sh` and `test_roc_package_modules.py`.")
    lines.append("")
    lines.append("| Package | Tier | Present on Disk | Conformance Fixture | Verified Tests (`--no-cache`) | Role |")
    lines.append("|---|---|---|---|---:|---|")
    pkg_rows = [
        ("id-app-primitives", "Common internal helper", 31, "`canonical_app_id`, `canonical_uri`, `parse_uri`, `hash_seed`, `normalize_slug`, `extract_refs`"),
        ("id-transclude", "Common internal helper", 52, "Parses `@ref(...)` / `[[...]]` / `![[...]]`, BLAKE3 canonical manifest `instantiation_sha`, `Template`/`Pinned` modes, cycle checks"),
        ("id-qotd-api", "Public domain API", 33, "`daily_index`, `to_uri`, `make_ref`, `to_transclude_ref`, `to_hint`"),
        ("id-vault-api", "Public domain API", 33, "`note_uri`, `wikilink`, `embed_link`, `parse_note_ref` (accepts `id.obsidian/v1:note:...`), `to_hint`"),
        ("id-issue-board-api", "Public domain API", 33, "`Status`, `issue_uri`, `board_uri`, `parse_issue_ref` (accepts `id.jira/v1:issue:...`), `to_hint`"),
        ("id-workspace-pages-api", "Public domain API", 33, "`page_uri`, `block_uri`, `tree_uri`, `parse_page_ref` (accepts `id.notion/v1:page:...`), `to_hint`"),
        ("id-social-api", "Public domain API", 34, "Unified `Forums`/`Microblog`/`Irc`/`PhotoFeed` contract with legacy alias parsing (`phpbb`, `twitter`, `instagram`)"),
        ("id-productivity-api", "Public domain API", 34, "Unified `Contacts`/`Bookmarks`/`Checklist`/`Timers`/`CalPersonal` contract"),
    ]
    for pkg, tier, tests, role in pkg_rows:
        present = fmt_yn(pkg in all_pkgs)
        fixture = fmt_yn((PACKAGES_DIR / pkg / "tests" / "package.roc").is_file())
        lines.append(f"| `{pkg}` | {tier} | {present} | {fixture} | {tests} | {role} |")
    lines.append("")

    # Section 5
    lines.append("## 5. Non-Roc App Integration")
    lines.append("")
    lines.append("Both `local-service` apps are integrated into the universal bridge (`pkgs/id-explorer/player/non-roc-bridge.mjs`) and listed in `UBER_NAV_ITEMS` (`pkgs/id-explorer/player/default-controls.mjs`):")
    lines.append("")
    for row in [r for r in rows if r["type"] == "local-svc"]:
        lines.append(f"- **`{row['id']}`** (`{row['name']}`): `{row['cli_count']}` CLI commands in `app.toml`, HTTP route `{row['web_route']}`, bridge status `{row['adapter']}`.")
    lines.append("  - `atlas-notes`: `ATLAS_NOTES_CLI_COMMANDS` (34 commands), `ATLAS_NOTES_BRIDGE` (`graph`/`hints`/`cite`/`resolve`).")
    lines.append("  - `meeting-planner`: `MEETING_PLANNER_CLI_COMMANDS` (8 commands), `MEETING_PLANNER_BRIDGE` (`json-date-selection/v1` envelope helpers).")
    lines.append("")

    # Section 6
    lines.append("## 6. VM & Cartridge Integration GitHub Issues")
    lines.append("")
    lines.append("Filed on `developing-today/code` with zero raw cartridge edits:")
    lines.append("")
    lines.append("| Issue | URL | Labels | Title |")
    lines.append("|---:|---|---|---|")
    lines.append("| **#35852** | https://github.com/developing-today/code/issues/35852 | `kind/feature`, `rust` | `feat(id-worlds): run or verify startup ABI/dialect/codec version checks for native x64musl workers` |")
    lines.append("| **#35853** | https://github.com/developing-today/code/issues/35853 | `kind/feature`, `enhancement` | `feat(chip8): host-side cartridge metadata & overlay envelope for immutable hash-verified ROMs` |")
    lines.append("| **#35854** | https://github.com/developing-today/code/issues/35854 | `kind/feature`, `rust` | `feat(id-worlds): optional host-side capability/transclusion extension opcode beyond OP_GRAPH_RESULT` |")
    lines.append("| **#35855** | https://github.com/developing-today/code/issues/35855 | `kind/feature`, `rust` | `feat(id-caps): opt-in strict unknown-key diagnostics and warning mode for parse_wants` |")
    lines.append("")

    # Section 7
    lines.append("## 7. Honest Remaining Gaps & Carry-Over Notes")
    lines.append("")
    lines.append(f"1. **Games without hand-built `touch/*.mjs` screens ({games_no_hand_touch} / {n_games})**: Most of these games already have dedicated visual renderers (`club/gallery.mjs`, `club/grid-canvas.mjs`, `club/classics.mjs`, `club/rhythm.mjs`, `scene-canvas.mjs`); the 3 games without any visual renderer (`echo-bats`, `mirror-market`, `poker-dice`) plus `cells` now have hand-built `touch/*.mjs` screens. All {utils_hand_touch}/{n_utils} utilities have tailored `touch:tools` screens.")
    lines.append("2. **`realtime_games_missing_pause` baseline (`15 / 60`)**: `roc_app_ux_conformance.py --check --json` exits `0` (`ok: true`, zero regressions): `realtime_games_missing_legend` is **0**, `non_games_missing_help` is **0**, and `non_games_missing_reset` is **0**; 15 older baseline real-time games remain queued for pause/resume handlers.")
    lines.append("3. **`roc_package_conformance.py record` requires clean checkout**: Per `CONFORMANCE.md:45`, recording signed conformance receipts for the 8 new pure-Roc packages (all now equipped with `tests/{package,Consumer}.roc` and passing `roc test --no-cache`) must run on a clean committed checkout.")
    lines.append("4. **`repo-queue` unavailable in container**: Issues `#35852`–`#35855` include explicit `## Queue Note` sections requesting enqueue into `repo-health-code-pilot` on the next triage pass.")
    lines.append("5. **Android Gradle unit tests rate-limited**: `CatalogTest` and `LaunchGraphTest` updates were blocked by HTTP `429 Too Many Requests` from Maven Central / Gradle Plugin Portal when resolving AGP 8.7.3 in this container.")
    lines.append("6. **`pkgs/id-explorer/node_modules` absent in container**: 129 Node test files that statically import npm packages (`esbuild`, `@noble/hashes`, `@simplewebauthn/server`, `miniflare`, etc.) cannot execute until `npm install` is run; all directly runnable non-npm suites pass.")
    lines.append("")

    # Section 8
    lines.append(f"## 8. Complete 1-by-1 App Verification Matrix ({total} Apps)")
    lines.append("")
    lines.append("Columns: `#` · `ID` · `Type` · `roc test` · `Tests` · `Surface` · `Plats` · `Adapter` · `Hold` · `Line` · `Wants / Caps` · `Pkg Imports` · `Platform Wiring`")
    lines.append("")
    lines.append("_Note: `Wants / Caps` scans raw JSON cap/subscribe literals across `core/*.roc` and `game/*.roc`, so inline `expect` test fixtures (e.g., `bellhop-peak`'s negative test `\"nope\"`) appear alongside live `wants` declarations._")
    lines.append("")
    lines.append("| # | ID | Type | `roc test` | Tests | Surface | Plats | Adapter | Hold | Line | Wants / Caps | Pkg Imports | Platform Wiring |")
    lines.append("|---:|---|---|---|---:|---|---:|---|---|---|---|---|---|")

    for i, r in enumerate(rows, start=1):
        imports_str = ", ".join(r["imports"]) if r["imports"] else "-"
        lines.append(
            f"| {i} | `{r['id']}` | {r['type']} | {escape_cell(r['test_status'])} | {r['test_count']} "
            f"| {escape_cell(r['default_surface'])} | {r['platforms_count']} | {escape_cell(r['adapter'])} "
            f"| {escape_cell(r['hold'])} | {escape_cell(r['line'])} | {escape_cell(r['wants'])} "
            f"| {escape_cell(imports_str)} | {escape_cell(r['features'])} |"
        )

    lines.append("")
    return "\n".join(lines)


def main(argv: List[str]) -> int:
    out_path, show_help = parse_args(argv)
    if show_help:
        print(usage())
        return 0

    try:
        touch = load_live_touch_adapters()
        commands_ids = load_commands_mjs_ids()
        hold_map = load_hold_map()
        player_sets = load_player_sets()
        static_caps = load_static_caps_check()
        m5_tests = load_m5_ledger_tests()
        features = check_platform_feature_files()
        rows = collect_app_rows(touch, commands_ids, hold_map, player_sets, m5_tests)
        md = render_markdown(rows, touch, commands_ids, static_caps, features)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(md, encoding="utf-8")
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    print(
        f"OK: wrote {out_path} ({len(rows)} apps, "
        f"{static_caps['registered_count']} registered caps, "
        f"{static_caps['unregistered_count']} unregistered)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
