#!/usr/bin/env bash
# Focused oracle: mocked gh calls must label each generated issue and invoke
# GitHub's native addSubIssue mutation with that issue and epic #8979; targets
# outside developing-today/code and blank outputs must make no calls, and API
# failures must fail the script visibly.
set -euo pipefail

# Resolve symlinks before anchoring (#24126): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would test the decoy tree's script.
script_path="$(readlink -f "$0")" || script_path=""
if [[ -z $script_path || ! -f $script_path ]]; then
  echo "test-attach-scheduled-issues-to-epic: cannot resolve script path: $0" >&2
  exit 2
fi
root="$(cd "$(dirname "$script_path")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cat >"$tmp/gh" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$GH_CALLS"
if [[ "${FAIL_MUTATION:-0}" == 1 && "$*" == *addSubIssue* ]]; then
  echo '{"errors":[{"message":"denied"}]}'
  exit 1
fi
if [[ "$*" == *'query($owner:String!'* ]]; then
  child=""
  for arg in "$@"; do
    [[ "$arg" == child=* ]] && child="${arg#child=}"
  done
  if [[ -n ${FAIL_CHILD:-} && $child == "$FAIL_CHILD" ]]; then
    echo '{"errors":[{"message":"denied"}]}'
    exit 1
  elif [[ "${BAD_SHAPE:-none}" == numeric ]]; then
    printf '{"data":{"repository":{"parent":{"id":123,"number":8979},"child":{"id":456,"number":%s,"parent":null}}}}\n' "$child"
  elif [[ "${BAD_SHAPE:-none}" == parent-string ]]; then
    printf '{"data":{"repository":{"parent":{"id":"PARENT_ID","number":8979},"child":{"id":"CHILD_%s","number":%s,"parent":"oops"}}}}\n' "$child" "$child"
  elif [[ "${BAD_SHAPE:-none}" == wrong-parent-number ]]; then
    printf '{"data":{"repository":{"parent":{"id":"PARENT_ID","number":42},"child":{"id":"CHILD_%s","number":%s,"parent":null}}}}\n' "$child" "$child"
  elif [[ "${BAD_SHAPE:-none}" == wrong-child-number ]]; then
    printf '{"data":{"repository":{"parent":{"id":"PARENT_ID","number":8979},"child":{"id":"CHILD_%s","number":999999,"parent":null}}}}\n' "$child"
  elif [[ "${EXISTING_PARENT:-none}" == same ]]; then
    printf '{"data":{"repository":{"parent":{"id":"PARENT_ID","number":8979},"child":{"id":"CHILD_%s","number":%s,"parent":{"id":"PARENT_ID","number":8979}}}}}\n' "$child" "$child"
  elif [[ "${EXISTING_PARENT:-none}" == other ]]; then
    printf '{"data":{"repository":{"parent":{"id":"PARENT_ID","number":8979},"child":{"id":"CHILD_%s","number":%s,"parent":{"id":"OTHER_PARENT","number":12}}}}}\n' "$child" "$child"
  else
    printf '{"data":{"repository":{"parent":{"id":"PARENT_ID","number":8979},"child":{"id":"CHILD_%s","number":%s,"parent":null}}}}\n' "$child" "$child"
  fi
elif [[ "$*" == *addSubIssue* ]]; then
  parent=""
  child=""
  for arg in "$@"; do
    [[ "$arg" == issueId=* ]] && parent="${arg#issueId=}"
    [[ "$arg" == subIssueId=* ]] && child="${arg#subIssueId=}"
  done
  number="${child#CHILD_}"
  [[ "$parent" == PARENT_ID ]] || exit 1
  printf '{"data":{"addSubIssue":{"subIssue":{"id":"%s","number":%s}}}}\n' "$child" "$number"
fi
MOCK
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"
export GH_TOKEN=test-token
export GH_CALLS="$tmp/calls"

bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 101 --palette 202 --suggestions 303
for issue in 101 202 303; do
  grep -F "issue edit $issue --repo developing-today/code --add-label epic/scheduled-tasks" "$GH_CALLS" >/dev/null
  grep -F -- "-F child=$issue" "$GH_CALLS" >/dev/null
  grep -F -- "-F subIssueId=CHILD_$issue" "$GH_CALLS" >/dev/null
done
grep -F -- '-F issueId=PARENT_ID' "$GH_CALLS" >/dev/null
[[ "$(grep -c addSubIssue "$GH_CALLS")" == 3 ]]

: >"$GH_CALLS"
bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt '' --palette 202 --suggestions ''
[[ "$(grep -c 'issue edit' "$GH_CALLS")" == 1 ]]

: >"$GH_CALLS"
bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/zettel --bolt 101 --palette 202 --suggestions 303
test ! -s "$GH_CALLS"

: >"$GH_CALLS"
EXISTING_PARENT=same bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 404
grep -F 'issue edit 404 --repo developing-today/code --add-label epic/scheduled-tasks' "$GH_CALLS" >/dev/null
! grep -F addSubIssue "$GH_CALLS" >/dev/null

: >"$GH_CALLS"
if EXISTING_PARENT=other bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 505; then
  echo "expected a conflicting native parent to fail" >&2
  exit 1
fi
! grep -F addSubIssue "$GH_CALLS" >/dev/null
! grep -F 'issue edit 505' "$GH_CALLS" >/dev/null

if FAIL_MUTATION=1 bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 101; then
  echo "expected native relationship failure to fail the script" >&2
  exit 1
fi

workflow="$root/../workflows/pm-scheduled.yml"
caller="$root/../workflows/agents.yml"
grep -F "steps.resolve.outputs.repo == 'developing-today/code'" "$workflow" >/dev/null
grep -F 'BOLT_ISSUE_NUMBER: ${{ steps.bolt.outputs.issue_number }}' "$workflow" >/dev/null
grep -F 'PALETTE_ISSUE_NUMBER: ${{ steps.palette.outputs.issue_number }}' "$workflow" >/dev/null
grep -F 'SUGGESTIONS_ISSUE_NUMBER: ${{ steps.suggestions.outputs.issue_number }}' "$workflow" >/dev/null
grep -F 'issues: write' "$caller" >/dev/null

# Malformed values (#23754) are usage errors with no gh calls, never
# the foreign-repo skip.
: >"$GH_CALLS"
for bad in "--repo --bolt --bolt 5" "--repo developing-today/code --bolt 99999999999999999999999999" "--repo developing-today/code --bolt --palette"; do
  # shellcheck disable=SC2086 # deliberate word-splitting of the arg list
  if bash "$root/attach-scheduled-issues-to-epic.sh" $bad >/dev/null 2>&1; then
    echo "FAIL: malformed invocation accepted: $bad" >&2
    exit 1
  fi
done
test ! -s "$GH_CALLS"

# Repo boundary (#23839): padded/misshapen repo and duplicate issue
# numbers are usage errors with no gh calls, never the foreign skip;
# a case variant of the canonical repo attaches normally.
: >"$GH_CALLS"
for bad in "--repo ' developing-today/code' --bolt 5" "--repo developing-today --bolt 5" "--repo developing-today/code/extra --bolt 5" "--repo developing-today/code --bolt 123 --palette 123" "--repo other/repo --bolt 123 --suggestions 123"; do
  # shellcheck disable=SC2086 # deliberate word-splitting of the arg list
  if eval "bash \"$root/attach-scheduled-issues-to-epic.sh\" $bad" >/dev/null 2>&1; then
    echo "FAIL: malformed invocation accepted: $bad" >&2
    exit 1
  fi
done
test ! -s "$GH_CALLS"

: >"$GH_CALLS"
bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo Developing-Today/Code --bolt 606
grep -F 'issue edit 606 --repo developing-today/code --add-label epic/scheduled-tasks' "$GH_CALLS" >/dev/null

# Token boundary (#23861, #24049): whitespace-only/padded GH_TOKEN
# (ASCII or NBSP/BOM/ZWSP padding) fails
# closed naming GH_TOKEN, with no gh calls and without echoing it.
: >"$GH_CALLS"
for bad_token in "   " " padded-secret" "padded-secret " "$(printf 'pad\tded-secret')" \
  "$(printf '\xc2\xa0padded-secret\xc2\xa0')" "$(printf '\xef\xbb\xbfpadded-secret')" \
  "$(printf '\xe2\x80\x8bpadded-secret\xe2\x80\x8b')" "$(printf '\xc2\xa0')"; do
  set +e
  out=$(GH_TOKEN="$bad_token" bash "$root/attach-scheduled-issues-to-epic.sh" \
    --repo developing-today/code --bolt 707 2>&1)
  code=$?
  set -e
  if [[ $code -eq 0 ]]; then
    echo "FAIL: malformed GH_TOKEN accepted" >&2
    exit 1
  fi
  case "$out" in
  *GH_TOKEN*) ;;
  *)
    echo "FAIL: malformed GH_TOKEN error does not name GH_TOKEN: $out" >&2
    exit 1
    ;;
  esac
  case "$out" in
  *padded-secret* | *ded-secret*)
    echo "FAIL: malformed GH_TOKEN error echoes the token" >&2
    exit 1
    ;;
  esac
done
test ! -s "$GH_CALLS"

# Repo shape (#24022): owner-illegal and dot-only names are usage
# errors with no gh calls, never the foreign-repo skip; a well-formed
# foreign repo still skips with exit 0.
: >"$GH_CALLS"
for bad_repo in '../..' './.' 'foo_bar/baz' 'foo.bar/baz' 'foo-/baz' 'foo/..' 'foo/.' 'foo/...' 'foo/.git'; do
  if bash "$root/attach-scheduled-issues-to-epic.sh" \
    --repo "$bad_repo" --bolt 5 >/dev/null 2>&1; then
    echo "FAIL: misshapen repo accepted: $bad_repo" >&2
    exit 1
  fi
done
test ! -s "$GH_CALLS"
bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo foo-bar/baz_qux.txt --bolt 5 >/dev/null
test ! -s "$GH_CALLS"

# GraphQL shape (#24022): numeric ids, a string parent, and wrong
# parent/child numbers fail cleanly with no mutation or label call.
for shape in numeric parent-string wrong-parent-number wrong-child-number; do
  : >"$GH_CALLS"
  set +e
  out=$(BAD_SHAPE="$shape" bash "$root/attach-scheduled-issues-to-epic.sh" \
    --repo developing-today/code --bolt 808 2>&1)
  code=$?
  set -e
  if [[ $code -eq 0 ]]; then
    echo "FAIL: bad GraphQL shape accepted: $shape" >&2
    exit 1
  fi
  case "$out" in
  *'::error::could not resolve epic and child issue IDs for #808'*) ;;
  *)
    echo "FAIL: bad GraphQL shape error is not clean ($shape): $out" >&2
    exit 1
    ;;
  esac
  ! grep -F addSubIssue "$GH_CALLS" >/dev/null
  ! grep -F 'issue edit' "$GH_CALLS" >/dev/null
done

# Partial progress (#24022): a palette failure must not abandon
# suggestions; the run still exits non-zero.
: >"$GH_CALLS"
if FAIL_CHILD=202 bash "$root/attach-scheduled-issues-to-epic.sh" \
  --repo developing-today/code --bolt 101 --palette 202 --suggestions 303 \
  >/dev/null 2>&1; then
  echo "FAIL: partial failure exited 0" >&2
  exit 1
fi
grep -F 'issue edit 101 --repo developing-today/code --add-label epic/scheduled-tasks' "$GH_CALLS" >/dev/null
grep -F 'issue edit 303 --repo developing-today/code --add-label epic/scheduled-tasks' "$GH_CALLS" >/dev/null
! grep -F 'issue edit 202' "$GH_CALLS" >/dev/null

# Newline-forging (#24237): $0 in the usage line must be %q-quoted; a
# newline-named copy must not forge an ::error:: workflow-command line.
cp "$root/attach-scheduled-issues-to-epic.sh" "$tmp/"$'attach\n::error::FORGED.sh'
set +e
out=$(bash "$tmp/"$'attach\n::error::FORGED.sh' --bogus 1 2>&1)
code=$?
set -e
if [[ $code -ne 2 ]] || printf '%s\n' "$out" | grep -qx '::error::FORGED.sh --repo REPO [--bolt ISSUE] [--palette ISSUE] [--suggestions ISSUE]'; then
  echo "FAIL: newline-bearing $0 forged a log line (exit $code): $out" >&2
  exit 1
fi

# Symlink-decoy regression (#24126): invoking this suite through a
# symlink in a decoy tree (broken attach script, empty workflows)
# must still test the real tree and pass. Guarded against recursion.
if [[ -z ${ATTACH_SYMLINK_DECOY:-} ]]; then
  decoy="$tmp/decoy"
  mkdir -p "$decoy/scripts" "$decoy/workflows"
  printf '#!/usr/bin/env bash\necho decoy attach script >&2\nexit 99\n' >"$decoy/scripts/attach-scheduled-issues-to-epic.sh"
  ln -s "$script_path" "$decoy/scripts/test-attach-scheduled-issues-to-epic.sh"
  ATTACH_SYMLINK_DECOY=1 bash "$decoy/scripts/test-attach-scheduled-issues-to-epic.sh" >/dev/null
fi

echo "scheduled issue lineage test: passed (oracle: mocked label and addSubIssue calls plus workflow wiring)"
