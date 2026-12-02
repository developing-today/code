#!/usr/bin/env bash
set -uo pipefail
fail=0
for t in nixos/services/pm-apps/pm-apps-health.test.sh nixos/services/pm-apps/pm-apps-units.test.sh nixos/services/lab-tunnel/tunnel-units.test.sh nixos/services/lab-tunnel/lab-tunnel-watchdog.test.sh; do
  echo "RUN $t"
  if bash "$t"; then echo "PASS $t"; else
    echo "FAIL $t"
    fail=1
  fi
done
if [ "$fail" = 0 ]; then echo VERIFY_OK_17749; else
  echo VERIFY_FAILED_17749
  exit 1
fi
