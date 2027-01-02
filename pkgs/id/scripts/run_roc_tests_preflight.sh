#!/usr/bin/env bash
# Preflight helper for Roc tests (#3352 strict argument contract).
#
# Usage:
#   run_roc_tests_preflight.sh [--no-cache] [--] [ROC_FILE ...]
#   run_roc_tests_preflight.sh --help | -h
#
# Ensures `pkgs/id/packages/id-sprites/Gallery.roc` exists and is up to date via
# `ensure-gallery.sh`, then runs `roc test` (with `--no-cache` when requested)
# for each positional `.roc` file. With no positional files, only runs the
# preflight gallery refresh and exits 0.
#
# Strict argument contract:
#   - Declared flags: --no-cache, --help, -h, --
#   - Positionals: zero or more .roc test entrypoint paths
#   - Any unknown flag or unexpected argument exits 2 without side effects.
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: run_roc_tests_preflight.sh [--no-cache] [--] [ROC_FILE ...]
       run_roc_tests_preflight.sh --help | -h
EOF
}

no_cache=0
files=()
end_of_opts=0

while [[ $# -gt 0 ]]; do
  arg="$1"
  if [[ $end_of_opts -eq 0 ]]; then
    case "$arg" in
      -h|--help)
        usage
        exit 0
        ;;
      --no-cache)
        no_cache=1
        shift
        continue
        ;;
      --)
        end_of_opts=1
        shift
        continue
        ;;
      -*)
        printf 'run_roc_tests_preflight.sh: unknown option: %s\n' "$arg" >&2
        usage
        exit 2
        ;;
    esac
  fi
  if [[ -z "$arg" ]]; then
    printf 'run_roc_tests_preflight.sh: empty file path argument\n' >&2
    usage
    exit 2
  fi
  files+=("$arg")
  shift
done

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$script_dir/../../.." && pwd)"
ensure_gallery="$repo_root/pkgs/id/packages/id-sprites/ensure-gallery.sh"

if [[ ! -f "$ensure_gallery" ]]; then
  printf 'run_roc_tests_preflight.sh: missing %s\n' "$ensure_gallery" >&2
  exit 1
fi

bash "$ensure_gallery"

if [[ ${#files[@]} -eq 0 ]]; then
  exit 0
fi

roc_args=(test)
if [[ $no_cache -eq 1 ]]; then
  roc_args+=(--no-cache)
fi

for target in "${files[@]}"; do
  roc "${roc_args[@]}" "$target"
done
