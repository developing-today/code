#!/usr/bin/env bash
set -u
probe() {
  if python3 -m unittest discover -s "$1" -p "$2" > "/tmp/probe-$2.log" 2>&1; then
    echo "SUITE-PASS $1/$2"
  else
    echo "SUITE-FAIL $1/$2"
  fi
  tail -4 "/tmp/probe-$2.log"
}
probe pm-stack/fleet-monitor test_epic_close_check.py
probe pm-stack/fleet-monitor test_review_loop_checks.py
probe pm-stack/health-hooks test_run.py
probe pm-stack/provider-usage test_reconcile.py
probe pm-stack/scheduled-history test_watchdog.py
probe pm-stack/alignment-handler test_handler.py
probe pm-stack/shared-schema test_ainventory_turso_guards.py
probe pm-stack/shared-schema test_orchestration_writer_args.py
probe pm-stack/shared-schema test_orchestration_writer_turso.py
probe infra/pm-cloudflare test_model.py
