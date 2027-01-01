#!/usr/bin/env bash
# Recover only the Android leg of a verified, still-live main deployment.
set -euo pipefail
[[ $GITHUB_EVENT_NAME == workflow_dispatch && $GITHUB_REF == refs/heads/main ]]
[[ $GITHUB_REPOSITORY == developing-today/code && $RECOVER_RUN =~ ^[1-9][0-9]{0,16}$ ]]
repo="repos/$GITHUB_REPOSITORY"
run="$repo/actions/runs/$RECOVER_RUN"
live=$(curl -fsS --max-time 30 https://id-launchpad.developing-today.workers.dev/version | jq -er .version)
[[ $live =~ ^[0-9a-f]{40}$ ]]

gh api "$run" | jq -e --arg sha "$live" --arg repo "$GITHUB_REPOSITORY" --argjson id "$RECOVER_RUN" '
    .id == $id and .event == "push" and .head_branch == "main" and .head_sha == $sha
    and .path == ".github/workflows/id-explorer-deploy.yml" and .run_attempt == 1
    and .status == "completed" and .conclusion == "failure"
    and .repository.full_name == $repo and .head_repository.full_name == $repo'
gh api "$repo/compare/$live...$GITHUB_SHA?per_page=1" | jq -e '.status == "ahead" or .status == "identical"'
gh api "$run/jobs?per_page=100" | jq -e '
    def job($name; $result):
      [.jobs[] | select(.name == $name) | .conclusion] == [$result];
    .total_count == (.jobs | length)
    and job("candidate"; "success")
    and job("apps: build and check browser assets"; "success")
    and job("publish: release and verify the public Launchpad"; "success")
    and job("deploy: release the id-explorer Worker"; "success")
    and job("android: test and package the same offline apps as an unsigned signing input"; "failure")
    and job("android-publish: sign and release the Launchpad APK"; "skipped")
    and ([.jobs[] | select(.conclusion != "success")] | length == 2)'

asset=$(gh api "$run/artifacts?per_page=100" | jq -ce --arg sha "$live" --argjson id "$RECOVER_RUN" '
    [.artifacts[] | select(.name == "id-browser-apps")] | select(length == 1) | .[0] |
    select(.workflow_run.id == $id and .workflow_run.head_sha == $sha and .expired == false
      and .workflow_run.head_repository_id == .workflow_run.repository_id
      and .size_in_bytes > 0 and .size_in_bytes <= 268435456
      and (.digest | test("^sha256:[a-f0-9]{64}$")))')
id=$(jq -er .id <<<"$asset")
digest=$(jq -er '.digest | sub("^sha256:";"")' <<<"$asset")
archive=$(mktemp)
trap 'rm -f -- "$archive"' EXIT
gh api "$repo/actions/artifacts/$id/zip" >"$archive"
echo "$digest  $archive" | sha256sum --check -
cd pkgs/id-explorer
python3 - "$archive" <<'PY'
import sys, zipfile
from pathlib import Path

with zipfile.ZipFile(sys.argv[1]) as bundle:
    names = bundle.namelist()
    if len(set(names)) != len(names) or sum(x.file_size for x in bundle.infolist()) > 1024**3:
        sys.exit("Invalid browser bundle")
    if any(not x.startswith("try/") or ".." in Path(x).parts or "\\" in x for x in names):
        sys.exit("Unexpected path in browser bundle")
    Path("built").mkdir()
    bundle.extractall("built")
PY

# Gradle reads the roster and five community assets directly from source.
# Keep those inputs at the web revision. verify_offline checks every entry.
gh api -H "Accept: application/vnd.github.raw+json" "$repo/contents/pkgs/id-explorer/src/packaged.json?ref=$live" >src/packaged.json
for file in target.mjs appearance.mjs appearance.css portraits.mjs audio.mjs; do
  cp "built/try/community/$file" "community/$file"
done
echo "live=$live" >>"$GITHUB_OUTPUT"
echo "Android $GITHUB_SHA uses live web $live from run $RECOVER_RUN, artifact $id (sha256 $digest)." >>"$GITHUB_STEP_SUMMARY"
