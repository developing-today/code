#!/usr/bin/env bash
# Usage: bash release-plan.sh (no arguments). Inputs come from GitHub Actions.
# shellcheck disable=SC2154 # GITHUB_EVENT_NAME/GITHUB_REF/GITHUB_OUTPUT/GITHUB_REPOSITORY are set by GitHub Actions
set -euo pipefail
if (($#)); then echo 'Usage: bash release-plan.sh' >&2; exit 2; fi
cd "$(dirname "$0")"
name=$(sed -n 's/^versionName=//p' release.properties)
code=$(sed -n 's/^versionCode=//p' release.properties)
part='(0|[1-9][0-9]{0,8})'
[[ $name =~ ^$part\.$part\.$part$ && $code =~ ^[1-9][0-9]{0,9}$ && $code -le 2100000000 ]]
if [[ $GITHUB_EVENT_NAME == release ]]; then
  [[ $GITHUB_REF == "refs/tags/id-launchpad-v$name" ]] || {
    echo '::error::Release tag must match the Launchpad release.properties version.' >&2
    exit 1
  }
elif [[ $GITHUB_REF != refs/heads/main ]]; then
  echo 'android=false' >>"$GITHUB_OUTPUT"
  exit 0
fi

# Check only our channel. The repository-wide latest release belongs to many products.
tmp=$(mktemp)
trap 'rm -f -- "$tmp"' EXIT
address="https://github.com/$GITHUB_REPOSITORY/releases/download/id-launchpad-android/latest.json"
status=$(curl --proto '=https' --proto-redir '=https' --retry 3 -LsS --max-time 30 --max-filesize 4096 -o "$tmp" -w '%{http_code}' "$address")
case $status in
  404) old=0 ;;
  200)
    old=$(jq -er 'select(.schema == 1 and .package == "today.developing.id.launchpad") | .versionCode' "$tmp")
    [[ $old =~ ^[1-9][0-9]{0,9}$ ]]
    if [[ $old == "$code" && $(jq -r .versionName "$tmp") != "$name" ]]; then
      echo '::error::Increment versionCode as well as versionName.' >&2
      exit 1
    fi ;;
  *) echo "::error::Release lookup returned HTTP $status" >&2; exit 1 ;;
esac
if ((code > old)); then
  echo 'android=true' >>"$GITHUB_OUTPUT"
else
  echo 'android=false' >>"$GITHUB_OUTPUT"
fi
