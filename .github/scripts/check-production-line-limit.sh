#!/usr/bin/env bash
# F11.10 regression guard (#1411, split tracked by #808).
#
# Fails when any production .rs file under pkgs/ (or apps/, when it
# exists) exceeds 2500 production lines. Production lines = all lines
# except test code, where test code is any item gated by a cfg
# predicate that requires `test`: plain #[cfg(test)] or a compound
# predicate such as #[cfg(all(test, feature = "world"))] (an all(...)
# that has a test-requiring arm can only compile in test builds).
# An item is an inline `mod tests { ... }` block, an out-of-line
# `mod tests;` declaration, a #[cfg(test)] fn/use, ... This refines
# the #1078 audit method ("lines before the first #[cfg(test)]"),
# which undercounts files that declare out-of-line test modules
# before their production code (e.g. pkgs/id/src/world_session/mod.rs
# declares its test modules at the top) — Codex finding on PR #4709.
# Test files are out of scope entirely: files under a tests/
# directory and files named tests.rs are skipped. Build output is
# out of scope too: target/ directories are pruned at any depth
# under the scanned roots (matching the repo's **/target ignore),
# so a built tree's generated .rs files are never counted.
#
# Grandfather list: files that already exceeded the limit when the
# guard landed. Each entry names the issue that removes it; when the
# file drops under the limit, delete its entry in the same PR.
#
# TypeScript (#12671): production .ts files under a src/ directory
# in pm-stack/ get the same limit. A TypeScript file's tests live in
# their own files, so every line of a production .ts file counts;
# *.test.ts, *.d.ts, files under test/, tests/ or __tests__/, and
# node_modules/ and dist/ are out of scope. Oversize files that
# predate this extension share the grandfather list below.
#
# Usage: check-production-line-limit.sh [ROOT]   (default: repo root)
#
# Argument contract (#3352): the whole command line is the single
# optional positional argument below; anything else is a usage
# error (exit 2) before any work happens.
set -euo pipefail

usage_error() {
  echo "Usage: check-production-line-limit.sh [ROOT]" >&2
  exit 2
}

[[ $# -le 1 ]] || usage_error
# An explicitly empty or option-like ROOT is unaccounted for, not a
# request for the default root: silently substituting the repo root
# would certify a tree the caller never named (#23696).
if [[ $# -eq 1 && (-z $1 || $1 == -*) ]]; then
  usage_error
fi

LIMIT=2500
# Resolve symlinks before anchoring (#23967): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
if [[ $# -eq 1 ]]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [[ -z $script_path ]]; then
    printf 'check-production-line-limit: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi

# A ROOT that is not a directory containing pkgs/ cannot be the
# tree this guard certifies: every scanned root below is skipped
# when absent, so a mistyped ROOT would pass having checked zero
# files (#23696).
if [[ ! -d $ROOT ]]; then
  printf '::error::production-line-guard: root not found: %q\n' "$ROOT"
  exit 1
fi
if [[ ! -d $ROOT/pkgs ]]; then
  printf '::error::production-line-guard: no pkgs/ under root: %q\n' "$ROOT"
  exit 1
fi

# path -> removal issue
declare -A GRANDFATHERED=(
  # Grandfathered 2026-11-11 in the #7089 re-arm landing: each file
  # below was already over the limit when the guard's triggers were
  # restored, so it is grandfathered with a linked split issue,
  # per this guard's convention. The entry is deleted in the same
  # PR that lands the split.
  ["pkgs/id/src/boards.rs"]="#8891"
  # Grandfathered 2026-11-22 when the guard was extended to pm-stack
  # TypeScript (#12671): each was already over the limit when the
  # guard was extended to TypeScript; each split has its own issue
  # (re-pointed 2026-11-23 so every entry names the issue that
  # removes it, per this guard's convention).
  # The id-worlds files below moved from pkgs/id/src/ to
  # pkgs/id/crates/id-worlds/src/ in the id crate restructure; a key
  # must name the file's CURRENT path or the entry silently stops
  # matching (#8894). The contract tests assert every key exists.
  # serve.rs and directory.rs moved again in that restructure - to
  # pkgs/id/crates/id-cli/ and pkgs/id/crates/id-directory/ - and
  # their keys were re-pointed in the #9526 fix; same rule.
  ["pkgs/fleet/crates/fleet-cert/src/cli.rs"]="#28864"
  ["pkgs/fleet/crates/fleet-queue/src/secrets_broker.rs"]="#28864"
  ["pkgs/fleet/crates/fleet-queue/src/turso_queue/admin.rs"]="#28864"
  ["pkgs/fleet/crates/fleet/src/deploy_host.rs"]="#28864"
  ["pkgs/id/crates/id-worlds/src/world/actor/execution.rs"]="#28864"
)

# Count production lines of one file: every line that is not part of
# a test-gated item. Brace counting finds the end of an inline test
# item; a test item terminated by ";" (out-of-line module
# declaration, use, ...) excludes only its own lines; a test item
# whose braces balance on one line (fn helper() {}) excludes only
# that line — skipping must end there, or the production items after
# it are silently discarded (Codex findings on PR #4709). Brace
# counting ignores braces inside // and /* */ comments, "..."
# strings, raw strings, and char literals: a test that builds a
# malformed-JSON string containing "{" must not stretch the skipped
# region over the production code that follows the test module.
# Item termination is judged on that lexical content too, so a
# trailing comment (mod tests; // note) still terminates the item.
production_lines() {
  awk '
    BEGIN {
      rawhash = -1; instring = 0; blockdepth = 0
      skipdepth = 0; pending = 0; count = 0
      q = sprintf("%c", 39)
      pat_u = "^" q "\\\\u\\{[0-9a-fA-F]+\\}" q
      pat_x = "^" q "\\\\x[0-9a-fA-F][0-9a-fA-F]" q
      pat_e = "^" q "\\\\." q
      pat_c = "^" q "[^\\\\" q "]" q
    }
    # scan_braces(s): net { } count of one line, ignoring braces in
    # comments, strings, raw strings, and char literals. Lexer state
    # persists across the lines of one file (one awk run per file).
    function scan_braces(s,   i, c, n, h, rest) {
      n = 0; lastcode = ""; sawbrace = 0
      for (i = 1; i <= length(s); i++) {
        c = substr(s, i, 1)
        if (rawhash >= 0) {
          if (c == "\"" && (rawhash == 0 || (substr(s, i + 1, rawhash) ~ /^#+$/ && length(substr(s, i + 1, rawhash)) == rawhash))) {
            i += rawhash; rawhash = -1
          }
          continue
        }
        if (instring) {
          if (c == "\\") i++
          else if (c == "\"") instring = 0
          continue
        }
        if (blockdepth > 0) {
          if (c == "/" && substr(s, i + 1, 1) == "*") { blockdepth++; i++ }
          else if (c == "*" && substr(s, i + 1, 1) == "/") { blockdepth--; i++ }
          continue
        }
        if (c == "/" && substr(s, i + 1, 1) == "/") break
        if (c == "/" && substr(s, i + 1, 1) == "*") { blockdepth = 1; i++; continue }
        if (c == "\"") { instring = 1; continue }
        if (c == "r") {
          h = 0
          while (substr(s, i + 1 + h, 1) == "#") h++
          if (substr(s, i + 1 + h, 1) == "\"") { rawhash = h; i += 1 + h; continue }
          continue
        }
        if (c == q) {
          rest = substr(s, i)
          if (match(rest, pat_u) || match(rest, pat_x) || match(rest, pat_e) || match(rest, pat_c)) {
            i += RLENGTH - 1
          }
          continue
        }
        if (c != " " && c != "\t") lastcode = c
        if (c == "{") { n++; sawbrace = 1 }
        else if (c == "}") { n--; sawbrace = 1 }
      }
      return n
    }
    # test_only(pred): whitespace-stripped cfg predicate requires a
    # test build: exactly "test", or all(...) with a top-level arm
    # that is itself test_only. any(...) / not(...) / feature arms
    # can compile without test, so they stay production.
    function test_only(p,   inner, i, c, depth, arg) {
      if (p == "test") return 1
      if (p ~ /^all\(/ && p ~ /\)$/) {
        inner = substr(p, 5, length(p) - 5)
        depth = 0; arg = ""
        for (i = 1; i <= length(inner); i++) {
          c = substr(inner, i, 1)
          if (c == "(") depth++
          else if (c == ")") depth--
          if (c == "," && depth == 0) {
            if (test_only(arg)) return 1
            arg = ""; continue
          }
          arg = arg c
        }
        return test_only(arg)
      }
      return 0
    }
    # is_test_attr(line): line carries a #[cfg(...)] attribute whose
    # predicate is test_only.
    function is_test_attr(line,   rest, pred, depth, i, c) {
      if (!match(line, /#\[cfg\(/)) return 0
      rest = substr(line, RSTART + 6)
      depth = 1; pred = ""
      for (i = 1; i <= length(rest); i++) {
        c = substr(rest, i, 1)
        if (c == "(") depth++
        else if (c == ")") { depth--; if (depth == 0) break }
        pred = pred c
      }
      gsub(/[[:space:]]/, "", pred)
      return test_only(pred)
    }
    {
      d = scan_braces($0)
      if (skipdepth > 0) {
        skipdepth += d
        if (skipdepth <= 0) skipdepth = 0
        next
      }
      if (pending) {
        if (d > 0) { pending = 0; skipdepth = d; next }
        if (d < 0) { pending = 0; next }
        if (lastcode == ";") { pending = 0; next }
        if (sawbrace) { pending = 0; next }
        next   # multi-line item header: keep waiting for { or ;
      }
      if (is_test_attr($0)) {
        if (d > 0) skipdepth = d
        else if (d < 0) { }
        else if (lastcode == ";") { }
        else if (sawbrace) { }
        else pending = 1
        next
      }
      count++
    }
    END { print count + 0 }
  ' "$1"
}

fail=0
checked=0

# A symlinked/FIFO/other non-regular *.rs or *.ts is not counted by the
# -type f scans below, so without this check an over-limit file could
# bypass the guard entirely by being a symlink (#23752). Refuse to
# certify a tree containing one in scope.
for base in pkgs apps; do
  [ -d "$ROOT/$base" ] || continue
  while IFS= read -r -d "" file; do
    rel="${file#"$ROOT"/}"
    case "/$rel" in
    */tests/*) continue ;;
    esac
    case "$(basename "$file")" in
    tests.rs) continue ;;
    esac
    printf '::error::production-line-guard: non-regular production source file (symlink/FIFO/other) not counted: %q\n' "$rel"
    fail=1
  done < <(find "$ROOT/$base" -type d -name target -prune -o -name "*.rs" ! -type f ! -type d -print0 | sort -z)
done
if [ -d "$ROOT/pm-stack" ]; then
  while IFS= read -r -d "" file; do
    rel="${file#"$ROOT"/}"
    case "/$rel" in
    */src/*) ;;
    *) continue ;;
    esac
    case "/$rel" in
    */test/* | */tests/* | */__tests__/*) continue ;;
    esac
    case "$(basename "$file")" in
    *.test.ts | *.d.ts) continue ;;
    esac
    printf '::error::production-line-guard: non-regular production source file (symlink/FIFO/other) not counted: %q\n' "$rel"
    fail=1
  done < <(find "$ROOT/pm-stack" -type d \( -name node_modules -o -name dist -o -name target \) -prune -o -name "*.ts" ! -type f ! -type d -print0 | sort -z)
fi

# check_count <rel> <production-lines>: report one file against the
# limit and the grandfather list.
check_count() {
  local rel="$1" prod="$2"
  checked=$((checked + 1))
  if [ "$prod" -gt "$LIMIT" ]; then
    if [ -n "${GRANDFATHERED[$rel]:-}" ]; then
      printf '::warning::GRANDFATHERED %q: %s production lines (limit %s) - split tracked by %s\n' "$rel" "$prod" "$LIMIT" "${GRANDFATHERED[$rel]}"
    else
      printf '::error::OVER LIMIT %q: %s production lines (limit %s) - split the module or, if it predates this guard, grandfather it with a linked split issue (#1411)\n' "$rel" "$prod" "$LIMIT"
      fail=1
    fi
  fi
}

for base in pkgs apps; do
  [ -d "$ROOT/$base" ] || continue
  while IFS= read -r -d "" file; do
    rel="${file#"$ROOT"/}"
    case "/$rel" in
    */tests/*) continue ;;
    esac
    case "$(basename "$file")" in
    tests.rs) continue ;;
    esac
    check_count "$rel" "$(production_lines "$file")"
  done < <(find "$ROOT/$base" -type d -name target -prune -o -name "*.rs" -type f -print0 | sort -z)
done
rs_checked=$checked

# TypeScript (#12671): every line of a production .ts file counts.
if [ -d "$ROOT/pm-stack" ]; then
  while IFS= read -r -d "" file; do
    rel="${file#"$ROOT"/}"
    case "/$rel" in
    */src/*) ;;
    *) continue ;;
    esac
    case "/$rel" in
    */test/* | */tests/* | */__tests__/*) continue ;;
    esac
    case "$(basename "$file")" in
    *.test.ts | *.d.ts) continue ;;
    esac
    check_count "$rel" "$(wc -l <"$file" | tr -d '[:space:]')"
  done < <(find "$ROOT/pm-stack" -type d \( -name node_modules -o -name dist -o -name target \) -prune -o -name "*.ts" -type f -print0 | sort -z)
fi
ts_checked=$((checked - rs_checked))

echo "production-line-guard: checked $rs_checked production .rs files and $ts_checked production .ts files, limit $LIMIT"
if [ "$checked" -eq 0 ]; then
  printf '::error::production-line-guard: checked zero production files under %q - refusing to pass vacuously (#23696)\n' "$ROOT"
  exit 1
fi
if [ "$fail" -ne 0 ]; then
  echo "production-line-guard: FAILED - file(s) over the $LIMIT production-line limit listed above"
  exit 1
fi
echo "production-line-guard: OK"
