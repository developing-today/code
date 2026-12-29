#!/usr/bin/env bash
# Usage: bash scripts/check-rust-hint-invariants.sh (no arguments).
# Contract (#24687): this guard accepts no arguments. It exits 0 only
# when every `unreachable_unchecked()` / `assert_unchecked()` call in
# the repo's Rust sources carries a `// SAFETY:` comment (on the call
# line or within the 3 lines above it) that states the proof and
# references its benchmark justification (the word "benchmark"), and
# no `black_box` use appears in a cryptographic / constant-time
# context (a path containing "crypt" or "constant-time"), where it
# must never be mistaken for a constant-time barrier.
if (($# != 0)); then
  printf 'usage: bash scripts/check-rust-hint-invariants.sh\n' >&2
  exit 2
fi
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# certify/operate on some other tree than the cwd worktree (#24071).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

REPO="$(git rev-parse --show-toplevel)"

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}

violations="$(
  cd "$REPO" && python3 - <<'PY'
import os, re, sys

root = os.getcwd()
unchecked = re.compile(r'\b(unreachable_unchecked|assert_unchecked)\s*\(')
black_box = re.compile(r'\bblack_box\s*\(')
violations = []
rs_files = []
for dirpath, dirnames, filenames in os.walk(root):
    dirnames[:] = [d for d in dirnames if d not in ('.git', 'target')]
    for name in filenames:
        if name.endswith('.rs'):
            rs_files.append(os.path.join(dirpath, name))

for path in sorted(rs_files):
    rel = os.path.relpath(path, root)
    with open(path, encoding='utf-8', errors='replace') as f:
        lines = f.read().splitlines()
    crypto_ctx = ('crypt' in rel.lower()
                  or 'constant-time' in rel.lower()
                  or 'constant_time' in rel.lower())
    for i, line in enumerate(lines):
        if unchecked.search(line):
            window = lines[max(0, i - 3):i + 1]
            safety = [w for w in window if '// SAFETY:' in w]
            if not safety:
                violations.append(
                    f'{rel}:{i + 1}: unchecked hint call without a '
                    f'// SAFETY: proof')
            elif not any('benchmark' in w.lower() for w in window):
                violations.append(
                    f'{rel}:{i + 1}: // SAFETY: proof for unchecked hint '
                    f'call does not reference a benchmark justification')
        if crypto_ctx and black_box.search(line):
            violations.append(
                f'{rel}:{i + 1}: black_box used in a cryptographic / '
                f'constant-time context; black_box is not a constant-time '
                f'barrier')

for v in violations:
    print(v)
sys.exit(1 if violations else 0)
PY
)" || fail "rust hint invariant violations:
$violations"

printf 'PASS: no unchecked hint call lacks a // SAFETY: proof with benchmark justification; no black_box in a cryptographic/constant-time context\n'
