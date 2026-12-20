#!/usr/bin/env bash
# Run explicit, real native build-and-command transcripts for standalone Roc apps.
set -euo pipefail

apps=(axiom-blocks-stdio brass-lantern-stdio mml-midi-file prism-match-stdio tetromino-stdio)

usage() {
  printf '%s\n' 'Usage: roc-native-smoke.sh --list | --all | <example> [<example> ...]'
}

binary_for() {
  case "$1" in
    axiom-blocks-stdio) printf '%s\n' axiom-blocks ;;
    brass-lantern-stdio) printf '%s\n' brass-lantern ;;
    mml-midi-file) printf '%s\n' mml-midi ;;
    prism-match-stdio) printf '%s\n' prism-match ;;
    tetromino-stdio) printf '%s\n' tetromino-stdio ;;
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

script_path="$(readlink -f "${BASH_SOURCE[0]}")"
id_root="$(dirname "$script_path")/.."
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
