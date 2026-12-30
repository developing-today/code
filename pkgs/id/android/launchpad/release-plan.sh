#!/usr/bin/env bash
# Usage: bash release-plan.sh (no arguments). Inputs come from GitHub Actions.
# shellcheck disable=SC2154 # GITHUB_EVENT_NAME/GITHUB_REF/GITHUB_OUTPUT/GITHUB_REPOSITORY are set by GitHub Actions
set -euo pipefail
if (($#)); then
  echo 'Usage: bash release-plan.sh' >&2
  exit 2
fi
cd "$(dirname "$0")"
if [[ ! -f release.properties ]]; then
  echo '::error::Missing release.properties in Android Launchpad directory.' >&2
  exit 1
fi
for required_var in GITHUB_EVENT_NAME GITHUB_REF GITHUB_REPOSITORY GITHUB_OUTPUT; do
  if [[ -z ${!required_var:-} ]]; then
    echo "::error::Missing required environment variable: $required_var" >&2
    exit 1
  fi
done
name=$(sed -n 's/^versionName=//p' release.properties | tr -d '\r')
code=$(sed -n 's/^versionCode=//p' release.properties | tr -d '\r')
[[ -f release.properties ]] || {
  echo '::error::Missing release.properties.' >&2
  exit 1
}
: "${GITHUB_EVENT_NAME:?GITHUB_EVENT_NAME is required}"
: "${GITHUB_REF:?GITHUB_REF is required}"
: "${GITHUB_OUTPUT:?GITHUB_OUTPUT is required}"
name=$(tr -d '\r' <release.properties | sed -n 's/^versionName=//p')
code=$(tr -d '\r' <release.properties | sed -n 's/^versionCode=//p')
[[ $(printf '%s\n' "$name" | wc -l) -eq 1 && $(printf '%s\n' "$code" | wc -l) -eq 1 ]] || {
  echo '::error::release.properties must contain exactly one versionName and versionCode.' >&2
  exit 1
}
part='(0|[1-9][0-9]{0,8})'
if [[ ! $name =~ ^$part\.$part\.$part$ || ! $code =~ ^[1-9][0-9]{0,9}$ || $((10#$code)) -gt 2100000000 ]]; then
  echo '::error::Invalid versionName or versionCode in release.properties.' >&2
  exit 1
fi
if [[ $GITHUB_EVENT_NAME == release ]]; then
  [[ $GITHUB_REF == "refs/tags/id-launchpad-v$name" ]] || {
    echo '::error::Release tag must match the Launchpad release.properties version.' >&2
    exit 1
  }
elif [[ $GITHUB_REF != refs/heads/main ]]; then
  echo 'android=false' >>"$GITHUB_OUTPUT"
  exit 0
fi

: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is required}"
for tool in curl jq; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "::error::Missing required tool: $tool" >&2
    exit 1
  }
done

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
  if [[ $old == "$code" && $(jq -er .versionName "$tmp") != "$name" ]]; then
    echo '::error::Increment versionCode as well as versionName.' >&2
    exit 1
  fi
  ;;
*)
  echo "::error::Release lookup returned HTTP $status" >&2
  exit 1
  ;;
esac
if ((10#$code > 10#$old)); then
  echo 'android=true' >>"$GITHUB_OUTPUT"
else
  echo 'android=false' >>"$GITHUB_OUTPUT"
fi
