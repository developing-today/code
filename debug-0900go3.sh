#!/usr/bin/env bash
set -u
work=$(mktemp -d)
cp -r nixos/home "$work/home"
chmod -R u+w "$work/home"
cd "$work/home" || exit 1
bash pm-dashboard-backup-monthly.test.sh > "$work/suite.log" 2>&1
echo "suite exit: $?"
grep -E "FAIL:" "$work/suite.log"
troot=$(ls -td /tmp/tmp.* | head -1)
echo "suite tmp root: $troot"
echo ===RUNLOG===
cat "$troot"/run-*.log
echo ===HASHES===
find "$troot" -name "dashboard-*.tar.zst" | sort | xargs sha256sum
echo ===LOCAL===
find "$troot" -path "*backups/dashboard*" -type f | sort
