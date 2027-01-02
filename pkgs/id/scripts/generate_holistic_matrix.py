#!/usr/bin/env python3
"""Generate the holistic platform source-census matrix.

The Dec 31 default output is historical evidence; CI retains a fresh report
for its exact revision. Use --out for a current report. The default --check
remains strict and will report drift against the historical snapshot.

CLI argument contract (#3352):
  Usage: generate_holistic_matrix.py [--write | --check] [--out PATH] [--help]
  - Boolean flags: --write, --check, -h, --help
  - Value options: --out <path> (also accepts --out=<path>)
  - Default mode when neither --write nor --check is passed: --write
    (backwards-compatible with callers passing no flags or --out PATH).
  - Duplicate/conflicting mode flags, unknown flags, missing/empty option
    values, and stray positionals exit 2 before reading files or writing output.

Exit codes:
  0  Matrix report generated (--write) or matched disk byte-for-byte (--check).
  1  Drift detected (--check), missing output file (--check), or runtime
     inspection failure (missing expected repo files or tool failure).
  2  Usage error (invalid CLI arguments).
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import tomllib
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Set, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_OUT = REPO_ROOT / "doc" / "holistic-platform-matrix-2026-12-31.md"

APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
PACKAGES_DIR = REPO_ROOT / "pkgs" / "id" / "packages"
EXPLORER_DIR = REPO_ROOT / "pkgs" / "id-explorer"
PLAYER_DIR = EXPLORER_DIR / "player"
STORE_DIR = EXPLORER_DIR / "store"
APP_METADATA_PATH = EXPLORER_DIR / "src" / "app-metadata.json"
STATIC_CAPS_SCRIPT = REPO_ROOT / "pkgs" / "id" / "scripts" / "check-static-caps.py"
UX_CONFORMANCE_SCRIPT = (
    REPO_ROOT / "pkgs" / "id" / "scripts" / "roc_app_ux_conformance.py"
)
CATALOG_RS = (
    REPO_ROOT / "pkgs" / "id" / "crates" / "id-caps" / "src" / "world_caps" / "catalog.rs"
)
CLIENT_CATALOG_RS = (
    REPO_ROOT / "pkgs" / "id" / "crates" / "id-caps" / "src" / "world_caps" / "client.rs"
)
CHIP8_MANIFEST = APPS_DIR / "chip8" / "cartridges" / "manifest.json"
GALLERY_ROC = PACKAGES_DIR / "id-sprites" / "Gallery.roc"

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
RE_EXPECT_LINE = re.compile(r'^\s*expect\b', re.M)
RE_COMMANDS_JS_ID = re.compile(
    r'(?:id\s*===\s*"([a-z0-9-]+)"|"([a-z0-9-]+)"\s*:\s*\[)'
)
RE_HOLD_ENTRY = re.compile(
    r'\["([a-z0-9-]+)",\s*(?:"([a-z]+)"|\[([^\]]+)\])\]'
)
RE_PLAYER_SET = re.compile(r'const\s+([A-Z0-9_]+)\s*=\s*new\s+Set\(\[([^\]]*)\]\)')


@dataclass(frozen=True)
class CliOptions:
    mode: str  # "write" or "check"
    out_path: Path
    show_help: bool


def usage() -> str:
    return (
        "Usage: generate_holistic_matrix.py [--write | --check] [--out PATH] [--help]\n"
        "  --write      Write the generated matrix to --out (default mode)\n"
        "  --check      Verify --out matches the generated matrix byte-for-byte\n"
        "  --out PATH   Output markdown path (default: doc/holistic-platform-matrix-2026-12-31.md)\n"
        "  -h, --help   Show this help message and exit 0"
    )


def parse_args(argv: Sequence[str]) -> CliOptions:
    """Strictly parse CLI arguments per #3352 before any I/O."""
    write_flag = False
    check_flag = False
    out_path: Optional[Path] = None
    show_help = False
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            show_help = True
            i += 1
        elif arg == "--write":
            if write_flag:
                print("ERROR: duplicate option: --write", file=sys.stderr)
                print(usage(), file=sys.stderr)
                sys.exit(2)
            write_flag = True
            i += 1
        elif arg == "--check":
            if check_flag:
                print("ERROR: duplicate option: --check", file=sys.stderr)
                print(usage(), file=sys.stderr)
                sys.exit(2)
            check_flag = True
            i += 1
        elif arg == "--out":
            if i + 1 >= len(argv) or not argv[i + 1].strip():
                print("ERROR: --out requires a non-empty file path.", file=sys.stderr)
                print(usage(), file=sys.stderr)
                sys.exit(2)
            if out_path is not None:
                print("ERROR: duplicate option: --out", file=sys.stderr)
                print(usage(), file=sys.stderr)
                sys.exit(2)
            val = Path(argv[i + 1])
            out_path = val if val.is_absolute() else (Path.cwd() / val)
            i += 2
        elif arg.startswith("--out="):
            raw = arg.split("=", 1)[1].strip()
            if not raw:
                print("ERROR: --out= requires a non-empty file path.", file=sys.stderr)
                print(usage(), file=sys.stderr)
                sys.exit(2)
            if out_path is not None:
                print("ERROR: duplicate option: --out", file=sys.stderr)
                print(usage(), file=sys.stderr)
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

    if show_help:
        return CliOptions(mode="write", out_path=out_path or DEFAULT_OUT, show_help=True)

    if write_flag and check_flag:
        print("ERROR: --write and --check are mutually exclusive.", file=sys.stderr)
        print(usage(), file=sys.stderr)
        sys.exit(2)

    mode = "check" if check_flag else "write"
    return CliOptions(mode=mode, out_path=out_path or DEFAULT_OUT, show_help=False)


def load_live_touch_adapters() -> Dict[str, Set[str]]:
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
    if not res.stdout.strip():
        raise RuntimeError(
            f"check-static-caps.py produced no JSON output (exit {res.returncode}): {res.stderr.strip()}"
        )
    data = json.loads(res.stdout)
    data["exit_code"] = res.returncode
    return data


def load_catalog_breakdown() -> Dict[str, int]:
    """Parse live capability catalog counts directly from id-caps Rust sources."""
    cat_text = CATALOG_RS.read_text(encoding="utf-8")
    m_prod = re.search(r"define_provider_registry!\s*\{(.*?)\n\}", cat_text, re.S)
    if not m_prod:
        raise RuntimeError(f"Could not locate define_provider_registry! in {CATALOG_RS}")
    prod_block = m_prod.group(1)
    req = len(re.findall(r"ProviderKind::Request\b", prod_block))
    sub = len(re.findall(r"ProviderKind::Subscription\b", prod_block))
    evt = len(re.findall(r"ProviderKind::Event\b", prod_block))
    pm = len(re.findall(r"ProviderKind::PlatformModule\b", prod_block))
    inc = len(re.findall(r"DefaultCeiling::Included\b", prod_block))
    exc = len(re.findall(r"DefaultCeiling::Excluded\b", prod_block))
    host = req + sub + evt + pm

    client_text = CLIENT_CATALOG_RS.read_text(encoding="utf-8")
    m_client = re.search(
        r"pub const CLIENT_CATALOG_ENTRIES.*?=\s*&\[(.*?)\];", client_text, re.S
    )
    if not m_client:
        raise RuntimeError(
            f"Could not locate CLIENT_CATALOG_ENTRIES in {CLIENT_CATALOG_RS}"
        )
    client_items = [x.strip() for x in m_client.group(1).split(",") if x.strip()]
    client = len(client_items)

    return {
        "host": host,
        "runtime": req + sub + evt,
        "request": req,
        "subscription": sub,
        "event": evt,
        "platform_module": pm,
        "included": inc,
        "excluded": exc,
        "client": client,
        "total": host + client,
    }


def load_ux_conformance() -> Dict[str, Any]:
    res = subprocess.run(
        ["python3", "-I", str(UX_CONFORMANCE_SCRIPT), "--check", "--json"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if not res.stdout.strip():
        raise RuntimeError(
            f"roc_app_ux_conformance.py produced no JSON output (exit {res.returncode}): {res.stderr.strip()}"
        )
    data = json.loads(res.stdout)
    data["exit_code"] = res.returncode
    return data


def load_media_inventory() -> Dict[str, int]:
    meta = json.loads(APP_METADATA_PATH.read_text(encoding="utf-8"))
    ss_dir = STORE_DIR / "screenshots"
    demos_dir = STORE_DIR / "demos"
    icons_dir = STORE_DIR / "cabinet-icons"
    return {
        "metadata_entries": len(meta),
        "screenshots_png": len(list(ss_dir.glob("*.png"))) if ss_dir.is_dir() else 0,
        "demos_gif": len(list(demos_dir.glob("*.gif"))) if demos_dir.is_dir() else 0,
        "demos_mp4": len(list(demos_dir.glob("*.mp4"))) if demos_dir.is_dir() else 0,
        "tier_32": len(list(icons_dir.glob("*-32.png"))) if icons_dir.is_dir() else 0,
        "tier_64": len(list(icons_dir.glob("*-64.png"))) if icons_dir.is_dir() else 0,
        "tier_128": len(list(icons_dir.glob("*-128.png"))) if icons_dir.is_dir() else 0,
    }


def load_chip8_count() -> int:
    if not CHIP8_MANIFEST.is_file():
        return 0
    data = json.loads(CHIP8_MANIFEST.read_text(encoding="utf-8"))
    if isinstance(data, dict):
        carts = data.get("cartridges")
        if isinstance(carts, list):
            return len(carts)
    elif isinstance(data, list):
        return len(data)
    return 0


def count_package_expects(pkg_name: str) -> int:
    pkg_dir = PACKAGES_DIR / pkg_name
    total = 0
    if not pkg_dir.is_dir():
        return 0
    for rf in sorted(pkg_dir.rglob("*.roc")):
        text = rf.read_text(encoding="utf-8", errors="replace")
        total += len(RE_EXPECT_LINE.findall(text))
    return total


def scan_roc_sources(app_dir: Path, kind: str) -> Dict[str, Any]:
    """Scan main.roc imports, core/*.roc or game/*.roc wants/caps, and expect counts."""
    imports: Set[str] = set()
    caps: Set[str] = set()
    subs: Set[str] = set()
    has_wants = False
    expect_count = 0
    roc_files: List[Path] = []

    if kind == "roc-world":
        for sub in ("core", "game"):
            sub_dir = app_dir / sub
            if sub_dir.is_dir():
                roc_files.extend(sorted(sub_dir.glob("*.roc")))

    for rf in roc_files:
        text = rf.read_text(encoding="utf-8", errors="replace")
        expect_count += len(RE_EXPECT_LINE.findall(text))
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
        "expect_count": expect_count,
        "roc_file_count": len(roc_files),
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
        checks["graph.mjs_api"] = (
            'url.searchParams.has("op")' in gtxt and "atlas_backend_unavailable" in gtxt
        )
    player_mjs = PLAYER_DIR / "player.mjs"
    if player_mjs.is_file():
        txt = player_mjs.read_text(encoding="utf-8", errors="replace")
        checks["player.mjs_uber_cmd"] = (
            "uber-cmd-toggle" in txt and "isTerminalHotkey" in txt
        )
    vault_mjs = PLAYER_DIR / "vault.mjs"
    if vault_mjs.is_file():
        txt = vault_mjs.read_text(encoding="utf-8", errors="replace")
        checks["vault.mjs_transclude"] = (
            "createTranscludeBar" in txt
            and "attachAutoHints" in txt
            and "attachLinkPreviews" in txt
        )
    nb_mjs = PLAYER_DIR / "notebook.mjs"
    if nb_mjs.is_file():
        txt = nb_mjs.read_text(encoding="utf-8", errors="replace")
        checks["notebook.mjs_hints"] = (
            "attachAutoHints" in txt and "attachLinkPreviews" in txt
        )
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

        # Deterministic tracked test-surface status (no untracked ledger files).
        if kind == "local-service":
            test_status = "NON_ROC"
            expect_str = "-"
        elif roc_info["expect_count"] > 0:
            test_status = "ROC_EXPECTS"
            expect_str = str(roc_info["expect_count"])
        else:
            test_status = "NO_EXPECTS"
            expect_str = "0"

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
                "expect_count": expect_str,
                "expect_int": roc_info["expect_count"],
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
    catalog: Dict[str, int],
    ux: Dict[str, Any],
    media: Dict[str, int],
    chip8_count: int,
    features: Dict[str, bool],
) -> str:
    total = len(rows)
    by_type = Counter(r["type"] for r in rows)
    n_games = by_type["game"]
    n_utils = by_type["util"]
    n_local = by_type["local-svc"]
    n_roc = n_games + n_utils

    roc_with_expects = sum(
        1 for r in rows if r["type"] in ("game", "util") and r["expect_int"] > 0
    )
    total_expects = sum(r["expect_int"] for r in rows if r["type"] in ("game", "util"))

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

    ux_summary = ux.get("summary", {})
    rt_games = ux_summary.get("realtime_games", 0)
    rt_missing_pause = ux_summary.get("realtime_games_missing_pause", 0)
    rt_missing_legend = ux_summary.get("realtime_games_missing_legend", 0)
    ng_missing_help = ux_summary.get("non_games_missing_help", 0)
    ng_missing_reset = ux_summary.get("non_games_missing_reset", 0)

    lines: List[str] = []
    lines.append("# Holistic Platform Integration Matrix (checkout census)")
    lines.append("")
    lines.append("- **Generator**: `python3 -I pkgs/id/scripts/generate_holistic_matrix.py --write --out /tmp/holistic-matrix.md`")
    lines.append("- **Verify**: `python3 -I pkgs/id/scripts/generate_holistic_matrix.py --check --out /tmp/holistic-matrix.md`")
    lines.append("- **Scope**: Source census only; runtime, deployment, issue and queue statements from the Dec 31 audit are historical context, not fresh verification. For a current report use the ID source-contracts run artifact or explicit --out; the dated checked-in report is not automatically rewritten.")
    lines.append("- **Source of truth**: Mechanical scan of the current checkout (including generated Gallery presence) (`pkgs/id/apps/`, `pkgs/id/packages/`, `pkgs/id/crates/id-caps/src/world_caps/{catalog,client}.rs`, `pkgs/id-explorer/{player,src,store}/`, `check-static-caps.py --json`, `roc_app_ux_conformance.py --check --json`).")
    lines.append("")

    # Section 1
    lines.append("## 1. Executive Summary & Source Census Metrics")
    lines.append("")
    lines.append("| Metric | Checkout Value | Notes |")
    lines.append("|---|---:|---|")
    lines.append(f"| **Total app directories (`pkgs/id/apps/`)** | **{total}** | {n_games} games + {n_utils} utilities + {n_local} non-Roc `local-service` (+ `notes-wall` tutorial = **{media['metadata_entries']}** cataloged apps in `app-metadata.json`) |")
    lines.append(f"| **Roc apps with inline `expect` suites** | **{roc_with_expects} / {n_roc}** | **{total_expects:,}** tracked `expect` assertions across `core/*.roc` & `game/*.roc` |")
    lines.append(f"| **UX conformance (`roc_app_ux_conformance.py`)** | **exit `{ux['exit_code']}`** | `ok: {str(ux.get('ok', False)).lower()}` — `{rt_missing_pause}/{rt_games}` missing pause, `{rt_missing_legend}` missing legend, `{ng_missing_help}` missing help, `{ng_missing_reset}` missing reset |")
    lines.append(f"| **Registered capabilities (`id-caps`)** | **{static_caps['registered_count']}** | `{catalog['host']}` host (`PRODUCTION_CATALOG_ENTRIES`) + `{catalog['client']}` client (`CLIENT_CATALOG_ENTRIES`) |")
    lines.append(f"| **Unregistered static capabilities** | **{static_caps['unregistered_count']}** | `check-static-caps.py --json` exit `{static_caps['exit_code']}` (`{static_caps['allowlisted_count']}` explicitly allowlisted) |")
    lines.append(f"| **Store media inventory (`app-metadata.json`)** | **{media['screenshots_png']} / {media['metadata_entries']}** | `{media['screenshots_png']}` PNG, `{media['demos_gif']}` GIF, `{media['demos_mp4']}` `+faststart` H.264 MP4, `{media['tier_32']}`/`{media['tier_64']}`/`{media['tier_128']}` `{{32,64,128}}` tiers |")
    app_id_set = {r["id"] for r in rows}
    extra_tools = sorted(touch["tools"] - app_id_set)
    extra_tools_note = (
        f" (+ non-app entry: `{', '.join(extra_tools)}`)" if extra_tools else ""
    )
    lines.append(f"| **Touch adapter: `tools.mjs`** | **{len(touch['tools'])}** | All {utils_hand_touch}/{n_utils} utilities have tailored `touch:tools` screens{extra_tools_note} |")
    lines.append(f"| **Touch adapter: `arcade.mjs`** | **{len(touch['arcade'])}** | Hand-built arcade touch screens |")
    lines.append(f"| **Touch adapter: `puzzles.mjs`** | **{len(touch['puzzles'])}** | Hand-built puzzle touch screens |")
    lines.append(f"| **Touch adapter: `tables.mjs`** | **{len(touch['tables'])}** | Card, board, and table game touch screens |")
    lines.append(f"| **Touch adapter: `semantic-fallback.mjs`** | **{len(touch['semanticFallback'])}** | `{', '.join(sorted(touch['semanticFallback']))}` |")
    lines.append(f"| **`commands.mjs` referenced IDs** | **{len(commands_ids)}** | `{', '.join(sorted(commands_ids))}` |")
    lines.append(f"| **Games with hand-built `touch/*.mjs` screen** | **{games_hand_touch} / {n_games}** | Remaining without hand-built `touch/*.mjs`: **{games_no_hand_touch}** ({games_no_adapter} `none`, {games_cmd_only} `commands`-only) |")
    lines.append(f"| **Utilities with hand-built `touch/*.mjs` screen** | **{utils_hand_touch} / {n_utils}** | Remaining without hand-built `touch/*.mjs`: **{utils_no_hand_touch}** |")
    lines.append(f"| **Hold / continuous-stick enabled (`hold.mjs`)** | **{hold_enabled}** | Includes `toggle:x` for `cave-copter` |")
    lines.append(f"| **Apps with non-empty `wants` subs/caps in Roc** | **{apps_with_wants_caps}** | Extracted from `core/*.roc` / `game/*.roc` JSON literals |")
    lines.append(f"| **Apps importing shared `pkgs/id/packages/*`** | **{apps_with_pkg_imports}** | Extracted from `main.roc` package paths |")
    lines.append(f"| **Total pure-Roc packages (`pkgs/id/packages/`)** | **{len(all_pkgs)}** | Includes **{len(new_pkgs_present)}/8** shared app libraries (`id-app-primitives`, `id-transclude`, 6 `id-*-api`) |")
    lines.append(f"| **`id-sprites/Gallery.roc` present** | **{fmt_yn(gallery_exists)}** | `{gallery_bytes}` bytes (refreshed by `ensure-gallery.sh` / `run_roc_tests_preflight.sh`) |")
    lines.append(f"| **Non-Roc bridge (`non-roc-bridge.mjs`)** | **{fmt_yn(features['non-roc-bridge.mjs'])}** | Covers `atlas-notes` (34 CLI cmds) and `meeting-planner` (8 CLI cmds) |")
    lines.append(f"| **CHIP-8 manifest entries (`manifest.json`)** | **{chip8_count}** | Manifest entry count; verify separately via import_chip8_archive.py --verify |")
    lines.append(f"| **VM & Cartridge GitHub issues (historical reference)** | **4** | `#35852`–`#35855` (recorded Dec 31; current status not queried) |")
    lines.append("")

    # Section 2
    lines.append("## 2. Capabilities, Turn-Loop Dispatch, Dynamic Caps (§7) & Static-Cap Check")
    lines.append("")
    lines.append(
        f"- **Catalog totals (`pkgs/id/crates/id-caps/src/world_caps/{{catalog,client}}.rs`)**: "
        f"`{catalog['host']}` host (`PRODUCTION_CATALOG_ENTRIES`: `{catalog['runtime']}` runtime = "
        f"`{catalog['request']}` Request + `{catalog['subscription']}` Subscription + `{catalog['event']}` Event; "
        f"`{catalog['platform_module']}` `PlatformModule`; `{catalog['included']}` Included + `{catalog['excluded']}` Excluded) + "
        f"`{catalog['client']}` client (`CLIENT_CATALOG_ENTRIES`) = **`{catalog['total']}` total**."
    )
    lines.append("- **Graph, Hints, Activity, Atlas & Terminal Providers**:")
    lines.append("  - Graph/search `Request`: `graph.get`, `graph.query`, `hints.suggest`, `activity.recent`, `search.atlas` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`).")
    lines.append("  - Graph/social `Subscription`: `boards`, `feed`, `issues`, `media`, `notes` (`RequiredScope::Join`, `CLASS_WORLD_RECORDS`) and `chat` (`RequiredScope::ChatRead`, `CLASS_CHAT_READ`).")
    lines.append("  - Terminal `Request`: `terminal.sandboxed` and `terminal.direct` (consent-gated via `world_caps.rs` / `requests.rs`, classified in `purity.rs`, and enforced by `wants_protocol_*` contracts).")
    lines.append("- **Live `WorldActor::execute` dispatch & `GraphIndexAtlasBackend` (`pkgs/id/crates/id-worlds/src/world/actor/execution/requests.rs`, `world_native/graph_services.rs`, `world_hub.rs`)**:")
    lines.append("  - Routes `\"graph.query\" | \"hints.suggest\" | \"activity.recent\" | \"search.atlas\"` through `dispatch_host_graph_request` when `WorldActor.graph_services` is mounted; `WorldHub` mounts `OwnedGraphHostServices` with `GraphIndexAtlasBackend` over `id-store::GraphIndex` via `OnceCell`.")
    lines.append("  - `graph.get` dispatches via `world_native::graph_dispatch`.")
    lines.append("- **Dynamic capabilities (`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` §7)**:")
    lines.append("  - Uncataloged/dynamic provider names fail closed across `purity.rs`, `factory_discreetness.rs`, and `composition_purity.rs`.")
    lines.append("  - Structured delegation uses `CreationCap`, `AgentDelegation`, `TaskDelegation`, `WorldScopes::allows_effect`, and `grant_on_use`.")
    lines.append("- **Static-cap registration check (`pkgs/id/scripts/check-static-caps.py`)**:")
    lines.append(f"  - Live dual-root run (`pkgs/id` + `pkgs/id-explorer`): `python3 -I pkgs/id/scripts/check-static-caps.py --json` → exit **`{static_caps['exit_code']}`**, `{static_caps['registered_count']}` registered, `{static_caps['allowlisted_count']}` allowlisted, `{static_caps['unregistered_count']}` unregistered.")
    lines.append("  - Supports repeatable `--root PATH` and `--catalog-root PATH`; exit contract: `0` clean, `1` unregistered caps with `file:line` + coverage/registration/security guidance, `2` usage error (strict `#3352` CLI parsing).")
    lines.append("  - Enforced in Rust via `pkgs/id/crates/id-caps/tests/static_caps_registered_contract.rs`.")
    lines.append("")

    # Section 3
    lines.append("## 3. Universal `Cmd` Uber Terminal, Transport, Auto-Hints, Mini Previews & Content Transposition (`@ref` Daily SHA)")
    lines.append("")
    lines.append("| Subsystem | Primary Files | Source Presence | Key Behavior |")
    lines.append("|---|---|---|---|")
    lines.append(f"| **Quake-Style `Cmd` Uber Terminal** | `player/default-controls.mjs`, `player/player.mjs`, `player/player.css`, `super/main.mjs` | `{fmt_yn(features['default-controls.mjs'] and features['player.mjs_uber_cmd'])}` | Persistent `#uber-cmd-toggle` (`Cmd`) button mounted globally in Player and in-Super; tabs cover commands, apps, chat/DM, forums, notifications, activity, graph, and settings; `isTerminalHotkey(event)`. |")
    lines.append(f"| **Browser↔Host Graph & Atlas Transport** | `pkgs/id-explorer/src/graph.mjs`, `player/graph-client.mjs`, `player/graph-sync.mjs` | `{fmt_yn(features['graph.mjs_api'] and features['graph-client.mjs'] and features['graph-sync.mjs'])}` | `GET /try/graph/api?op=hints\\|query\\|activity\\|atlas`; `op=atlas` proxies through `atlasSearchResponse` when authenticated + door configured, falls back to `env.GRAPH` directory index, or degrades honestly to `available: false`. |")
    lines.append(f"| **Context-Specific Auto-Hints** | `player/auto-hints.mjs`, `vault.mjs`, `notebook.mjs`, `graph-explorer.mjs`, `touch/tool-form.mjs`, `player.mjs` | `{fmt_yn(features['auto-hints.mjs'] and features['vault.mjs_transclude'] and features['notebook.mjs_hints'] and features['graph-explorer.mjs_hints'] and features['tool-form.mjs_hints'])}` | Triggers on `[[` (`wikilink`) and `@ref(` (`atref`); merges local records + async `graph-client.mjs` suggestions; guards minimal DOM mocks without `appendChild`. |")
    lines.append(f"| **Mini Link Previews** | `player/link-preview.mjs`, `player/graph-explorer.css`, `player/player.mjs` | `{fmt_yn(features['link-preview.mjs'])}` | Hover/focus/click `.id-link-preview` popover wired into `vault`, `notebook`, and `renderSurface()` document/knowledge/social surfaces containing `[[...]]` or `@ref(...)`, with `Open` / `Pin Snapshot` / `Inspect in Graph` actions. |")
    lines.append(f"| **Content Transposition (`@ref` Daily SHA)** | `pkgs/id/packages/id-transclude/Transclude.roc`, `player/transclude.mjs` | `{fmt_yn(features['transclude.mjs'] and ('id-transclude' in all_pkgs))}` | Parses `@ref(target=\"...\", k=\"v\")`, `[[target]]`, `![[target]]` with cycle/depth guards. Two-mode editing: `Template` (re-instantiates with new day digest on reopen) vs `Pinned` (freezes resolved `target_sha` + args). Both Roc (`Blake3.hash_str`) and JS (`graph/blake3.mjs` `blake3Hex`) use identical BLAKE3-256 digests. |")
    lines.append("")

    # Section 4
    lines.append("## 4. Two-Tier Public/Private Shared App Libraries (Conformance-Ready)")
    lines.append("")
    lines.append("Apps never import each other horizontally (`../../apps/`); all shared logic lives under `pkgs/id/packages/` with zero host FFI. All 8 shared app libraries include `README.md` + `tests/package.roc` + `tests/Consumer.roc` conformance fixtures and are wired into `pkgs/id/scripts/roc-test.sh` and `test_roc_package_modules.py`.")
    lines.append("")
    lines.append("| Package | Tier | Present on Disk | Conformance Fixture | Tracked `expect`s | Role |")
    lines.append("|---|---|---|---|---:|---|")
    pkg_rows = [
        ("id-app-primitives", "Common internal helper", "`canonical_app_id`, `canonical_uri`, `parse_uri`, `hash_seed`, `normalize_slug`, `extract_refs`, `OptionalCap`, `Cohort`"),
        ("id-transclude", "Common internal helper", "Parses `@ref(...)` / `[[...]]` / `![[...]]`, BLAKE3 canonical manifest `instantiation_sha`, `Template`/`Pinned` modes, cycle checks"),
        ("id-qotd-api", "Public domain API", "`daily_index`, `to_uri`, `make_ref`, `to_transclude_ref`, `to_hint`"),
        ("id-vault-api", "Public domain API", "`note_uri`, `wikilink`, `embed_link`, `parse_note_ref` (accepts `id.obsidian/v1:note:...`), `to_hint`"),
        ("id-issue-board-api", "Public domain API", "`Status`, `issue_uri`, `board_uri`, `parse_issue_ref` (accepts `id.jira/v1:issue:...`), `to_hint`"),
        ("id-workspace-pages-api", "Public domain API", "`page_uri`, `block_uri`, `tree_uri`, `parse_page_ref` (accepts `id.notion/v1:page:...`), `to_hint`"),
        ("id-social-api", "Public domain API", "Unified `Forums`/`Microblog`/`Irc`/`PhotoFeed` contract with legacy alias parsing (`phpbb`, `twitter`, `instagram`)"),
        ("id-productivity-api", "Public domain API", "Unified `Contacts`/`Bookmarks`/`Checklist`/`Timers`/`CalPersonal` contract"),
    ]
    for pkg, tier, role in pkg_rows:
        present = fmt_yn(pkg in all_pkgs)
        fixture = fmt_yn((PACKAGES_DIR / pkg / "tests" / "package.roc").is_file())
        exp_cnt = count_package_expects(pkg)
        lines.append(f"| `{pkg}` | {tier} | {present} | {fixture} | {exp_cnt} | {role} |")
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
    lines.append("## 6. Historical VM & Cartridge Integration GitHub Issues")
    lines.append("")
    lines.append("Historical Dec 31 audit references; current issue state and queue membership are not queried by this source census:")
    lines.append("")
    lines.append("| Issue | URL | Labels | Queue Task | Title |")
    lines.append("|---:|---|---|---:|---|")
    lines.append("| **#35852** | https://github.com/developing-today/code/issues/35852 | `kind/feature`, `rust` | `29749` | `feat(id-worlds): run or verify startup ABI/dialect/codec version checks for native x64musl workers` |")
    lines.append("| **#35853** | https://github.com/developing-today/code/issues/35853 | `kind/feature`, `enhancement` | `29750` | `feat(chip8): host-side cartridge metadata & overlay envelope for immutable hash-verified ROMs` |")
    lines.append("| **#35854** | https://github.com/developing-today/code/issues/35854 | `kind/feature`, `rust` | `29751` | `feat(id-worlds): optional host-side capability/transclusion extension opcode beyond OP_GRAPH_RESULT` |")
    lines.append("| **#35855** | https://github.com/developing-today/code/issues/35855 | `kind/feature`, `rust` | `29752` | `feat(id-caps): opt-in strict unknown-key diagnostics and warning mode for parse_wants` |")
    lines.append("")

    # Section 7
    lines.append("## 7. Historical Phase-6 Notes & Checkout Counts")
    lines.append("")
    lines.append(f"1. **Games without hand-built `touch/*.mjs` screens ({games_no_hand_touch} / {n_games})**: Most of these games use dedicated visual renderers (`club/gallery.mjs`, `club/grid-canvas.mjs`, `club/classics.mjs`, `club/rhythm.mjs`, `scene-canvas.mjs`) plus universal `default-controls.mjs` / hold-stick support; all {utils_hand_touch}/{n_utils} utilities have tailored `touch:tools` screens.")
    lines.append(f"2. **UX conformance (`roc_app_ux_conformance.py --check --json` exit `{ux['exit_code']}`)**: `ok: {str(ux.get('ok', False)).lower()}` — `realtime_games_missing_pause` is **{rt_missing_pause} / {rt_games}** (all 15 legacy baseline games upgraded in Phase 4), `realtime_games_missing_legend` is **{rt_missing_legend}**, `non_games_missing_help` is **{ng_missing_help}**, and `non_games_missing_reset` is **{ng_missing_reset}**.")
    lines.append(f"3. **Media inventory & progressive tiers**: `{media['screenshots_png']}/{media['metadata_entries']}` cataloged apps have recorded PNG screenshots, `{media['demos_gif']}` animated GIFs, `{media['demos_mp4']}` `+faststart` H.264 MP4s, and `{media['tier_32']}`/`{media['tier_64']}`/`{media['tier_128']}` `{{32, 64, 128}}` progressive cabinet tiers.")
    lines.append(f"4. **VM & CHIP-8 archive inventory**: **{chip8_count}** manifest entries; this census does not run the archive verifier. Run `pkgs/id/apps/chip8/scripts/import_chip8_archive.py --verify` separately; `#35852`–`#35855` were recorded in the Dec 31 audit (see section 6); live state is not checked.")
    lines.append("5. **Android Gradle & `id-maven-mirror`**: Dec 31 audit reported that the `id-maven-mirror` Cloudflare Worker + R2 backup (`b25d6e67-4ec0-435d-824c-4ed2065b036b`) serves AGP/Kotlin/Gradle artifacts without Maven Central HTTP 429 rate-limits, unblocking Android `:launchpad:testDebugUnitTest` execution.")
    lines.append("6. **Shared Roc package conformance receipts**: Dec 31 audit recorded passing shared pure-Roc conformance; `roc_package_conformance.py record` runs on a clean committed checkout per `CONFORMANCE.md`.")
    lines.append("7. **Historical container environment notes**: Dec 31 audit used `pkgs/id-explorer/node_modules` for full Node test execution; `id-native-shell` remains gated on host `wayland-client.pc` headers on headless Linux containers.")
    lines.append("")

    # Section 8
    lines.append(f"## 8. Complete 1-by-1 App Source Matrix ({total} Apps)")
    lines.append("")
    lines.append("Columns: `#` · `ID` · `Type` · `Test Surface` · `Expects` · `Surface` · `Plats` · `Adapter` · `Hold` · `Line` · `Wants / Caps` · `Pkg Imports` · `Platform Wiring`")
    lines.append("")
    lines.append("_Note: `Wants / Caps` scans raw JSON cap/subscribe literals across `core/*.roc` and `game/*.roc`, so inline `expect` test fixtures (e.g., `bellhop-peak`'s negative test `\"nope\"`) appear alongside live `wants` declarations._")
    lines.append("")
    lines.append("| # | ID | Type | Test Surface | Expects | Surface | Plats | Adapter | Hold | Line | Wants / Caps | Pkg Imports | Platform Wiring |")
    lines.append("|---:|---|---|---|---:|---|---:|---|---|---|---|---|---|")

    for i, r in enumerate(rows, start=1):
        imports_str = ", ".join(r["imports"]) if r["imports"] else "-"
        lines.append(
            f"| {i} | `{r['id']}` | {r['type']} | {escape_cell(r['test_status'])} | {r['expect_count']} "
            f"| {escape_cell(r['default_surface'])} | {r['platforms_count']} | {escape_cell(r['adapter'])} "
            f"| {escape_cell(r['hold'])} | {escape_cell(r['line'])} | {escape_cell(r['wants'])} "
            f"| {escape_cell(imports_str)} | {escape_cell(r['features'])} |"
        )

    lines.append("")
    return "\n".join(lines)


def generate_markdown() -> Tuple[str, int, Dict[str, Any]]:
    touch = load_live_touch_adapters()
    commands_ids = load_commands_mjs_ids()
    hold_map = load_hold_map()
    player_sets = load_player_sets()
    static_caps = load_static_caps_check()
    catalog = load_catalog_breakdown()
    ux = load_ux_conformance()
    media = load_media_inventory()
    chip8_count = load_chip8_count()
    features = check_platform_feature_files()
    rows = collect_app_rows(touch, commands_ids, hold_map, player_sets)
    md = render_markdown(
        rows,
        touch,
        commands_ids,
        static_caps,
        catalog,
        ux,
        media,
        chip8_count,
        features,
    )
    return md, len(rows), static_caps


def main(argv: Sequence[str]) -> int:
    opts = parse_args(argv)
    if opts.show_help:
        print(usage())
        return 0

    try:
        md, app_count, static_caps = generate_markdown()
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    if opts.mode == "check":
        if not opts.out_path.is_file():
            print(
                f"DRIFT: {opts.out_path} does not exist. Run with --write to generate it.",
                file=sys.stderr,
            )
            return 1
        existing = opts.out_path.read_text(encoding="utf-8")
        if existing != md:
            print(
                f"DRIFT: {opts.out_path} is out of date. Run with --write to update it.",
                file=sys.stderr,
            )
            return 1
        print(
            f"OK: {opts.out_path} is up to date ({app_count} apps, "
            f"{static_caps['registered_count']} registered caps, "
            f"{static_caps['unregistered_count']} unregistered)."
        )
        return 0

    opts.out_path.parent.mkdir(parents=True, exist_ok=True)
    opts.out_path.write_text(md, encoding="utf-8")
    print(
        f"OK: wrote {opts.out_path} ({app_count} apps, "
        f"{static_caps['registered_count']} registered caps, "
        f"{static_caps['unregistered_count']} unregistered)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
