#!/usr/bin/env bash
set -u
work=$(mktemp -d)
cp -r nixos/home "$work/home"
chmod -R u+w "$work/home"
cd "$work/home" || exit 1
sed -i 's|^trap .*EXIT|echo "SUITE_TMP_ROOT=$TMP_ROOT"|' pm-dashboard-backup-monthly.test.sh
bash pm-dashboard-backup-monthly.test.sh > "$work/suite.log" 2>&1
echo "suite exit: $?"
grep -E "FAIL:|SUITE_TMP_ROOT" "$work/suite.log"
troot=$(grep -oE "SUITE_TMP_ROOT=.*" "$work/suite.log" | head -1 | cut -d= -f2)
echo ===RUNLOG===
cat "$troot"/run-*.log
echo ===HASHES===
find "$troot" -name "dashboard-*.tar.zst" | sort | xargs sha256sum
