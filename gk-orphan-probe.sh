#!/bin/bash
# 0900-GK probe: run each orphaned scripts test suite, report per-suite verdict.
suites="
scripts/fleet/ci-silence test_check_silence.py
scripts/fleet/conductor-silence test_check_conductor.py
scripts/fleet/event-drain test_drain_events.py
scripts/fleet/tip-hygiene test_check_tip.py
scripts/id test_gate.py
scripts/id test_affected_crates.py
scripts/recovery test_import_aa_missing.py
scripts/recovery test_import_config_sources.py
scripts/recovery test_import_mirror_history.py
scripts/recovery test_import_platform_missing.py
scripts/recovery test_import_runtime.py
scripts/recovery test_pg_copy_archive.py
scripts/recovery test_prepare_runtime.py
scripts/recovery test_read_pipeline.py
scripts/tests test_ainventory_interpretation.py
scripts/tests test_fleet_turso.py
scripts/tests test_inspect_sheet_staging_schema.py
scripts/tests test_lane_prompts_use_agent_next.py
scripts/tests test_muse_bootstrap_tokens.py
scripts/tests test_openchamber_start.py
scripts/tests test_sheet_staging_idempotence.py
scripts/tests test_sheet_staging_inventory.py
"
echo "$suites" | while read -r dir pat; do
  [ -z "$dir" ] && continue
  out=$(python3 -I -m unittest discover -s "$dir" -p "$pat" 2>&1 | tail -4)
  if echo "$out" | grep -q "^OK"; then verdict=PASS; else verdict=FAIL; fi
  ran=$(echo "$out" | grep -o "Ran [0-9]* test" | head -1)
  echo "PROBE $verdict $dir/$pat $ran"
done
echo PROBE_DONE
