#!/usr/bin/env python3
"""Static capability registration verifier for developing-today/code.

CLI argument contract (#3352):
  Usage: check-static-caps.py [--root PATH]... [--catalog-root PATH] [--allowlist PATH] [--json] [--help]
  - Boolean flags: --json, -h, --help
  - Value options: --root <path> (repeatable), --catalog-root <path>,
    --allowlist <path> (all also accept --opt=value)
  - Unknown flags, missing option values, and stray positionals exit 2 before
    reading files or performing any work.

Exit codes:
  0  All discovered static capability literals are registered in id-caps or
     explicitly justified in the allowlist.
  1  One or more unregistered static capability literals were found.
  2  Usage error (invalid CLI arguments or unreadable configuration).
"""

from __future__ import annotations

import json
import os
import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import Dict, List, Set, Tuple

DEFAULT_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_EXPLORER_ROOT = DEFAULT_ROOT.parent / "id-explorer"
DEFAULT_ALLOWLIST = Path(__file__).resolve().parent / "static-caps-allowlist.json"

# Regex patterns for extracting registered capability names from id-caps.
RE_REGISTRY_ENTRY = re.compile(r'^\s*"([a-zA-Z0-9._-]+)"\s*=>\s*\{', re.MULTILINE)
RE_CLIENT_NAME = re.compile(r'pub\s+const\s+CLIENT_[A-Z0-9_]+_NAME\s*:\s*&str\s*=\s*"([^"]+)"')

# Regex patterns for extracting static capability references from source files.
RE_CAP_JSON = re.compile(r'\\?"cap\\?"\s*:\s*\\?"([a-zA-Z0-9._-]+)\\?"')
RE_SUBSCRIBE_JSON = re.compile(r'\\?"subscribe\\?"\s*:\s*\[([^\]]*)\]')
RE_QUOTED_STR = re.compile(r'\\?"([a-zA-Z0-9._-]+(?::[0-9]+)?)\\?"')
RE_ROC_JSON_CAP_FIELD = re.compile(
    r'key\s*:\s*"cap"[^}]*?value\s*:\s*RocJson\.String\s*\(\s*"([a-zA-Z0-9._-]+)"\s*\)',
    re.DOTALL,
)
RE_RUST_REQ_CAP_EQ = re.compile(r'request\.cap\s*==\s*"([a-zA-Z0-9._-]+)"')

JS_SCAN_SUBDIRS = (
    # pkgs/id
    "peer-explorer",
    "web",
    "hosted-worker",
    "nav-worker",
    "packages",
    "presenters",
    # pkgs/id-explorer
    "src",
    "player",
    "platforms",
    "store",
    "super",
    "scripts",
    "test",
)
SKIP_DIR_NAMES = {"target", "node_modules", ".git", "roc-cache", "dist", "build"}


def parse_args(argv: List[str]) -> Tuple[List[Path], Path, Path, bool, bool]:
    """Strictly parse CLI arguments per #3352 before any I/O."""
    roots: List[Path] = []
    catalog_root = DEFAULT_ROOT
    allowlist = DEFAULT_ALLOWLIST
    emit_json = False
    show_help = False

    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in ("-h", "--help"):
            show_help = True
            i += 1
        elif arg == "--json":
            emit_json = True
            i += 1
        elif arg == "--root":
            if i + 1 >= len(argv) or argv[i + 1].startswith("-"):
                print("ERROR: option '--root' requires a value", file=sys.stderr)
                sys.exit(2)
            roots.append(Path(argv[i + 1]))
            i += 2
        elif arg.startswith("--root="):
            value = arg[len("--root=") :]
            if not value:
                print("ERROR: option '--root=' requires a non-empty value", file=sys.stderr)
                sys.exit(2)
            roots.append(Path(value))
            i += 1
        elif arg == "--catalog-root":
            if i + 1 >= len(argv) or argv[i + 1].startswith("-"):
                print("ERROR: option '--catalog-root' requires a value", file=sys.stderr)
                sys.exit(2)
            catalog_root = Path(argv[i + 1])
            i += 2
        elif arg.startswith("--catalog-root="):
            value = arg[len("--catalog-root=") :]
            if not value:
                print("ERROR: option '--catalog-root=' requires a non-empty value", file=sys.stderr)
                sys.exit(2)
            catalog_root = Path(value)
            i += 1
        elif arg == "--allowlist":
            if i + 1 >= len(argv) or argv[i + 1].startswith("-"):
                print("ERROR: option '--allowlist' requires a value", file=sys.stderr)
                sys.exit(2)
            allowlist = Path(argv[i + 1])
            i += 2
        elif arg.startswith("--allowlist="):
            value = arg[len("--allowlist=") :]
            if not value:
                print("ERROR: option '--allowlist=' requires a non-empty value", file=sys.stderr)
                sys.exit(2)
            allowlist = Path(value)
            i += 1
        elif arg.startswith("-"):
            print(f"ERROR: unknown option: {arg}", file=sys.stderr)
            sys.exit(2)
        else:
            print(f"ERROR: unexpected positional argument: {arg}", file=sys.stderr)
            sys.exit(2)

    if not roots:
        roots = [DEFAULT_ROOT]
        if DEFAULT_EXPLORER_ROOT.is_dir():
            roots.append(DEFAULT_EXPLORER_ROOT)

    return roots, catalog_root, allowlist, emit_json, show_help


def print_help() -> None:
    print(
        "Usage: check-static-caps.py [--root PATH]... [--catalog-root PATH] [--allowlist PATH] [--json] [--help]\n"
        "\n"
        "Scan Rust, Roc, and JS/TS sources for static capability literals and verify\n"
        "that every capability is registered in id-caps (catalog.rs / client.rs) or\n"
        "explicitly justified in static-caps-allowlist.json.\n"
        "\n"
        "Options:\n"
        "  --root PATH          Source root to scan; repeatable (default: pkgs/id and\n"
        "                       sibling pkgs/id-explorer when present)\n"
        "  --catalog-root PATH  Repository pkgs/id root containing id-caps catalog\n"
        "                       (default: script parent)\n"
        "  --allowlist PATH     JSON allowlist of event tags/test fixtures\n"
        "  --json               Emit machine-readable JSON output\n"
        "  -h, --help           Show this help message and exit\n"
        "\n"
        "Exit codes: 0 clean, 1 unregistered caps found, 2 usage error."
    )


def load_registered_caps(root: Path) -> Set[str]:
    registered: Set[str] = set()
    catalog_path = root / "crates" / "id-caps" / "src" / "world_caps" / "catalog.rs"
    client_path = root / "crates" / "id-caps" / "src" / "world_caps" / "client.rs"

    if catalog_path.is_file():
        text = catalog_path.read_text(encoding="utf-8", errors="replace")
        marker = "define_provider_registry! {"
        start = text.find(marker)
        if start != -1:
            body = text[start:]
            for match in RE_REGISTRY_ENTRY.finditer(body):
                registered.add(match.group(1))

    if client_path.is_file():
        text = client_path.read_text(encoding="utf-8", errors="replace")
        for match in RE_CLIENT_NAME.finditer(text):
            registered.add(match.group(1))

    return registered


def load_allowlist(allowlist_path: Path) -> Tuple[Set[str], Dict[str, str]]:
    if not allowlist_path.is_file():
        print(f"ERROR: allowlist file not found: {allowlist_path}", file=sys.stderr)
        sys.exit(2)
    try:
        data = json.loads(allowlist_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        print(f"ERROR: failed to read allowlist {allowlist_path}: {exc}", file=sys.stderr)
        sys.exit(2)

    entries = data.get("entries", [])
    allowed: Set[str] = set()
    reasons: Dict[str, str] = {}
    for entry in entries:
        cap = entry.get("cap")
        reason = entry.get("reason", "").strip()
        if not isinstance(cap, str) or not cap or not reason:
            print(
                f"ERROR: invalid allowlist entry (requires non-empty 'cap' and 'reason'): {entry}",
                file=sys.stderr,
            )
            sys.exit(2)
        allowed.add(cap)
        reasons[cap] = reason
    return allowed, reasons


def line_number_at(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def scan_file(
    path: Path,
    findings: Dict[str, List[Tuple[str, int]]],
    base_root: Path,
    prefix_root_name: bool = False,
) -> None:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return

    rel = str(path.relative_to(base_root))
    if prefix_root_name:
        rel = f"{base_root.name}/{rel}"
    suffix = path.suffix.lower()

    for match in RE_CAP_JSON.finditer(text):
        cap = match.group(1)
        findings[cap].append((rel, line_number_at(text, match.start())))

    if suffix == ".roc":
        for sub_match in RE_SUBSCRIBE_JSON.finditer(text):
            inner = sub_match.group(1)
            line_no = line_number_at(text, sub_match.start())
            for item in RE_QUOTED_STR.finditer(inner):
                raw = item.group(1)
                cap = raw.split(":", 1)[0]
                if cap:
                    findings[cap].append((rel, line_no))

        for match in RE_ROC_JSON_CAP_FIELD.finditer(text):
            cap = match.group(1)
            findings[cap].append((rel, line_number_at(text, match.start())))

    if suffix == ".rs":
        for match in RE_RUST_REQ_CAP_EQ.finditer(text):
            cap = match.group(1)
            findings[cap].append((rel, line_number_at(text, match.start())))


def iter_source_files(root: Path) -> List[Path]:
    files: List[Path] = []
    scan_dirs: List[Path] = []

    for rel in ("apps", "examples", "crates"):
        candidate = root / rel
        if candidate.is_dir():
            scan_dirs.append(candidate)

    for rel in JS_SCAN_SUBDIRS:
        candidate = root / rel
        if candidate.is_dir():
            scan_dirs.append(candidate)

    # Also support scanning a small synthetic fixture directory passed via --root.
    if not scan_dirs and root.is_dir():
        scan_dirs.append(root)

    allowed_exts = {".roc", ".rs", ".js", ".mjs", ".ts", ".mts"}
    for scan_dir in scan_dirs:
        for dirpath, dirnames, filenames in os.walk(scan_dir):
            dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIR_NAMES)
            for name in sorted(filenames):
                path = Path(dirpath) / name
                if path.suffix.lower() in allowed_exts:
                    files.append(path)
    return files


def format_guidance(cap: str, locations: List[Tuple[str, int]]) -> str:
    lines = [f"ERROR: Unregistered static capability '{cap}' found at:"]
    seen = set()
    for rel, line_no in locations:
        key = (rel, line_no)
        if key in seen:
            continue
        seen.add(key)
        lines.append(f"  - {rel}:{line_no}")
    lines.extend(
        [
            "",
            "Before adding a new capability:",
            "  (a) Check if covered by an existing cap in pkgs/id/crates/id-caps/WANTS_PROTOCOL.md §4",
            "      (e.g., chat.history/chat.say, records.read, kv.*, blob.*, http.request, ws.*, net.*).",
            "  (b) How to register in id-caps:",
            "      1. Add an entry to define_provider_registry! in pkgs/id/crates/id-caps/src/world_caps/catalog.rs",
            "         (or CLIENT_CATALOG_ENTRIES in client.rs if ProviderSide::Client).",
            "      2. Update purity classification in pkgs/id/crates/id-caps/src/world_caps/purity.rs.",
            "      3. Document args, response, bounds, and authority rules in pkgs/id/crates/id-caps/WANTS_PROTOCOL.md §4/§6.",
            "      4. Update the catalog-count lock tests across id-caps/tests/ and id-worlds/tests/.",
            "  (c) Security / scope / test aspects to cover:",
            "      - DefaultCeiling::Excluded unless strictly pure/inward-facing.",
            "      - RequiredScope (Join/Chat/ChatRead) and cap_class (is_sensor_cap if ambient/PII).",
            "      - Bounded ArgumentSchema and ProviderBound (ArgsBytes, ResponseBytes, Items/Rate).",
            "      - Read-authority filtering (e.g. GraphReadPolicy) and deny-by-default for missing classification.",
            "      - Unit/contract tests for denied (ungranted), outside_ceiling, bad_args, and happy path.",
            "      - If this is a host->guest event tag or negative test fixture, add it to static-caps-allowlist.json with a reason.",
            "",
        ]
    )
    return "\n".join(lines)


def main(argv: List[str]) -> int:
    roots, catalog_root, allowlist_path, emit_json, show_help = parse_args(argv)
    if show_help:
        print_help()
        return 0

    if not catalog_root.is_dir():
        print(f"ERROR: catalog root directory does not exist: {catalog_root}", file=sys.stderr)
        return 2

    for root in roots:
        if not root.is_dir():
            print(f"ERROR: root directory does not exist: {root}", file=sys.stderr)
            return 2

    registered = load_registered_caps(catalog_root)
    allowed, _reasons = load_allowlist(allowlist_path)

    findings: Dict[str, List[Tuple[str, int]]] = defaultdict(list)
    prefix_root_name = len(roots) > 1
    for root in roots:
        for path in iter_source_files(root):
            scan_file(path, findings, root, prefix_root_name=prefix_root_name)

    unregistered = {
        cap: locs
        for cap, locs in sorted(findings.items())
        if cap not in registered and cap not in allowed
    }

    if emit_json:
        payload = {
            "registered_count": len(registered),
            "allowlisted_count": len(allowed),
            "roots": [str(r) for r in roots],
            "catalog_root": str(catalog_root),
            "unregistered_count": len(unregistered),
            "unregistered": [
                {
                    "cap": cap,
                    "locations": [{"file": rel, "line": line_no} for rel, line_no in sorted(set(locs))],
                }
                for cap, locs in unregistered.items()
            ],
        }
        print(json.dumps(payload, indent=2))
    else:
        if unregistered:
            for cap, locs in unregistered.items():
                print(format_guidance(cap, sorted(set(locs))))
        else:
            root_names = ", ".join(r.name for r in roots)
            print(
                f"OK: all static capabilities accounted for across [{root_names}] "
                f"({len(registered)} registered in id-caps, {len(allowed)} allowlisted)."
            )

    return 1 if unregistered else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
