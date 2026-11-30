#!/usr/bin/env bash
set -u
cd "$(dirname "$0")"
command -v zstd || echo "INNER zstd STILL MISSING"
for f in nixos/home/openclaw-backup.test.sh nixos/home/pm-dashboard-backup.test.sh nixos/home/pm-dashboard-backup-copy.test.sh nixos/home/pm-dashboard-backup-date.test.sh nixos/home/pm-dashboard-backup-manifest.test.sh nixos/home/pm-dashboard-backup-monthly.test.sh nixos/home/pm-dashboard-backup-pmp-links.test.sh nixos/home/pm-dashboard-backup-prune.test.sh nixos/home/pm-dashboard-backup-record.test.sh; do
  out=$(timeout 300 bash "$f" 2>&1)
  code=$?
  if [ $code -eq 0 ]; then verdict=PASS; else verdict="FAIL($code)"; fi
  echo "PROBE2 $verdict sh $f"
  if [ $code -ne 0 ]; then printf '%s\n' "$out" | grep -a "FAIL:" | head -8; fi
done
echo "PROBE2 INNER DONE"
