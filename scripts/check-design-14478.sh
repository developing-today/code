#!/usr/bin/env bash
# Scope guard for #14478 slice 1 (design spike: AI tag-suggestions v1).
# Oracle: exit 0 iff the design note exists, states the one-capability
# decision with its safety boundary, cites the closed dependencies, and
# all referenced repo paths resolve — and the working diff touches only
# this doc plus this script (no production implementation).
#
# Fail-closed contract (#23793): no arguments (mirroring the sibling
# check-design-19585.sh guard), and the scope comparison must actually
# run — an unresolvable origin/main or any git diff/status failure is
# a refusal, never a vacuous "diff touches only ..." PASS.
if (($# != 0)); then
  printf 'usage: bash scripts/check-design-14478.sh\n' >&2
  exit 2
fi
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# certify/operate on some other tree than the cwd worktree (#24071,
# the #24007/#23879 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
REPO="$(git rev-parse --show-toplevel)"
DOC="$REPO/doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md"
fail() {
  echo "FAIL: $1" >&2
  exit 1
}
pass() { echo "PASS: $1"; }

# The note and referenced paths must be regular files, not symlinks
# to unrelated files (#24017, mirroring the 19585 guard's #23823
# rule): test -f follows symlinks and certifies any target.
if [ ! -f "$DOC" ] || [ -L "$DOC" ]; then
  fail "design note missing or not a regular file: doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md"
fi

for phrase in \
  "NO-GO for AI inference in v1" \
  "AI-assisted tag suggestions" \
  "Data and safety boundary" \
  "Provider-registry interface" \
  "go-no-go" \
  "#6377" \
  "#1061" \
  "13741" \
  "No production code"; do
  grep -qF "$phrase" "$DOC" || fail "design note missing required phrase: $phrase"
done
pass "design note present with required sections and citations"

for ref in \
  "pkgs/id/book/reference/data-stores.md" \
  "pkgs/id/ARCHITECTURE.md" \
  "pkgs/id/crates/id-native-shell/src/providers.rs" \
  "pkgs/id/crates/id-caps/src/world_caps.rs"; do
  if [ ! -f "$REPO/$ref" ] || [ -L "$REPO/$ref" ]; then
    fail "referenced path is not a regular file: $ref"
  fi
done
pass "all referenced repo paths resolve"

# Spike scope: only the doc and this script may differ from origin/main.
# Each git invocation is checked separately: folding them into one
# command substitution would mask a diff failure behind the status
# exit code and certify scope without comparing anything.
git -C "$REPO" rev-parse --verify -q 'origin/main^{commit}' >/dev/null ||
  fail "origin/main does not resolve; cannot verify spike scope"
if ! committed="$(git -C "$REPO" diff --name-only origin/main...HEAD)"; then
  fail "git diff origin/main...HEAD failed; cannot verify spike scope"
fi
if ! working="$(git -C "$REPO" status --porcelain | cut -c4-)"; then
  fail "git status failed; cannot verify spike scope"
fi
changed="$(printf '%s\n%s\n' "$committed" "$working")"
if echo "$changed" | grep -v '^$' | grep -vE '^(doc/2026-11-24_design_id14478_ai-tag-suggestions-v1\.md|scripts/check-design-14478\.sh)$' | grep -q .; then
  fail "out-of-scope files changed (spike is doc-only): $(echo "$changed" | tr '\n' ' ')"
fi
pass "diff touches only the design note plus this script"

echo "OK: #14478 slice 1 scope guard green"
