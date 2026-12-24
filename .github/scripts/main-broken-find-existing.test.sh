#!/usr/bin/env bash
# Tests for main-broken-find-existing.sh (#9546): a fake gh on PATH
# serves a canned issue list; the replay case at the end is the
# acceptance scenario from #9546 -- two watcher firings for the same
# run id must produce exactly one issue and one dispatch decision.
set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/main-broken-find-existing.sh"
WATCHER_YML="$(cd "$(dirname "${BASH_SOURCE[0]}")/../workflows" && pwd)/main-broken.yml"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/bin"

cat >"$TMP/bin/gh" <<'GH'
#!/usr/bin/env bash
# Fake gh: only the paginated issue-list API request is supported. It
# emits canned API pages in gh's --slurp output shape.
if [ "$1" = "api" ] && [ "$2" = "--paginate" ] && [ "$3" = "--slurp" ] \
  && [ "$4" = "repos/developing-today/code/issues?state=all&labels=main-broken&per_page=100" ]; then
  jq -c 'if all(.[]; type == "array") then . else [.] end' "$FAKE_ISSUES_JSON"
  exit 0
fi
echo "fake gh: unsupported invocation: $*" >&2
exit 1
GH
chmod +x "$TMP/bin/gh"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

find_existing() { # $1 = issues json file
  PATH="$TMP/bin:$PATH" FAKE_ISSUES_JSON="$1" \
    GH_REPO=developing-today/code BID=f846e6189265 RUN_ID=43392267205 \
    bash "$SCRIPT"
}

# Case 1: nothing filed yet -> no match (the firing creates the issue).
echo '[]' >"$TMP/none.json"
[ -z "$(find_existing "$TMP/none.json")" ] || fail "empty list must match nothing"

# Case 2: open issue carrying the Breakage-ID -> append target.
cat >"$TMP/open-bid.json" <<'JSON'
[{"number": 9528, "state": "open", "body": "Run: https://github.com/developing-today/code/actions/runs/43399999999\n- Breakage-ID: f846e6189265\n"}]
JSON
[ "$(find_existing "$TMP/open-bid.json")" = "$(printf '9528\topen')" ] || fail "open Breakage-ID match"

# Case 3: open issue carrying this run's URL (different Breakage-ID) -> append.
cat >"$TMP/open-run.json" <<'JSON'
[{"number": 9531, "state": "open", "body": "Run: https://github.com/developing-today/code/actions/runs/43392267205\n- Breakage-ID: 000000000000\n"}]
JSON
[ "$(find_existing "$TMP/open-run.json")" = "$(printf '9531\topen')" ] || fail "open run-id match"

# Case 4: closed issue carrying this run's URL -> comment, never file.
cat >"$TMP/closed-run.json" <<'JSON'
[{"number": 9523, "state": "closed", "body": "Run: https://github.com/developing-today/code/actions/runs/43392267205\n- Breakage-ID: f846e6189265\n"}]
JSON
[ "$(find_existing "$TMP/closed-run.json")" = "$(printf '9523\tclosed')" ] || fail "closed run-id match"

# Case 5: closed issue with only the Breakage-ID (a NEW run recurring)
# must NOT match -- a genuine recurrence files fresh.
cat >"$TMP/closed-bid.json" <<'JSON'
[{"number": 9523, "state": "closed", "body": "Run: https://github.com/developing-today/code/actions/runs/43300000000\n- Breakage-ID: f846e6189265\n"}]
JSON
[ -z "$(find_existing "$TMP/closed-bid.json")" ] || fail "closed Breakage-ID-only must not match"

# Case 6: priority -- an open Breakage-ID match beats a closed run match.
cat >"$TMP/both.json" <<'JSON'
[{"number": 9523, "state": "closed", "body": "Run: https://github.com/developing-today/code/actions/runs/43392267205\n"},
 {"number": 9528, "state": "open", "body": "- Breakage-ID: f846e6189265\n"}]
JSON
[ "$(find_existing "$TMP/both.json")" = "$(printf '9528\topen')" ] || fail "open bid must outrank closed run"

# Acceptance replay (#9546): firing 1 sees no issue and creates #9528;
# firing 2 for the SAME run id must find #9528 open (append), so the
# run yields exactly one issue; and the workflow's dispatch keys are
# keyed on the failing run id, so both firings carry the same
# dedupe_key and the queue dispatches exactly one fix session.
first="$(find_existing "$TMP/none.json")"
[ -z "$first" ] || fail "replay firing 1 must find nothing"
cat >"$TMP/after-create.json" <<'JSON'
[{"number": 9528, "state": "open", "body": "Run: https://github.com/developing-today/code/actions/runs/43392267205\n- Breakage-ID: f846e6189265\n"}]
JSON
second="$(find_existing "$TMP/after-create.json")"
[ "$second" = "$(printf '9528\topen')" ] || fail "replay firing 2 must append to the issue firing 1 created"
grep -Fq 'dedupe_key: main-broken-run-${{ steps.identify.outputs.run_id }}-dispatch-append' "$WATCHER_YML" ||
  fail "append dispatch is not keyed on the failing run id"
grep -Fq 'dedupe_key: main-broken-run-${{ steps.identify.outputs.run_id }}-dispatch-create' "$WATCHER_YML" ||
  fail "create dispatch is not keyed on the failing run id"
grep -Fq "steps.identify.outputs.action == 'comment'" "$WATCHER_YML" ||
  fail "watcher has no comment-only path for closed run matches"

# Case 7 (#23737): a prefix RUN_ID must not match a longer run id,
# and a substring BID must not match a longer Breakage-ID: either
# would append to another run's issue and suppress filing.
find_existing_env() { # $1 = json, $2 = BID, $3 = RUN_ID, rest = args
  local json="$1" bid="$2" run="$3"
  shift 3
  PATH="$TMP/bin:$PATH" FAKE_ISSUES_JSON="$json" \
    GH_REPO=developing-today/code BID="$bid" RUN_ID="$run" \
    bash "$SCRIPT" "$@"
}
[ -z "$(find_existing_env "$TMP/open-run.json" 111111111111 4339226720)" ] ||
  fail "prefix RUN_ID must not match a longer run id"
[ -z "$(find_existing_env "$TMP/open-bid.json" f846e618 43392267205)" ] ||
  fail "substring BID must not match a longer Breakage-ID"
# Positive controls: the exact identifiers still match.
[ "$(find_existing_env "$TMP/open-run.json" 111111111111 43392267205)" = "$(printf '9531\topen')" ] ||
  fail "exact RUN_ID must still match"
[ "$(find_existing_env "$TMP/open-bid.json" f846e6189265 43399999999)" = "$(printf '9528\topen')" ] ||
  fail "exact BID must still match"

# Case 8 (#23737): extra arguments and a non-numeric RUN_ID are
# usage errors (exit 2), not silently ignored.
for spec in "extra-arg" "nonnumeric-run"; do
  set +e
  if [ "$spec" = "extra-arg" ]; then
    find_existing_env "$TMP/none.json" f846e6189265 43392267205 extra >/dev/null 2>&1
  else
    find_existing_env "$TMP/none.json" f846e6189265 abc >/dev/null 2>&1
  fi
  code=$?
  set -e
  [ "$code" -eq 2 ] || fail "$spec should exit 2 (got $code)"
done

# Case 9 (#23828): a misshapen entry (the REST API spells states in lowercase)
# and a misshapen GH_REPO are exit 2, never "no existing issue".
echo '[{"number": 9528, "state": "OPEN", "body": "Breakage-ID: f846e6189265"}]' >"$TMP/upper.json"
for spec in upper badrepo; do
  set +e
  if [ "$spec" = "badrepo" ]; then
    PATH="$TMP/bin:$PATH" FAKE_ISSUES_JSON="$TMP/none.json" \
      GH_REPO="not-a-repo" BID=f846e6189265 RUN_ID=43392267205 \
      bash "$SCRIPT" >/dev/null 2>&1
  else
    find_existing_env "$TMP/$spec.json" f846e6189265 43392267205 >/dev/null 2>&1
  fi
  code=$?
  set -e
  [ "$code" -eq 2 ] || fail "$spec should exit 2 (got $code)"
done

# Case 12: paginate past the former 200-item ceiling, and do not treat
# a pull request carrying the label as a breakage issue.
jq -n '[range(201) | {number: (1000 + .), state: "closed", body: "unrelated"}]' >"$TMP/page-one.json"
cat >"$TMP/page-two.json" <<'JSON'
[{"number": 1300, "state": "open", "body": "Breakage-ID: f846e6189265"}]
JSON
# A page collection models `gh api --paginate --slurp` and exercises a
# match beyond the former first-page limit.
printf '[%s,%s]\n' "$(cat "$TMP/page-one.json")" "$(cat "$TMP/page-two.json")" >"$TMP/paged.json"
[ "$(PATH="$TMP/bin:$PATH" FAKE_ISSUES_JSON="$TMP/paged.json" GH_REPO=developing-today/code BID=f846e6189265 RUN_ID=43392267205 bash "$SCRIPT")" = "$(printf '1300\topen')" ] ||
  fail "matching issue on a later page must be found"
cat >"$TMP/pr-only.json" <<'JSON'
[{"number": 1301, "state": "open", "body": "Breakage-ID: f846e6189265", "pull_request": {"url": "https://api.github.com/repos/developing-today/code/pulls/1301"}}]
JSON
[ -z "$(PATH="$TMP/bin:$PATH" FAKE_ISSUES_JSON="$TMP/pr-only.json" GH_REPO=developing-today/code BID=f846e6189265 RUN_ID=43392267205 bash "$SCRIPT")" ] ||
  fail "pull request must not match as a breakage issue"

# Case 10 (#23987): a zero-padded RUN_ID canonicalizes and still
# matches the canonical run URL (never a duplicate filing); all-zero
# and over-long RUN_IDs and an over-long BID are usage errors.
[ "$(find_existing_env "$TMP/open-run.json" 111111111111 043392267205)" = "$(printf '9531\topen')" ] ||
  fail "zero-padded RUN_ID must match the canonical run URL"
long_bid=$(printf 'a%.0s' $(seq 129))
for spec in zero-run long-run long-bid; do
  set +e
  case "$spec" in
  zero-run) find_existing_env "$TMP/none.json" f846e6189265 000 >/dev/null 2>&1 ;;
  long-run) find_existing_env "$TMP/none.json" f846e6189265 123456789012345678901 >/dev/null 2>&1 ;;
  long-bid) find_existing_env "$TMP/none.json" "$long_bid" 43392267205 >/dev/null 2>&1 ;;
  esac
  code=$?
  set -e
  [ "$code" -eq 2 ] || fail "$spec should exit 2 (got $code)"
done

# Case 11 (#23987): float/negative/zero .number, duplicate numbers,
# and body:false are misshapen (exit 2), never an append target or
# "no existing issue"; equal-rank ties pick the smallest number
# regardless of list order.
echo '[{"number": 1.5, "state": "open", "body": "Breakage-ID: f846e6189265"}]' >"$TMP/float.json"
echo '[{"number": -3, "state": "open", "body": "Breakage-ID: f846e6189265"}]' >"$TMP/neg.json"
echo '[{"number": 0, "state": "open", "body": "Breakage-ID: f846e6189265"}]' >"$TMP/zero.json"
echo '[{"number": 9528, "state": "open", "body": "Breakage-ID: f846e6189265"},{"number": 9528, "state": "closed", "body": "x"}]' >"$TMP/dup.json"
echo '[{"number": 9528, "state": "open", "body": false}]' >"$TMP/bodyfalse.json"
for spec in float neg zero dup bodyfalse; do
  set +e
  find_existing_env "$TMP/$spec.json" f846e6189265 43392267205 >/dev/null 2>&1
  code=$?
  set -e
  [ "$code" -eq 2 ] || fail "$spec should exit 2 (got $code)"
done
cat >"$TMP/tie.json" <<'JSON'
[{"number": 9600, "state": "open", "body": "- Breakage-ID: f846e6189265\n"},
 {"number": 9528, "state": "open", "body": "- Breakage-ID: f846e6189265\n"}]
JSON
[ "$(find_existing "$TMP/tie.json")" = "$(printf '9528\topen')" ] ||
  fail "equal-rank tie must pick the smallest issue number"
# Positive control: body:null (empty body) stays accepted.
echo '[{"number": 9528, "state": "open", "body": null}]' >"$TMP/bodynull.json"
[ -z "$(find_existing "$TMP/bodynull.json")" ] || fail "body:null must be accepted as empty"

echo "main-broken-find-existing.test: all tests passed"
