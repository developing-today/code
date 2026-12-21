#!/usr/bin/env bash
set -euo pipefail
scripts="$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
git -c init.defaultBranch=main init -q
git config user.name 'Native smoke fixture'
git config user.email 'fixture@example.invalid'
export GIT_CONFIG_NOSYSTEM=1
git config commit.gpgsign false
runner=pkgs/id/scripts/roc-native-smoke.sh
mkdir -p "$(dirname "$runner")" pkgs/id/{examples,packages}
cp "$scripts/roc-native-smoke.sh" "$runner"
git add .
git commit -qm baseline
base="$(git rev-parse HEAD)"
[[ $(bash "$runner" --list | wc -l) -eq 18 ]]
[[ -z "$(bash "$runner" --list-changed "$base" "$base")" ]]

mkdir -p pkgs/id/examples/cage-sudoku-stdio
touch pkgs/id/examples/cage-sudoku-stdio/README.md
git add .; git commit -qm docs
docs="$(git rev-parse HEAD)"
[[ -z "$(bash "$runner" --list-changed "$base" "$docs")" ]]
[[ "$(bash "$runner" --changed "$base" "$docs")" == ID_ROC_NATIVE_SMOKE_NO_CHANGES ]]

printf '%s\n' dirty >pkgs/id/examples/cage-sudoku-stdio/README.md
[[ -z "$(bash "$runner" --list-changed "$base" "$docs")" ]]
if result="$(bash "$runner" --changed "$base" "$docs" 2>&1)"; then exit 1; else [[ $? -eq 64 ]]; fi
grep -Fx 'Tracked changes in the checkout; use a clean checkout for --changed.' <<<"$result"
git add pkgs/id/examples/cage-sudoku-stdio/README.md
if result="$(bash "$runner" --changed "$base" "$docs" 2>&1)"; then exit 1; else [[ $? -eq 64 ]]; fi
grep -Fx 'Tracked changes in the checkout; use a clean checkout for --changed.' <<<"$result"
git restore --staged --worktree -- pkgs/id/examples/cage-sudoku-stdio/README.md
touch local-untracked-note
[[ "$(bash "$runner" --changed "$base" "$docs")" == ID_ROC_NATIVE_SMOKE_NO_CHANGES ]]
rm -- local-untracked-note


touch "pkgs/id/examples/cage-sudoku-stdio/with space.roc"
git add .; git commit -qm cage
cage="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$docs" "$cage")" == cage-sudoku-stdio ]]

mkdir -p pkgs/id/packages/id-brass-lantern
touch pkgs/id/packages/id-brass-lantern/Episode.roc
git add .; git commit -qm brass
brass="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$docs" "$brass")" == $'brass-lantern-stdio\ncage-sudoku-stdio' ]]
if bash "$runner" --changed "$docs" "$cage"; then exit 1; else [[ $? -eq 64 ]]; fi

mkdir -p pkgs/id/packages/id-orb-merge
touch pkgs/id/packages/id-orb-merge/Game.roc
git add .; git commit -qm orb
orb="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$brass" "$orb")" == orb-merge-stdio ]]

mkdir -p pkgs/id/packages/id-daily-lexicon pkgs/id/examples/daily-lexicon-stdio
touch pkgs/id/packages/id-daily-lexicon/Daily.roc
git add .; git commit -qm daily_core
daily_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$orb" "$daily_core")" == daily-lexicon-stdio ]]
touch pkgs/id/examples/daily-lexicon-stdio/smoke.py
git add .; git commit -qm daily_host
daily_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$daily_core" "$daily_host")" == daily-lexicon-stdio ]]

mkdir -p pkgs/id/packages/id-chomper-maze pkgs/id/examples/chomper-maze-stdio
touch pkgs/id/packages/id-chomper-maze/Maze.roc
git add .; git commit -qm chomper_core
chomper_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$daily_host" "$chomper_core")" == chomper-maze-stdio ]]
touch pkgs/id/examples/chomper-maze-stdio/smoke.py
git add .; git commit -qm chomper_host
chomper_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$chomper_core" "$chomper_host")" == chomper-maze-stdio ]]

mkdir -p pkgs/id/packages/id-ember-engine pkgs/id/examples/ember-engine-stdio
touch pkgs/id/packages/id-ember-engine/Engine.roc
git add .; git commit -qm ember_core
ember_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$chomper_host" "$ember_core")" == ember-engine-stdio ]]
touch pkgs/id/examples/ember-engine-stdio/smoke.py
git add .; git commit -qm ember_host
ember_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$ember_core" "$ember_host")" == ember-engine-stdio ]]

mkdir -p pkgs/id/packages/id-lexicon-ledger pkgs/id/examples/lexicon-ledger-stdio
touch pkgs/id/packages/id-lexicon-ledger/Ledger.roc
git add .; git commit -qm ledger_core
ledger_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$ember_host" "$ledger_core")" == lexicon-ledger-stdio ]]
touch pkgs/id/examples/lexicon-ledger-stdio/smoke.py
git add .; git commit -qm ledger_host
ledger_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$ledger_core" "$ledger_host")" == lexicon-ledger-stdio ]]

mkdir -p pkgs/id/packages/id-star-sector pkgs/id/examples/star-sector-stdio
touch pkgs/id/packages/id-star-sector/Sector.roc
git add .; git commit -qm star_core
star_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$ledger_host" "$star_core")" == star-sector-stdio ]]
touch pkgs/id/examples/star-sector-stdio/smoke.py
git add .; git commit -qm star_host
star_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$star_core" "$star_host")" == star-sector-stdio ]]

mkdir -p pkgs/id/packages/id-dragon-inn pkgs/id/examples/dragon-inn-stdio
touch pkgs/id/packages/id-dragon-inn/Inn.roc
git add .; git commit -qm dragon_core
dragon_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$star_host" "$dragon_core")" == dragon-inn-stdio ]]
touch pkgs/id/examples/dragon-inn-stdio/smoke.py
git add .; git commit -qm dragon_host
dragon_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$dragon_core" "$dragon_host")" == dragon-inn-stdio ]]

mkdir -p pkgs/id/packages/id-archivists-conspiracy pkgs/id/examples/archivists-conspiracy-stdio
touch pkgs/id/packages/id-archivists-conspiracy/Case.roc
git add .; git commit -qm archivist_core
archivist_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$dragon_host" "$archivist_core")" == archivists-conspiracy-stdio ]]
touch pkgs/id/examples/archivists-conspiracy-stdio/smoke.py
git add .; git commit -qm archivist_host
archivist_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$archivist_core" "$archivist_host")" == archivists-conspiracy-stdio ]]

mkdir -p pkgs/id/packages/{id-skill-cooldown,id-mastermind}
touch pkgs/id/packages/id-skill-cooldown/Roster.roc
git add .; git commit -qm courier_core
courier_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$archivist_host" "$courier_core")" == clockwork-courier-stdio ]]
touch pkgs/id/packages/id-mastermind/Mastermind.roc
git add .; git commit -qm flags_core
flags_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$courier_core" "$flags_core")" == festival-flags-stdio ]]
mkdir -p pkgs/id/examples/{clockwork-courier-stdio,festival-flags-stdio}
touch pkgs/id/examples/clockwork-courier-stdio/main.roc pkgs/id/examples/festival-flags-stdio/smoke.py
git add .; git commit -qm puzzle_hosts
puzzle_hosts="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$flags_core" "$puzzle_hosts")" == $'clockwork-courier-stdio\nfestival-flags-stdio' ]]

mkdir -p pkgs/id/packages/id-tower-shift pkgs/id/examples/tower-shift-stdio
touch pkgs/id/packages/id-tower-shift/Tower.roc
git add .; git commit -qm tower_core
tower_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$puzzle_hosts" "$tower_core")" == tower-shift-stdio ]]
touch pkgs/id/examples/tower-shift-stdio/smoke.py
git add .; git commit -qm tower_host
tower_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$tower_core" "$tower_host")" == tower-shift-stdio ]]

mkdir -p pkgs/id/packages/id-bastion-turn pkgs/id/examples/bastion-turn-stdio
touch pkgs/id/packages/id-bastion-turn/Bastion.roc
git add .; git commit -qm bastion_core
bastion_core="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$tower_host" "$bastion_core")" == bastion-turn-stdio ]]
touch pkgs/id/examples/bastion-turn-stdio/smoke.py
git add .; git commit -qm bastion_host
bastion_host="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$bastion_core" "$bastion_host")" == bastion-turn-stdio ]]

mkdir -p pkgs/id/examples/roc-stdio
touch pkgs/id/examples/roc-stdio/platform.roc
git add .; git commit -qm shared
shared="$(git rev-parse HEAD)"
[[ "$(bash "$runner" --list-changed "$bastion_host" "$shared")" == "$(bash "$runner" --list)" ]]
if bash "$runner" --list-changed --help "$shared"; then exit 1; else [[ $? -eq 64 ]]; fi

# A failed first fixture does not skip a second one. Validate aggregate status.
mkdir -p pkgs/id/examples/axiom-blocks-stdio
printf '%s\n' 'exit 1' > pkgs/id/examples/axiom-blocks-stdio/build.sh
printf '%s\n' 'exit 0' > pkgs/id/examples/cage-sudoku-stdio/build.sh
printf '%s\n' 'print("FIXTURE_CAGE_RUN")' > pkgs/id/examples/cage-sudoku-stdio/smoke.py
if result="$(bash "$runner" axiom-blocks-stdio cage-sudoku-stdio 2>&1)"; then exit 1; else [[ $? -eq 1 ]]; fi
grep -Fx 'FAIL axiom-blocks-stdio' <<<"$result"
grep -Fx 'PASS cage-sudoku-stdio' <<<"$result"
grep -Fx 'FIXTURE_CAGE_RUN' <<<"$result"
printf '%s\n' ID_ROC_NATIVE_SMOKE_SELECTION_OK
