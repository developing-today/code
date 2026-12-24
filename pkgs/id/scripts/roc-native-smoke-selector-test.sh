#!/usr/bin/env bash
# Check the changed-only selector in an isolated Git repository. Never build.
set -euo pipefail
here="$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")"
repo="$(mktemp -d)"
trap 'rm -rf -- "$repo"' EXIT
cd "$repo"
git init -q
git config user.name 'Selector fixture'
git config user.email 'selector@example.invalid'
mkdir -p pkgs/id/scripts pkgs/id/packages/{id-ui-widgets,id-dragon-inn,id-star-sector,id-other}
cp "$here/roc-native-smoke.sh" pkgs/id/scripts/
commit() {
  git add --all
  git -c commit.gpgsign=false commit -qm "$1"
}
selected_apps() {
  bash pkgs/id/scripts/roc-native-smoke.sh --list-changed "$1" "$2"
}
commit start
base="$(git rev-parse HEAD)"
echo 'fixture' >pkgs/id/packages/id-ui-widgets/Dialogue.roc
commit shared_widget
shared="$(git rev-parse HEAD)"
expected=$'brass-lantern-stdio\ndragon-inn-stdio\nstar-sector-stdio'
[[ "$(selected_apps "$base" "$shared")" == "$expected" ]]
echo 'fixture' >pkgs/id/packages/id-star-sector/Sector.roc
commit one_consumer
one="$(git rev-parse HEAD)"
[[ "$(selected_apps "$shared" "$one")" == star-sector-stdio ]]
[[ "$(selected_apps "$base" "$one")" == "$expected" ]]
echo 'docs' >pkgs/id/packages/id-ui-widgets/README.md
echo 'fixture' >pkgs/id/packages/id-other/Rules.roc
commit unreferenced
[[ -z "$(selected_apps "$one" HEAD)" ]]
echo 'ID_ROC_NATIVE_SHARED_SELECTOR_OK'
