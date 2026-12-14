#!/usr/bin/env bash
# check-controlled-pool-tests.sh — the controlled-pool-tests
# reference guard (#1342, #1334).
#
# The procedure (doc/agents/controlled-pool-tests.md) pins test arms
# by pool route and identifies them from the queue's claim stamps and
# route_usage readout; the results template
# (doc/agents/controlled-pool-test-template.md) carries the per-arm
# measurements a verdict needs. If the queue code renames those
# symbols, or a required section/field goes missing, the procedure
# silently goes stale — a lane would pin an arm the code can no
# longer stamp, or record a verdict the template cannot hold.
#
# This guard fails — naming the offender — when:
#   (a) the procedure doc is missing or lacks a required section
#       (Authorization gate, Batch design, Route pinning,
#       Measurements, Verdict, Records), or its Route pinning
#       section no longer requires launching each arm as a
#       separate session on its managed route before claiming
#       (the Codex P1 on #13419: --pool declares pool identity
#       only and does not launch a route);
#   (b) the template is missing or lacks a required field (flag
#       issue, candidate/incumbent route, tasks per arm, completion,
#       wall-clock, tokens, stalls/nudges, rework within 48h,
#       verdict, headroom evidence);
#   (c) a load-bearing code reference the procedure cites no longer
#       exists: stamp_claim_model, the claim_model TEXT column, or
#       derive_completion_telemetry / lastServing.
#
# Argument contract (#3352): the whole command line is one optional
# positional, REPO_ROOT (default: this repo). Any extra argument is
# a usage error naming the offender, exit 2.
#
# Usage: check-controlled-pool-tests.sh [REPO_ROOT]
# Exit: 0 = procedure, template and code agree; 1 = violations
# (named on stdout); 2 = usage error.
set -euo pipefail

if [ "$#" -gt 1 ]; then
  echo "usage: check-controlled-pool-tests.sh [REPO_ROOT]" >&2
  printf 'check-controlled-pool-tests: usage error: unexpected argument(s):' >&2
  printf ' %q' "${@:2}" >&2
  printf '\n' >&2
  exit 2
fi

# An explicitly empty or option-like REPO_ROOT is likewise a usage
# error, not a request for the default root (#23735).
if [ "$#" -eq 1 ] && { [ -z "$1" ] || [ "${1#-}" != "$1" ]; }; then
  echo "usage: check-controlled-pool-tests.sh [REPO_ROOT]" >&2
  printf 'check-controlled-pool-tests: usage error: REPO_ROOT must be a non-empty directory path, got: %q\n' "$1" >&2
  exit 2
fi

# Resolve symlinks before anchoring (#24089): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
if [ "$#" -eq 1 ]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [ -z "$script_path" ] || [ ! -f "$script_path" ]; then
    printf 'check-controlled-pool-tests: usage error: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi
if [ ! -d "$ROOT" ]; then
  printf 'check-controlled-pool-tests: usage error: REPO_ROOT is not a directory: %q\n' "$ROOT" >&2
  exit 2
fi
PROC="$ROOT/doc/agents/controlled-pool-tests.md"
TMPL="$ROOT/doc/agents/controlled-pool-test-template.md"
CLAIM="$ROOT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
SCHEMA="$ROOT/pkgs/fleet/crates/fleet-queue/src/turso_queue.rs"
SUPPORT="$ROOT/pkgs/fleet/crates/fleet-queue/src/client/support.rs"
CLIENT="$ROOT/pkgs/fleet/crates/fleet-queue/src/client.rs"

# Comment/fence-only matches do not certify (#23859, #23894): a
# required field or code reference that survives only inside a
# comment or a fenced code block is gone for every reader the guard
# protects. md_stripped removes HTML comments and fenced code
# blocks (backtick and tilde fences) and indented code blocks
# (4-space/tab, #23933); code_has strips Rust // line
# comments and nested /* */ block comments anywhere on the line,
# while respecting string literals (a /* inside a string, e.g. the
# user/* glob in client/support.rs, must not swallow the file),
# raw strings, and char literals.
md_stripped() { # md_stripped <file>
  awk '
    function fence_of(line,   s, n, ch) {
      s = line
      sub(/^ {0,3}/, "", s)
      ch = substr(s, 1, 1)
      if (ch != "`" && ch != "~") return ""
      n = 0
      while (substr(s, n + 1, 1) == ch) n++
      if (n < 3) return ""
      rest = substr(s, n + 1)
      # A backtick fence info string may not contain backticks.
      if (ch == "`" && index(rest, "`")) return ""
      fence_rest = rest
      return ch n
    }
    {
      line = $0
      # Indented code block (#23933): a 4-space/tab-indented line is
      # quoted example text, not live procedure/template content, so
      # a field or requirement surviving only there must not certify.
      if (!infence && line ~ /^(    |\t)/) next
      if (infence) {
        f = fence_of(line)
        if (f != "" && substr(f, 1, 1) == fence_ch && substr(f, 2) + 0 >= fence_len \
            && fence_rest ~ /^[ \t]*$/) infence = 0
        next
      }
      if (!incomment) {
        f = fence_of(line)
        if (f != "") {
          infence = 1; fence_ch = substr(f, 1, 1); fence_len = substr(f, 2) + 0
          next
        }
      }
      out = ""
      while (length(line)) {
        if (incomment) {
          i = index(line, "-->")
          if (!i) { line = ""; break }
          line = substr(line, i + 3); incomment = 0; continue
        }
        i = index(line, "<!--")
        if (i) { out = out substr(line, 1, i - 1); line = substr(line, i + 4); incomment = 1; continue }
        out = out line; line = ""
      }
      print out
    }' "$1"
}
md_has() { # md_has <file> <needle>
  [ -f "$1" ] || return 1
  md_stripped "$1" | grep -F -- "$2" >/dev/null
}
code_has() { # code_has <file> <needle>
  [ -f "$1" ] || return 1
  NEEDLE="$2" awk '
    BEGIN { needle = ENVIRON["NEEDLE"] }
    function is_ident(ch) { return ch ~ /[A-Za-z0-9_]/ }
    {
      line = $0; n = length(line); out = ""; i = 1
      while (i <= n) {
        c = substr(line, i, 1); c2 = substr(line, i, 2)
        if (depth > 0) {
          if (c2 == "/*") { depth++; i += 2 }
          else if (c2 == "*/") { depth--; i += 2 }
          else i++
          continue
        }
        if (raw >= 0 && inraw) {
          if (c == "\"" && substr(line, i + 1, raw) == hashes) {
            out = out c hashes; i += 1 + raw; inraw = 0; continue
          }
          out = out c; i++; continue
        }
        if (instring) {
          out = out c
          if (c == "\\" && i < n) { out = out substr(line, i + 1, 1); i += 2 }
          else { if (c == "\"") instring = 0; i++ }
          continue
        }
        if (c2 == "//") break
        if (c2 == "/*") { depth = 1; out = out " "; i += 2; continue }
        prev = (i > 1) ? substr(line, i - 1, 1) : ""
        if (!is_ident(prev)) {
          # Raw / byte strings: r".." r#".."#, br".." br#".."# b".."
          j = i
          if (substr(line, j, 2) == "br") j += 2
          else if (c == "r" || c == "b") j += 1
          if (j > i) {
            k = j; h = 0
            while (substr(line, k, 1) == "#") { h++; k++ }
            if (substr(line, k, 1) == "\"" && (c == "r" || substr(line, i, 2) == "br" || h == 0)) {
              out = out substr(line, i, k - i + 1)
              if (c == "b" && substr(line, i, 2) != "br") instring = 1
              else { inraw = 1; raw = h; hashes = substr(line, j, h) }
              i = k + 1; continue
            }
          }
        }
        if (c == "\"") { instring = 1; out = out c; i++; continue }
        if (c == "'\''") {
          # Char literal (incl. escapes and \u{...}); a bare lifetime
          # tick does not open anything.
          rest = substr(line, i)
          if (rest ~ /^'\''\\u\{[0-9A-Fa-f]+\}'\''/) {
            match(rest, /^'\''\\u\{[0-9A-Fa-f]+\}'\''/)
            out = out substr(rest, 1, RLENGTH); i += RLENGTH; continue
          }
          if (rest ~ /^'\''\\.'\''/ || rest ~ /^'\''[^'\''\\]'\''/) {
            out = out substr(line, i, (substr(line, i + 1, 1) == "\\") ? 4 : 3)
            i += (substr(line, i + 1, 1) == "\\") ? 4 : 3; continue
          }
          out = out c; i++; continue
        }
        out = out c; i++
      }
      if (index(out, needle)) found = 1
    }
    END { exit !found }' "$1"
}

failures=0
fail() {
  echo "::error::$1"
  failures=$((failures + 1))
}

# (a) Procedure sections.
if [ ! -f "$PROC" ]; then
  fail "controlled-pool-tests: procedure doc missing: $(printf '%q' "$PROC")"
else
  for section in "Authorization gate" "Batch design" "Route pinning" "Measurements" "Verdict" "Records"; do
    # Anchored whole-line level-2 heading (#23841) on the
    # fence/comment-stripped text (#23894): an unanchored substring
    # match also certifies a demoted '### <section>' (the substring
    # starts at the second '#'), a prefixed '## <section>keeping',
    # a mid-line mention, or a heading quoted in a fenced block.
    if ! md_stripped "$PROC" | grep -E "^## $section[[:space:]]*$" >/dev/null; then
      fail "controlled-pool-tests: procedure doc lacks section: $section"
    fi
  done
  if ! md_has "$PROC" "Launch each arm as a separate session"; then
    fail "controlled-pool-tests: procedure doc lacks the separate-session launch requirement (Route pinning: --pool does not launch a route)"
  fi
fi

# (b) Template fields.
if [ ! -f "$TMPL" ]; then
  fail "controlled-pool-tests: results template missing: $(printf '%q' "$TMPL")"
else
  for field in "Flag issue" "Candidate route" "Incumbent route" "Tasks per arm" "Completion" "Wall-clock" "Tokens" "Stalls/nudges" "Rework within 48h" "Verdict" "Headroom evidence"; do
    if ! md_has "$TMPL" "$field"; then
      fail "controlled-pool-tests: template lacks field: $field"
    fi
  done
fi

# (c) Load-bearing code references.
if ! code_has "$CLAIM" "stamp_claim_model"; then
  fail "controlled-pool-tests: stamp_claim_model missing from $(printf '%q' "$CLAIM") (route pinning cites it)"
fi
if ! code_has "$SCHEMA" "claim_model TEXT"; then
  fail "controlled-pool-tests: claim_model TEXT column missing from $(printf '%q' "$SCHEMA") (route pinning cites it)"
fi
if ! code_has "$SUPPORT" "derive_completion_telemetry"; then
  fail "controlled-pool-tests: derive_completion_telemetry missing from $(printf '%q' "$SUPPORT") (arm identity cites it)"
fi
if ! code_has "$SUPPORT" "lastServing" && ! code_has "$CLIENT" "lastServing"; then
  fail "controlled-pool-tests: lastServing readout missing from $(printf '%q' "$SUPPORT") and $(printf '%q' "$CLIENT") (arm identity cites it)"
fi

if [ "$failures" -ne 0 ]; then
  echo "controlled-pool-tests: FAIL — $failures violation(s)"
  exit 1
fi
echo "controlled-pool-tests: OK — procedure, template and code agree"
