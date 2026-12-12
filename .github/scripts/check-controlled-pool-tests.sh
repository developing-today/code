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
  echo "check-controlled-pool-tests: usage error: unexpected argument(s): ${*:2}" >&2
  exit 2
fi

# An explicitly empty or option-like REPO_ROOT is likewise a usage
# error, not a request for the default root (#23735).
if [ "$#" -eq 1 ] && { [ -z "$1" ] || [ "${1#-}" != "$1" ]; }; then
  echo "usage: check-controlled-pool-tests.sh [REPO_ROOT]" >&2
  echo "check-controlled-pool-tests: usage error: REPO_ROOT must be a non-empty directory path, got: $1" >&2
  exit 2
fi

ROOT="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
if [ ! -d "$ROOT" ]; then
  echo "check-controlled-pool-tests: usage error: REPO_ROOT is not a directory: $ROOT" >&2
  exit 2
fi
PROC="$ROOT/doc/agents/controlled-pool-tests.md"
TMPL="$ROOT/doc/agents/controlled-pool-test-template.md"
CLAIM="$ROOT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
SCHEMA="$ROOT/pkgs/fleet/crates/fleet-queue/src/turso_queue.rs"
SUPPORT="$ROOT/pkgs/fleet/crates/fleet-queue/src/client/support.rs"
CLIENT="$ROOT/pkgs/fleet/crates/fleet-queue/src/client.rs"

# Comment-only matches do not certify (#23859): a required field or
# code reference that survives only inside a comment is gone for
# every reader the guard protects. md_has strips HTML comments;
# code_has strips Rust // line comments (incl. /// doc comments)
# and line-initial /* */ block comments before matching. (A //
# inside a string literal on the same line as the needle could
# false-strip it; the needles here never share a line with one.)
md_has() { # md_has <file> <needle>
  [ -f "$1" ] || return 1
  NEEDLE="$2" awk '
    BEGIN { needle = ENVIRON["NEEDLE"] }
    { line = $0; out = ""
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
      if (index(out, needle)) found = 1
    }
    END { exit !found }' "$1"
}
code_has() { # code_has <file> <needle>
  [ -f "$1" ] || return 1
  NEEDLE="$2" awk '
    BEGIN { needle = ENVIRON["NEEDLE"] }
    { line = $0; out = ""
      while (length(line)) {
        if (inblock) {
          i = index(line, "*/")
          if (!i) { line = ""; break }
          line = substr(line, i + 2); inblock = 0; continue
        }
        i = index(line, "/*"); j = index(line, "//")
        if (j && (!i || j < i)) { out = out substr(line, 1, j - 1); line = ""; break }
        if (i) {
          # Only a block comment that starts a line (modulo indent)
          # opens a block: a /* inside a string literal (a glob
          # like user/*) must not swallow the rest of the file.
          prefix = out substr(line, 1, i - 1)
          if (prefix ~ /^[ 	]*$/) {
            out = prefix; line = substr(line, i + 2); inblock = 1; continue
          }
          out = prefix "/*"; line = substr(line, i + 2); continue
        }
        out = out line; line = ""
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
  fail "controlled-pool-tests: procedure doc missing: $PROC"
else
  for section in "Authorization gate" "Batch design" "Route pinning" "Measurements" "Verdict" "Records"; do
    # Anchored whole-line level-2 heading (#23841): an unanchored
    # substring match also certifies a demoted '### <section>'
    # (the substring starts at the second '#'), a prefixed
    # '## <section>keeping', or a mid-line mention.
    if ! grep -qE "^## $section[[:space:]]*$" "$PROC"; then
      fail "controlled-pool-tests: procedure doc lacks section: $section"
    fi
  done
  if ! md_has "$PROC" "Launch each arm as a separate session"; then
    fail "controlled-pool-tests: procedure doc lacks the separate-session launch requirement (Route pinning: --pool does not launch a route)"
  fi
fi

# (b) Template fields.
if [ ! -f "$TMPL" ]; then
  fail "controlled-pool-tests: results template missing: $TMPL"
else
  for field in "Flag issue" "Candidate route" "Incumbent route" "Tasks per arm" "Completion" "Wall-clock" "Tokens" "Stalls/nudges" "Rework within 48h" "Verdict" "Headroom evidence"; do
    if ! md_has "$TMPL" "$field"; then
      fail "controlled-pool-tests: template lacks field: $field"
    fi
  done
fi

# (c) Load-bearing code references.
if ! code_has "$CLAIM" "stamp_claim_model"; then
  fail "controlled-pool-tests: stamp_claim_model missing from $CLAIM (route pinning cites it)"
fi
if ! code_has "$SCHEMA" "claim_model TEXT"; then
  fail "controlled-pool-tests: claim_model TEXT column missing from $SCHEMA (route pinning cites it)"
fi
if ! code_has "$SUPPORT" "derive_completion_telemetry"; then
  fail "controlled-pool-tests: derive_completion_telemetry missing from $SUPPORT (arm identity cites it)"
fi
if ! code_has "$SUPPORT" "lastServing" && ! code_has "$CLIENT" "lastServing"; then
  fail "controlled-pool-tests: lastServing readout missing from $SUPPORT and $CLIENT (arm identity cites it)"
fi

if [ "$failures" -ne 0 ]; then
  echo "controlled-pool-tests: FAIL — $failures violation(s)"
  exit 1
fi
echo "controlled-pool-tests: OK — procedure, template and code agree"
