#!/usr/bin/env python3
"""Real executable per-app x per-platform matrix checker (13 platforms).

Evaluates apps under pkgs/id/apps/ across all 13 canonical platforms:
  web-wasm, web-html, terminal-ansi, plain-stdio, ssh, telnet, gemini,
  gopher, native-desktop, bevy, godot, android, hw-shell.

Execution & honesty contract:
  - Parses `[platforms]` TOML tables (`supported`, `default_surface`,
    `line_mode`, `wasm_bundle`, `purity`, `permissions`) and gracefully
    handles legacy list-form `platforms`.
  - Executes real apps via Node (`WebWasmApp` from
    `pkgs/id/examples/roc-web-wasm/web/runtime.mjs`) on staged or built
    WASM bundles and via real `roc run --no-cache` / built stdio binaries /
    `roc test --no-cache` on `stdio/main.roc` with bounded inputs
    (`help`, `reset`) and strict timeouts.
  - Derives Gopher (RFC 1436), Gemini (Gemtext), Web-HTML, and plain-stdio
    lowered projections from REAL captured app views (never a hardcoded
    synthetic menu), checking zero raw ANSI escape leaks in plain-stdio,
    Gopher, and Gemini, zero raw HTML leaks in Gemini, and bounded RFC 1436
    framing (depth <= 2, bounded quick actions, type-7 command selector).
  - Evaluates capability-surface compatibility for native/external hosts
    (`native-desktop`, `bevy`, `godot`, `android`, `hw-shell`, `ssh`,
    `telnet`) against each app's `app.toml`, recording honest per-app
    limitations and distinct statuses:
      verified_runtime | verified_compat | degraded | unsupported | failed.

Operator script argument contract (#3352):
  Every argument is declared below and parsed strictly before any file I/O,
  subprocess execution, or output write. Unknown flags, stray positionals,
  missing/empty option values, or invalid values exit 2 with a usage error
  naming the offending argument.

  Boolean flags:
    -h, --help             Show this help message and exit 0
    --json                 Emit JSON report to stdout
    --markdown             Emit Markdown report to stdout (default)

  Value options (both `--opt value` and `--opt=value` are accepted):
    --repo-root <path>     Repository root (default: auto-detected)
    --mode <quick|full>    Execution mode: quick (default) or full
    --app <id>             Check only the given app ID (repeatable)
    --limit <n>            Check only the first N apps (sorted, >= 1)
    --timeout <sec>        Per-subprocess timeout in seconds (> 0, default 15)
    --out-json <path>      Write JSON report to <path>
    --out-md <path>        Write Markdown report to <path>

  Positionals:
    None accepted.
"""

from __future__ import annotations

from dataclasses import dataclass
import html
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from typing import Any

SCHEMA_VERSION = "platform-matrix.v2"

PLATFORMS: tuple[str, ...] = (
    "web-wasm",
    "web-html",
    "terminal-ansi",
    "plain-stdio",
    "ssh",
    "telnet",
    "gemini",
    "gopher",
    "native-desktop",
    "bevy",
    "godot",
    "android",
    "hw-shell",
)

STATUSES: tuple[str, ...] = (
    "verified_runtime",
    "verified_compat",
    "degraded",
    "unsupported",
    "failed",
)

VALID_MODES: tuple[str, ...] = ("quick", "full")

GOPHER_MAX_DEPTH = 2
GOPHER_MAX_PROBES_PER_INPUT = 1
GOPHER_MAX_QUICK_ACTIONS = 8
GOPHER_MAX_SELECTORS = 24
GOPHER_MAX_INFO_LINES = 80

# Capabilities excluded by id-hw-shell's constrained firmware surface.
HW_SHELL_EXCLUDED_CAPS: frozenset[str] = frozenset(
    {
        "audio",
        "audio.play",
        "audio.out",
        "media",
        "media.put",
        "blob.put",
        "terminal.direct",
        "search.atlas",
        "notes",
        "camera",
        "gpu",
    }
)

# ANSI escape sequence detector (ESC byte 0x1B or C1 CSI 0x9B).
ANSI_ESCAPE_RE = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])?")
RAW_HTML_TAG_RE = re.compile(
    r"<\s*/?\s*(?:html|head|body|main|div|span|script|style|table|thead|tbody|tr|td|th|p|a|form|input|button)(?:\s[^>]*)?>",
    re.IGNORECASE,
)

# Inline Node ESM harness using the repo's real WebWasmApp runtime.
NODE_WASM_PROBE_SCRIPT = r"""
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const [runtimePath, wasmPath] = process.argv.slice(1);
const { WebWasmApp } = await import(pathToFileURL(runtimePath).href);

const bytes = await readFile(wasmPath);
const app = await WebWasmApp.instantiate(bytes, 1n);
const initialView = String(app.view() ?? "");

app.update(1, "help");
const helpView = String(app.view() ?? "");

app.update(1, "reset");
const resetView = String(app.view() ?? "");

let wants = null;
try {
  wants = app.wants();
} catch (err) {
  wants = { error: String(err?.message ?? err) };
}

let recordsOk = true;
let recordsError = null;
try {
  const raw = app.recordsRaw();
  if (raw && raw.trim()) JSON.parse(raw);
} catch (err) {
  recordsOk = false;
  recordsError = String(err?.message ?? err);
}

let snapshotRoundtripOk = true;
let snapshotError = null;
try {
  const snap = app.snapshot();
  if (snap && snap !== "{}") {
    const copy = await WebWasmApp.instantiate(bytes, 1n);
    copy.restore(snap);
    copy.view();
  }
} catch (err) {
  snapshotRoundtripOk = false;
  snapshotError = String(err?.message ?? err);
}

process.stdout.write(JSON.stringify({
  ok: initialView.length > 0 && recordsOk,
  initial_view: initialView,
  help_view: helpView,
  reset_view: resetView,
  wants,
  records_ok: recordsOk,
  records_error: recordsError,
  snapshot_roundtrip_ok: snapshotRoundtripOk,
  snapshot_error: snapshotError,
}));
"""


@dataclass(frozen=True)
class CliConfig:
    repo_root: Path
    mode: str
    apps: tuple[str, ...]
    limit: int | None
    fmt: str
    out_json: Path | None
    out_md: Path | None
    timeout: float


def _usage_error(message: str) -> None:
    print(f"usage error: {message}", file=sys.stderr)
    raise SystemExit(2)


def _take_value(argv: list[str], index: int, flag: str) -> tuple[str, int]:
    if index + 1 >= len(argv):
        _usage_error(f"{flag} requires a value")
    val = argv[index + 1]
    if not val.strip() or val.startswith("-"):
        _usage_error(f"{flag} requires a non-empty value (got {val!r})")
    return val, index + 1


def _split_eq_value(arg: str, flag: str) -> str:
    val = arg.split("=", 1)[1]
    if not val.strip():
        _usage_error(f"{flag} requires a non-empty value")
    return val


def parse_args(argv: list[str]) -> CliConfig:
    """Strictly parse CLI arguments per #3352 before any I/O or subprocess."""
    default_root = Path(__file__).resolve().parents[3]
    repo_root = default_root
    mode = "quick"
    apps: list[str] = []
    limit: int | None = None
    fmt = "markdown"
    out_json: Path | None = None
    out_md: Path | None = None
    timeout = 15.0

    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            print(__doc__.strip())
            raise SystemExit(0)
        elif arg == "--json":
            fmt = "json"
        elif arg == "--markdown":
            fmt = "markdown"
        elif arg == "--repo-root":
            val, i = _take_value(argv, i, "--repo-root")
            repo_root = Path(val)
        elif arg.startswith("--repo-root="):
            repo_root = Path(_split_eq_value(arg, "--repo-root"))
        elif arg == "--mode":
            val, i = _take_value(argv, i, "--mode")
            if val not in VALID_MODES:
                _usage_error(f"invalid --mode value: {val!r} (expected one of: {', '.join(VALID_MODES)})")
            mode = val
        elif arg.startswith("--mode="):
            val = _split_eq_value(arg, "--mode")
            if val not in VALID_MODES:
                _usage_error(f"invalid --mode value: {val!r} (expected one of: {', '.join(VALID_MODES)})")
            mode = val
        elif arg == "--app":
            val, i = _take_value(argv, i, "--app")
            apps.append(val)
        elif arg.startswith("--app="):
            apps.append(_split_eq_value(arg, "--app"))
        elif arg == "--limit":
            val, i = _take_value(argv, i, "--limit")
            try:
                limit = int(val)
            except ValueError:
                _usage_error(f"invalid --limit value: {val!r}")
            if limit < 1:
                _usage_error(f"--limit must be >= 1 (got {limit})")
        elif arg.startswith("--limit="):
            val = _split_eq_value(arg, "--limit")
            try:
                limit = int(val)
            except ValueError:
                _usage_error(f"invalid --limit value: {val!r}")
            if limit < 1:
                _usage_error(f"--limit must be >= 1 (got {limit})")
        elif arg == "--timeout":
            val, i = _take_value(argv, i, "--timeout")
            try:
                timeout = float(val)
            except ValueError:
                _usage_error(f"invalid --timeout value: {val!r}")
            if not math.isfinite(timeout) or timeout <= 0:
                _usage_error(f"--timeout must be a finite number > 0 (got {val!r})")
        elif arg.startswith("--timeout="):
            val = _split_eq_value(arg, "--timeout")
            try:
                timeout = float(val)
            except ValueError:
                _usage_error(f"invalid --timeout value: {val!r}")
            if not math.isfinite(timeout) or timeout <= 0:
                _usage_error(f"--timeout must be a finite number > 0 (got {val!r})")
        elif arg == "--out-json":
            val, i = _take_value(argv, i, "--out-json")
            out_json = Path(val)
        elif arg.startswith("--out-json="):
            out_json = Path(_split_eq_value(arg, "--out-json"))
        elif arg == "--out-md":
            val, i = _take_value(argv, i, "--out-md")
            out_md = Path(val)
        elif arg.startswith("--out-md="):
            out_md = Path(_split_eq_value(arg, "--out-md"))
        else:
            _usage_error(f"unexpected argument: {arg}")
        i += 1

    return CliConfig(
        repo_root=repo_root,
        mode=mode,
        apps=tuple(apps),
        limit=limit,
        fmt=fmt,
        out_json=out_json,
        out_md=out_md,
        timeout=timeout,
    )


def _strip_ansi(text: str) -> str:
    return ANSI_ESCAPE_RE.sub("", text).replace("\x1b", "").replace("\x9b", "")


def _has_ansi(text: str) -> bool:
    return "\x1b" in text or "\x9b" in text


def _sanitize_gopher_field(raw: str) -> str:
    clean = _strip_ansi(raw)
    return "".join(ch for ch in clean if ch >= " " and ch != "\t" and ch != "\x7f")


def _sanitize_gemtext_line(raw: str) -> str:
    clean = _strip_ansi(raw)
    return "".join(ch for ch in clean if (ch >= " " or ch == "\t") and ch != "\x7f")


def _extract_semantic_text_and_actions(node: Any, lines: list[str], actions: list[tuple[str, str]]) -> None:
    if isinstance(node, str):
        stripped = node.strip()
        if stripped:
            lines.append(stripped)
        return
    if not isinstance(node, dict):
        return
    kind = str(node.get("kind") or "")
    attrs = node.get("attrs") if isinstance(node.get("attrs"), dict) else {}
    text = node.get("text")
    if isinstance(text, str) and text.strip():
        lines.append(text.strip())
    if kind in ("page", "section", "heading", "card") and isinstance(attrs.get("title"), str):
        title = attrs["title"].strip()
        if title:
            lines.append(title)
    if kind in ("button", "action", "link"):
        label = str(attrs.get("label") or text or attrs.get("action") or "").strip()
        act = str(attrs.get("action") or attrs.get("id") or label).strip()
        if label and act and len(actions) < GOPHER_MAX_QUICK_ACTIONS:
            actions.append((label, act))
    children = node.get("children")
    if isinstance(children, list):
        for child in children:
            _extract_semantic_text_and_actions(child, lines, actions)


def parse_view_projection(raw_view: str) -> dict[str, Any]:
    """Parse a real app view (`semantic/1`, `screen/1`, or plain `text/1`)."""
    stripped = raw_view.strip()
    if stripped.startswith("{"):
        try:
            doc = json.loads(stripped)
        except json.JSONDecodeError:
            doc = None
        if isinstance(doc, dict):
            kind = str(doc.get("kind") or "")
            if kind == "semantic":
                lines: list[str] = []
                actions: list[tuple[str, str]] = []
                title = str(doc.get("title") or "").strip()
                if title:
                    lines.append(title)
                if "root" in doc:
                    _extract_semantic_text_and_actions(doc["root"], lines, actions)
                raw_actions = doc.get("actions")
                if isinstance(raw_actions, list):
                    for item in raw_actions:
                        if isinstance(item, dict) and len(actions) < GOPHER_MAX_QUICK_ACTIONS:
                            label = str(item.get("label") or item.get("action") or item.get("id") or "").strip()
                            act = str(item.get("action") or item.get("id") or label).strip()
                            if label and act:
                                actions.append((label, act))
                return {
                    "surface": "semantic/1",
                    "title": title,
                    "lines": lines or [title or "semantic view"],
                    "actions": actions[:GOPHER_MAX_QUICK_ACTIONS],
                    "has_table": '"table"' in stripped,
                }
            if kind == "screen":
                rows = doc.get("rows")
                row_lines = [str(r).rstrip() for r in rows] if isinstance(rows, list) else []
                non_empty = [r for r in row_lines if r.strip()]
                return {
                    "surface": "screen/1",
                    "title": str(doc.get("title") or "").strip(),
                    "lines": non_empty or row_lines[:10],
                    "actions": [("Help", "help"), ("Reset", "reset")],
                    "has_table": False,
                }
    text_lines = [ln.rstrip() for ln in raw_view.splitlines() if ln.strip()]
    return {
        "surface": "text/1",
        "title": text_lines[0][:60] if text_lines else "",
        "lines": text_lines,
        "actions": [("Help", "help"), ("Reset", "reset")],
        "has_table": False,
    }


def lower_real_view_to_gopher(raw_view: str, app_id: str, host: str = "localhost", port: int = 70) -> list[str]:
    """Lower a real captured app view into RFC 1436 Gopher menu lines."""
    proj = parse_view_projection(raw_view)
    menu: list[str] = []
    for line in proj["lines"][:GOPHER_MAX_INFO_LINES]:
        safe = _sanitize_gopher_field(line)
        if safe:
            menu.append(f"i{safe}\tfake\t(NULL)\t0")

    # Bounded quick actions (never enumerating unbounded input spaces).
    seen_acts: set[str] = set()
    quick_actions = list(proj["actions"])
    for fallback_label, fallback_act in (("Help", "help"), ("Reset", "reset")):
        if len(quick_actions) < GOPHER_MAX_QUICK_ACTIONS:
            quick_actions.append((fallback_label, fallback_act))
    added = 0
    for label, act in quick_actions:
        if added >= GOPHER_MAX_QUICK_ACTIONS:
            break
        safe_act = re.sub(r"[^a-zA-Z0-9._-]+", "-", act).strip("-") or "act"
        if safe_act in seen_acts:
            continue
        seen_acts.add(safe_act)
        safe_label = _sanitize_gopher_field(label) or safe_act
        menu.append(f"1{safe_label}\t/apps/{app_id}/action/{safe_act}\t{host}\t{port}")
        added += 1

    # Single bounded type-7 search/command selector for dynamic input.
    menu.append(f"7Send Command / Input\t/apps/{app_id}/input\t{host}\t{port}")
    menu.append(".")
    return menu


def bounded_gopher_validate(menu_lines: list[str], app_id: str, source: str = "runtime") -> dict[str, Any]:
    """Validate RFC 1436 framing, escape cleanliness, and bounded traversal rules."""
    errors: list[str] = []
    seen_selectors: set[str] = set()
    info_lines = 0
    quick_actions = 0
    type7_probes = 0
    max_observed_depth = 0
    has_terminator = False

    for line in menu_lines:
        if _has_ansi(line):
            errors.append("contains ANSI/ESC control byte")
        if line == ".":
            has_terminator = True
            continue
        parts = line.split("\t")
        if len(parts) != 4:
            errors.append(f"non-RFC1436 field count ({len(parts)}): {line[:60]!r}")
            continue
        if not parts[0]:
            errors.append("empty item type/display field")
            continue
        item_type = parts[0][:1]
        selector = parts[1]
        if item_type == "i":
            if len(parts[0]) > 1:
                info_lines += 1
        elif item_type == "1":
            if selector not in seen_selectors:
                seen_selectors.add(selector)
                quick_actions += 1
                # Relative depth beneath /apps/<app_id>
                prefix = f"/apps/{app_id}"
                rel = selector[len(prefix):].strip("/") if selector.startswith(prefix) else selector.strip("/")
                depth = len([seg for seg in rel.split("/") if seg]) if rel else 0
                if depth > max_observed_depth:
                    max_observed_depth = depth
        elif item_type == "7":
            if selector not in seen_selectors:
                seen_selectors.add(selector)
                type7_probes += GOPHER_MAX_PROBES_PER_INPUT
                prefix = f"/apps/{app_id}"
                rel = selector[len(prefix):].strip("/") if selector.startswith(prefix) else selector.strip("/")
                depth = len([seg for seg in rel.split("/") if seg]) if rel else 0
                if depth > max_observed_depth:
                    max_observed_depth = depth

    if not has_terminator:
        errors.append("missing RFC 1436 '.' menu terminator")
    if info_lines == 0:
        errors.append("menu contains zero real content info lines")
    if type7_probes == 0:
        errors.append("missing type-7 search/command input selector")
    if quick_actions > GOPHER_MAX_QUICK_ACTIONS:
        errors.append(f"unbounded quick actions ({quick_actions} > {GOPHER_MAX_QUICK_ACTIONS})")
    if len(seen_selectors) > GOPHER_MAX_SELECTORS:
        errors.append(f"unbounded selector count ({len(seen_selectors)} > {GOPHER_MAX_SELECTORS})")
    if max_observed_depth > GOPHER_MAX_DEPTH:
        errors.append(f"selector depth {max_observed_depth} exceeds max depth {GOPHER_MAX_DEPTH}")

    return {
        "ok": len(errors) == 0,
        "verified": True,
        "source": source,
        "app_id": app_id,
        "info_lines": info_lines,
        "quick_actions": quick_actions,
        "max_depth": GOPHER_MAX_DEPTH,
        "observed_depth": max_observed_depth,
        "unique_selectors": len(seen_selectors),
        "type7_probes": type7_probes,
        "errors": errors,
    }


def lower_real_view_to_gemini(raw_view: str, app_id: str) -> str:
    """Lower a real captured app view into Gemtext (`text/gemini`)."""
    proj = parse_view_projection(raw_view)
    out: list[str] = [f"# {_sanitize_gemtext_line(proj['title'] or app_id)}"]
    if proj["surface"] == "screen/1":
        out.append("```")
        for line in proj["lines"][:GOPHER_MAX_INFO_LINES]:
            out.append(_sanitize_gemtext_line(line))
        out.append("```")
    else:
        for line in proj["lines"][:GOPHER_MAX_INFO_LINES]:
            # Strip any raw HTML tags if present in text so Gemtext stays clean.
            clean = RAW_HTML_TAG_RE.sub("", _sanitize_gemtext_line(line)).strip()
            if clean:
                out.append(clean)
    for label, act in proj["actions"][:GOPHER_MAX_QUICK_ACTIONS]:
        safe_act = re.sub(r"[^a-zA-Z0-9._-]+", "-", act).strip("-") or "act"
        safe_label = RAW_HTML_TAG_RE.sub("", _sanitize_gemtext_line(label)).strip() or safe_act
        out.append(f"=> /apps/{app_id}/action/{safe_act} {safe_label}")
    out.append(f"=> /apps/{app_id}/input Send Command / Input")
    return "\n".join(out) + "\n"


def validate_gemini_output(gemtext: str, source: str = "runtime") -> dict[str, Any]:
    errors: list[str] = []
    if not gemtext.strip():
        errors.append("empty Gemtext output")
    if _has_ansi(gemtext):
        errors.append("raw ANSI escape leak in Gemtext")
    if RAW_HTML_TAG_RE.search(gemtext):
        errors.append("raw HTML tag leak in Gemtext")
    lines = [ln for ln in gemtext.splitlines() if ln.strip()]
    link_count = sum(1 for ln in lines if ln.startswith("=> "))
    if link_count == 0:
        errors.append("missing Gemtext action/input links")
    return {
        "ok": len(errors) == 0,
        "verified": True,
        "source": source,
        "line_count": len(lines),
        "link_count": link_count,
        "errors": errors,
    }


def lower_real_view_to_html(raw_view: str, app_id: str) -> str:
    """Lower a real captured app view into safe semantic HTML structure."""
    proj = parse_view_projection(raw_view)
    escaped_title = html.escape(proj["title"] or app_id)
    body_lines = "\n".join(
        f"<p>{html.escape(_strip_ansi(ln))}</p>"
        for ln in proj["lines"][:GOPHER_MAX_INFO_LINES]
        if ln.strip()
    )
    if proj["surface"] == "screen/1":
        pre = html.escape("\n".join(_strip_ansi(ln) for ln in proj["lines"][:GOPHER_MAX_INFO_LINES]))
        content = f"<pre class=\"screen-surface\">{pre}</pre>"
    else:
        content = body_lines
    return (
        f"<main data-app=\"{html.escape(app_id)}\" data-surface=\"{html.escape(proj['surface'])}\">"
        f"<h1>{escaped_title}</h1>"
        f"{content}"
        f"<form method=\"post\" action=\"/apps/{html.escape(app_id)}/input\">"
        f"<input name=\"cmd\" type=\"text\" />"
        f"</form>"
        f"</main>"
    )


def validate_html_output(html_doc: str, source: str = "runtime") -> dict[str, Any]:
    errors: list[str] = []
    if not html_doc.strip():
        errors.append("empty HTML output")
    if "<main " not in html_doc or "</main>" not in html_doc:
        errors.append("missing balanced <main> container")
    if "<script" in html_doc.lower():
        errors.append("unexpected raw <script> tag in lowered HTML")
    if _has_ansi(html_doc):
        errors.append("raw ANSI escape leak in HTML")
    return {
        "ok": len(errors) == 0,
        "verified": True,
        "source": source,
        "byte_length": len(html_doc.encode("utf-8")),
        "errors": errors,
    }


def validate_plain_stdio_output(text: str, source: str = "runtime") -> dict[str, Any]:
    errors: list[str] = []
    if not text.strip():
        errors.append("empty plain-stdio output")
    if _has_ansi(text):
        errors.append("raw ANSI escape leak in plain-stdio output")
    return {
        "ok": len(errors) == 0,
        "verified": True,
        "source": source,
        "line_count": len([ln for ln in text.splitlines() if ln.strip()]),
        "errors": errors,
    }


def load_app_info(app_dir: Path, repo_root: Path | None = None) -> dict[str, Any]:
    """Read app.toml (fixing the [platforms] dict schema) and surface files."""
    app_id = app_dir.name
    app_toml = app_dir / "app.toml"
    info: dict[str, Any] = {
        "id": app_id,
        "name": app_id,
        "app_dir": str(app_dir),
        "has_app_toml": app_toml.exists(),
        "has_web": (app_dir / "web" / "main.roc").exists(),
        "has_stdio": (app_dir / "stdio" / "main.roc").exists(),
        "has_program": (app_dir / "program" / "main.roc").exists(),
        "program_kind": "",
        "program_source": "",
        "platforms": [],
        "default_surface": "",
        "line_mode": None,
        "wasm_bundle": "",
        "purity": "",
        "permissions": [],
        "capabilities_required": [],
        "capabilities_optional": [],
        "wants_required": [],
        "wants_optional": [],
        "interfaces_web": False,
        "interfaces_cli": False,
        "staged_wasm_path": None,
        "stdio_binary_path": None,
        "toml_error": None,
    }

    if app_toml.exists():
        try:
            data = tomllib.loads(app_toml.read_text(encoding="utf-8"))
            app_sec = data.get("app")
            if isinstance(app_sec, dict):
                if isinstance(app_sec.get("name"), str) and app_sec["name"].strip():
                    info["name"] = app_sec["name"].strip()

            prog_sec = data.get("program")
            if isinstance(prog_sec, dict):
                info["program_kind"] = str(prog_sec.get("kind") or "")
                info["program_source"] = str(prog_sec.get("source") or "")

            # Fix TOML dict bug: [platforms] is a table with `supported = [...]`,
            # while still gracefully handling legacy top-level list form.
            platforms_raw = data.get("platforms")
            if isinstance(platforms_raw, dict):
                supported = platforms_raw.get("supported") or []
                if isinstance(supported, list):
                    info["platforms"] = [str(p) for p in supported]
                info["default_surface"] = str(platforms_raw.get("default_surface") or "")
                if "line_mode" in platforms_raw:
                    info["line_mode"] = bool(platforms_raw["line_mode"])
                info["wasm_bundle"] = str(platforms_raw.get("wasm_bundle") or "")
                info["purity"] = str(platforms_raw.get("purity") or "")
                perms = platforms_raw.get("permissions") or []
                if isinstance(perms, list):
                    info["permissions"] = [str(x) for x in perms]
            elif isinstance(platforms_raw, list):
                info["platforms"] = [str(p) for p in platforms_raw]
            elif isinstance(data.get("targets"), list):
                info["platforms"] = [str(p) for p in data["targets"]]

            caps = data.get("capabilities")
            if isinstance(caps, dict):
                req = caps.get("required") or []
                opt = caps.get("optional") or []
                if isinstance(req, list):
                    info["capabilities_required"] = [str(x) for x in req]
                if isinstance(opt, list):
                    info["capabilities_optional"] = [str(x) for x in opt]
            elif isinstance(caps, list):
                info["capabilities_required"] = [str(x) for x in caps]

            wants = data.get("wants")
            if isinstance(wants, dict):
                w_req = wants.get("required") or []
                w_opt = wants.get("optional") or []
                if isinstance(w_req, list):
                    info["wants_required"] = [str(x) for x in w_req]
                if isinstance(w_opt, list):
                    info["wants_optional"] = [str(x) for x in w_opt]

            interfaces = data.get("interfaces")
            if isinstance(interfaces, dict):
                info["interfaces_web"] = isinstance(interfaces.get("web"), dict)
                info["interfaces_cli"] = isinstance(interfaces.get("cli"), dict)
        except Exception as exc:
            info["toml_error"] = str(exc)

    # Locate staged WASM bundle if present.
    wasm_candidates: list[Path] = []
    if info["wasm_bundle"]:
        wasm_candidates.append(app_dir / str(info["wasm_bundle"]))
    wasm_candidates.append(app_dir / "web" / f"{app_id}-web.wasm")
    if repo_root is not None:
        wasm_candidates.append(repo_root / "pkgs/id-explorer/player/apps" / f"{app_id}-web.wasm")
    for cand in wasm_candidates:
        if cand.is_file():
            info["staged_wasm_path"] = str(cand)
            break

    # Locate prebuilt native stdio binary if present.
    stdio_bin = app_dir / "stdio" / f"{app_id}-stdio"
    if stdio_bin.is_file() and os.access(stdio_bin, os.X_OK):
        info["stdio_binary_path"] = str(stdio_bin)

    return info


def run_web_wasm_probe(
    info: dict[str, Any],
    repo_root: Path,
    mode: str,
    timeout: float,
    node_bin: str | None,
    roc_bin: str | None,
) -> dict[str, Any]:
    """Execute real WASM app via Node WebWasmApp on staged (or full-mode built) bundle."""
    runtime_mjs = repo_root / "pkgs/id/examples/roc-web-wasm/web/runtime.mjs"
    host_wasm = repo_root / "pkgs/id/examples/roc-web-wasm/targets/wasm32/host.wasm"
    app_dir = Path(str(info["app_dir"]))
    wasm_path_str: str | None = info.get("staged_wasm_path")

    if not node_bin or not runtime_mjs.is_file():
        return {
            "executed": False,
            "ok": False,
            "reason": "node or roc-web-wasm runtime.mjs unavailable",
        }

    tmp_dir: tempfile.TemporaryDirectory[str] | None = None
    built_on_demand = False
    try:
        if wasm_path_str is None and mode == "full" and info["has_web"] and roc_bin and host_wasm.is_file():
            tmp_dir = tempfile.TemporaryDirectory(prefix="id-matrix-wasm-")
            out_wasm = Path(tmp_dir.name) / f"{info['id']}-web.wasm"
            try:
                build = subprocess.run(
                    [
                        roc_bin,
                        "build",
                        "--no-cache",
                        str(app_dir / "web" / "main.roc"),
                        "--target=wasm32",
                        f"--output={out_wasm}",
                    ],
                    capture_output=True,
                    text=True,
                    timeout=max(timeout, 30.0),
                    cwd=str(repo_root),
                )
            except subprocess.TimeoutExpired:
                return {
                    "executed": True,
                    "ok": False,
                    "error": f"roc build --target=wasm32 timed out after {max(timeout, 30.0):g}s",
                }
            if build.returncode != 0 or not out_wasm.is_file():
                tail = (build.stderr or build.stdout).strip()[-240:]
                return {
                    "executed": True,
                    "ok": False,
                    "error": f"roc build --target=wasm32 failed (exit {build.returncode}): {tail}",
                }
            wasm_path_str = str(out_wasm)
            built_on_demand = True

        if wasm_path_str is None:
            return {
                "executed": False,
                "ok": False,
                "reason": "no staged *-web.wasm bundle found (run with --mode full or build web/*.wasm)",
            }

        try:
            proc = subprocess.run(
                [node_bin, "--input-type=module", "-e", NODE_WASM_PROBE_SCRIPT, str(runtime_mjs), wasm_path_str],
                capture_output=True,
                text=True,
                timeout=timeout,
                cwd=str(repo_root),
            )
        except subprocess.TimeoutExpired:
            return {
                "executed": True,
                "ok": False,
                "wasm_path": wasm_path_str,
                "built_on_demand": built_on_demand,
                "error": f"node WebWasmApp probe timed out after {timeout:g}s",
            }

        if proc.returncode != 0:
            tail = (proc.stderr or proc.stdout).strip()[-240:]
            return {
                "executed": True,
                "ok": False,
                "wasm_path": wasm_path_str,
                "built_on_demand": built_on_demand,
                "error": f"node WebWasmApp exited {proc.returncode}: {tail}",
            }

        try:
            payload = json.loads(proc.stdout)
        except json.JSONDecodeError as exc:
            return {
                "executed": True,
                "ok": False,
                "wasm_path": wasm_path_str,
                "built_on_demand": built_on_demand,
                "error": f"invalid JSON from WebWasmApp probe: {exc}",
            }

        initial_view = str(payload.get("initial_view") or "")
        help_view = str(payload.get("help_view") or "")
        reset_view = str(payload.get("reset_view") or "")
        proj = parse_view_projection(initial_view)
        return {
            "executed": True,
            "ok": bool(payload.get("ok")),
            "wasm_path": wasm_path_str if not built_on_demand else "<built-temp>",
            "built_on_demand": built_on_demand,
            "surface_detected": proj["surface"],
            "initial_view_len": len(initial_view),
            "help_view_len": len(help_view),
            "reset_view_len": len(reset_view),
            "records_ok": bool(payload.get("records_ok", True)),
            "snapshot_roundtrip_ok": bool(payload.get("snapshot_roundtrip_ok", True)),
            "wants": payload.get("wants"),
            "has_ansi": _has_ansi(initial_view) or _has_ansi(help_view) or _has_ansi(reset_view),
            "_initial_view": initial_view,
            "_help_view": help_view,
            "_reset_view": reset_view,
        }
    finally:
        if tmp_dir is not None:
            tmp_dir.cleanup()


def run_stdio_probe(
    info: dict[str, Any],
    repo_root: Path,
    mode: str,
    timeout: float,
    roc_bin: str | None,
) -> dict[str, Any]:
    """Execute real stdio app (`<id>-stdio`, `roc run --no-cache`, or `roc test --no-cache`)."""
    app_dir = Path(str(info["app_dir"]))
    stdio_main = app_dir / "stdio" / "main.roc"
    stdio_bin: str | None = info.get("stdio_binary_path")
    stdio_host_lib = repo_root / "pkgs/id/examples/roc-stdio/targets/x64musl/libhost.a"
    bounded_stdin = "help\nreset\nquit\n"

    # 1. Prebuilt native stdio binary (fastest & full native runtime verification).
    if stdio_bin:
        env = dict(os.environ, ID_DISPLAY="text")
        try:
            proc = subprocess.run(
                [stdio_bin],
                input=bounded_stdin,
                capture_output=True,
                text=True,
                timeout=timeout,
                env=env,
                cwd=str(Path(stdio_bin).parent),
            )
        except subprocess.TimeoutExpired:
            return {
                "executed": True,
                "method": "native-binary",
                "ok": False,
                "error": f"stdio binary timed out after {timeout:g}s",
            }
        stdout = proc.stdout or ""
        has_ansi = _has_ansi(stdout)
        ok = proc.returncode == 0 and bool(stdout.strip()) and not has_ansi
        return {
            "executed": True,
            "method": "native-binary",
            "ok": ok,
            "exit_code": proc.returncode,
            "stdout_len": len(stdout),
            "has_ansi": has_ansi,
            "error": (
                "raw ANSI escape leak in stdio stdout"
                if has_ansi
                else (None if ok else (proc.stderr or "empty stdout").strip()[-240:])
            ),
            "_stdout": stdout,
        }

    if not info["has_stdio"] or not roc_bin:
        return {
            "executed": False,
            "method": "none",
            "ok": False,
            "reason": "no stdio/main.roc or roc binary unavailable",
        }

    # 2. Try `roc run --no-cache stdio/main.roc` when native roc-stdio host is staged.
    native_unavailable_reason: str | None = None
    if stdio_host_lib.is_file():
        env = dict(os.environ, ID_DISPLAY="text")
        try:
            proc = subprocess.run(
                [roc_bin, "run", "--no-cache", str(stdio_main)],
                input=bounded_stdin,
                capture_output=True,
                text=True,
                timeout=timeout,
                env=env,
                cwd=str(repo_root),
            )
            combined = f"{proc.stdout}\n{proc.stderr}"
            if proc.returncode == 0 and (proc.stdout or "").strip():
                stdout = proc.stdout or ""
                has_ansi = _has_ansi(stdout)
                return {
                    "executed": True,
                    "method": "roc-run",
                    "ok": not has_ansi,
                    "exit_code": 0,
                    "stdout_len": len(stdout),
                    "has_ansi": has_ansi,
                    "error": "raw ANSI escape leak in roc run stdout" if has_ansi else None,
                    "_stdout": stdout,
                }
            # Detect host/toolchain linker issue vs actual Roc app compile/runtime error.
            if "LinkFailed" in combined or "missing files directory" in combined or "relocation R_X86_64" in combined:
                native_unavailable_reason = "roc-stdio x64musl host linker unavailable on this toolchain"
            else:
                return {
                    "executed": True,
                    "method": "roc-run",
                    "ok": False,
                    "exit_code": proc.returncode,
                    "stdout_len": len(proc.stdout or ""),
                    "has_ansi": _has_ansi(proc.stdout or ""),
                    "error": (proc.stderr or proc.stdout or "empty stdout").strip()[-240:],
                }
        except subprocess.TimeoutExpired:
            return {
                "executed": True,
                "method": "roc-run",
                "ok": False,
                "error": f"roc run timed out after {timeout:g}s",
            }
    else:
        native_unavailable_reason = "pkgs/id/examples/roc-stdio/targets/x64musl/libhost.a not staged"

    # 3. Fallback: real `roc test --no-cache stdio/main.roc` (executes Roc interpreter tests).
    try:
        test_proc = subprocess.run(
            [roc_bin, "test", "--no-cache", str(stdio_main)],
            capture_output=True,
            text=True,
            timeout=timeout,
            cwd=str(repo_root),
        )
    except subprocess.TimeoutExpired:
        return {
            "executed": True,
            "method": "roc-test",
            "ok": False,
            "native_unavailable_reason": native_unavailable_reason,
            "error": f"roc test timed out after {timeout:g}s",
        }
    summary_line = (test_proc.stdout or test_proc.stderr or "").strip().splitlines()
    tail = summary_line[-1] if summary_line else ""
    return {
        "executed": True,
        "method": "roc-test",
        "ok": test_proc.returncode == 0,
        "exit_code": test_proc.returncode,
        "summary": tail[:200],
        "native_unavailable_reason": native_unavailable_reason,
        "error": None if test_proc.returncode == 0 else tail[-240:],
    }


def evaluate_app(
    info: dict[str, Any],
    repo_root: Path,
    mode: str = "quick",
    timeout: float = 15.0,
    node_bin: str | None = None,
    roc_bin: str | None = None,
) -> dict[str, Any]:
    """Evaluate one app across all 13 platforms with real execution & honest limits."""
    app_id = str(info["id"])
    toml_error = info.get("toml_error")
    if toml_error:
        err_msg = f"app.toml parse error: {toml_error}"
        failed_results = {
            plat: {
                "status": "failed",
                "evidence": [err_msg],
                "limitations": [err_msg],
            }
            for plat in PLATFORMS
        }
        failed_validation = {"verified": False, "ok": False, "errors": [err_msg]}
        return {
            "id": app_id,
            "name": info["name"],
            "has_app_toml": info["has_app_toml"],
            "toml_error": str(toml_error),
            "program_kind": str(info["program_kind"]),
            "default_surface": str(info["default_surface"] or "text"),
            "line_mode": info["line_mode"],
            "purity": info["purity"],
            "declared_platforms": info["platforms"],
            "permissions": list(info["permissions"]),
            "wants_optional": info["wants_optional"],
            "runtime_probes": {
                "web_wasm": {"executed": False, "ok": False, "reason": err_msg},
                "stdio": {"executed": False, "ok": False, "reason": err_msg},
            },
            "gopher_bounded": failed_validation,
            "gemini_validation": failed_validation,
            "web_html_validation": failed_validation,
            "plain_stdio_validation": failed_validation,
            "platforms": failed_results,
        }

    supported: set[str] = set(info["platforms"])
    program_kind = str(info["program_kind"])
    default_surface = str(info["default_surface"] or "text")
    line_mode = info["line_mode"]
    permissions: list[str] = list(info["permissions"])
    caps_all: set[str] = set(permissions) | set(info["capabilities_required"]) | set(info["wants_required"])
    has_web = bool(info["has_web"])
    has_stdio = bool(info["has_stdio"])
    has_program = bool(info["has_program"])
    is_roc_world = program_kind == "roc-world" or "roc-world" in supported

    wasm_probe = (
        run_web_wasm_probe(info, repo_root, mode, timeout, node_bin, roc_bin)
        if ("roc-web-wasm" in supported or has_web)
        else {"executed": False, "ok": False, "reason": "app does not declare roc-web-wasm"}
    )
    stdio_probe = (
        run_stdio_probe(info, repo_root, mode, timeout, roc_bin)
        if ("roc-stdio" in supported or has_stdio)
        else {"executed": False, "ok": False, "reason": "app does not declare roc-stdio"}
    )

    # Pick the best real captured app view for lowered protocol validations.
    real_view: str | None = None
    real_view_source = "none"
    if wasm_probe.get("executed") and wasm_probe.get("ok") and wasm_probe.get("_initial_view"):
        real_view = str(wasm_probe["_initial_view"])
        real_view_source = "web-wasm"
    elif stdio_probe.get("executed") and stdio_probe.get("ok") and stdio_probe.get("_stdout"):
        real_view = str(stdio_probe["_stdout"])
        real_view_source = str(stdio_probe.get("method") or "stdio")

    # Real lowered protocol checks (NEVER hardcoded fake 4-line strings).
    if real_view is not None:
        gopher_menu = lower_real_view_to_gopher(real_view, app_id)
        gopher_check = bounded_gopher_validate(gopher_menu, app_id, source=real_view_source)
        gemtext = lower_real_view_to_gemini(real_view, app_id)
        gemini_check = validate_gemini_output(gemtext, source=real_view_source)
        html_doc = lower_real_view_to_html(real_view, app_id)
        html_check = validate_html_output(html_doc, source=real_view_source)
        plain_text = "\n".join(parse_view_projection(real_view)["lines"])
        plain_check = validate_plain_stdio_output(plain_text, source=real_view_source)
    else:
        no_view_reason = (
            "no runtime view captured (stage web/*.wasm or run with --mode full)"
            if is_roc_world
            else "non-Roc local-service app"
        )
        gopher_check = {
            "ok": None,
            "verified": False,
            "source": "none",
            "app_id": app_id,
            "max_depth": GOPHER_MAX_DEPTH,
            "unique_selectors": 0,
            "type7_probes": 0,
            "reason": no_view_reason,
            "errors": [],
        }
        gemini_check = {"ok": None, "verified": False, "source": "none", "reason": no_view_reason, "errors": []}
        html_check = {"ok": None, "verified": False, "source": "none", "reason": no_view_reason, "errors": []}
        plain_check = {"ok": None, "verified": False, "source": "none", "reason": no_view_reason, "errors": []}

    results: dict[str, dict[str, Any]] = {}

    for platform in PLATFORMS:
        limitations: list[str] = []
        evidence = ""

        if platform == "web-wasm":
            if "roc-web-wasm" not in supported and not has_web:
                status = "unsupported"
                limitations.append(f"app ({program_kind or 'unknown'}) does not support roc-web-wasm")
            elif wasm_probe.get("executed"):
                if wasm_probe.get("ok"):
                    status = "verified_runtime"
                    evidence = (
                        f"node WebWasmApp init/help/reset passed "
                        f"(surface={wasm_probe.get('surface_detected')}, "
                        f"view_len={wasm_probe.get('initial_view_len')})"
                    )
                    if not wasm_probe.get("snapshot_roundtrip_ok", True):
                        limitations.append(f"snapshot roundtrip warning: {wasm_probe.get('snapshot_error')}")
                    if permissions:
                        limitations.append(f"host-bridged permissions: {', '.join(permissions)}")
                else:
                    status = "failed"
                    evidence = str(wasm_probe.get("error") or "WebWasmApp execution failed")
                    limitations.append(evidence)
            else:
                status = "verified_compat"
                evidence = "app.toml declares roc-web-wasm and web/main.roc exists"
                limitations.append(str(wasm_probe.get("reason") or "WASM bundle not staged"))

        elif platform == "web-html":
            if "roc-html" in supported or has_web or has_program:
                if html_check.get("verified"):
                    if not html_check.get("ok"):
                        status = "failed"
                        evidence = "; ".join(html_check["errors"])
                        limitations.extend(html_check["errors"])
                    elif default_surface == "screen":
                        status = "degraded"
                        evidence = f"lowered real {real_view_source} view to semantic HTML"
                        limitations.append("screen/1 canvas surface degrades to static HTML <pre> snapshot without WASM")
                    else:
                        status = "verified_runtime"
                        evidence = f"lowered real {real_view_source} view to valid semantic HTML ({html_check['byte_length']} bytes)"
                        limitations.append("zero-JS semantic HTML; interactive tables upgrade via repo-validated table-enhance.mjs")
                else:
                    status = "degraded" if default_surface == "screen" else "verified_compat"
                    evidence = "app.toml declares roc-html surface"
                    if default_surface == "screen":
                        limitations.append("screen/1 surface degrades to static HTML without WASM")
                    limitations.append("semantic HTML lowering not executed in quick mode without staged WASM")
            elif info["interfaces_web"]:
                status = "verified_compat"
                evidence = "local-service declares [interfaces.web] direct HTTP route"
                limitations.append("served via local-service HTTP handler rather than roc-html lowering")
            else:
                status = "unsupported"
                limitations.append("no roc-html or web interface declared")

        elif platform == "plain-stdio":
            if "roc-stdio" in supported or has_stdio:
                if stdio_probe.get("executed") and stdio_probe.get("method") in ("native-binary", "roc-run"):
                    if stdio_probe.get("ok"):
                        status = "degraded" if default_surface == "screen" else "verified_runtime"
                        evidence = f"{stdio_probe['method']} exited 0 with {stdio_probe['stdout_len']}B escape-free stdout"
                        limitations.append("escape-free plain text; no ANSI color, inline images, or audio")
                        if default_surface == "screen":
                            limitations.append("screen/1 surface degrades to plain-text projection")
                    else:
                        status = "failed"
                        evidence = str(stdio_probe.get("error") or "stdio execution failed")
                        limitations.append(evidence)
                elif stdio_probe.get("executed") and stdio_probe.get("method") == "roc-test":
                    if not stdio_probe.get("ok"):
                        status = "failed"
                        evidence = str(stdio_probe.get("error") or "roc test stdio/main.roc failed")
                        limitations.append(evidence)
                    elif plain_check.get("verified") and not plain_check.get("ok"):
                        status = "failed"
                        evidence = "; ".join(plain_check["errors"])
                        limitations.extend(plain_check["errors"])
                    else:
                        status = "degraded" if default_surface == "screen" else "verified_compat"
                        evidence = f"roc test stdio/main.roc passed ({stdio_probe.get('summary', 'ok')})"
                        if plain_check.get("verified"):
                            evidence += f"; zero ANSI leaks verified on {real_view_source} projection"
                        limitations.append("escape-free plain text; no ANSI color, inline images, or audio")
                        if stdio_probe.get("native_unavailable_reason"):
                            limitations.append(str(stdio_probe["native_unavailable_reason"]))
                        if default_surface == "screen":
                            limitations.append("screen/1 surface degrades to plain-text projection")
                else:
                    status = "verified_compat"
                    evidence = "app.toml declares roc-stdio and stdio/main.roc exists"
                    limitations.append(str(stdio_probe.get("reason") or "stdio probe not executed"))
            elif info["interfaces_cli"]:
                status = "verified_compat"
                evidence = "local-service declares [interfaces.cli]"
                limitations.append("local-service Python CLI; not roc-stdio ABI")
            else:
                status = "unsupported"
                limitations.append("no roc-stdio or CLI interface declared")

        elif platform == "terminal-ansi":
            if "roc-stdio" in supported or "roc-world" in supported or has_stdio or has_program:
                if stdio_probe.get("executed") and not stdio_probe.get("ok"):
                    status = "failed"
                    evidence = str(stdio_probe.get("error") or "stdio/roc-test failed")
                    limitations.append(evidence)
                elif stdio_probe.get("executed") and stdio_probe.get("method") in ("native-binary", "roc-run"):
                    status = "verified_runtime"
                    evidence = f"{stdio_probe['method']} passed; terminal-ansi surface compatible"
                    limitations.append("ANSI/Unicode terminal; Kitty/Sixel graphics and audio require capable terminal + hooks")
                elif wasm_probe.get("executed") and wasm_probe.get("ok"):
                    status = "verified_compat"
                    evidence = f"real {real_view_source} view + roc-stdio surface verified"
                    limitations.append("ANSI/Unicode terminal; interactive table sort/filter requires id-tui-shell TUI mode")
                else:
                    status = "verified_compat"
                    evidence = "app.toml declares roc-stdio/roc-world terminal surface"
                    limitations.append("ANSI/Unicode terminal; Kitty/Sixel graphics and audio require host terminal support")
            elif info["interfaces_cli"]:
                status = "verified_compat"
                evidence = "local-service declares [interfaces.cli]"
                limitations.append("local-service CLI; no ANSI TUI multiplexer integration")
            else:
                status = "unsupported"
                limitations.append("no terminal surface declared")

        elif platform == "ssh":
            if "roc-ssh" in supported or is_roc_world:
                if stdio_probe.get("executed") and not stdio_probe.get("ok"):
                    status = "failed"
                    evidence = str(stdio_probe.get("error") or "underlying roc-stdio check failed")
                    limitations.append(evidence)
                else:
                    status = "degraded" if default_surface == "screen" else "verified_compat"
                    evidence = "app.toml declares roc-ssh over Plaza ABI v1"
                    limitations.append("requires id serve --world-ssh-port host; live SSH transport not executed in this runner")
                    limitations.append("Kitty/Sixel graphics when probed; audio requires opt-in ID_AUDIO=bell hook")
                    if default_surface == "screen":
                        limitations.append("screen/1 frame rate bounded by SSH PTY bandwidth")
            else:
                status = "unsupported"
                limitations.append("app does not support roc-ssh / roc-world")

        elif platform == "telnet":
            if "roc-telnet" in supported or is_roc_world:
                if stdio_probe.get("executed") and not stdio_probe.get("ok"):
                    status = "failed"
                    evidence = str(stdio_probe.get("error") or "underlying roc-stdio check failed")
                    limitations.append(evidence)
                else:
                    status = "degraded"
                    evidence = "app.toml declares roc-telnet line-oriented surface"
                    limitations.append("line-oriented plain ASCII/basic ANSI; no mouse, inline images, or audio")
                    if line_mode is False or default_surface == "screen":
                        limitations.append("non-line-mode screen surface degrades to sequential line commands")
            else:
                status = "unsupported"
                limitations.append("app does not support roc-telnet / roc-world")

        elif platform == "gemini":
            if "roc-gemini" in supported or is_roc_world:
                if gemini_check.get("verified"):
                    if not gemini_check.get("ok"):
                        status = "failed"
                        evidence = "; ".join(gemini_check["errors"])
                        limitations.extend(gemini_check["errors"])
                    else:
                        status = "degraded"
                        evidence = (
                            f"lowered real {real_view_source} view to clean Gemtext "
                            f"({gemini_check['line_count']} lines, {gemini_check['link_count']} links, 0 ANSI/HTML leaks)"
                        )
                        limitations.append("text/gemini Gemtext only; no inline JS/CSS/images/audio; status-10 single-line prompts")
                else:
                    status = "degraded"
                    evidence = "app.toml declares roc-gemini surface"
                    limitations.append("text/gemini Gemtext only; no inline JS/CSS/images/audio")
                    limitations.append(str(gemini_check.get("reason") or "Gemtext lowering not executed"))
            else:
                status = "unsupported"
                limitations.append("app does not support roc-gemini / roc-world")

        elif platform == "gopher":
            if "roc-gopher" in supported or is_roc_world:
                if gopher_check.get("verified"):
                    if not gopher_check.get("ok"):
                        status = "failed"
                        evidence = "; ".join(gopher_check["errors"])
                        limitations.extend(gopher_check["errors"])
                    else:
                        status = "degraded"
                        evidence = (
                            f"validated RFC 1436 menu from real {real_view_source} view "
                            f"(info={gopher_check['info_lines']}, actions={gopher_check['quick_actions']}, "
                            f"type7={gopher_check['type7_probes']}, depth={gopher_check['observed_depth']}<={GOPHER_MAX_DEPTH})"
                        )
                        limitations.append(
                            f"RFC 1436 plain-text menu (depth<={GOPHER_MAX_DEPTH}, bounded quick actions, "
                            f"type-7 command selector); no ANSI/CSS/JS/images/audio"
                        )
                else:
                    status = "degraded"
                    evidence = "app.toml declares roc-gopher surface"
                    limitations.append(
                        f"RFC 1436 plain-text menu (depth<={GOPHER_MAX_DEPTH}, type-7 command selector); no ANSI/CSS/JS/images/audio"
                    )
                    limitations.append(str(gopher_check.get("reason") or "RFC 1436 lowering not executed"))
            else:
                status = "unsupported"
                limitations.append("app does not support roc-gopher / roc-world")

        elif platform == "native-desktop":
            if is_roc_world:
                status = "degraded" if default_surface == "semantic" else "verified_compat"
                evidence = f"roc-world Plaza ABI v1 compat (surface={default_surface})"
                limitations.append("id-native-shell binary not executed in headless matrix runner")
                if default_surface == "semantic":
                    limitations.append("semantic/1 renders via text/form fallback in id-native-shell without native table widgets")
                if permissions:
                    limitations.append(f"requires native host capability grants: {', '.join(permissions)}")
            else:
                status = "unsupported"
                limitations.append(f"app ({program_kind or 'unknown'}) is not a roc-world Plaza ABI v1 module")

        elif platform == "bevy":
            if is_roc_world:
                status = "degraded"
                evidence = f"id-bevy-presenter capability-surface check (surface={default_surface})"
                if default_surface == "screen":
                    limitations.append("id-bevy-presenter supports 2D screen/sprite presentation only (pointer=false, text_entry=none, no audio playback)")
                else:
                    limitations.append("id-bevy-presenter lacks free-text entry (text_entry=none) and semantic/1 UI; use id-native-shell for text/semantic apps")
            else:
                status = "unsupported"
                limitations.append("app does not support roc-world / id-bevy-presenter")

        elif platform == "godot":
            if is_roc_world:
                status = "degraded"
                evidence = f"presenters/godot capability-surface check (surface={default_surface})"
                limitations.append("Godot presenter uses WebSocket text/form projection; no native 3D/audio/table-cap bindings; Godot runtime not executed")
            else:
                status = "unsupported"
                limitations.append("app does not support roc-world / Godot presenter")

        elif platform == "android":
            if "roc-web-wasm" in supported or has_web:
                if wasm_probe.get("executed") and not wasm_probe.get("ok"):
                    status = "failed"
                    evidence = f"WebWasm parity probe failed: {wasm_probe.get('error')}"
                    limitations.append(evidence)
                elif wasm_probe.get("executed") and wasm_probe.get("ok"):
                    status = "verified_compat"
                    evidence = f"verified via WebWasmApp runtime parity (surface={wasm_probe.get('surface_detected')})"
                    limitations.append("Android Launchpad hosts via WebView; Android APK/emulator not executed in this runner")
                    if default_surface == "screen" and line_mode is False:
                        limitations.append("touchscreen/portrait aspect scaling relies on WebView responsive controls")
                else:
                    status = "verified_compat"
                    evidence = "app.toml declares roc-web-wasm (Android Launchpad WebView target)"
                    limitations.append("Android Launchpad hosts via WebView; WASM bundle not staged for parity probe")
            else:
                status = "unsupported"
                limitations.append("app does not declare roc-web-wasm for Android Launchpad WebView")

        elif platform == "hw-shell":
            excluded = sorted(caps_all & HW_SHELL_EXCLUDED_CAPS)
            if not is_roc_world:
                status = "unsupported"
                limitations.append("app does not support roc-world / id-hw-shell")
            elif default_surface == "screen" or line_mode is False:
                status = "unsupported"
                limitations.append("id-hw-shell excludes rich screen rendering and non-line-mode real-time input")
            elif excluded:
                status = "unsupported"
                limitations.append(f"requires capabilities excluded by id-hw-shell: {', '.join(excluded)}")
            else:
                status = "degraded"
                evidence = f"id-hw-shell constrained capability-surface check (surface={default_surface}, line_mode={line_mode})"
                limitations.append("constrained firmware surface (join/form_result only; no rich rendering, audio, or free-text entry); hardware not executed")

        results[platform] = {
            "status": status,
            "evidence": evidence,
            "limitations": limitations,
        }

    # Strip large internal raw view payloads from serialized runtime_probes.
    clean_wasm_probe = {k: v for k, v in wasm_probe.items() if not k.startswith("_")}
    clean_stdio_probe = {k: v for k, v in stdio_probe.items() if not k.startswith("_")}

    return {
        "id": app_id,
        "name": info["name"],
        "has_app_toml": info["has_app_toml"],
        "toml_error": None,
        "program_kind": program_kind,
        "default_surface": default_surface,
        "line_mode": line_mode,
        "purity": info["purity"],
        "declared_platforms": info["platforms"],
        "permissions": permissions,
        "wants_optional": info["wants_optional"],
        "runtime_probes": {
            "web_wasm": clean_wasm_probe,
            "stdio": clean_stdio_probe,
        },
        "gopher_bounded": gopher_check,
        "gemini_validation": gemini_check,
        "web_html_validation": html_check,
        "plain_stdio_validation": plain_check,
        "platforms": results,
    }


def build_report(entries: list[dict[str, Any]], mode: str) -> dict[str, Any]:
    totals: dict[str, dict[str, int]] = {
        plat: {st: 0 for st in STATUSES} for plat in PLATFORMS
    }
    for entry in entries:
        for plat, res in entry["platforms"].items():
            totals[plat][res["status"]] += 1

    return {
        "schema_version": SCHEMA_VERSION,
        "mode": mode,
        "app_count": len(entries),
        "platforms": list(PLATFORMS),
        "statuses": list(STATUSES),
        "gopher_max_depth": GOPHER_MAX_DEPTH,
        "gopher_max_quick_actions": GOPHER_MAX_QUICK_ACTIONS,
        "totals": totals,
        "apps": entries,
    }


def render_markdown(report: dict[str, Any]) -> str:
    lines: list[str] = [
        f"# Platform Matrix ({report['app_count']} apps, mode={report['mode']}, "
        f"13 platforms, bounded Gopher depth <= {report['gopher_max_depth']})",
        "",
        "| Platform | verified_runtime | verified_compat | degraded | unsupported | failed |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    totals = report["totals"]
    for plat in PLATFORMS:
        t = totals[plat]
        lines.append(
            f"| {plat} | {t['verified_runtime']} | {t['verified_compat']} | "
            f"{t['degraded']} | {t['unsupported']} | {t['failed']} |"
        )
    lines.append("")
    lines.append("## Per-App Platform Status (first 25 apps)")
    lines.append("")
    header = "| App | " + " | ".join(PLATFORMS) + " |"
    sep = "|---|" + "|".join("---" for _ in PLATFORMS) + "|"
    lines.append(header)
    lines.append(sep)
    for entry in report["apps"][:25]:
        row = [str(entry["id"])] + [str(entry["platforms"][plat]["status"]) for plat in PLATFORMS]
        lines.append("| " + " | ".join(row) + " |")
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    cfg = parse_args(argv)
    apps_dir = cfg.repo_root / "pkgs/id/apps"
    if not apps_dir.is_dir():
        print(f"error: apps directory not found: {apps_dir}", file=sys.stderr)
        return 1

    app_dirs = sorted(p for p in apps_dir.iterdir() if p.is_dir() and not p.name.startswith("."))
    if cfg.apps:
        wanted = set(cfg.apps)
        found_names = {p.name for p in app_dirs}
        missing = sorted(wanted - found_names)
        if missing:
            print(f"error: unknown app ID(s): {', '.join(missing)}", file=sys.stderr)
            return 1
        app_dirs = [p for p in app_dirs if p.name in wanted]
    if cfg.limit is not None:
        app_dirs = app_dirs[: cfg.limit]

    node_bin = shutil.which("node")
    roc_bin = shutil.which("roc")

    entries = [
        evaluate_app(
            load_app_info(p, repo_root=cfg.repo_root),
            repo_root=cfg.repo_root,
            mode=cfg.mode,
            timeout=cfg.timeout,
            node_bin=node_bin,
            roc_bin=roc_bin,
        )
        for p in app_dirs
    ]
    report = build_report(entries, mode=cfg.mode)
    json_text = json.dumps(report, indent=2) + "\n"
    md_text = render_markdown(report)

    if cfg.out_json is not None:
        cfg.out_json.parent.mkdir(parents=True, exist_ok=True)
        cfg.out_json.write_text(json_text, encoding="utf-8")
    if cfg.out_md is not None:
        cfg.out_md.parent.mkdir(parents=True, exist_ok=True)
        cfg.out_md.write_text(md_text, encoding="utf-8")

    if cfg.fmt == "json":
        sys.stdout.write(json_text)
    else:
        sys.stdout.write(md_text)

    any_failed = any(
        res["status"] == "failed"
        for entry in entries
        for res in entry["platforms"].values()
    )
    return 1 if any_failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
