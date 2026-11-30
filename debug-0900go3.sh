#!/usr/bin/env bash
set -u
work=$(mktemp -d)
mkdir -p "$work/tmp"
cp -r nixos/home "$work/home"
chmod -R u+w "$work/home"
cd "$work/home" || exit 1
TMPDIR="$work/tmp" bash pm-dashboard-backup-monthly.test.sh > "$work/suite.log" 2>&1
echo "suite exit: $?"
grep -E "FAIL:" "$work/suite.log"
echo ===RUNLOG===
cat "$work"/tmp/*/run-*.log
echo ===TREES===
find "$work"/tmp -path "*monthly*" -type f | sort
echo ===HASHES===
find "$work"/tmp -name "dashboard-*.tar.zst" | sort | xargs sha256sum
