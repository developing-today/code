#!/usr/bin/env bash
# Lane 0900-GR probe: run the orphan suites from issues 17761/17764/17766
# and print a per-suite verdict. Temporary file; not part of any PR.
set -u
cd "$(dirname "$0")"

run_py() {
  dir="$1"; pat="$2"
  out=$(python3 -I -m unittest discover -s "$dir" -p "$pat" 2>&1)
  code=$?
  ran=$(printf '%s\n' "$out" | grep -oE 'Ran [0-9]+ test' | head -1)
  if [ $code -eq 0 ]; then verdict=PASS; else verdict=FAIL; fi
  echo "PROBE $verdict py $dir/$pat [$ran]"
  if [ $code -ne 0 ]; then printf '%s\n' "$out" | tail -15; fi
}

run_sh() {
  f="$1"
  out=$(timeout 300 bash "$f" 2>&1)
  code=$?
  if [ $code -eq 0 ]; then verdict=PASS; else verdict="FAIL($code)"; fi
  echo "PROBE $verdict sh $f"
  if [ $code -ne 0 ]; then printf '%s\n' "$out" | tail -12; fi
}

for p in test_heartbeat_lease.py test_laptop_agent_delegate.py test_laptop_agent_fetch_failure.py test_python_client_selector.py test_tailnet_proxy_env.py; do
  run_py pkgs/fleet/tests "$p"
done
for p in test_export_d1.py test_restore_drill.py; do
  run_py infra/queue-backup/tests "$p"
done
for f in nixos/home/*.test.sh; do
  run_sh "$f"
done
echo "PROBE DONE"
