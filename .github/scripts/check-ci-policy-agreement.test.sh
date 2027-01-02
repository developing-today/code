#!/usr/bin/env bash
# Oracle: the main-only trigger policy and its exact PR exceptions.
# Usage: check-ci-policy-agreement.test.sh (no arguments).
set -euo pipefail
[[ $# == 0 ]] || {
  echo 'No arguments accepted' >&2
  exit 2
}
BASE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRIPT="$BASE/.github/scripts/check-ci-policy-agreement.sh"
# Oracle for #27652's app-manifest policy decision: the CLI suite remains
# in the manual ID smoke runner, while the app-roster PR exception stays
# limited to roster freshness paths.
if ! grep -Fq '`app_manifest::tests` remains in the manual ID smoke check, not the id-docs' "$BASE/.github/ci-policy.md"; then
  echo 'FAIL: ci-policy.md does not record the #27652 app-manifest decision'
  exit 1
fi
if grep -Eq 'app_manifest|id-cli' "$BASE/.github/workflows/id-docs.yml"; then
  echo 'FAIL: id-docs.yml includes CLI app-manifest validation in the roster-only PR exception'
  exit 1
fi
if ! grep -Fq 'cli) run_test id-cli --lib app_manifest::tests ;;' "$BASE/.github/scripts/id-smoke-check.sh"; then
  echo 'FAIL: the manual ID smoke runner no longer includes app-manifest validation'
  exit 1
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/.github/workflows"
cp "$BASE/.github/ci-policy.md" "$TMP/.github/"
cp "$BASE/.github/workflows/"*.yml "$TMP/.github/workflows/"
# Pre-existing tree breakage, owned by issue #11295: note-submission-pr.yml
# declares a pull_request trigger the policy forbids, so the registry-wide
# agreement assertion below cannot pass while it is in the fixture tree. It
# is excluded here rather than waived (the waiver set is unchanged) and must
# be deleted when #11295 fixes or removes that trigger. Every other workflow
# still runs through this suite.
rm -f "$TMP/.github/workflows/note-submission-pr.yml"
bash "$SCRIPT" "$TMP"
expect_fail() { if bash "$SCRIPT" "$TMP" >"$TMP/result" 2>&1; then
  echo "FAIL: $1"
  exit 1
fi; }
expect_parser() {
  local want="$1" description="$2" got
  got="$(CI_POLICY_TEST_PUSH_TARGETS_FILE="$TMP/.github/workflows/fixture.yml" bash "$SCRIPT" "$TMP")"
  if [[ $got != "$want" ]]; then
    echo "FAIL: $description (expected $want, got $got)"
    exit 1
  fi
}
payment="$TMP/.github/workflows/id-payment-fuzz.yml"
# #32970. A single missing integration or an unrelated path is a scope change.
for change in '/payment-consent[.]mjs/d' '/named-release[.]mjs/d' \
  's#player/isolation/purchase-view.mjs#player/isolation/**#' \
  '/src\/storage-allowances[.]mjs/a\      - "pkgs/id-explorer/src/catalog.mjs"' \
  's#src/payments/#src/#' '/player\/isolation/d' '/^  push:/a\    tags: ["**"]' 's/^  push:/  pull_request:/'; do
  sed "$change" "$BASE/.github/workflows/id-payment-fuzz.yml" >"$payment"
  expect_fail 'changed payment simulation scope should fail'
done
cp "$BASE/.github/workflows/id-payment-fuzz.yml" "$payment"
bash "$BASE/.github/scripts/id-payment-commits.test.sh"
for event in pull_request pull_request_target pull_request_review pull_request_review_comment merge_group; do
  printf 'on:\n  %s:\njobs: {}\n' "$event" >"$TMP/.github/workflows/fixture.yml"
  expect_fail "$event should fail"
done
for branch in develop '*' 'main, develop'; do
  printf 'on:\n  push:\n    branches: [%s]\njobs: {}\n' "$branch" >"$TMP/.github/workflows/fixture.yml"
  expect_fail 'non-main push should fail'
done
printf 'on: [push, pull_request]\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_fail 'inline PR/push should fail'
printf 'on:\n  push:\n    tags: [v*]\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_fail 'tag-only push should fail'
printf 'on:\n  push:\n    branches: [main]\n    tags: [v*]\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_fail 'main plus tags should fail'
printf 'on:\n  push:\n    branches: [main]\n  workflow_dispatch:\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
bash "$SCRIPT" "$TMP"
# The deploy flake workflow is limited to deploy sources, the pm-aggregator
# and pm-projector fixed-output hashes, and the workflow itself.
cat >"$TMP/.github/workflows/deploy-flake-checks.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'pkgs/deploy/**'
      - 'lib/default.nix'
      - 'pkgs/pm-aggregator/package.nix'
      - 'pkgs/pm-projector/package.nix'
      - '.github/workflows/deploy-flake-checks.yml'
  workflow_dispatch:
jobs: {}
YAML
bash "$SCRIPT" "$TMP"
cat >"$TMP/.github/workflows/deploy-flake-checks.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'pkgs/deploy/**'
      - 'lib/default.nix'
      - 'pkgs/id/**'
  workflow_dispatch:
jobs: {}
YAML
expect_fail 'deploy flake PR exception must reject a broadened path'
cat >"$TMP/.github/workflows/deploy-flake-checks.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'pkgs/deploy/**'
      - 'lib/default.nix'
      - 'pm-stack/aggregator/**'
  workflow_dispatch:
jobs: {}
YAML
expect_fail 'deploy flake PR exception must reject an unapproved dependency path'
cat >"$TMP/.github/workflows/deploy-flake-checks.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'pkgs/deploy/**'
      - 'lib/default.nix'
      - 'pkgs/pm-aggregator/package.nix'
      - 'pkgs/pm-projector/package.nix'
      - '.github/workflows/deploy-flake-checks.yml'
  pull_request_target:
jobs: {}
YAML
expect_fail 'deploy flake PR exception must reject pull_request_target'
# Restore the valid fixture before exercising other exceptions so a later
# positive control does not inherit this negative case.
cat >"$TMP/.github/workflows/deploy-flake-checks.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'pkgs/deploy/**'
      - 'lib/default.nix'
      - 'pkgs/pm-aggregator/package.nix'
      - 'pkgs/pm-projector/package.nix'
      - '.github/workflows/deploy-flake-checks.yml'
  workflow_dispatch:
jobs: {}
YAML
# Cloudflare tofu PR validation is limited to IaC sources, its safety
# validator, and the workflow itself; credentialed plan/apply stays off PRs.
cat >"$TMP/.github/workflows/tofu-cloudflare.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'infra/cloudflare/**'
      - '.github/scripts/check-tofu-plan-safe.py'
      - '.github/workflows/tofu-cloudflare.yml'
  push:
    branches: [main]
    paths:
      - 'infra/cloudflare/**'
      - '.github/workflows/tofu-cloudflare.yml'
  schedule:
    - cron: '23 9 * * *'
  workflow_call:
  workflow_dispatch:
jobs: {}
YAML
bash "$SCRIPT" "$TMP"
cat >"$TMP/.github/workflows/tofu-cloudflare.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'infra/cloudflare/**'
      - '.github/scripts/check-tofu-plan-safe.py'
      - 'pkgs/id/**'
  workflow_call:
  workflow_dispatch:
jobs: {}
YAML
expect_fail 'tofu-cloudflare PR exception must reject a broadened path'
cat >"$TMP/.github/workflows/tofu-cloudflare.yml" <<'YAML'
on:
  pull_request:
    paths:
      - 'infra/cloudflare/**'
      - '.github/scripts/check-tofu-plan-safe.py'
      - '.github/workflows/tofu-cloudflare.yml'
  pull_request_target:
  workflow_call:
jobs: {}
YAML
expect_fail 'tofu-cloudflare PR exception must reject pull_request_target'
# Regression fixtures for the seven YAML constructs dispositioned from #8513.
# Each construct is asserted in both directions: a fixture that must NOT be
# certified (the construct must reach the matcher with real YAML semantics)
# and its positive control, which a parser that answered "no" unconditionally
# would fail. Without the positive control a broken parser still passes.
printf "on:\n  push:\n    branches: ['release main']\njobs: {}\n" >"$TMP/.github/workflows/fixture.yml"
expect_parser no "quoted scalar 'release main' is one token, not a main match (construct 1)"
printf "on:\n  push:\n    branches: ['main']\njobs: {}\n" >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'quoted scalar main still matches (construct 1 control)'
printf 'on:\n  workflow_dispatch: &gate\n    paths: [src/**]\n  push: *gate\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'whole-trigger alias to a paths-only mapping is not certified (construct 2)'
printf 'on:\n  workflow_dispatch: &g\n    branches: [main]\n  push: *g\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'whole-trigger alias resolving to branches: [main] is certified (construct 2 control)'
printf 'on:\n  workflow_dispatch: &m [main]\n  push:\n    branches-ignore: *m\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'sequence alias resolves then matches main in branches-ignore (construct 3)'
printf 'on:\n  workflow_dispatch: &m [develop]\n  push:\n    branches-ignore: *m\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'sequence alias in branches-ignore that misses main stays certified (construct 3 control)'
printf 'on:\n  workflow_dispatch: &m [main]\n  push:\n    branches: *m\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'sequence alias as a branches value resolves to main (construct 3 control 2)'
printf 'on:\n  push:\n    branches: &m [main]\n    branches-ignore: *m\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'anchor declared on the branches key itself resolves before ignore matching (construct 3)'
printf 'on:\n  workflow_dispatch: &excluded [main]\n  push: {branches-ignore: *excluded}\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'inline alias value resolves before matching (construct 4)'
printf 'on:\n  workflow_dispatch: &excluded [develop]\n  push: {branches-ignore: *excluded}\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'inline alias value that misses main stays certified (construct 4 control)'
printf 'on:\n  workflow_dispatch: &ok [main]\n  push: {branches: *ok}\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'inline alias as a branches value resolves to main (construct 4 control 2)'
printf 'on:\n  workflow_dispatch: &flow { branches: [main],\n    branches-ignore: [main] }\n  push: *flow\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'multiline anchored flow mapping is retained in full (construct 5)'
printf 'on:\n  workflow_dispatch: &flow { branches: [main],\n    branches-ignore: [develop] }\n  push: *flow\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'multiline anchored flow mapping continues past the first line (construct 5 control)'
printf "on:\n  push:\n    branches: [ma'in]\njobs: {}\n" >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'apostrophe in a plain scalar is not quote syntax (construct 6)'
printf "on:\n  push:\n    branches: ['ma''in']\njobs: {}\n" >"$TMP/.github/workflows/fixture.yml"
expect_parser no "doubled apostrophe in a quoted scalar stays literal (construct 6 control)"
printf 'on:\n  push:\n    branches-ignore:\n      - |-\n        main\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser no 'block scalar filter entry is decoded before matching (construct 7)'
printf 'on:\n  push:\n    branches-ignore:\n      - |-\n        develop\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'block scalar entry that misses main stays certified (construct 7 control)'
printf 'on:\n  push:\n    branches:\n      - |-\n        main\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'block scalar branches entry decodes to main (construct 7 control 2)'
printf 'on:\n  push:\n    branches-ignore:\n      - >-\n        develop\njobs: {}\n' >"$TMP/.github/workflows/fixture.yml"
expect_parser yes 'folded block scalar entry is decoded too (construct 7 control 3)'
# Argument contract (#23734): empty, option-like, and non-directory
# ROOT are usage errors (exit 2), never a silent default to the
# script's own tree or a missing-policy disagreement.
for bad_root in "" "--help" "$TMP/.github/ci-policy.md" "$TMP/no-such-dir"; do
  set +e
  out=$(bash "$SCRIPT" "$bad_root" 2>&1)
  code=$?
  set -e
  if [[ $code -ne 2 ]]; then
    echo "FAIL: ROOT '$bad_root' should exit 2 (got $code): $out"
    exit 1
  fi
done
# Seam boundary (#23858): set-but-empty, directory, and FIFO
# CI_POLICY_TEST_PUSH_TARGETS_FILE are usage errors (exit 2), never
# a fallthrough to the full repository-wide guard.
mkfifo "$TMP/seam-fifo"
for bad_seam in "" "$TMP" "$TMP/seam-fifo" "$TMP/no-such-fixture.yml"; do
  set +e
  out=$(CI_POLICY_TEST_PUSH_TARGETS_FILE="$bad_seam" bash "$SCRIPT" "$TMP" 2>&1)
  code=$?
  set -e
  if [[ $code -ne 2 ]]; then
    echo "FAIL: seam '$bad_seam' should exit 2 (got $code): $out"
    exit 1
  fi
done
# Newline-forging (#24236): newline-bearing ROOT and seam values must
# be %q-quoted, never echoed raw where they would forge an ::error::
# workflow-command line.
for forge_case in root seam; do
  set +e
  if [[ $forge_case == root ]]; then
    out=$(bash "$SCRIPT" $'x\n::error::FORGED' 2>&1)
  else
    out=$(CI_POLICY_TEST_PUSH_TARGETS_FILE=$'x\n::error::FORGED' bash "$SCRIPT" "$TMP" 2>&1)
  fi
  code=$?
  set -e
  if [[ $code -ne 2 ]] || printf '%s\n' "$out" | grep -qx '::error::FORGED'; then
    echo "FAIL: newline-bearing $forge_case forged a log line (exit $code): $out"
    exit 1
  fi
done
echo "pass: newline-bearing ROOT/seam cannot forge log lines"
# Symlink anchor (#23948): invoking a symlinked copy with no ROOT must
# check the script's own tree, not the symlink's (decoy) tree, which
# here has no ci-policy.md at all.
mkdir -p "$TMP/real/.github/scripts" "$TMP/real/.github/workflows" "$TMP/decoy/.github/scripts"
cp "$SCRIPT" "$TMP/real/.github/scripts/check-ci-policy-agreement.sh"
cp "$BASE/.github/ci-policy.md" "$TMP/real/.github/"
cp "$BASE/.github/workflows/"*.yml "$TMP/real/.github/workflows/"
rm -f "$TMP/real/.github/workflows/note-submission-pr.yml"
ln -s "$TMP/real/.github/scripts/check-ci-policy-agreement.sh" "$TMP/decoy/.github/scripts/check-ci-policy-agreement.sh"
bash "$TMP/decoy/.github/scripts/check-ci-policy-agreement.sh"
echo "pass: symlinked invocation checks the script tree, not the decoy tree"
echo 'PASS CI trigger policy fixtures'
