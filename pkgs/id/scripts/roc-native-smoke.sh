#!/usr/bin/env bash
# Run explicit, real native build-and-command transcripts for standalone Roc apps.
set -euo pipefail

apps=(archivists-conspiracy-stdio axiom-blocks-stdio bastion-turn-stdio brass-lantern-stdio cage-sudoku-stdio chomper-maze-stdio clockwork-courier-stdio daily-lexicon-stdio dragon-inn-stdio ember-engine-stdio festival-flags-stdio lexicon-ledger-stdio mml-midi-file orb-merge-stdio prism-match-stdio star-sector-stdio tetromino-stdio tower-shift-stdio)

usage() {
  printf '%s\n' 'Usage: roc-native-smoke.sh --list | --all | --changed BASE HEAD | --list-changed BASE HEAD | <example> [<example> ...]'
}

binary_for() {
  case "$1" in
    archivists-conspiracy-stdio) printf '%s\n' archivists-conspiracy ;;
    axiom-blocks-stdio) printf '%s\n' axiom-blocks ;;
    bastion-turn-stdio) printf '%s\n' bastion-turn ;;
    brass-lantern-stdio) printf '%s\n' brass-lantern ;;
    cage-sudoku-stdio) printf '%s\n' cage-sudoku ;;
    chomper-maze-stdio) printf '%s\n' chomper-maze ;;
    clockwork-courier-stdio) printf '%s\n' clockwork-courier ;;
    daily-lexicon-stdio) printf '%s\n' daily-lexicon ;;
    dragon-inn-stdio) printf '%s\n' dragon-inn ;;
    ember-engine-stdio) printf '%s\n' ember-engine ;;
    festival-flags-stdio) printf '%s\n' festival-flags ;;
    lexicon-ledger-stdio) printf '%s\n' lexicon-ledger ;;
    mml-midi-file) printf '%s\n' mml-midi ;;
    orb-merge-stdio) printf '%s\n' orb-merge ;;
    prism-match-stdio) printf '%s\n' prism-match ;;
    star-sector-stdio) printf '%s\n' star-sector ;;
    tetromino-stdio) printf '%s\n' tetromino-stdio ;;
    tower-shift-stdio) printf '%s\n' tower-shift ;;
    *) return 1 ;;
  esac
}

if (( $# == 0 )); then
  usage >&2
  exit 64
fi

if (( $# == 1 )); then
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --list) printf '%s\n' "${apps[@]}"; exit 0 ;;
    --all) set -- "${apps[@]}" ;;
  esac
fi

script_path="$(readlink -f "${BASH_SOURCE[0]}")"
id_root="$(dirname "$script_path")/.."

packages_for() {
  case "$1" in
    archivists-conspiracy-stdio) printf '%s\n' id-archivists-conspiracy ;;
    axiom-blocks-stdio) printf '%s\n' id-axiom-rules ;;
    bastion-turn-stdio) printf '%s\n' id-bastion-turn ;;
    brass-lantern-stdio) printf '%s\n' id-brass-lantern id-ui-widgets ;;
    cage-sudoku-stdio) printf '%s\n' id-cage-sudoku ;;
    chomper-maze-stdio) printf '%s\n' id-chomper-maze ;;
    clockwork-courier-stdio) printf '%s\n' id-skill-cooldown ;;
    daily-lexicon-stdio) printf '%s\n' id-daily-lexicon ;;
    dragon-inn-stdio) printf '%s\n' id-dragon-inn id-ui-widgets ;;
    ember-engine-stdio) printf '%s\n' id-ember-engine ;;
    festival-flags-stdio) printf '%s\n' id-mastermind ;;
    lexicon-ledger-stdio) printf '%s\n' id-lexicon-ledger ;;
    mml-midi-file) printf '%s\n' id-audio-mml ;;
    orb-merge-stdio) printf '%s\n' id-orb-merge ;;
    prism-match-stdio) printf '%s\n' id-prism-match ;;
    star-sector-stdio) printf '%s\n' id-star-sector id-ui-widgets ;;
    tetromino-stdio) printf '%s\n' id-tetromino ;;
    tower-shift-stdio) printf '%s\n' id-tower-shift ;;
  esac
}

# Print only example names. Use a NUL-delimited diff and explicitly preserve
# the command's exit status instead of hiding it in process substitution.
select_changed() (
  base="$(git -C "$id_root" rev-parse --verify --end-of-options "$1^{commit}")" || exit 64
  head="$(git -C "$id_root" rev-parse --verify --end-of-options "$2^{commit}")" || exit 64
  if [[ "$3" == run && "$(git -C "$id_root" rev-parse HEAD)" != "$head" ]]; then
    printf '%s\n' 'The checked-out HEAD does not match the selected head.' >&2
    exit 64
  fi
  if [[ "$3" == run ]]; then
    # Ref identity is insufficient when the files used by a build have local edits.
    tracked_state="$(git -C "$id_root" status --porcelain=v1 --untracked-files=no --ignore-submodules=untracked)" || exit 1
    if [[ -n "$tracked_state" ]]; then
      printf '%s\n' 'Tracked changes in the checkout; use a clean checkout for --changed.' >&2
      exit 64
    fi
  fi
  tmp="$(mktemp)"
  trap 'rm -f "$tmp"' EXIT
  git -C "$id_root" diff --name-only --no-renames -z "$base" "$head" -- >"$tmp" || exit 1
  declare -A wanted=()
  while IFS= read -r -d '' path; do
    case "$path" in
      *.md|*.rst|*/.gitignore) continue ;;
      pkgs/id/examples/roc-stdio/*|pkgs/id/examples/roc-toolchain.sh|pkgs/id/nix/roc*|\
      pkgs/id/flake.nix|pkgs/id/flake.lock|pkgs/id-explorer/starter-tools.nix|\
      pkgs/id-explorer/flake.nix|pkgs/id-explorer/flake.lock|pkgs/id/scripts/roc-native-smoke.sh)
        for app in "${apps[@]}"; do wanted[$app]=yes; done
        continue
        ;;
    esac
    for app in "${apps[@]}"; do
      if [[ "$path" == pkgs/id/examples/"$app"/* ]]; then
        wanted[$app]=yes
        continue
      fi
      while IFS= read -r package; do
        if [[ "$path" == pkgs/id/packages/"$package"/* ]]; then
          wanted[$app]=yes
          break
        fi
      done <<<"$(packages_for "$app")"
    done
  done <"$tmp"
  for app in "${apps[@]}"; do
    if [[ ${wanted[$app]+yes} ]]; then printf '%s\n' "$app"; fi
  done
  return 0
)

case "$1" in
  --changed|--list-changed)
    if (( $# != 3 )); then usage >&2; exit 64; fi
    mode=list
    if [[ "$1" == --changed ]]; then mode=run; fi
    names="$(select_changed "$2" "$3" "$mode")" || exit $?
    if [[ "$mode" == list ]]; then
      if [[ -n "$names" ]]; then printf '%s\n' "$names"; fi
      exit 0
    fi
    if [[ -z "$names" ]]; then printf '%s\n' ID_ROC_NATIVE_SMOKE_NO_CHANGES; exit 0; fi
    mapfile -t changed_apps <<<"$names"
    set -- "${changed_apps[@]}"
    ;;
esac

# Check every argument before building anything. Deduplicate but retain order.
selected=()
declare -A seen=()
for app in "$@"; do
  if ! binary_for "$app" >/dev/null; then
    printf 'Unknown native example: %s\n' "$app" >&2
    usage >&2
    exit 64
  fi
  if [[ ! ${seen[$app]+yes} ]]; then
    seen[$app]=yes
    selected+=("$app")
  fi
done

failures=()
for app in "${selected[@]}"; do
  binary="$(binary_for "$app")"
  printf '\n=== Native smoke: %s ===\n' "$app"
  if (cd "$id_root/examples/$app" && bash ./build.sh && python3 -B ./smoke.py "./$binary"); then
    printf 'PASS %s\n' "$app"
  else
    printf 'FAIL %s\n' "$app" >&2
    failures+=("$app")
  fi
done

if (( ${#failures[@]} )); then
  printf 'Failed native examples: %s\n' "${failures[*]}" >&2
  exit 1
fi
printf '%s\n' ID_ROC_NATIVE_SMOKE_OK
