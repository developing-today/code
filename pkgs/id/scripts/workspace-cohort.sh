#!/usr/bin/env bash
# Original #29671 consumer cohort. Run with the pinned Roc compiler on Fleet.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
allow_hold=false
case "${1-}" in
  "") ;;
  --allow-held-compost) allow_hold=true ;;
  *) echo "Usage: $0 [--allow-held-compost]" >&2; exit 2 ;;
esac
if (( $# > 1 )); then exit 2; fi

# The inventory at a98910fab3ec810b144b3afb5bcfe33d104f121c
# (last main before #29671 was filed). Do not silently shrink the set.
line=(aquarium-stocking case-slug-convert)
commands=(fence-post-calc floor-pack frame-mitre-calc paint-plan print-fit rain-harvest-calc shift-hours stair-stringer text-counter tile-grout-calc tyre-size-compare)
modes=(ev-charging-planner laundry-symbols power-cost race-pace-splits rent-affordability solar-tilt-planner sourdough-hydration ups-runtime)
tested=0
roc test packages/id-utility-kit/tests/package.roc
check_consumer() {
  local app=$1 layer=$2 source="apps/$1/core/App.roc"
  test -f "$source"
  test -f "apps/$app/core/main.roc"
  # Require an actual shared dispatch or command call, not an import alone.
  grep -Eq "${layer}\\.(apply|export|history|history_with_row|preset|presets)\\(" "$source"
  roc test "apps/$app/core/main.roc"
  tested=$((tested+1))
  printf 'WORKSPACE_COHORT_APP_OK %s %s\n' "$app" "$layer"
}
for app in "${line[@]}"; do check_consumer "$app" WorkspaceLine; done
for app in "${commands[@]}"; do check_consumer "$app" WorkspaceCommands; done
for app in "${modes[@]}"; do check_consumer "$app" WorkspaceModes; done
test "$tested" -eq 21

if grep -Eq 'Workspace(Commands|Line|Modes|View)\.(apply|export|history|history_with_row|preset|presets)\(' apps/compost-ratio/core/App.roc; then
  roc test apps/compost-ratio/core/main.roc
  echo "WORKSPACE_COHORT_APP_OK compost-ratio migrated"
  echo "WORKSPACE_COHORT_22_TESTED"
elif "$allow_hold"; then
  echo "WORKSPACE_COHORT_21_TESTED_1_HELD compost-ratio #31311"
else
  echo "WORKSPACE_COHORT_INCOMPLETE compost-ratio #31311" >&2
  exit 1
fi
