#!/usr/bin/env bash
# Contract tests for check-workflows.sh (#5743): the validator passes
# a well-formed workflow and a well-formed composite action, and
# fails — with a diagnostic — on a broken ${{ }} expression, on an
# unknown input to a well-known action, on action metadata with no
# runs section, and on action metadata with an unsupported runtime.
# It also pins the explicit-file contract (#6872): relative FILE args
# resolve against the caller's cwd, and a missing action file reports
# a cannot-read diagnostic instead of a shape misdiagnosis. A
# newline-bearing argument/path cannot forge a verdict line (#24189).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-workflows.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

RC=0
run_check() { # run_check FILE [FILE..]
  RC=0
  bash "$CHECK" "$@" >"$TMP/out" 2>&1 || RC=$?
}

expect_pass() { # expect_pass <name>
  if [ "$RC" -ne 0 ]; then
    echo "FAIL: $1 should have passed check-workflows" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $1 passes"
}

expect_fail() { # expect_fail <name>
  if [ "$RC" -eq 0 ]; then
    echo "FAIL: $1 should have failed check-workflows" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $1 fails"
}

# 1. A well-formed workflow passes.
cat >"$TMP/valid-workflow.yml" <<'EOF'
name: demo
on:
  push:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - run: echo "hello ${{ github.sha }}"
EOF
run_check "$TMP/valid-workflow.yml"
expect_pass "valid workflow"

# 2. A broken ${{ }} expression fails.
cat >"$TMP/bad-expression.yml" <<'EOF'
name: demo
on:
  push:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - run: echo "${{ github.event..name }}"
EOF
run_check "$TMP/bad-expression.yml"
expect_fail "workflow with a broken expression"

# 3. An unknown input to a well-known action fails. Keep checkout v4
# in this fixture because it is in the pinned actionlint's offline database.
cat >"$TMP/bad-input.yml" <<'EOF'
name: demo
on:
  push:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          not-a-real-input: x
EOF
run_check "$TMP/bad-input.yml"
expect_fail "workflow passing an unknown input to actions/checkout"

# 4. A well-formed composite action passes.
mkdir -p "$TMP/good-action"
cat >"$TMP/good-action/action.yml" <<'EOF'
name: demo-action
description: A well-formed composite action fixture.
inputs:
  who:
    description: Who to greet
    required: false
runs:
  using: composite
  steps:
    - run: echo "hello"
      shell: bash
EOF
run_check "$TMP/good-action/action.yml"
expect_pass "valid composite action"

# 5. Action metadata with no runs section fails.
mkdir -p "$TMP/no-runs-action"
cat >"$TMP/no-runs-action/action.yml" <<'EOF'
name: demo-action
description: Missing its runs section entirely.
inputs:
  who:
    description: Who to greet
    required: false
EOF
run_check "$TMP/no-runs-action/action.yml"
expect_fail "action metadata with no runs section"

# 6. Action metadata with an unsupported runtime fails.
mkdir -p "$TMP/bad-using-action"
cat >"$TMP/bad-using-action/action.yml" <<'EOF'
name: demo-action
description: Declares a runtime GitHub does not support.
runs:
  using: banana
  steps:
    - run: echo "hello"
      shell: bash
EOF
run_check "$TMP/bad-using-action/action.yml"
expect_fail "action metadata with runs.using: banana"

# Cases 7-11 exercise the PyYAML branch of the validator (per-runtime
# fields and composite step shapes). The structural fallback is an
# explicitly supported, reduced contract, and workflow-lint.yml
# tolerates PyYAML being unavailable — so these cases run only
# when PyYAML is importable, and are skipped (not failed) otherwise.
if python3 -c 'import yaml' >/dev/null 2>&1; then
  # 7. A node action with no runs.main fails.
  mkdir -p "$TMP/node-no-main-action"
  cat >"$TMP/node-no-main-action/action.yml" <<'EOF'
name: demo-action
description: A node action missing its entry point.
runs:
  using: node20
EOF
  run_check "$TMP/node-no-main-action/action.yml"
  expect_fail "node action with no runs.main"

  # 8. A node action with runs.main passes.
  mkdir -p "$TMP/node-main-action"
  cat >"$TMP/node-main-action/action.yml" <<'EOF'
name: demo-action
description: A node action with its entry point.
runs:
  using: node20
  main: dist/index.js
EOF
  run_check "$TMP/node-main-action/action.yml"
  expect_pass "node action with runs.main"

  # 9. A composite step declaring neither run nor uses fails.
  mkdir -p "$TMP/composite-empty-step-action"
  cat >"$TMP/composite-empty-step-action/action.yml" <<'EOF'
name: demo-action
description: A composite action whose step does nothing.
runs:
  using: composite
  steps:
    - name: not a real step
EOF
  run_check "$TMP/composite-empty-step-action/action.yml"
  expect_fail "composite step with neither run nor uses"

  # 10. Composite steps written as bare strings fail.
  mkdir -p "$TMP/composite-string-steps-action"
  cat >"$TMP/composite-string-steps-action/action.yml" <<'EOF'
name: demo-action
description: A composite action whose steps are strings.
runs:
  using: composite
  steps:
    - echo "hello"
EOF
  run_check "$TMP/composite-string-steps-action/action.yml"
  expect_fail "composite steps as bare strings"

  # 11. A composite run step without shell fails.
  mkdir -p "$TMP/composite-no-shell-action"
  cat >"$TMP/composite-no-shell-action/action.yml" <<'EOF'
name: demo-action
description: A composite action whose run step has no shell.
runs:
  using: composite
  steps:
    - run: echo "hello"
EOF
  run_check "$TMP/composite-no-shell-action/action.yml"
  expect_fail "composite run step without shell"
else
  echo "skip: PyYAML-branch contract cases (PyYAML unavailable; reduced fallback contract)"
fi

# 12. A valid action file passed by RELATIVE path from its own
# directory behaves identically to the absolute-path invocation:
# explicit FILE args resolve against the caller's cwd, not the repo
# root the checker cd'ed to (#6872).
RC=0
(cd "$TMP/good-action" && bash "$CHECK" action.yml >"$TMP/out" 2>&1) || RC=$?
expect_pass "valid composite action by relative path from its own directory"

# 13. A missing action file fails with a cannot-read diagnostic naming
# the file and the OS error — never "invalid YAML" (PyYAML branch) and
# never "unexpected top-level key ''" (fallback branch) (#6872).
run_check "$TMP/no-such-action/action.yml"
expect_fail "missing action file"
if ! grep -q "cannot read action file: No such file or directory" "$TMP/out"; then
  echo "FAIL: missing action file should report a cannot-read diagnostic" >&2
  cat "$TMP/out" >&2
  exit 1
fi
if grep -qE "invalid YAML|unexpected top-level key ''" "$TMP/out"; then
  echo "FAIL: missing action file was misdiagnosed as a shape failure" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: missing action file reports a cannot-read diagnostic"

# 14. Empty and option-like FILE args are usage errors (exit 2), never
# resolved as paths and handed to actionlint; an existing non-regular
# file (FIFO action metadata) is refused before anything opens it.
run_check ""
if [ "$RC" -ne 2 ]; then
  echo "FAIL: empty FILE argument should be a usage error (exit 2), got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: empty FILE argument is a usage error"
run_check --help
if [ "$RC" -ne 2 ]; then
  echo "FAIL: --help should be a usage error (exit 2), got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: option-like FILE argument is a usage error"
mkdir -p "$TMP/fifo-action"
mkfifo "$TMP/fifo-action/action.yml"
RC=0
timeout 10 bash "$CHECK" "$TMP/fifo-action/action.yml" >"$TMP/out" 2>&1 || RC=$?
if [ "$RC" -ne 2 ] || ! grep -q "not a regular file" "$TMP/out"; then
  echo "FAIL: FIFO action file should be refused as non-regular (exit 2), got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: FIFO action file refused before opening"

# Boundary hardening: discovery mode must not pass vacuously when the
# roots are missing/empty, and discovered FIFOs are refused before the
# linter opens them (stub actionlint: the refusal is the script's own).
mkdir -p "$TMP/tree/.github/scripts"
cp "$CHECK" "$TMP/tree/.github/scripts/check-workflows.sh"
printf '#!/bin/sh\nexit 0\n' >"$TMP/stub-actionlint"
chmod +x "$TMP/stub-actionlint"
RC=0
ACTIONLINT_BIN="$TMP/stub-actionlint" timeout 10 bash "$TMP/tree/.github/scripts/check-workflows.sh" >"$TMP/out" 2>&1 || RC=$?
if [ "$RC" -eq 0 ] || ! grep -q "discovery root is missing" "$TMP/out"; then
  echo "FAIL: missing discovery roots should fail named, got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: missing discovery roots fail instead of vacuous OK"
mkdir -p "$TMP/tree/.github/workflows" "$TMP/tree/.github/actions"
RC=0
ACTIONLINT_BIN="$TMP/stub-actionlint" timeout 10 bash "$TMP/tree/.github/scripts/check-workflows.sh" >"$TMP/out" 2>&1 || RC=$?
if [ "$RC" -eq 0 ] || ! grep -q "refusing to pass vacuously" "$TMP/out"; then
  echo "FAIL: empty discovery set should fail named, got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: empty discovery set fails instead of vacuous OK"
mkfifo "$TMP/tree/.github/workflows/x.yml"
RC=0
ACTIONLINT_BIN="$TMP/stub-actionlint" timeout 10 bash "$TMP/tree/.github/scripts/check-workflows.sh" >"$TMP/out" 2>&1 || RC=$?
if [ "$RC" -eq 0 ] || ! grep -q "not a regular file" "$TMP/out"; then
  echo "FAIL: discovered FIFO workflow should be refused, got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: discovered FIFO workflow refused before linting"

# #23883 legs (PyYAML branch where noted).
if python3 -c 'import yaml' >/dev/null 2>&1; then
  mkdir -p "$TMP/dup-key-action"
  cat >"$TMP/dup-key-action/action.yml" <<'EOF'
name: demo-action
description: Duplicate runs key.
runs:
  using: bogus-runtime
runs:
  using: composite
  steps:
    - run: echo hi
      shell: bash
EOF
  run_check "$TMP/dup-key-action/action.yml"
  expect_fail "action metadata with duplicate runs key"
  mkdir -p "$TMP/ws-action"
  cat >"$TMP/ws-action/action.yml" <<'EOF'
name: "   "
description: "  "
runs:
  using: composite
  steps:
    - run: "   "
      uses: actions/checkout@v4
      shell: "  "
EOF
  run_check "$TMP/ws-action/action.yml"
  expect_fail "action metadata with whitespace fields"
  mkdir -p "$TMP/run-uses-action"
  cat >"$TMP/run-uses-action/action.yml" <<'EOF'
name: demo-action
description: Step declares both run and uses.
runs:
  using: composite
  steps:
    - run: echo hi
      uses: actions/checkout@v4
      shell: bash
EOF
  run_check "$TMP/run-uses-action/action.yml"
  expect_fail "composite step with both run and uses"
  mkdir -p "$TMP/traversal-action"
  cat >"$TMP/traversal-action/action.yml" <<'EOF'
name: demo-action
description: Node main escapes the action directory.
runs:
  using: node20
  main: ../../etc/passwd
EOF
  run_check "$TMP/traversal-action/action.yml"
  expect_fail "node action with traversing runs.main"
fi
RC=0
bash "$CHECK" "$TMP/good-action/action.yml" "$TMP/good-action/action.yml" >"$TMP/out" 2>&1 || RC=$?
if [ "$RC" -ne 2 ] || ! grep -q "duplicate file argument" "$TMP/out"; then
  echo "FAIL: duplicate explicit file should be a usage error, got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: duplicate explicit file refused"

# Symlink anchor (#23948): invoking a symlinked copy in discovery mode
# must lint the script's own tree, not the decoy tree (missing roots).
mkdir -p "$TMP/real/.github/scripts" "$TMP/real/.github/workflows" "$TMP/real/.github/actions" "$TMP/decoy/.github/scripts"
cp "$CHECK" "$TMP/real/.github/scripts/check-workflows.sh"
cp "$TMP/valid-workflow.yml" "$TMP/real/.github/workflows/valid.yml"
ln -s "$TMP/real/.github/scripts/check-workflows.sh" "$TMP/decoy/.github/scripts/check-workflows.sh"
RC=0
ACTIONLINT_BIN="$TMP/stub-actionlint" timeout 10 bash "$TMP/decoy/.github/scripts/check-workflows.sh" >"$TMP/out" 2>&1 || RC=$?
if [ "$RC" -ne 0 ] || ! grep -q "actionlint over 1 workflow" "$TMP/out"; then
  echo "FAIL: symlinked invocation should lint the script tree, got $RC" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: symlinked invocation lints the script tree, not the decoy tree"

# Newline-bearing caller values cannot forge a verdict line (#24189):
# diagnostics %q-quote the argument/path, so the forged PASS stays
# escaped on the diagnostic line while the exit code stays 2.
run_check "$(printf -- '-x\nPASS: forged-workflows')"
if [ "$RC" -ne 2 ] || ! grep -q "unexpected argument" "$TMP/out" ||
  grep -q '^PASS: forged-workflows' "$TMP/out"; then
  echo "FAIL: newline-bearing unexpected argument forged a verdict or misreported" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: newline-bearing unexpected argument cannot forge a verdict line"
forge_dir="$TMP/wfdir"$'\n'"PASS: forged-wf2"
mkdir -p "$forge_dir"
run_check "$forge_dir"
if [ "$RC" -ne 2 ] || ! grep -q "is not a regular file" "$TMP/out" ||
  grep -q '^PASS: forged-wf2' "$TMP/out"; then
  echo "FAIL: newline-bearing non-regular path forged a verdict or misreported" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: newline-bearing non-regular path cannot forge a verdict line"
run_check "$forge_dir/action.yml" "$forge_dir/action.yml"
if [ "$RC" -ne 2 ] || ! grep -q "duplicate file argument" "$TMP/out" ||
  grep -q '^PASS: forged-wf2' "$TMP/out"; then
  echo "FAIL: newline-bearing duplicate argument forged a verdict or misreported" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: newline-bearing duplicate argument cannot forge a verdict line"

# The queue compatibility rule applies only to one known diagnostic.
if python3 -c 'import yaml' >/dev/null 2>&1; then
  (
    mkdir -p "$TMP/queues/.git" "$TMP/queues/.github/"{workflows,scripts}
    cp "$CHECK" "$TMP/queues/.github/scripts/"
    cp "$SCRIPT_DIR/../actionlint.yaml" "$TMP/queues/.github/"
    cd "$TMP/queues"
    CHECK="$PWD/.github/scripts/check-workflows.sh"
    target=.github/workflows/id-launchpad-queues.yml
    cat >"$TMP/queues-good.yml" <<'EOF'
name: queues
on: push
concurrency:
  group: build
  queue: single
jobs:
  deploy:
    runs-on: ubuntu-latest
    concurrency:
      group: release
      cancel-in-progress: false
      queue: max
    steps:
      - run: echo checked
EOF
    cp "$TMP/queues-good.yml" "$target"
    run_check "$target"
    expect_pass "valid workflow and job queues"
    grep -q "checked 2 concurrency queue(s)" "$TMP/out"
    for edit in 's/queue: single/queue: bad/' 's/queue: max/queue: [max]/' 's/cancel-in-progress: false/cancel-in-progress: true/' 's/group: release/group: ""/' 's/queue: max/queue: max\n      queue: max/'; do
      sed "$edit" "$TMP/queues-good.yml" >"$target"
      run_check "$target"
      expect_fail "invalid concurrency $edit"
      grep -q "invalid concurrency queue" "$TMP/out"
    done
    for workflow in pm-dispatch daily-codebase-ideation id-explorer-deploy id-launchpad-queues; do
      target=".github/workflows/$workflow.yml"
      cp "$TMP/queues-good.yml" "$target"
      run_check "$target"
      expect_pass "$workflow queue exception"
      grep -q "checked 2 concurrency queue(s)" "$TMP/out"
      sed 's/queue: max/queue: max\n      unrelated: true/' "$TMP/queues-good.yml" >"$target"
      run_check "$target"
      expect_fail "$workflow unrelated concurrency key"
      grep -q 'unexpected key "unrelated"' "$TMP/out"
      sed 's/echo checked/echo ${{ invalid-context.value }}/' "$TMP/queues-good.yml" >"$target"
      run_check "$target"
      expect_fail "$workflow invalid expression"
      grep -q 'invalid-context' "$TMP/out"
    done
  )
fi

echo "check-workflows.test: all contract tests passed"
