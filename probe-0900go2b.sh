#!/usr/bin/env bash
set -u
for f in pm-stack/health-hooks/test_run.py pm-stack/provider-usage/test_reconcile.py pm-stack/scheduled-history/test_watchdog.py infra/pm-cloudflare/test_model.py; do
  log="/tmp/probe2-$(basename $f).log"
  if python3 -I "$f" > "$log" 2>&1; then echo "SUITE-PASS $f"; else echo "SUITE-FAIL $f"; fi
  tail -4 "$log"
done
