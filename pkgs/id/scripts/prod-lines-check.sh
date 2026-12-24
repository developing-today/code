#!/usr/bin/env bash
# Production module-size guard for F11.10 (issue #1411).
#
# Fails when any production Rust file under pkgs/id exceeds 2,500
# production lines, where production = lines before the first
# test-module boundary line (the #1078 audit method): a line that is
# exactly `#[cfg(test)]`, or a `#[cfg(all(test, ...))]` gate — a test
# module with extra conditions (e.g. world_compile.rs's
# `#[cfg(all(test, feature = "sandbox"))]` tests, #16632) is test
# code, not production. Test-only files stay
# out of scope: the package-root `tests/` tree (cargo integration
# tests), vendored third-party code, and the module-gated test modules
# in TEST_ONLY below.
#
# Grandfathered over-limit files live in grandfather_allowance() as
# path|allowance|reason rows. The allowance is a ceiling that must only
# shrink: any growth fails, and deleting the entry (once the split
# lands) makes the plain 2,500 limit apply.
#
# Rows are keyed in package-relative `src/...` form. Before lookup a
# scanned path is normalized by stripping a leading `crates/<crate>/`
# (#10603), so the same row guards a module in the pre-split layout and
# after the crate split, and moving a file between crates does not
# silently disable its allowance or test-only exemption.
#
# Test seams (used by prod-lines-check-test.sh, not in CI):
#   PROD_LINES_ROOT   scan this tree instead of pkgs/id
#   PROD_LINES_LIMIT  compare against this limit instead of 2,500
set -euo pipefail

usage() {
  printf 'usage: %s\n' "$(basename "$0")" >&2
}

if [[ $# -ne 0 ]]; then
  printf '%s: unexpected argument: %s\n' "$(basename "$0")" "$1" >&2
  usage
  exit 2
fi

# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "prod-lines-check: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
pkg_dir="$(cd "$(dirname "$script_path")/.." && pwd)"
# Explicitly-empty seam env is a caller error, not a request for the
# default: silently substituting the default certifies a tree/limit
# the caller never named.
if [[ ${PROD_LINES_ROOT+x} && -z $PROD_LINES_ROOT ]]; then
  echo "prod-lines-check: PROD_LINES_ROOT must not be empty" >&2
  exit 2
fi
if [[ ${PROD_LINES_LIMIT+x} && -z $PROD_LINES_LIMIT ]]; then
  echo "prod-lines-check: PROD_LINES_LIMIT must not be empty" >&2
  exit 2
fi
root="${PROD_LINES_ROOT:-$pkg_dir}"
root="$(cd "$root" && pwd)"
limit="${PROD_LINES_LIMIT:-2500}"

# A non-integer or overflowing limit makes the `[ -gt ]` comparison
# below error out, which the elif treats as false: every file passes
# and the guard silently disables itself. Refuse anything that is not
# a positive decimal integer in a sane range before scanning (#23642).
case "$limit" in
'' | *[!0-9]*)
  echo "prod-lines-check: PROD_LINES_LIMIT must be a positive integer, got: $limit" >&2
  exit 2
  ;;
esac
# Normalize leading zeroes so the range check and comparisons see the
# decimal value (08 is eight, not an octal error).
while [[ ${#limit} -gt 1 && ${limit:0:1} == 0 ]]; do
  limit="${limit#0}"
done
if [[ ${#limit} -gt 9 || $limit -eq 0 ]]; then
  echo "prod-lines-check: PROD_LINES_LIMIT must be a positive integer, got: ${PROD_LINES_LIMIT:-}" >&2
  exit 2
fi

# Grandfathered over-limit production files: path|allowance|reason.
# Allowance is lines of production code, not total lines.
#
# Dropped 2026-11-16 (#10603, crate split): `src/cli.rs`, `src/web/routes.rs`
# and `src/web/markdown.rs` no longer exist at those paths and their
# successors are under the plain limit (routes.rs is now 2,096 production
# lines, markdown.rs 1,196; id-cli's modules were split out), so their
# allowances guarded nothing. Add a row only for a file that is over the
# plain limit today.
grandfather_allowance() {
  case "$1" in
  crates/id-directory/src/directory.rs)
    # Migrated from `src/directory.rs` after the crate split (#10603).
    # Baseline allowance 2026-11-08 at 2,610 production lines (Codex P1
    # baseline disposition on PR #7187: explicit allowances at exact
    # current counts so the guard lands as a ratchet). The F11.10 split
    # that shrinks it is tracked in #1438. Any growth fails.
    printf '2610|F11.10 split tracked in #1438 — allowance must only shrink'
    return 0
    ;;
  esac
  return 1
}

# Test-only production-tree files with no in-file #[cfg(test)] marker
# (module-gated via `#[cfg(test)] mod <name>;` in the parent module):
# path|reason.
test_only_reason() {
  case "$1" in
  src/encryption/tests.rs)
    printf 'module-gated test module (#[cfg(test)] mod tests in src/encryption/mod.rs)'
    return 0
    ;;
  src/world_session/tests.rs)
    printf 'module-gated test module (#[cfg(test)] mod tests in src/world_session/mod.rs)'
    return 0
    ;;
  src/cli/tests.rs)
    printf 'module-gated test module (#[cfg(test)] mod tests in src/cli/mod.rs)'
    return 0
    ;;
  src/groups/tests.rs)
    printf 'module-gated test module (#[cfg(test)] mod tests in src/groups/mod.rs)'
    return 0
    ;;
  src/blob_migration/tests.rs)
    printf 'module-gated test module (#[cfg(test)] mod tests in src/blob_migration/mod.rs)'
    return 0
    ;;
  esac
  return 1
}

# Package-relative lookup key: strip a leading `crates/<crate>/` so rows
# stay valid across the crate split (#10603).
normalize_rel() {
  local rel="$1"
  if [[ $rel == crates/*/* ]]; then
    rel="${rel#crates/}"
    printf '%s' "${rel#*/}"
  else
    printf '%s' "$rel"
  fi
}

# Rows may be keyed by their real path (post-split) or by the normalized
# `src/...` form (pre-split and across crate moves): try exact first.
match_grandfather() {
  grandfather_allowance "$1" || grandfather_allowance "$(normalize_rel "$1")"
}

match_test_only() {
  test_only_reason "$1" || test_only_reason "$(normalize_rel "$1")"
}

is_skipped_dir() {
  case "$1" in
  tests/* | vendor/* | target/* | node_modules/* | .git/*) return 0 ;;
  esac
  return 1
}

prod_lines() {
  awk 'BEGIN { n = 0 } /^[[:space:]]*#\[cfg\((test\)\]|all\(test[,\)])/ { exit } { n++ } END { print n }' "$1"
}

scanned=0
skipped_test_only=0
violations=0
max_file=""
max_lines=0
grandfather_hits=0

# Match directory names below the package only. Fleet checks out under
# .../target/pkgs/id, where an absolute */target/* filter hides every file.
scan_tree() {
  find "$root" -mindepth 1 \( -type d \( -name target -o -name node_modules -o -name .git \) -prune \) -o "$@" -print0
}

# Capture both find listings with find's exit status checked (#23799):
# inside a process substitution a failed find (unreadable subtree) is
# invisible and the guard passes having scanned only part of the tree.
# NUL-delimited so a newline in a path cannot split one entry in two.
listing_dir="$(mktemp -d)"
trap 'rm -rf "$listing_dir"' EXIT
if ! scan_tree -type l |
  sort -z >"$listing_dir/links"; then
  echo "::error::prod-lines-check: cannot list symlinks under $root — refusing to certify a partial scan" >&2
  exit 2
fi
if ! scan_tree -name '*.rs' |
  sort -z >"$listing_dir/files"; then
  echo "::error::prod-lines-check: cannot list .rs files under $root — refusing to certify a partial scan" >&2
  exit 2
fi

# A symlinked directory under crates/ or a src/ tree hides production
# files from find (which does not descend it); top-level convenience
# links (doc, docs, thoughts) point outside the package and are not
# production trees. Name the hiding link instead of passing over it.
while IFS= read -r -d '' link; do
  rel_link="${link#"$root"/}"
  case "$rel_link" in
  crates/* | src/* | */src/*)
    if ! linked_rs="$(find -L "$link" -name '*.rs' -print -quit 2>/dev/null)"; then
      echo "::error::prod-lines-check: cannot scan symlinked path $rel_link — refusing to pass over unscanned production code" >&2
      exit 2
    fi
    if [ -n "$linked_rs" ]; then
      echo "::error::prod-lines-check: symlinked directory $rel_link contains .rs files find would not scan — refusing to pass over unscanned production code" >&2
      exit 2
    fi
    ;;
  esac
done <"$listing_dir/links"

while IFS= read -r -d '' file; do
  rel="${file#"$root"/}"
  if [[ ! -f $file ]]; then
    echo "::error::prod-lines-check: $rel is not a regular file; refusing to read it" >&2
    exit 2
  fi
  if is_skipped_dir "$rel"; then
    continue
  fi
  if reason="$(match_test_only "$rel")"; then
    skipped_test_only=$((skipped_test_only + 1))
    echo "test-only: $rel ($reason)"
    continue
  fi
  count="$(prod_lines "$file")"
  scanned=$((scanned + 1))
  if [ "$count" -gt "$max_lines" ]; then
    max_lines="$count"
    max_file="$rel"
  fi
  if entry="$(match_grandfather "$rel")"; then
    grandfather_hits=$((grandfather_hits + 1))
    allowance="${entry%%|*}"
    greason="${entry#*|}"
    if [ "$count" -gt "$allowance" ]; then
      violations=$((violations + 1))
      echo "::error file=$rel::grandfathered file grew: $count production lines (allowance $allowance — $greason)"
    else
      echo "grandfathered: $rel at $count production lines (allowance $allowance — $greason)"
    fi
  elif [ "$count" -gt "$limit" ]; then
    violations=$((violations + 1))
    echo "::error file=$rel::$rel has $count production lines (limit $limit) — split the module per F11.10 (#1411)"
  fi
done <"$listing_dir/files"

if [ "$scanned" -eq 0 ]; then
  echo "::error::prod-lines-check found no .rs files under $root — the scan is broken, refusing to pass" >&2
  exit 2
fi

echo "prod-lines-check: $scanned production files scanned (limit $limit), largest $max_file at $max_lines lines, $skipped_test_only test-only skips, $grandfather_hits grandfathered"
if [ "$violations" -ne 0 ]; then
  echo "prod-lines-check: $violations file(s) over the limit" >&2
  exit 1
fi
echo "prod-lines-check passed"
