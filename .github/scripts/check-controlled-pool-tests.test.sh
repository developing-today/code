#!/usr/bin/env bash
# Contract tests for check-controlled-pool-tests.sh (#1342).
# Builds fixture roots and asserts the checker passes the good
# fixture and fails each mutated one, naming the broken leg.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-controlled-pool-tests.sh"
REAL_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

# Fixture: copy exactly the files the checker reads from the real
# tree, so the fixture can only drift when the checker gains a leg.
make_fixture() {
  local dest="$1"
  mkdir -p "$dest/doc/agents" "$dest/.github/scripts" \
    "$dest/pkgs/fleet/crates/fleet-queue/src/turso_queue" \
    "$dest/pkgs/fleet/crates/fleet-queue/src/client"
  cp "$REAL_ROOT/doc/agents/controlled-pool-tests.md" "$dest/doc/agents/"
  cp "$REAL_ROOT/doc/agents/controlled-pool-test-template.md" "$dest/doc/agents/"
  cp "$REAL_ROOT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs" "$dest/pkgs/fleet/crates/fleet-queue/src/turso_queue/"
  cp "$REAL_ROOT/pkgs/fleet/crates/fleet-queue/src/turso_queue.rs" "$dest/pkgs/fleet/crates/fleet-queue/src/"
  cp "$REAL_ROOT/pkgs/fleet/crates/fleet-queue/src/client/support.rs" "$dest/pkgs/fleet/crates/fleet-queue/src/client/"
  cp "$REAL_ROOT/pkgs/fleet/crates/fleet-queue/src/client.rs" "$dest/pkgs/fleet/crates/fleet-queue/src/"
}

expect_pass() { # expect_pass <root> <label>
  if bash "$CHECK" "$1" >/dev/null 2>&1; then
    echo "ok: $2 passes"
  else
    note_fail "$2 should pass"
  fi
}

expect_fail() { # expect_fail <root> <label>
  if bash "$CHECK" "$1" >/dev/null 2>&1; then
    note_fail "$2 should fail"
  else
    echo "ok: $2 fails"
  fi
}

GOOD="$TMP/good"
make_fixture "$GOOD"
expect_pass "$GOOD" "unmutated fixture"

MUT="$TMP/no-route-pinning-section"
make_fixture "$MUT"
sed -i '/^## Route pinning$/d' "$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure without the Route pinning section"

MUT="$TMP/no-verdict-field"
make_fixture "$MUT"
sed -i '/Verdict/d' "$MUT/doc/agents/controlled-pool-test-template.md"
expect_fail "$MUT" "template without the Verdict field"

MUT="$TMP/no-separate-session-launch"
make_fixture "$MUT"
sed -i '/Launch each arm as a separate session/d' "$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure without the separate-session launch requirement"

MUT="$TMP/no-claim-model-column"
make_fixture "$MUT"
sed -i '/claim_model TEXT/d' "$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue.rs"
expect_fail "$MUT" "queue code without the claim_model TEXT column"

MUT="$TMP/no-stamp-claim-model"
make_fixture "$MUT"
sed -i '/stamp_claim_model/d' "$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
expect_fail "$MUT" "queue code without stamp_claim_model"

MUT="$TMP/no-derive-telemetry"
make_fixture "$MUT"
sed -i '/derive_completion_telemetry/d' "$MUT/pkgs/fleet/crates/fleet-queue/src/client/support.rs"
expect_fail "$MUT" "queue code without derive_completion_telemetry"

MUT="$TMP/no-last-serving"
make_fixture "$MUT"
sed -i '/lastServing/d' "$MUT/pkgs/fleet/crates/fleet-queue/src/client/support.rs" \
  "$MUT/pkgs/fleet/crates/fleet-queue/src/client.rs"
expect_fail "$MUT" "queue code without the lastServing readout"

# Argument contract (#3352): an extra positional is a usage error,
# exit 2, naming the offender.
set +e
out=$(bash "$CHECK" "$GOOD" extra 2>&1)
code=$?
set -e
if [ "$code" -ne 2 ] || ! printf '%s' "$out" | grep -q "usage error"; then
  note_fail "extra argument should exit 2 with a usage error (got $code)"
else
  echo "ok: extra argument fails as a usage error"
fi

# Argument contract (#23735): empty, option-like, and non-directory
# REPO_ROOT are usage errors (exit 2), never a silent default to
# the script's own tree.
for bad_root in "" "--help" "$GOOD/doc/agents/controlled-pool-tests.md" "$TMP/no-such-dir"; do
  set +e
  out=$(bash "$CHECK" "$bad_root" 2>&1)
  code=$?
  set -e
  if [ "$code" -ne 2 ] || ! printf '%s' "$out" | grep -q "usage error"; then
    note_fail "REPO_ROOT '$bad_root' should exit 2 with a usage error (got $code)"
  else
    echo "ok: REPO_ROOT '$bad_root' fails as a usage error"
  fi
done

# Newline-forging (#24236): newline-bearing extra arguments and
# REPO_ROOT must be %q-quoted, never echoed raw where they would
# forge an ::error:: workflow-command line.
for forge_case in extra root; do
  set +e
  if [ "$forge_case" = extra ]; then
    out=$(bash "$CHECK" "$GOOD" $'x\n::error::FORGED' 2>&1)
  else
    out=$(bash "$CHECK" $'x\n::error::FORGED' 2>&1)
  fi
  code=$?
  set -e
  if [ "$code" -ne 2 ] || printf '%s\n' "$out" | grep -qx '::error::FORGED'; then
    note_fail "newline-bearing $forge_case forged a log line (exit $code)"
  else
    echo "ok: newline-bearing $forge_case cannot forge log lines"
  fi
done

# Heading boundary (#23841): demoted (###) or prefixed
# (## <section>keeping) required headings must fail, not certify.
MUT="$TMP/demoted-headings"
make_fixture "$MUT"
sed -i -E 's/^## (Authorization gate|Batch design|Route pinning|Measurements|Verdict|Records)$/### \1/' \
  "$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with demoted required headings"

MUT="$TMP/prefixed-heading"
make_fixture "$MUT"
sed -i 's/^## Verdict$/## Verdicts and more/' \
  "$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with prefixed Verdict heading"

# Comment-only boundary (#23859): required template fields inside
# an HTML comment, and code references inside // or /* */ comments,
# must fail, not certify.
MUT="$TMP/comment-only-template-fields"
make_fixture "$MUT"
python3 - "$MUT/doc/agents/controlled-pool-test-template.md" <<'PYEOF'
import pathlib, sys
fields = ["Flag issue", "Candidate route", "Incumbent route",
          "Tasks per arm", "Completion", "Wall-clock", "Tokens",
          "Stalls/nudges", "Rework within 48h", "Verdict",
          "Headroom evidence"]
p = pathlib.Path(sys.argv[1]); txt = p.read_text()
for f in fields:
    txt = txt.replace(f, "X")
p.write_text(txt + "\n<!-- " + " ".join(fields) + " -->\n")
PYEOF
expect_fail "$MUT" "template with fields only in an HTML comment"

MUT="$TMP/comment-only-code-refs"
make_fixture "$MUT"
sed -i 's/stamp_claim_model/REMOVED/g' "$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
printf '\n// stamp_claim_model (removed)\n' >>"$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
sed -i 's/claim_model TEXT/REMOVED/g' "$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue.rs"
printf '\n/* claim_model TEXT (removed) */\n' >>"$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue.rs"
sed -i 's/derive_completion_telemetry/REMOVED/g; s/lastServing/REMOVED/g' \
  "$MUT/pkgs/fleet/crates/fleet-queue/src/client/support.rs" \
  "$MUT/pkgs/fleet/crates/fleet-queue/src/client.rs"
printf '\n// derive_completion_telemetry lastServing (removed)\n' >>"$MUT/pkgs/fleet/crates/fleet-queue/src/client/support.rs"
printf '\n// lastServing (removed)\n' >>"$MUT/pkgs/fleet/crates/fleet-queue/src/client.rs"
expect_fail "$MUT" "queue code with references only in comments"

MUT="$TMP/comment-only-launch-requirement"
make_fixture "$MUT"
sed -i 's/Launch each arm as a separate session/REMOVED/' "$MUT/doc/agents/controlled-pool-tests.md"
printf '\n<!-- Launch each arm as a separate session -->\n' >>"$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with launch requirement only in an HTML comment"


# Inline block-comment boundary (#23894): a /* needle */ after code
# on the same line, and a nested block comment, must fail.
MUT="$TMP/inline-block-comment-code-refs"
make_fixture "$MUT"
sed -i 's/stamp_claim_model/REMOVED/g' "$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
printf '\nfn x() {} /* stamp_claim_model */\n' >>"$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
sed -i 's/derive_completion_telemetry/REMOVED/g' "$MUT/pkgs/fleet/crates/fleet-queue/src/client/support.rs"
printf '\nfn y() {} /* outer /* derive_completion_telemetry */ still comment */\n' >>"$MUT/pkgs/fleet/crates/fleet-queue/src/client/support.rs"
expect_fail "$MUT" "queue code with references only in inline block comments"

# A /* inside a string/raw-string/char literal must not swallow the
# real reference after it (#23894): this fixture must still pass.
MUT="$TMP/comment-markers-in-literals"
make_fixture "$MUT"
sed -i 's/stamp_claim_model/REMOVED/g' "$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs"
cat >>"$MUT/pkgs/fleet/crates/fleet-queue/src/turso_queue/claim.rs" <<'RSEOF'
const GLOB: &str = "user/*";
const RAW: &str = r#"/* not a comment"#;
const QUOTE: char = '"';
const SLASHES: &str = "// not a comment";
fn stamp_claim_model() {}
RSEOF
expect_pass "$MUT" "queue code with comment markers inside literals"

# Fenced-code boundary (#23894): required template fields inside a
# backtick or tilde fence must fail, not certify.
for fence in '```' '~~~'; do
  MUT="$TMP/fenced-template-fields-$fence"
  make_fixture "$MUT"
  FENCE="$fence" python3 - "$MUT/doc/agents/controlled-pool-test-template.md" <<'PYEOF2'
import os, pathlib, sys
fields = ["Flag issue", "Candidate route", "Incumbent route",
          "Tasks per arm", "Completion", "Wall-clock", "Tokens",
          "Stalls/nudges", "Rework within 48h", "Verdict",
          "Headroom evidence"]
p = pathlib.Path(sys.argv[1]); txt = p.read_text()
for f in fields:
    txt = txt.replace(f, "X")
fence = os.environ["FENCE"]
p.write_text(txt + "\n" + fence + "\n" + " ".join(fields) + "\n" + fence + "\n")
PYEOF2
  expect_fail "$MUT" "template with fields only in a $fence fence"
done

# Fenced headings / launch requirement (#23894): demoted real
# headings plus the ## forms quoted in a fence must fail.
MUT="$TMP/fenced-headings"
make_fixture "$MUT"
sed -i -E 's/^## (Authorization gate|Batch design|Route pinning|Measurements|Verdict|Records)$/### \1/' \
  "$MUT/doc/agents/controlled-pool-tests.md"
printf '\n```\n## Authorization gate\n## Batch design\n## Route pinning\n## Measurements\n## Verdict\n## Records\n```\n' \
  >>"$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with required headings only in a fence"

MUT="$TMP/fenced-launch-requirement"
make_fixture "$MUT"
sed -i 's/Launch each arm as a separate session/REMOVED/' "$MUT/doc/agents/controlled-pool-tests.md"
printf '\n```\nLaunch each arm as a separate session\n```\n' >>"$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with launch requirement only in a fence"

# Indented-code boundary (#23933): required template fields, the
# launch requirement, or required headings surviving only in a
# 4-space/tab indented code block must fail, not certify.
MUT="$TMP/indented-template-fields"
make_fixture "$MUT"
python3 - "$MUT/doc/agents/controlled-pool-test-template.md" <<'PYEOF3'
import pathlib, sys
fields = ["Flag issue", "Candidate route", "Incumbent route",
          "Tasks per arm", "Completion", "Wall-clock", "Tokens",
          "Stalls/nudges", "Rework within 48h", "Verdict",
          "Headroom evidence"]
p = pathlib.Path(sys.argv[1]); txt = p.read_text()
for f in fields:
    txt = txt.replace(f, "X")
p.write_text(txt + "\n\n" + "".join("    " + f + "\n" for f in fields))
PYEOF3
expect_fail "$MUT" "template with fields only in an indented code block"

MUT="$TMP/indented-launch-requirement"
make_fixture "$MUT"
sed -i 's/Launch each arm as a separate session/REMOVED/' "$MUT/doc/agents/controlled-pool-tests.md"
printf '\n\n\tLaunch each arm as a separate session\n' >>"$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with launch requirement only in an indented code block"

MUT="$TMP/indented-headings"
make_fixture "$MUT"
sed -i -E 's/^## (Authorization gate|Batch design|Route pinning|Measurements|Verdict|Records)$/### \1/' \
  "$MUT/doc/agents/controlled-pool-tests.md"
printf '\n\n    ## Authorization gate\n    ## Batch design\n    ## Route pinning\n    ## Measurements\n    ## Verdict\n    ## Records\n' \
  >>"$MUT/doc/agents/controlled-pool-tests.md"
expect_fail "$MUT" "procedure with required headings only in an indented code block"

# Symlink-decoy anchor (#24089): invoking through a symlink in a
# decoy tree (no required files) with no REPO_ROOT argument must
# judge the script's own (good) tree, not the symlink's tree.
SYM_GOOD="$TMP/symlink-good"
make_fixture "$SYM_GOOD"
cp "$CHECK" "$SYM_GOOD/.github/scripts/check-controlled-pool-tests.sh"
mkdir -p "$TMP/decoy/.github/scripts"
ln -s "$SYM_GOOD/.github/scripts/check-controlled-pool-tests.sh" \
  "$TMP/decoy/.github/scripts/check-controlled-pool-tests.sh"
if bash "$TMP/decoy/.github/scripts/check-controlled-pool-tests.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation judges script tree, not decoy"
else
  note_fail "symlinked invocation should judge script tree, not decoy"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-controlled-pool-tests tests: FAIL — $failures failure(s)"
  exit 1
fi
echo "check-controlled-pool-tests tests: OK"
