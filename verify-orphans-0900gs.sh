#!/usr/bin/env bash
# Lane 0900-GS orphan-suite verification: run each suite, report exit + counts.
run() {
  local name="$1"; shift
  echo "=== SUITE $name"
  local out rc
  out="$("$@" 2>&1)"; rc=$?
  printf '%s\n' "$out" | tail -5
  echo "--- $name exit=$rc"
}
run laptop-db-import python3 -I infra/laptop-db-backup/tests/test_import_to_turso.py
run laptop-db-legwiring python3 -I infra/laptop-db-backup/tests/test_leg_wiring.py
run laptop-db-restore python3 -I infra/laptop-db-backup/tests/test_restore_drill.py
run ghfleet-ledger python3 -I pkgs/gh-fleet/content-ledger/test_content_ledger.py
run ghfleet-throttle python3 -I pkgs/gh-fleet/content-throttle/test_content_throttle.py
run ghfleet-appleg python3 -I pkgs/gh-fleet/test-gh-post-app-leg.py
run ghfleet-runtime python3 -I pkgs/gh-fleet/test-gh-post-runtime.py
run reports-index python3 -m unittest discover -s pkgs/reports-index/tests -v
run lane-overlap python3 -I pkgs/lane-overlap-check/test_lane_overlap_check.py
run alignment-handler python3 -I pm-stack/alignment-handler/test_handler.py
run fleetmon-epic python3 -I pm-stack/fleet-monitor/test_epic_close_check.py
run fleetmon-review python3 -I pm-stack/fleet-monitor/test_review_loop_checks.py
echo "=== ALL DONE"
