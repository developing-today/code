#!/usr/bin/env bash
# Retirement gate for local proxies and model providers (#5610).
#
# When retiring a provider door, systemd unit, or proxy component,
# this gate verifies that no active references to that provider ID
# remain in OpenCode configuration files (repo tracked config,
# user deployed config, and runtime state configs).
#
# "Active" means a configuration value: JSONC comments (// line and
# /* */ block) are stripped before searching, so retirement history
# recorded in comments does not block a retirement whose real
# references are gone (PR #7679 Codex finding 4506184819).
#
# Matching is by provider identity, not arbitrary substring: a
# reference is a quoted provider key ("<id>": ...) or a model
# reference ("<id>/<model>"). An ID that is merely a substring of an
# unrelated provider, package, or model name (retiring "opencode"
# while "opencode-route/workhorse" exists) does not block
# (PR #7679 Codex finding 4506371633).
#
# Entries in a "disabled_providers" array are tombstones, not active
# references: the tracked config REQUIRES that already-retired
# providers stay listed there, because removing an entry reactivates
# the provider through the catalog. Those entries are blanked before
# searching (PR #7679 Codex finding 4506484591).
#
# Usage:
#   scripts/check-provider-retirement-gate.sh [options] <provider-id> [provider-id...]
#   scripts/check-provider-retirement-gate.sh --check-config-drift [drift-options]
#
# Argument contract (#3352): every flag, value option, and positional
# is declared and strictly parsed before reading any config or file;
# unknown flags, stray positionals, `--opt=value`, empty/missing option
# values, and `--help` combined with any other argument exit 2.
#
# Options:
#   --config <path>        Explicit config file to check (may be repeated).
#   --allow-empty          Succeed even if no config files exist on disk.
#   --check-config-drift   Audit config/gatherer drift instead of checking
#                          named providers: fail (exit 1) if any entry in
#                          top-level "disabled_providers" is unconditionally
#                          polled in gather-quota.ts EXPLICIT_ASK_PROVIDERS
#                          without an EXPLICIT_ASK_DISABLE_GATES env gate
#                          (verified set to =1 in quota-gatherer.service when
#                          present) or a `// retirement-gate: override <id>`
#                          comment; warn (exit 1 with --strict-warnings) if a
#                          Do-NOT-re-enable / ToS-ban comment references a
#                          provider absent from "disabled_providers".
#   --gatherer <path>      Override gather-quota.ts path (drift mode only).
#   --systemd-unit <path>  Override quota-gatherer.service path (drift mode only).
#   --strict-warnings      Treat drift-mode warnings as failures (exit 1).
#   -h, --help             Show this help message.
#
# Exit codes:
#   0: No references found / no drift errors (safe)
#   1: Active references exist or drift errors found (BLOCKED)
#   2: Usage error / missing files / a config that could not be searched
#      (fail closed: an unreadable config is never "no references")
set -euo pipefail

usage() {
  cat <<'EOF'
Usage:
  scripts/check-provider-retirement-gate.sh [options] <provider-id> [provider-id...]
  scripts/check-provider-retirement-gate.sh --check-config-drift [drift-options]

Check that no configuration references remain for a provider before retiring its
service unit, proxy script, or network port (#5610), or audit config/gatherer
drift across disabled_providers and EXPLICIT_ASK_PROVIDERS.

Options:
  --config <path>        Explicit config file to check (can be specified multiple times).
  --allow-empty          Exit 0 if no config files exist on disk.
  --check-config-drift   Audit disabled_providers vs gather-quota.ts and ToS comments.
  --gatherer <path>      Path to gather-quota.ts (default: pm-stack/aggregator/scripts/gather-quota.ts).
  --systemd-unit <path>  Path to quota-gatherer.service (default: pm-stack/aggregator/systemd/quota-gatherer.service).
  --strict-warnings      Fail (exit 1) on drift-mode warnings as well as errors.
  -h, --help             Show this help message.

Exit codes:
  0: Safe to retire / no drift errors.
  1: Retirement BLOCKED / config drift error found.
  2: Configuration error or invalid usage (including a config file that
     could not be read/searched — the gate fails closed).
EOF
}

# Strip JSONC comments from a config file, writing the result to stdout.
# Comment characters are replaced with spaces (newlines preserved) so
# line numbers in the output still match the source file. String
# literals are passed through untouched, including // and /* sequences
# inside them. Returns non-zero when the file cannot be read, or when a
# block comment is still open at end of input: an unterminated comment
# would blank the rest of the file and hide any references in it, so
# the strip fails and the caller fails closed (PR #7679 CodeRabbit
# finding 4506377624).
strip_jsonc_comments() {
  awk '
    BEGIN { in_str = 0; in_block = 0; esc = 0 }
    {
      out = ""
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1); d = substr($0, i + 1, 1)
        if (in_block) {
          if (c == "*" && d == "/") { in_block = 0; out = out "  "; i++ }
          else { out = out " " }
          continue
        }
        if (in_str) {
          out = out c
          if (esc) { esc = 0 }
          else if (c == "\\") { esc = 1 }
          else if (c == "\"") { in_str = 0 }
          continue
        }
        if (c == "\"") { in_str = 1; out = out c; continue }
        if (c == "/" && d == "/") {
          for (j = i; j <= n; j++) out = out " "
          i = n
          break
        }
        if (c == "/" && d == "*") { in_block = 1; out = out "  "; i++; continue }
        out = out c
      }
      print out
    }
    END { if (in_block) exit 1 }' "$1"
}

# Blank the entries of the top-level "disabled_providers" array in a
# comment-stripped config, preserving line numbers: a tombstone entry
# suppresses a retired provider, it does not use it.
strip_disabled_providers() {
  awk '
    BEGIN { in_str = 0; esc = 0; awaiting_colon = 0; awaiting_bracket = 0; in_disabled = 0; depth = 0; objdepth = 0; str = "" }
    {
      out = ""
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1)
        if (in_disabled) {
          out = out " "
          if (in_str) {
            if (esc) { esc = 0 }
            else if (c == "\\") { esc = 1 }
            else if (c == "\"") { in_str = 0 }
            continue
          }
          if (c == "\"") { in_str = 1; esc = 0; continue }
          if (c == "[") { depth++; continue }
          if (c == "]") { depth--; if (depth == 0) { in_disabled = 0 } continue }
          continue
        }
        if (awaiting_colon) {
          if (c == " " || c == "\t") { out = out c; continue }
          if (c == ":") { awaiting_colon = 0; awaiting_bracket = 1; out = out c; continue }
          awaiting_colon = 0
        }
        if (awaiting_bracket) {
          if (c == " " || c == "\t") { out = out c; continue }
          if (c == "[") { awaiting_bracket = 0; in_disabled = 1; depth = 1; out = out " "; continue }
          awaiting_bracket = 0
        }
        if (in_str) {
          out = out c
          if (esc) { esc = 0 }
          else if (c == "\\") { esc = 1 }
          else if (c == "\"") { in_str = 0; if (str == "disabled_providers" && objdepth == 1) { awaiting_colon = 1 } str = "" }
          else { str = str c }
          continue
        }
        if (c == "\"") { in_str = 1; esc = 0; str = ""; out = out c; continue }
        if (c == "{") { objdepth++ }
        if (c == "}") { objdepth-- }
        out = out c
      }
      print out
    }' "$1"
}

# Extract entries (one per line) from the top-level "disabled_providers"
# array of a comment-stripped JSONC config.
extract_disabled_providers() {
  awk '
    BEGIN { in_str = 0; esc = 0; awaiting_colon = 0; awaiting_bracket = 0; in_disabled = 0; depth = 0; objdepth = 0; str = "" }
    {
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1)
        if (in_disabled) {
          if (in_str) {
            if (esc) { str = str c; esc = 0 }
            else if (c == "\\") { esc = 1 }
            else if (c == "\"") { in_str = 0; if (depth == 1 && str != "") print str; str = "" }
            else { str = str c }
            continue
          }
          if (c == "\"") { in_str = 1; esc = 0; str = ""; continue }
          if (c == "[") { depth++; continue }
          if (c == "]") { depth--; if (depth == 0) { in_disabled = 0 } continue }
          continue
        }
        if (awaiting_colon) {
          if (c == " " || c == "\t") continue
          if (c == ":") { awaiting_colon = 0; awaiting_bracket = 1; continue }
          awaiting_colon = 0
        }
        if (awaiting_bracket) {
          if (c == " " || c == "\t") continue
          if (c == "[") { awaiting_bracket = 0; in_disabled = 1; depth = 1; continue }
          awaiting_bracket = 0
        }
        if (in_str) {
          if (esc) { esc = 0 }
          else if (c == "\\") { esc = 1 }
          else if (c == "\"") { in_str = 0; if (str == "disabled_providers" && objdepth == 1) { awaiting_colon = 1 } str = "" }
          else { str = str c }
          continue
        }
        if (c == "\"") { in_str = 1; esc = 0; str = ""; continue }
        if (c == "{") { objdepth++ }
        if (c == "}") { objdepth-- }
      }
    }' "$1"
}

# Tokenize a TypeScript source file and extract EXPLICIT_ASK_PROVIDERS,
# EXPLICIT_ASK_DISABLE_GATES, or real `// retirement-gate: override <id>`
# line comments (never matching inside strings, template literals, regex
# literals, or `/* ... */` block comments). Fails non-zero on unreadable
# files, unterminated comments/strings, or missing/unterminated
# EXPLICIT_ASK_PROVIDERS (fail closed).
ts_drift_extract() {
  local mode="$1"
  local ts_file="$2"
  python3 - "$mode" "$ts_file" <<'PY'
import re
import sys

mode = sys.argv[1]
path = sys.argv[2]

try:
    with open(path, "r", encoding="utf-8") as fh:
        src = fh.read()
except OSError as exc:
    sys.stderr.write(f"error reading {path}: {exc}\n")
    sys.exit(1)

REGEX_PREV_KEYWORDS = frozenset(
    {
        "return",
        "case",
        "throw",
        "in",
        "of",
        "typeof",
        "void",
        "delete",
        "new",
        "yield",
        "await",
        "else",
        "do",
    }
)
REGEX_NON_PREFIX_PUNCT = frozenset({")", "]", "}", "++", "--"})
ESC_SIMPLE = {
    "\\": "\\",
    "'": "'",
    '"': '"',
    "`": "`",
    "n": "\n",
    "r": "\r",
    "t": "\t",
    "b": "\b",
    "f": "\f",
    "v": "\v",
    "0": "\0",
}


def decode_js_string(raw: str) -> str:
    out = []
    i = 0
    n = len(raw)
    while i < n:
        ch = raw[i]
        if ch != "\\":
            out.append(ch)
            i += 1
            continue
        i += 1
        if i >= n:
            break
        nxt = raw[i]
        if nxt == "\n":
            i += 1
        elif nxt == "\r":
            i += 2 if (i + 1 < n and raw[i + 1] == "\n") else 1
        elif nxt in ESC_SIMPLE:
            out.append(ESC_SIMPLE[nxt])
            i += 1
        elif nxt == "x" and i + 2 < n:
            hx = raw[i + 1 : i + 3]
            try:
                out.append(chr(int(hx, 16)))
                i += 3
            except ValueError:
                out.append(nxt)
                i += 1
        elif nxt == "u":
            if i + 1 < n and raw[i + 1] == "{":
                end = raw.find("}", i + 2)
                if end != -1:
                    try:
                        out.append(chr(int(raw[i + 2 : end], 16)))
                        i = end + 1
                        continue
                    except ValueError:
                        pass
            elif i + 4 < n:
                hx = raw[i + 1 : i + 5]
                try:
                    out.append(chr(int(hx, 16)))
                    i += 5
                    continue
                except ValueError:
                    pass
            out.append(nxt)
            i += 1
        else:
            out.append(nxt)
            i += 1
    return "".join(out)


def can_start_regex(prev_tok):
    if prev_tok is None:
        return True
    kind, val = prev_tok
    if kind == "punct":
        return val not in REGEX_NON_PREFIX_PUNCT
    if kind == "ident":
        return val in REGEX_PREV_KEYWORDS
    return False


def tokenize_ts(text: str):
    code_tokens = []
    line_comments = []
    n = len(text)
    i = 0
    prev_sig = None
    # Stack entries are ("template",) or ("brace", depth)
    mode_stack = []

    def emit_code(kind: str, val: str):
        nonlocal prev_sig
        tok = (kind, val)
        code_tokens.append(tok)
        prev_sig = tok

    while i < n:
        ch = text[i]

        # Continuing inside a template literal chunk (after ` or after closing } of ${...})
        if mode_stack and mode_stack[-1][0] == "template":
            buf = []
            start = i
            has_expr = mode_stack[-1][1]
            while i < n:
                c = text[i]
                if c == "\\":
                    if i + 1 >= n:
                        raise ValueError("unterminated escape in template literal")
                    buf.append(text[i : i + 2])
                    i += 2
                    continue
                if c == "`":
                    i += 1
                    _, prev_has_expr, prev_buf = mode_stack.pop()
                    if not prev_has_expr and not has_expr:
                        emit_code("str", decode_js_string("".join(prev_buf) + "".join(buf)))
                    else:
                        emit_code("tpl", "")
                    break
                if c == "$" and i + 1 < n and text[i + 1] == "{":
                    i += 2
                    mode_stack[-1] = ("template", True, mode_stack[-1][2] + buf)
                    mode_stack.append(("brace", 1))
                    emit_code("punct", "${")
                    break
                buf.append(c)
                i += 1
            else:
                raise ValueError(f"unterminated template literal near offset {start}")
            continue

        if ch in " \t\r\n\f\v":
            i += 1
            continue

        nxt = text[i + 1] if i + 1 < n else ""

        if ch == "/" and nxt == "/":
            i += 2
            end = text.find("\n", i)
            if end == -1:
                line_comments.append(text[i:])
                i = n
            else:
                line_comments.append(text[i:end])
                i = end + 1
            continue

        if ch == "/" and nxt == "*":
            i += 2
            end = text.find("*/", i)
            if end == -1:
                raise ValueError("unterminated block comment")
            i = end + 2
            continue

        if ch in ("'", '"'):
            quote = ch
            i += 1
            buf = []
            while i < n:
                c = text[i]
                if c == "\\":
                    if i + 1 >= n:
                        raise ValueError("unterminated escape in string literal")
                    buf.append(text[i : i + 2])
                    i += 2
                    continue
                if c == quote:
                    i += 1
                    emit_code("str", decode_js_string("".join(buf)))
                    break
                if c == "\n":
                    raise ValueError("unterminated string literal at newline")
                buf.append(c)
                i += 1
            else:
                raise ValueError("unterminated string literal")
            continue

        if ch == "`":
            i += 1
            mode_stack.append(("template", False, []))
            continue

        if ch == "/" and can_start_regex(prev_sig):
            i += 1
            in_class = False
            while i < n:
                c = text[i]
                if c == "\\":
                    if i + 1 >= n:
                        raise ValueError("unterminated escape in regex literal")
                    i += 2
                    continue
                if c == "[":
                    in_class = True
                    i += 1
                    continue
                if c == "]":
                    in_class = False
                    i += 1
                    continue
                if c == "/" and not in_class:
                    i += 1
                    while i < n and text[i].isalpha():
                        i += 1
                    emit_code("regex", "")
                    break
                if c == "\n":
                    raise ValueError("unterminated regex literal")
                i += 1
            else:
                raise ValueError("unterminated regex literal")
            continue

        if ch.isalpha() or ch in "_$":
            start = i
            i += 1
            while i < n and (text[i].isalnum() or text[i] in "_$"):
                i += 1
            emit_code("ident", text[start:i])
            continue

        if ch.isdigit():
            start = i
            i += 1
            while i < n and (text[i].isalnum() or text[i] in "._"):
                i += 1
            emit_code("num", text[start:i])
            continue

        if mode_stack and mode_stack[-1][0] == "brace":
            if ch == "{":
                mode_stack[-1] = ("brace", mode_stack[-1][1] + 1)
            elif ch == "}":
                depth = mode_stack[-1][1] - 1
                if depth == 0:
                    mode_stack.pop()
                    i += 1
                    continue
                mode_stack[-1] = ("brace", depth)

        three = text[i : i + 3]
        two = text[i : i + 2]
        if three in ("===", "!==", ">>>", "..."):
            emit_code("punct", three)
            i += 3
        elif two in ("==", "!=", "<=", ">=", "&&", "||", "??", "++", "--", "=>", "+=", "-="):
            emit_code("punct", two)
            i += 2
        else:
            emit_code("punct", ch)
            i += 1

    if mode_stack:
        raise ValueError("unterminated template interpolation")
    return code_tokens, line_comments


def find_const_init(tokens, name: str, open_punct: str):
    close_punct = "]" if open_punct == "[" else "}"
    n = len(tokens)
    for idx in range(n - 1):
        if tokens[idx] != ("ident", "const") or tokens[idx + 1] != ("ident", name):
            continue
        j = idx + 2
        angle = 0
        paren = 0
        bracket = 0
        brace = 0
        while j < n:
            k, v = tokens[j]
            if k == "punct":
                if v == "=" and angle == 0 and paren == 0 and bracket == 0 and brace == 0:
                    if j + 1 < n and tokens[j + 1] == ("punct", open_punct):
                        start = j + 2
                        depth = 1
                        m = start
                        while m < n and depth > 0:
                            mk, mv = tokens[m]
                            if mk == "punct":
                                if mv == open_punct:
                                    depth += 1
                                elif mv == close_punct:
                                    depth -= 1
                            m += 1
                        if depth != 0:
                            return None, False  # unterminated
                        return tokens[start : m - 1], True
                    break
                elif v == "<":
                    angle += 1
                elif v == ">" and angle > 0:
                    angle -= 1
                elif v == "(":
                    paren += 1
                elif v == ")" and paren > 0:
                    paren -= 1
                elif v == "[":
                    bracket += 1
                elif v == "]" and bracket > 0:
                    bracket -= 1
                elif v == "{":
                    brace += 1
                elif v == "}" and brace > 0:
                    brace -= 1
                elif v == ";" and angle == 0 and paren == 0 and bracket == 0 and brace == 0:
                    break
            j += 1
    return None, None  # absent


try:
    tokens, line_comments = tokenize_ts(src)
except ValueError as exc:
    sys.stderr.write(f"error parsing {path}: {exc}\n")
    sys.exit(1)

if mode == "overrides":
    override_re = re.compile(
        r"^[ \t]*retirement-gate:[ \t]*override[ \t]+([A-Za-z0-9_.:-]+)"
    )
    for comment in line_comments:
        m = override_re.match(comment)
        if m:
            print(m.group(1))
elif mode == "providers":
    body, found = find_const_init(tokens, "EXPLICIT_ASK_PROVIDERS", "[")
    if not found:
        sys.exit(1)
    for k, v in body:
        if k == "str" and v != "":
            print(v)
elif mode == "gates":
    body, found = find_const_init(tokens, "EXPLICIT_ASK_DISABLE_GATES", "{")
    if found is None:
        sys.exit(0)
    if found is False:
        sys.exit(1)
    env_re = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
    i = 0
    m = len(body)
    depth = 0
    while i < m:
        k, v = body[i]
        if k == "punct":
            if v in ("{", "[", "("):
                depth += 1
            elif v in ("}", "]", ")"):
                depth = max(0, depth - 1)
            i += 1
            continue
        if (
            depth == 0
            and k in ("ident", "str")
            and i + 2 < m
            and body[i + 1] == ("punct", ":")
            and body[i + 2][0] == "str"
        ):
            key = v
            val = body[i + 2][1]
            if key != "" and env_re.match(val):
                print(f"{key}\t{val}")
            i += 3
            continue
        i += 1
else:
    sys.stderr.write(f"unknown ts_drift_extract mode: {mode}\n")
    sys.exit(2)
PY
}

# Extract string entries from `const EXPLICIT_ASK_PROVIDERS = [ ... ]`.
extract_explicit_ask_providers() {
  ts_drift_extract providers "$1"
}

# Extract `provider<TAB>ENV_VAR` pairs from
# `const EXPLICIT_ASK_DISABLE_GATES ... = { ... }`.
extract_explicit_ask_gates() {
  ts_drift_extract gates "$1"
}

# Extract explicit override annotations of the form:
#   // retirement-gate: override <provider-id>
# Only real line comments outside string/template/regex literals and
# `/* ... */` block comments are honored.
extract_explicit_ask_overrides() {
  ts_drift_extract overrides "$1"
}

# Extract ENV variable names whose final effective value is `1` inside the
# `[Service]` section(s) of a systemd unit file, following systemd.syntax(7)
# and systemd.exec(5) semantics (line continuations, comment skipping, quoted
# single-assignment parsing, Environment= reset, last-write-wins, and
# UnsetEnvironment= removal). Fails closed (non-zero) on unterminated quotes,
# dangling continuations, or unsupported numeric/unicode C-escapes.
extract_systemd_env_ones() {
  python3 - "$1" <<'PY'
import re
import sys

path = sys.argv[1]
try:
    with open(path, "r", encoding="utf-8", newline="") as fh:
        content = fh.read()
except (OSError, UnicodeDecodeError) as exc:
    sys.stderr.write(f"error reading systemd unit {path}: {exc}\n")
    sys.exit(1)

raw_lines = re.split(r"\r\n|\n|\r", content)
if content.endswith(("\r\n", "\n", "\r")):
    raw_lines = raw_lines[:-1]

# Join systemd backslash line continuations per systemd.syntax(7).
# Comment lines (# or ;) are ignored even inside continuations.
logical_lines = []
buf = ""
for raw in raw_lines:
    stripped = raw.lstrip(" \t")
    if stripped.startswith("#") or stripped.startswith(";"):
        continue
    bs_count = len(raw) - len(raw.rstrip("\\"))
    if bs_count % 2 == 1:
        buf += raw[:-1] + " "
        continue
    logical_lines.append(buf + raw)
    buf = ""
if buf:
    sys.stderr.write(f"error parsing systemd unit {path}: unterminated line continuation\n")
    sys.exit(1)

SECTION_RE = re.compile(r"^[ \t]*\[([^][]*)\][ \t]*$")
DIRECTIVE_RE = re.compile(r"^[ \t]*(Environment|UnsetEnvironment)[ \t]*=(.*)$")
KEY_RE = re.compile(r"\A[A-Za-z_][A-Za-z0-9_]*\Z")
C_ESCAPES = {
    "n": "\n",
    "r": "\r",
    "t": "\t",
    "s": " ",
    "\\": "\\",
    '"': '"',
    "'": "'",
}


def tokenize_systemd_words(rhs):
    """Tokenize systemd Environment=/UnsetEnvironment= RHS per systemd.exec(5).

    Supports whitespace-separated words with double-quoted, single-quoted, and
    backslash-escaped segments. Each token represents at most one assignment.
    Raises ValueError on unterminated quotes, dangling trailing backslash, or
    unsupported numeric/unicode C-escapes (\\x, \\u, \\U, octal \\[0-7]).
    """
    words = []
    n = len(rhs)
    i = 0
    while i < n:
        while i < n and rhs[i] in (" ", "\t"):
            i += 1
        if i >= n:
            break
        out = []
        quote = ""
        while i < n:
            ch = rhs[i]
            if quote:
                if ch == "\\":
                    if i + 1 >= n:
                        raise ValueError("dangling backslash inside quote")
                    nxt = rhs[i + 1]
                    if nxt in ("x", "u", "U") or "0" <= nxt <= "7":
                        raise ValueError(f"unsupported systemd C-escape \\{nxt}")
                    out.append(C_ESCAPES.get(nxt, "\\" + nxt))
                    i += 2
                    continue
                if ch == quote:
                    quote = ""
                    i += 1
                    continue
                out.append(ch)
                i += 1
                continue
            if ch in (" ", "\t"):
                break
            if ch in ('"', "'"):
                quote = ch
                i += 1
                continue
            if ch == "\\":
                if i + 1 >= n:
                    raise ValueError("dangling trailing backslash")
                nxt = rhs[i + 1]
                if nxt in ("x", "u", "U") or "0" <= nxt <= "7":
                    raise ValueError(f"unsupported systemd C-escape \\{nxt}")
                out.append(C_ESCAPES.get(nxt, "\\" + nxt))
                i += 2
                continue
            out.append(ch)
            i += 1
        if quote:
            raise ValueError(f"unterminated {quote} quote")
        words.append("".join(out))
    return words


in_service = False
env = {}
unset_entries = []

for line_idx, line in enumerate(logical_lines, start=1):
    sec_m = SECTION_RE.match(line)
    if sec_m:
        in_service = sec_m.group(1) == "Service"
        continue
    if not in_service:
        continue
    dir_m = DIRECTIVE_RE.match(line)
    if not dir_m:
        continue
    directive, raw_rhs = dir_m.group(1), dir_m.group(2)
    rhs = raw_rhs.strip(" \t")
    if rhs == "":
        if directive == "Environment":
            env.clear()
        else:
            unset_entries.clear()
        continue
    try:
        words = tokenize_systemd_words(rhs)
    except ValueError as exc:
        sys.stderr.write(
            f"error parsing systemd unit {path} ({directive}= on logical line {line_idx}): {exc}\n"
        )
        sys.exit(1)
    if directive == "Environment":
        for word in words:
            if "=" not in word:
                continue
            key, val = word.split("=", 1)
            if KEY_RE.match(key):
                env[key] = val
    else:
        for word in words:
            if "=" in word:
                key, val = word.split("=", 1)
                if KEY_RE.match(key):
                    unset_entries.append((key, val))
            elif KEY_RE.match(word):
                unset_entries.append((word, None))

# Apply UnsetEnvironment= after all Environment= entries per systemd.exec(5).
for key, match_val in unset_entries:
    if key in env and (match_val is None or env[key] == match_val):
        del env[key]

for key, val in env.items():
    if val == "1":
        print(key)
PY
}

# Scan line (`//`) and block (`/* ... */`) comment paragraphs in a raw
# JSONC config (string-aware) for permanent / Do-NOT-re-enable /
# Terms-of-Service ban warnings whose subject provider is absent from
# disabled_providers. Emits `<start>-<end>\t<provider>\t<hit>`.
find_tos_warnings() {
  local raw_cfg="$1"
  local disabled_file="$2"
  python3 - "$raw_cfg" "$disabled_file" <<'PY'
import re
import sys

raw_cfg = sys.argv[1]
disabled_file = sys.argv[2]

try:
    with open(disabled_file, "r", encoding="utf-8") as fh:
        disabled = {line.strip() for line in fh if line.strip()}
    with open(raw_cfg, "r", encoding="utf-8") as fh:
        src = fh.read()
except OSError as exc:
    sys.stderr.write(f"error scanning {raw_cfg}: {exc}\n")
    sys.exit(1)

DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}(?:[^\d]|$)")
WARN_RE = re.compile(
    r"do not re-enable|terms of service|banned account|disable is permanent|permanently disabled"
)
REMOVAL_RE = re.compile(
    r"(^|[^a-z0-9_-])(leave|leaves|left|removed|re-enabled|restored)([^a-z0-9_-]|$)"
)
QUOTED_ID_RE = re.compile(r'"([A-Za-z0-9_.-]+)"|`([A-Za-z0-9_.-]+)`')
STAYS_RE = re.compile(
    r'(?:"(_?[a-z0-9][a-z0-9._-]*)"|`(_?[a-z0-9][a-z0-9._-]*)`|(_?[a-z0-9][a-z0-9._-]*))[ \t]+stays:[ \t]+banned account'
)

# Extract comment entries: list of (kind, start_line, end_line, lines_list)
# where kind is "line" or "block".
comments = []
n = len(src)
i = 0
line = 1
in_str = False
esc = False

while i < n:
    ch = src[i]
    if in_str:
        if esc:
            esc = False
        elif ch == "\\":
            esc = True
        elif ch == '"':
            in_str = False
        if ch == "\n":
            line += 1
        i += 1
        continue
    if ch == '"':
        in_str = True
        i += 1
        continue
    nxt = src[i + 1] if i + 1 < n else ""
    if ch == "/" and nxt == "/":
        start_line = line
        i += 2
        end = src.find("\n", i)
        if end == -1:
            body = src[i:]
            i = n
        else:
            body = src[i:end]
            i = end + 1
            line += 1
        comments.append(("line", start_line, start_line, [body.lstrip(" \t")]))
        continue
    if ch == "/" and nxt == "*":
        start_line = line
        i += 2
        end = src.find("*/", i)
        if end == -1:
            sys.stderr.write(f"error scanning {raw_cfg}: unterminated block comment\n")
            sys.exit(1)
        body = src[i:end]
        end_line = start_line + body.count("\n")
        line = end_line
        raw_lines = body.split("\n")
        cleaned_lines = []
        for idx, bl in enumerate(raw_lines):
            t = bl.strip(" \t")
            if idx > 0 and t.startswith("*"):
                t = t[1:].lstrip(" \t")
            cleaned_lines.append((start_line + idx, t))
        comments.append(("block", start_line, end_line, cleaned_lines))
        i = end + 2
        continue
    if ch == "\n":
        line += 1
    i += 1

# Group comments into paragraphs, splitting on date-stamped headers and non-adjacent lines.
paragraphs = []
cur_lines = []
cur_start = 0
cur_end = 0


def flush_para():
    global cur_lines, cur_start, cur_end
    if cur_lines:
        paragraphs.append((cur_start, cur_end, cur_lines))
        cur_lines = []
        cur_start = 0
        cur_end = 0


for kind, sline, eline, payload in comments:
    if kind == "line":
        text = payload[0]
        if cur_lines and (sline != cur_end + 1 or DATE_RE.match(text)):
            flush_para()
        if not cur_lines:
            cur_start = sline
        cur_lines.append(text)
        cur_end = sline
    else:
        flush_para()
        for bline, btext in payload:
            if not btext:
                flush_para()
                continue
            if cur_lines and DATE_RE.match(btext):
                flush_para()
            if not cur_lines:
                cur_start = bline
            cur_lines.append(btext)
            cur_end = bline
        flush_para()
flush_para()

seen = set()


def emit(pid: str, sline: int, eline: int, reason: str):
    if not pid or pid in disabled or pid in seen:
        return
    seen.add(pid)
    print(f"{sline}-{eline}\t{pid}\t{reason}")


for sline, eline, plines in paragraphs:
    para_head = plines[0]
    para_text = " ".join(plines)
    low = para_text.lower()
    if not WARN_RE.search(low):
        continue
    head_low = para_head.lower()
    if not REMOVAL_RE.search(head_low):
        for m in QUOTED_ID_RE.finditer(para_text):
            pid = m.group(1) or m.group(2)
            if (
                pid
                and pid != "disabled_providers"
                and any(c.isalnum() for c in pid)
                and not pid.endswith(".")
            ):
                emit(
                    pid,
                    sline,
                    eline,
                    "comment paragraph carries Do-NOT-re-enable/ToS warning",
                )
    for m in STAYS_RE.finditer(low):
        emit(
            m.group(1) or m.group(2) or m.group(3),
            sline,
            eline,
            "inline banned-account note",
        )
PY
}

# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "::error::check-provider-retirement-gate: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
repo_root="$(cd "$(dirname "$script_path")/.." && pwd)"

configs=()
providers=()
allow_empty=0
check_config_drift=0
strict_warnings=0
gatherer_path=""
gatherer_explicit=0
systemd_unit_path=""
systemd_unit_explicit=0

while [[ $# -gt 0 ]]; do
  case "$1" in
  --config)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "::error::--config requires a non-empty file path." >&2
      exit 2
    fi
    configs+=("$2")
    shift 2
    ;;
  --allow-empty)
    allow_empty=1
    shift
    ;;
  --check-config-drift)
    check_config_drift=1
    shift
    ;;
  --gatherer)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "::error::--gatherer requires a non-empty file path." >&2
      exit 2
    fi
    if [[ $gatherer_explicit -eq 1 ]]; then
      echo "::error::--gatherer may only be specified once." >&2
      exit 2
    fi
    gatherer_path="$2"
    gatherer_explicit=1
    shift 2
    ;;
  --systemd-unit)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "::error::--systemd-unit requires a non-empty file path." >&2
      exit 2
    fi
    if [[ $systemd_unit_explicit -eq 1 ]]; then
      echo "::error::--systemd-unit may only be specified once." >&2
      exit 2
    fi
    systemd_unit_path="$2"
    systemd_unit_explicit=1
    shift 2
    ;;
  --strict-warnings)
    strict_warnings=1
    shift
    ;;
  -h | --help)
    # Help must be the whole command line (#23808, #23807): remaining
    # $# alone misses `provider --help`, where help is last.
    if [[ $# -ne 1 || ${#providers[@]} -ne 0 || ${#configs[@]} -ne 0 || $allow_empty -ne 0 || $check_config_drift -ne 0 || $strict_warnings -ne 0 || $gatherer_explicit -ne 0 || $systemd_unit_explicit -ne 0 ]]; then
      echo "::error::--help takes no other arguments." >&2
      usage >&2
      exit 2
    fi
    usage
    exit 0
    ;;
  -*)
    echo "::error::Unknown option: $1" >&2
    usage >&2
    exit 2
    ;;
  *)
    providers+=("$1")
    shift
    ;;
  esac
done

if [[ $check_config_drift -eq 1 ]]; then
  if [[ ${#providers[@]} -ne 0 ]]; then
    echo "::error::--check-config-drift does not accept positional provider IDs: ${providers[*]}" >&2
    usage >&2
    exit 2
  fi
else
  if [[ $gatherer_explicit -eq 1 || $systemd_unit_explicit -eq 1 || $strict_warnings -eq 1 ]]; then
    echo "::error::--gatherer, --systemd-unit, and --strict-warnings require --check-config-drift." >&2
    usage >&2
    exit 2
  fi
  if [[ ${#providers[@]} -eq 0 ]]; then
    echo "::error::At least one provider ID must be specified." >&2
    usage >&2
    exit 2
  fi
  for provider in "${providers[@]}"; do
    if [[ -z $provider ]]; then
      echo "::error::Provider IDs must not be empty." >&2
      usage >&2
      exit 2
    fi
  done
fi

# Resolve candidate configs if none explicitly specified
resolved_configs=()
if [[ ${#configs[@]} -gt 0 ]]; then
  for cfg in "${configs[@]}"; do
    if [[ ! -f $cfg ]]; then
      echo "::error::Specified config file does not exist: $cfg" >&2
      exit 2
    fi
    # Dedup explicit configs (#23808): searching the same file twice
    # inflates the violation count.
    already=0
    for existing in "${resolved_configs[@]}"; do
      if [[ $existing == "$cfg" ]]; then
        already=1
        break
      fi
    done
    if [[ $already -eq 0 ]]; then
      resolved_configs+=("$cfg")
    fi
  done
else
  # Explicitly-empty XDG/HOME must fail closed, not silently default
  # via ${VAR:-...} and steer the gate away from the named location
  # (#23808).
  for var in XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME HOME; do
    if [[ -v $var && -z ${!var} ]]; then
      echo "::error::$var is explicitly empty; refusing to default the config search path." >&2
      exit 2
    fi
  done
  if [[ -z ${HOME:-} ]]; then
    echo "::error::HOME is unset; cannot resolve default config paths." >&2
    exit 2
  fi
  # Default paths checked for OpenCode configurations
  default_candidates=(
    "$repo_root/.opencode/opencode.jsonc"
    "${XDG_CONFIG_HOME:-$HOME/.config}/opencode/opencode.jsonc"
    "${XDG_DATA_HOME:-$HOME/.local/share}/opencode/opencode.jsonc"
    "${XDG_STATE_HOME:-$HOME/.local/state}/opencode/opencode-runtime.jsonc"
    # The deployed standing server's runtime overlay lives at a FIXED
    # location (home/common/default.nix sets OPENCODE_CONFIG to
    # %h/.local/state/opencode/opencode-runtime.jsonc) regardless of
    # XDG_STATE_HOME, so always check that exact file too — an XDG
    # override must not steer the gate away from the deployed overlay
    # (PR #7679 Codex finding 4506371638).
    "$HOME/.local/state/opencode/opencode-runtime.jsonc"
  )
  for candidate in "${default_candidates[@]}"; do
    # A candidate that exists but is not a regular file (FIFO,
    # directory, dangling symlink) is an unchecked config, never a
    # silent skip (#23807).
    if [[ (-e $candidate || -L $candidate) && ! -f $candidate ]]; then
      echo "::error::Default config candidate exists but is not a regular file: $candidate" >&2
      exit 2
    fi
    if [[ -f $candidate ]]; then
      already=0
      for existing in "${resolved_configs[@]}"; do
        if [[ $existing == "$candidate" ]]; then
          already=1
          break
        fi
      done
      if [[ $already -eq 0 ]]; then
        resolved_configs+=("$candidate")
      fi
    fi
  done
fi

if [[ ${#resolved_configs[@]} -eq 0 ]]; then
  if [[ $allow_empty -eq 1 ]]; then
    echo "Retirement gate OK: no configuration files found to check (--allow-empty)."
    exit 0
  fi
  echo "::error::No OpenCode configuration files found to check." >&2
  exit 2
fi

if [[ $check_config_drift -eq 1 ]]; then
  if [[ $gatherer_explicit -eq 0 ]]; then
    gatherer_path="$repo_root/pm-stack/aggregator/scripts/gather-quota.ts"
  fi
  if [[ ! -f $gatherer_path ]]; then
    echo "::error::Gatherer script does not exist or is not a regular file: $gatherer_path" >&2
    exit 2
  fi

  check_systemd_unit=0
  if [[ $systemd_unit_explicit -eq 1 ]]; then
    if [[ ! -f $systemd_unit_path ]]; then
      echo "::error::Specified systemd unit does not exist or is not a regular file: $systemd_unit_path" >&2
      exit 2
    fi
    check_systemd_unit=1
  else
    default_unit="$repo_root/pm-stack/aggregator/systemd/quota-gatherer.service"
    if [[ (-e $default_unit || -L $default_unit) && ! -f $default_unit ]]; then
      echo "::error::Default systemd unit exists but is not a regular file: $default_unit" >&2
      exit 2
    fi
    if [[ -f $default_unit ]]; then
      systemd_unit_path="$default_unit"
      check_systemd_unit=1
    fi
  fi

  drift_tmp="$(mktemp -d)"
  if [[ -z $drift_tmp || ! -d $drift_tmp ]]; then
    echo "::error::mktemp -d failed creating drift audit workspace; failing closed (exit 2)." >&2
    exit 2
  fi
  trap 'rm -rf "$drift_tmp"' EXIT

  ask_list_file="$drift_tmp/ask_providers"
  if ! extract_explicit_ask_providers "$gatherer_path" >"$ask_list_file"; then
    echo "::error::Could not parse EXPLICIT_ASK_PROVIDERS in '$gatherer_path'; failing closed (exit 2)." >&2
    exit 2
  fi

  gates_file="$drift_tmp/gates"
  if ! extract_explicit_ask_gates "$gatherer_path" >"$gates_file"; then
    echo "::error::Could not parse EXPLICIT_ASK_DISABLE_GATES in '$gatherer_path'; failing closed (exit 2)." >&2
    exit 2
  fi

  overrides_file="$drift_tmp/overrides"
  if ! extract_explicit_ask_overrides "$gatherer_path" >"$overrides_file"; then
    echo "::error::Could not scan override annotations in '$gatherer_path'; failing closed (exit 2)." >&2
    exit 2
  fi

  env_ones_file="$drift_tmp/env_ones"
  : >"$env_ones_file"
  if [[ $check_systemd_unit -eq 1 ]]; then
    if ! extract_systemd_env_ones "$systemd_unit_path" >"$env_ones_file"; then
      echo "::error::Could not read systemd unit '$systemd_unit_path'; failing closed (exit 2)." >&2
      exit 2
    fi
  fi

  drift_errors=0
  drift_warnings=0

  for cfg in "${resolved_configs[@]}"; do
    cfg_stripped="$drift_tmp/cfg.stripped"
    cfg_disabled="$drift_tmp/cfg.disabled"
    if ! strip_jsonc_comments "$cfg" >"$cfg_stripped"; then
      echo "::error::Config file '$cfg' could not be read/searched; failing closed (exit 2)." >&2
      exit 2
    fi
    if ! extract_disabled_providers "$cfg_stripped" >"$cfg_disabled"; then
      echo "::error::Could not parse disabled_providers in '$cfg'; failing closed (exit 2)." >&2
      exit 2
    fi

    # Rule 1: disabled_providers entries must not be unconditionally polled
    # in EXPLICIT_ASK_PROVIDERS unless gated by EXPLICIT_ASK_DISABLE_GATES
    # (and set to =1 in quota-gatherer.service when checked) or explicitly
    # annotated with `// retirement-gate: override <provider>`.
    while IFS= read -r disabled_pid; do
      [[ -n $disabled_pid ]] || continue
      if grep -qxF -- "$disabled_pid" "$ask_list_file"; then
        if grep -qxF -- "$disabled_pid" "$overrides_file"; then
          echo "Config drift OK (override): disabled provider '$disabled_pid' has explicit override annotation in $gatherer_path."
          continue
        fi
        gate_var="$(awk -F'\t' -v p="$disabled_pid" '$1 == p { print $2; exit }' "$gates_file")"
        if [[ -n $gate_var ]]; then
          if [[ $check_systemd_unit -eq 1 ]] && ! grep -qxF -- "$gate_var" "$env_ones_file"; then
            echo "::error::Config drift: disabled provider '$disabled_pid' ($cfg) is gated by '$gate_var' in $gatherer_path, but 'Environment=${gate_var}=1' is not set in $systemd_unit_path." >&2
            drift_errors=$((drift_errors + 1))
          else
            if [[ $check_systemd_unit -eq 1 ]]; then
              echo "Config drift OK (gated): disabled provider '$disabled_pid' is gated by ${gate_var}=1 in $systemd_unit_path."
            else
              echo "Config drift OK (gated): disabled provider '$disabled_pid' is gated by $gate_var in $gatherer_path."
            fi
          fi
        else
          echo "::error::Config drift: provider '$disabled_pid' is in disabled_providers ($cfg) but unconditionally polled in EXPLICIT_ASK_PROVIDERS ($gatherer_path) with no EXPLICIT_ASK_DISABLE_GATES entry or '// retirement-gate: override $disabled_pid' annotation." >&2
          drift_errors=$((drift_errors + 1))
        fi
      fi
    done <"$cfg_disabled"

    # Informational summary: explicit-ask providers that are NOT disabled.
    active_asks=()
    while IFS= read -r ask_pid; do
      [[ -n $ask_pid ]] || continue
      if ! grep -qxF -- "$ask_pid" "$cfg_disabled"; then
        active_asks+=("$ask_pid")
      fi
    done <"$ask_list_file"
    if [[ ${#active_asks[@]} -gt 0 ]]; then
      echo "Config drift INFO: non-disabled EXPLICIT_ASK_PROVIDERS in $gatherer_path (${cfg}): ${active_asks[*]}"
    fi

    # Rule 2: warn if a Do-NOT-re-enable / ToS-ban comment names a provider
    # that is absent from disabled_providers.
    tos_hits="$drift_tmp/tos_hits"
    if ! find_tos_warnings "$cfg" "$cfg_disabled" >"$tos_hits"; then
      echo "::error::Failed scanning ToS/Do-NOT-re-enable comments in '$cfg'; failing closed (exit 2)." >&2
      exit 2
    fi
    while IFS=$'\t' read -r line_range warn_pid warn_reason; do
      [[ -n $warn_pid ]] || continue
      echo "::warning::Config drift: '$cfg' lines ${line_range} carry a Do-NOT-re-enable / ToS-ban warning for '$warn_pid' (${warn_reason}), but '$warn_pid' is ABSENT from disabled_providers." >&2
      drift_warnings=$((drift_warnings + 1))
    done <"$tos_hits"
  done

  if [[ $drift_errors -gt 0 ]]; then
    echo "::error::Config drift check FAILED: $drift_errors error(s), $drift_warnings warning(s)." >&2
    exit 1
  fi
  if [[ $strict_warnings -eq 1 && $drift_warnings -gt 0 ]]; then
    echo "::error::Config drift check FAILED (--strict-warnings): 0 error(s), $drift_warnings warning(s)." >&2
    exit 1
  fi
  echo "Config drift check OK: 0 error(s), $drift_warnings warning(s) across ${#resolved_configs[@]} config file(s)."
  exit 0
fi

total_violations=0

for provider in "${providers[@]}"; do
  provider_matches=0
  for cfg in "${resolved_configs[@]}"; do
    stripped_file="$(mktemp)"
    if [[ -z $stripped_file || ! -f $stripped_file ]]; then
      echo "::error::mktemp failed creating the stripped-config temp file for '$cfg'; failing closed (exit 2)." >&2
      exit 2
    fi
    if ! strip_jsonc_comments "$cfg" >"$stripped_file"; then
      echo "::error::Config file '$cfg' could not be read/searched; failing closed (exit 2)." >&2
      rm -f "$stripped_file"
      exit 2
    fi
    filtered_file="$(mktemp)"
    if [[ -z $filtered_file || ! -f $filtered_file ]]; then
      echo "::error::mktemp failed creating the filtered-config temp file for '$cfg'; failing closed (exit 2)." >&2
      rm -f "$stripped_file"
      exit 2
    fi
    if ! strip_disabled_providers "$stripped_file" >"$filtered_file"; then
      echo "::error::Config file '$cfg' could not be read/searched; failing closed (exit 2)." >&2
      rm -f "$stripped_file" "$filtered_file"
      exit 2
    fi
    rm -f "$stripped_file"
    grep_status=0
    matches="$(grep -nF -e "\"$provider\"" -e "\"$provider/" "$filtered_file")" || grep_status=$?
    rm -f "$filtered_file"
    if [[ $grep_status -eq 2 ]]; then
      echo "::error::Config file '$cfg' could not be searched (grep error); failing closed (exit 2)." >&2
      exit 2
    fi
    if [[ $grep_status -ne 0 && $grep_status -ne 1 ]]; then
      echo "::error::Searching config file '$cfg' failed with unexpected status $grep_status; failing closed (exit 2)." >&2
      exit 2
    fi
    if [[ $grep_status -eq 0 ]]; then
      count="$(printf '%s\n' "$matches" | wc -l)"
      echo "::error::Config file '$cfg' contains $count reference(s) to provider '$provider':" >&2
      while IFS= read -r line; do
        echo "  $line" >&2
      done <<<"$matches"
      provider_matches=$((provider_matches + count))
    fi
  done

  if [[ $provider_matches -gt 0 ]]; then
    echo "::error::Provider '$provider' has $provider_matches active reference(s) across configuration files. Retirement BLOCKED (#5610)." >&2
    total_violations=$((total_violations + provider_matches))
  else
    echo "Retirement gate OK: no references to provider '$provider' found across ${#resolved_configs[@]} config file(s)."
  fi
done

if [[ $total_violations -gt 0 ]]; then
  exit 1
fi

exit 0
