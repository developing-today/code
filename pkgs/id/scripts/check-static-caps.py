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
     explicitly justified in the per-file allowlist for that exact path.
  1  One or more unregistered static capability literals were found (including
     allowlisted names used outside their declared file globs).
  2  Usage error (invalid CLI arguments or unreadable/malformed configuration).
"""

from __future__ import annotations

import json
import os
import re
import sys
import tomllib
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, List, Set, Tuple

DEFAULT_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_EXPLORER_ROOT = DEFAULT_ROOT.parent / "id-explorer"
DEFAULT_ALLOWLIST = Path(__file__).resolve().parent / "static-caps-allowlist.json"

# Regex patterns for extracting registered capability names from id-caps.
RE_REGISTRY_ENTRY = re.compile(r'^\s*"([a-zA-Z0-9._-]+)"\s*=>\s*\{', re.MULTILINE)
RE_CLIENT_NAME = re.compile(r'pub\s+const\s+CLIENT_[A-Z0-9_]+_NAME\s*:\s*&str\s*=\s*"([^"]+)"')

# Regex patterns for extracting static capability references from source files.
RE_CAP_NAME = re.compile(r"^[a-zA-Z0-9._-]+$")
RE_CAP_JSON = re.compile(r'\\?"cap\\?"\s*:\s*\\?"([a-zA-Z0-9._-]+)\\?"')
RE_SUBSCRIBE_JSON = re.compile(r'\\?"subscribe\\?"\s*:\s*\[([^\]]*)\]')
RE_QUOTED_STR = re.compile(r'\\?"([a-zA-Z0-9._-]+(?::[0-9]+)?)\\?"')
RE_ROC_JSON_CAP_FIELD = re.compile(
    r'key\s*:\s*"cap"[^}]*?value\s*:\s*RocJson\.String\s*\(\s*"([a-zA-Z0-9._-]+)"\s*\)',
    re.DOTALL,
)
RE_ROCCAP_CALL = re.compile(r"\bRocCap\.(wants_json|wants_document|issue|request)\s*\(")
RE_RUST_REQ_CAP_EQ = re.compile(
    r'request\.cap(?:\.(?:as_str|as_ref)\(\))?\s*==\s*"([a-zA-Z0-9._-]+)"'
)
RE_RUST_REQ_CAP_EQ_REV = re.compile(
    r'"([a-zA-Z0-9._-]+)"\s*==\s*request\.cap(?:\.(?:as_str|as_ref)\(\))?'
)
RE_RUST_MATCH_CAP = re.compile(r"\bmatch\s+[a-zA-Z0-9_.\s()]*\.cap\.(?:as_str|as_ref)\(\)\s*\{")

CORE_SCAN_SUBDIRS = ("apps", "examples", "crates", "src")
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
ALLOWED_EXTS = {".roc", ".rs", ".js", ".mjs", ".ts", ".mts", ".toml"}
SKIP_DIR_NAMES = {"target", "node_modules", ".git", "roc-cache", "dist", "build"}
FORBIDDEN_GLOBAL_GLOBS = {"*", "**", "*/*", "**/*", "/*"}


@dataclass(frozen=True)
class AllowlistEntry:
    cap: str
    reason: str
    files: Tuple[str, ...]


@dataclass(frozen=True)
class Finding:
    display_path: str
    scoped_path: str
    raw_rel_path: str
    line: int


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
        "Scan Rust, Roc, TOML manifests, and JS/TS sources for static capability literals\n"
        "and verify that every capability is registered in id-caps (catalog.rs / client.rs)\n"
        "or explicitly justified for that exact file path in static-caps-allowlist.json.\n"
        "\n"
        "Options:\n"
        "  --root PATH          Source root to scan; repeatable (default: pkgs/id and\n"
        "                       sibling pkgs/id-explorer when present)\n"
        "  --catalog-root PATH  Repository pkgs/id root containing id-caps catalog\n"
        "                       (default: script parent)\n"
        "  --allowlist PATH     JSON allowlist with per-file 'files' globs\n"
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


def is_overbroad_allowlist_glob(norm: str) -> bool:
    """Return True if a normalized allowlist glob matches a whole tree or extension."""
    if not norm or norm in FORBIDDEN_GLOBAL_GLOBS or set(norm) <= {"*", "/"}:
        return True
    trimmed = norm.lstrip("/")
    parts = [p for p in trimmed.split("/") if p]
    if not parts or ".." in parts:
        return True
    if "**" in norm:
        return True
    filename = parts[-1]
    if filename in ("*", "*.*") or set(filename) <= {"*", ".", "?"}:
        return True
    has_glob = any(ch in norm for ch in "*?[")
    if has_glob:
        dir_parts = parts[:-1]
        # Strip workspace root label when scoping across multi-root repos.
        rel_dir_parts = dir_parts[1:] if dir_parts and dir_parts[0] in ("id", "id-explorer") else dir_parts
        concrete_rel_dirs = [d for d in rel_dir_parts if not any(ch in d for ch in "*?[")]
        if not concrete_rel_dirs:
            return True
    return False


def load_allowlist(allowlist_path: Path) -> Dict[str, AllowlistEntry]:
    if not allowlist_path.is_file():
        print(f"ERROR: allowlist file not found: {allowlist_path}", file=sys.stderr)
        sys.exit(2)
    try:
        data = json.loads(allowlist_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        print(f"ERROR: failed to read allowlist {allowlist_path}: {exc}", file=sys.stderr)
        sys.exit(2)

    entries = data.get("entries")
    if not isinstance(entries, list):
        print(
            f"ERROR: invalid allowlist {allowlist_path}: top-level 'entries' must be a list",
            file=sys.stderr,
        )
        sys.exit(2)

    allowlist: Dict[str, AllowlistEntry] = {}
    for entry in entries:
        if not isinstance(entry, dict):
            print(f"ERROR: invalid allowlist entry (must be object): {entry}", file=sys.stderr)
            sys.exit(2)
        cap = entry.get("cap")
        reason = entry.get("reason", "")
        files = entry.get("files")
        if (
            not isinstance(cap, str)
            or not cap.strip()
            or not isinstance(reason, str)
            or not reason.strip()
        ):
            print(
                f"ERROR: invalid allowlist entry (requires non-empty 'cap' and 'reason'): {entry}",
                file=sys.stderr,
            )
            sys.exit(2)
        if not isinstance(files, list) or not files or not all(isinstance(f, str) and f.strip() for f in files):
            print(
                f"ERROR: invalid allowlist entry for '{cap}': requires non-empty 'files' glob list",
                file=sys.stderr,
            )
            sys.exit(2)
        cleaned_files: List[str] = []
        for pat in files:
            norm = pat.strip().replace("\\", "/")
            if is_overbroad_allowlist_glob(norm):
                print(
                    f"ERROR: invalid allowlist entry for '{cap}': global or overbroad wildcard '{pat}' is forbidden",
                    file=sys.stderr,
                )
                sys.exit(2)
            cleaned_files.append(norm)
        allowlist[cap] = AllowlistEntry(cap=cap, reason=reason.strip(), files=tuple(cleaned_files))
    return allowlist


def _glob_matches_path(path: str, pattern: str) -> bool:
    """Match a POSIX relative path against a glob without letting `*` or `?` cross `/`."""
    n = len(pattern)
    i = 0
    parts: List[str] = ["^"]
    while i < n:
        ch = pattern[i]
        if ch == "*":
            if i + 1 < n and pattern[i + 1] == "*":
                at_seg_start = i == 0 or pattern[i - 1] == "/"
                at_seg_end = i + 2 == n or pattern[i + 2] == "/"
                if at_seg_start and at_seg_end:
                    if i + 2 < n and pattern[i + 2] == "/":
                        parts.append("(?:.*/)?")
                        i += 3
                    else:
                        parts.append(".*")
                        i += 2
                else:
                    while i < n and pattern[i] == "*":
                        i += 1
                    parts.append("[^/]*")
            else:
                parts.append("[^/]*")
                i += 1
        elif ch == "?":
            parts.append("[^/]")
            i += 1
        elif ch == "[":
            j = i + 1
            if j < n and pattern[j] in ("!", "^"):
                j += 1
            if j < n and pattern[j] == "]":
                j += 1
            while j < n and pattern[j] != "]":
                j += 1
            if j >= n:
                parts.append(r"\[")
                i += 1
            else:
                stuff = pattern[i + 1 : j]
                neg = stuff.startswith(("!", "^"))
                if neg:
                    stuff = stuff[1:]
                stuff = stuff.replace("\\", r"\\")
                if neg:
                    parts.append(f"(?!/)[^{stuff}]")
                else:
                    parts.append(f"(?!/)[{stuff}]")
                i = j + 1
        else:
            parts.append(re.escape(ch))
            i += 1
    parts.append("$")
    try:
        return re.match("".join(parts), path) is not None
    except re.error:
        return False


def is_finding_allowlisted(
    cap: str,
    finding: Finding,
    allowlist: Dict[str, AllowlistEntry],
) -> bool:
    entry = allowlist.get(cap)
    if entry is None:
        return False
    for pattern in entry.files:
        if pattern.startswith(("id/", "id-explorer/")):
            if _glob_matches_path(finding.scoped_path, pattern):
                return True
        else:
            if _glob_matches_path(finding.raw_rel_path, pattern) or _glob_matches_path(
                finding.scoped_path, pattern
            ):
                return True
    return False


def line_number_at(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def _strip_subscription_interval(raw: str) -> str:
    return raw.strip().split(":", 1)[0].strip()


def _find_toml_value_line(text: str, cap: str, section_hint: str) -> int:
    """Best-effort line number for a capability string inside a TOML section."""
    sec_pos = text.find(f"[{section_hint}]")
    search_start = sec_pos if sec_pos != -1 else 0
    for needle in (f'"{cap}"', f"'{cap}'", f'"{cap}:', f"'{cap}:"):
        pos = text.find(needle, search_start)
        if pos != -1:
            return line_number_at(text, pos)
    if sec_pos != -1:
        return line_number_at(text, sec_pos)
    return 1


def _collect_toml_wants_caps(value: Any, out: List[str]) -> None:
    if isinstance(value, str):
        cap = _strip_subscription_interval(value)
        if cap:
            out.append(cap)
    elif isinstance(value, list):
        for item in value:
            _collect_toml_wants_caps(item, out)
    elif isinstance(value, dict):
        if isinstance(value.get("cap"), str):
            cap = _strip_subscription_interval(value["cap"])
            if cap:
                out.append(cap)
        for key, subval in value.items():
            if key in ("cap", "args", "id", "version", "v", "reason", "description"):
                continue
            if isinstance(subval, (list, dict)):
                _collect_toml_wants_caps(subval, out)
            elif key in ("subscribe", "requests", "permissions", "required", "optional") and isinstance(
                subval, str
            ):
                cap = _strip_subscription_interval(subval)
                if cap:
                    out.append(cap)


def extract_toml_caps(text: str) -> List[Tuple[str, int]]:
    """Extract static capabilities declared in TOML [platforms].permissions and [wants].*."""
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError:
        return []

    found: List[Tuple[str, int]] = []
    platforms = data.get("platforms")
    if isinstance(platforms, dict):
        perms = platforms.get("permissions")
        if isinstance(perms, list):
            for perm in perms:
                if isinstance(perm, str):
                    cap = _strip_subscription_interval(perm)
                    if cap:
                        found.append((cap, _find_toml_value_line(text, cap, "platforms")))

    if "wants" in data:
        wants_caps: List[str] = []
        _collect_toml_wants_caps(data["wants"], wants_caps)
        for cap in wants_caps:
            found.append((cap, _find_toml_value_line(text, cap, "wants")))

    return found


def _parse_rust_raw_string(text: str, start: int) -> Tuple[str, int] | None:
    """If `text[start:]` begins a Rust raw string (`r"..."`, `r#"..."#`), return `(content, end)`."""
    n = len(text)
    if text[start] != "r":
        return None
    j = start + 1
    while j < n and text[j] == "#":
        j += 1
    if j >= n or text[j] != '"':
        return None
    hashes = j - (start + 1)
    closing = '"' + ("#" * hashes)
    end = text.find(closing, j + 1)
    if end == -1:
        return ("", n)
    return (text[j + 1 : end], end + len(closing))


def extract_rust_match_cap_arms(text: str) -> List[Tuple[str, int]]:
    """Extract string literal patterns from `match <expr>.cap.as_str() { ... }` blocks."""
    out: List[Tuple[str, int]] = []
    n = len(text)
    for m in RE_RUST_MATCH_CAP.finditer(text):
        i = m.end()
        brace_depth = 1
        paren_depth = 0
        bracket_depth = 0
        in_pattern = True
        in_guard = False

        while i < n and brace_depth > 0:
            ch = text[i]
            # Line comment
            if ch == "/" and i + 1 < n and text[i + 1] == "/":
                nl = text.find("\n", i)
                i = n if nl == -1 else nl + 1
                continue
            # Block comment
            if ch == "/" and i + 1 < n and text[i + 1] == "*":
                end = text.find("*/", i + 2)
                i = n if end == -1 else end + 2
                continue
            # Raw string literal (extract cap patterns; skip arm bodies/guards)
            if ch == "r" and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
                raw_res = _parse_rust_raw_string(text, i)
                if raw_res is not None:
                    raw_lit, raw_end = raw_res
                    if (
                        brace_depth == 1
                        and paren_depth == 0
                        and bracket_depth == 0
                        and in_pattern
                        and not in_guard
                        and RE_CAP_NAME.fullmatch(raw_lit)
                    ):
                        out.append((raw_lit, line_number_at(text, i)))
                    i = raw_end
                    continue
            # Standard string literal
            if ch == '"':
                start = i
                i += 1
                while i < n:
                    if text[i] == "\\":
                        i += 2
                        continue
                    if text[i] == '"':
                        i += 1
                        break
                    i += 1
                if (
                    brace_depth == 1
                    and paren_depth == 0
                    and bracket_depth == 0
                    and in_pattern
                    and not in_guard
                ):
                    lit = text[start + 1 : i - 1]
                    if RE_CAP_NAME.fullmatch(lit):
                        out.append((lit, line_number_at(text, start)))
                continue
            # Char literal (avoid lifetimes like `'a`)
            if ch == "'" and i + 2 < n:
                if text[i + 1] == "\\":
                    end_c = text.find("'", i + 2)
                    if end_c != -1 and end_c - i <= 8:
                        i = end_c + 1
                        continue
                elif text[i + 2] == "'":
                    i += 3
                    continue
            # Detect `if` match guard before `=>` so guard strings are never treated as cap patterns
            if (
                brace_depth == 1
                and paren_depth == 0
                and bracket_depth == 0
                and in_pattern
                and not in_guard
                and text[i : i + 2] == "if"
                and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))
                and (i + 2 >= n or not (text[i + 2].isalnum() or text[i + 2] == "_"))
            ):
                in_guard = True
                i += 2
                continue

            if ch == "{":
                brace_depth += 1
                i += 1
                continue
            if ch == "}":
                brace_depth -= 1
                i += 1
                if brace_depth == 1 and paren_depth == 0 and bracket_depth == 0 and not in_pattern:
                    # Peek ahead past whitespace: block arms end unless chained with `.` or `?`
                    k = i
                    while k < n and text[k] in " \t\r\n":
                        k += 1
                    if k >= n or text[k] not in ".?":
                        in_pattern = True
                        in_guard = False
                continue
            if ch == "(":
                paren_depth += 1
            elif ch == ")":
                paren_depth = max(0, paren_depth - 1)
            elif ch == "[":
                bracket_depth += 1
            elif ch == "]":
                bracket_depth = max(0, bracket_depth - 1)
            elif brace_depth == 1 and paren_depth == 0 and bracket_depth == 0:
                if ch == "=" and i + 1 < n and text[i + 1] == ">":
                    in_pattern = False
                    in_guard = False
                    i += 2
                    continue
                if ch == "," and not in_pattern:
                    in_pattern = True
                    in_guard = False
                    i += 1
                    continue
            i += 1
    return out


def _split_roc_call_args(text: str, open_paren_end: int) -> List[Tuple[str, int]]:
    """Split top-level arguments of a Roc call starting right after `(`."""
    args: List[Tuple[str, int]] = []
    n = len(text)
    i = open_paren_end
    paren = 1
    bracket = 0
    brace = 0
    arg_start = i
    while i < n and paren > 0:
        ch = text[i]
        if ch == "#":
            nl = text.find("\n", i)
            i = n if nl == -1 else nl + 1
            continue
        if ch == '"':
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        if ch == "(":
            paren += 1
        elif ch == ")":
            paren -= 1
            if paren == 0:
                args.append((text[arg_start:i], arg_start))
                break
        elif ch == "[":
            bracket += 1
        elif ch == "]":
            bracket = max(0, bracket - 1)
        elif ch == "{":
            brace += 1
        elif ch == "}":
            brace = max(0, brace - 1)
        elif ch == "," and paren == 1 and bracket == 0 and brace == 0:
            args.append((text[arg_start:i], arg_start))
            arg_start = i + 1
        i += 1
    return args


def _strip_roc_comments(text: str) -> str:
    """Strip Roc `# ...` line comments outside double-quoted string literals."""
    out: List[str] = []
    n = len(text)
    i = 0
    in_str = False
    while i < n:
        ch = text[i]
        if in_str:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
        else:
            if ch == '"':
                in_str = True
                out.append(ch)
                i += 1
            elif ch == "#":
                nl = text.find("\n", i)
                if nl == -1:
                    break
                out.append("\n")
                i = nl + 1
            else:
                out.append(ch)
                i += 1
    return "".join(out)


def _parse_roc_string_literal(raw_arg: str) -> str | None:
    s = _strip_roc_comments(raw_arg).strip()
    if len(s) >= 2 and s[0] == '"' and s[-1] == '"' and "${" not in s:
        inner = s[1:-1]
        if '"' not in inner.replace('\\"', ""):
            return inner
    return None


def extract_roccap_calls(text: str) -> List[Tuple[str, int]]:
    """Extract literal capability names from RocCap.{wants_json,wants_document,issue,request}."""
    text = _strip_roc_comments(text)
    out: List[Tuple[str, int]] = []
    for m in RE_ROCCAP_CALL.finditer(text):
        fn = m.group(1)
        args = _split_roc_call_args(text, m.end())
        if fn in ("wants_json", "wants_document") and args:
            sub_arg, sub_off = args[0]
            comment_stripped = _strip_roc_comments(sub_arg)
            stripped = comment_stripped.strip()
            if stripped.startswith("[") and stripped.endswith("]"):
                base_line = line_number_at(text, sub_off)
                for sm in RE_QUOTED_STR.finditer(comment_stripped):
                    cap = _strip_subscription_interval(sm.group(1))
                    if cap and RE_CAP_NAME.fullmatch(cap):
                        line = base_line + comment_stripped.count("\n", 0, sm.start())
                        out.append((cap, line))
        elif fn == "issue" and len(args) >= 2:
            lit = _parse_roc_string_literal(args[1][0])
            if lit is not None and RE_CAP_NAME.fullmatch(lit):
                out.append((lit, line_number_at(text, args[1][1])))
        elif fn == "request" and args:
            str_args: List[Tuple[int, str, int]] = []
            for idx, (arg_text, arg_off) in enumerate(args):
                lit = _parse_roc_string_literal(arg_text)
                if lit is not None and RE_CAP_NAME.fullmatch(lit):
                    str_args.append((idx, lit, arg_off))
            if len(str_args) == 1:
                _, cap, off = str_args[0]
                out.append((cap, line_number_at(text, off)))
            elif len(str_args) >= 2:
                # When called as RocCap.request(id_str, cap_str, ...), arg 1 is the cap literal.
                picked = next(
                    ((lit, off) for idx, lit, off in str_args if idx == 1),
                    (str_args[0][1], str_args[0][2]),
                )
                out.append((picked[0], line_number_at(text, picked[1])))
    return out


def scan_file(
    path: Path,
    findings: Dict[str, List[Finding]],
    base_root: Path,
    prefix_root_name: bool = False,
) -> None:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return

    raw_rel = path.relative_to(base_root).as_posix()
    root_name = base_root.resolve().name
    scoped_rel = f"{root_name}/{raw_rel}"
    display_rel = scoped_rel if prefix_root_name else raw_rel
    suffix = path.suffix.lower()

    def record(cap: str, line_no: int) -> None:
        findings[cap].append(
            Finding(
                display_path=display_rel,
                scoped_path=scoped_rel,
                raw_rel_path=raw_rel,
                line=line_no,
            )
        )

    if suffix == ".toml":
        for cap, line_no in extract_toml_caps(text):
            record(cap, line_no)
        return

    for match in RE_CAP_JSON.finditer(text):
        record(match.group(1), line_number_at(text, match.start()))

    if suffix == ".roc":
        for sub_match in RE_SUBSCRIBE_JSON.finditer(text):
            inner = sub_match.group(1)
            line_no = line_number_at(text, sub_match.start())
            for item in RE_QUOTED_STR.finditer(inner):
                cap = _strip_subscription_interval(item.group(1))
                if cap:
                    record(cap, line_no)

        for match in RE_ROC_JSON_CAP_FIELD.finditer(text):
            record(match.group(1), line_number_at(text, match.start()))

        for cap, line_no in extract_roccap_calls(text):
            record(cap, line_no)

    if suffix == ".rs":
        for match in RE_RUST_REQ_CAP_EQ.finditer(text):
            record(match.group(1), line_number_at(text, match.start()))

        for match in RE_RUST_REQ_CAP_EQ_REV.finditer(text):
            record(match.group(1), line_number_at(text, match.start()))

        for cap, line_no in extract_rust_match_cap_arms(text):
            record(cap, line_no)


def iter_source_files(root: Path) -> List[Path]:
    files: List[Path] = []
    scan_dirs: List[Path] = []
    seen_dirs: Set[Path] = set()

    for rel in (*CORE_SCAN_SUBDIRS, *JS_SCAN_SUBDIRS):
        candidate = root / rel
        if candidate.is_dir():
            resolved = candidate.resolve()
            if resolved not in seen_dirs:
                seen_dirs.add(resolved)
                scan_dirs.append(candidate)

    # Also support scanning a small synthetic fixture directory passed via --root.
    if not scan_dirs and root.is_dir():
        scan_dirs.append(root)
    elif root.is_dir():
        # Include direct top-level files (e.g. `<root>/app.toml`) even when
        # known subdirectories like `src/` also exist under `--root`.
        for child in sorted(root.iterdir()):
            if child.is_file() and child.suffix.lower() in ALLOWED_EXTS:
                files.append(child)

    for scan_dir in scan_dirs:
        for dirpath, dirnames, filenames in os.walk(scan_dir):
            dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIR_NAMES)
            for name in sorted(filenames):
                path = Path(dirpath) / name
                if path.suffix.lower() in ALLOWED_EXTS:
                    files.append(path)
    return files


def format_guidance(
    cap: str,
    locations: List[Tuple[str, int]],
    allowlist_entry: AllowlistEntry | None = None,
) -> str:
    if allowlist_entry is not None:
        lines = [
            f"ERROR: Static capability '{cap}' is allowlisted ONLY for {list(allowlist_entry.files)}, "
            f"but was found outside its allowed file globs at:"
        ]
    else:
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
            "      (e.g., chat.history/chat.say, graph.get/graph.query, records.read, kv.*, blob.*, http.request, ws.*, net.*).",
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
            "      - If this is a host->guest event tag or negative test fixture, add it to static-caps-allowlist.json",
            "        with BOTH a clear 'reason' AND an explicit file-scoped 'files' glob list (global wildcards are rejected).",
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
    allowlist = load_allowlist(allowlist_path)

    findings: Dict[str, List[Finding]] = defaultdict(list)
    prefix_root_name = len(roots) > 1
    for root in roots:
        for path in iter_source_files(root):
            scan_file(path, findings, root, prefix_root_name=prefix_root_name)

    unregistered: Dict[str, List[Tuple[str, int]]] = {}
    for cap, items in sorted(findings.items()):
        if cap in registered:
            continue
        violating = [
            (item.display_path, item.line)
            for item in items
            if not is_finding_allowlisted(cap, item, allowlist)
        ]
        if violating:
            unregistered[cap] = sorted(set(violating))

    if emit_json:
        payload = {
            "registered_count": len(registered),
            "allowlisted_count": len(allowlist),
            "roots": [str(r) for r in roots],
            "catalog_root": str(catalog_root),
            "unregistered_count": len(unregistered),
            "unregistered": [
                {
                    "cap": cap,
                    "allowlist_scope_violation": cap in allowlist,
                    "locations": [{"file": rel, "line": line_no} for rel, line_no in locs],
                }
                for cap, locs in unregistered.items()
            ],
        }
        print(json.dumps(payload, indent=2))
    else:
        if unregistered:
            for cap, locs in unregistered.items():
                print(format_guidance(cap, locs, allowlist_entry=allowlist.get(cap)))
        else:
            root_names = ", ".join(r.resolve().name for r in roots)
            print(
                f"OK: all static capabilities accounted for across [{root_names}] "
                f"({len(registered)} registered in id-caps, {len(allowlist)} file-scoped allowlist entries)."
            )

    return 1 if unregistered else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
