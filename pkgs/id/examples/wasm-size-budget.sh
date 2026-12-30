#!/usr/bin/env bash
# Shared size budget for every optimized Roc WASM bundle (#26091).
# Usage: source this file, then call: wasm_size_budget <app-id> <wasm-file>
# The ceiling is 400 KiB (409600 bytes). ROC_WASM_BUDGET_BYTES replaces it
# for one build, and a row "<app-id> <bytes> # reason" in
# wasm-size-budgets.txt beside this file gives one app a reviewed override.
# A bundle over its ceiling fails the build with the app, size and ceiling.
# With ID_WASM_BUDGET_WARN=1, which the Launchpad release sets, a bundle up
# to twice its ceiling only warns, so one grown app cannot stop every app's
# release. Past twice the ceiling it still fails.
# Applies to import-free Wasm32 guest bundles targeting Plaza ABI v1
# (`roc-world/ABI.md`, 16 `plaza_*` exports) or `roc-web-wasm/ABI.md`
# (14 `web_*` exports); native `x64musl` stdio builds (`roc-stdio/platform.roc`)
# do not produce Wasm32 bundles.

ID_WASM_BUDGET_DEFAULT=409600
ID_WASM_BUDGET_FILE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/wasm-size-budgets.txt"

wasm_size_budget() {
  if [[ $# -ne 2 ]]; then
    echo "Usage: wasm_size_budget <app-id> <wasm-file>" >&2
    return 2
  fi
  local app=$1 file=$2 ceiling size source=default
  if [[ ! -f $file ]]; then
    printf 'WASM size budget: %s has no bundle at %s\n' "$app" "$file" >&2
    return 1
  fi
  ceiling=$ID_WASM_BUDGET_DEFAULT
  if [[ -f $ID_WASM_BUDGET_FILE ]]; then
    local row
    row="$(awk -v app="$app" '$1 == app { print $2; exit }' "$ID_WASM_BUDGET_FILE")"
    if [[ -n $row ]]; then
      ceiling=$row
      source=override
    fi
  fi
  if [[ -n ${ROC_WASM_BUDGET_BYTES:-} ]]; then
    ceiling=$ROC_WASM_BUDGET_BYTES
    source=ROC_WASM_BUDGET_BYTES
  fi
  if [[ ! $ceiling =~ ^[0-9]+$ ]]; then
    printf 'WASM size budget: %s has a non-numeric ceiling %q (%s)\n' "$app" "$ceiling" "$source" >&2
    return 2
  fi
  size=$(wc -c <"$file")
  size=${size//[[:space:]]/}
  if ((size > ceiling)) && [[ ${ID_WASM_BUDGET_WARN:-} == 1 ]] && ((size <= 2 * ceiling)); then
    printf 'WASM size budget warning: %s is %d bytes, over its %d-byte ceiling (%s)\n' "$app" "$size" "$ceiling" "$source" >&2
    return 0
  fi
  if ((size > ceiling)); then
    printf 'WASM size budget exceeded: %s is %d bytes, over its %d-byte ceiling (%s)\n' "$app" "$size" "$ceiling" "$source" >&2
    return 1
  fi
  printf 'WASM size budget: %s is %d of %d bytes (%s)\n' "$app" "$size" "$ceiling" "$source"
}
