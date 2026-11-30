#!/usr/bin/env bash
set -u
work=$(mktemp -d)
cp -r nixos/home "$work/home"
chmod -R u+w "$work/home"
cd "$work/home" || exit 1
for s in laptop-autocommit-deletion-guard laptop-scratch-sweep opencode-db-backup pm-dashboard-backup-monthly; do
  if bash "$s.test.sh" > "$work/$s.log" 2>&1; then echo "SUITE-PASS $s"; else echo "SUITE-FAIL $s"; fi
  tail -3 "$work/$s.log"
done
cd - >/dev/null || exit 1
python3 -m unittest discover -s nixos/home -p 'turso_mesh_verify_snapshots_test.py' -v 2>&1 | tail -5
