#!/usr/bin/env bash
# Lane 0900-GR verification for #17761: run all 23 nixos/home suites.
# Temporary file; removed before merge.
set -u
cd "$(dirname "$0")"
command -v zstd >/dev/null 2>&1 || sudo -n apt-get install -y -qq zstd || echo "VERIFY no zstd"
pass=0; fail=0
for f in nixos/home/*.test.sh; do
  out=$(timeout 300 bash "$f" 2>&1)
  code=$?
  if [ $code -eq 0 ]; then echo "VERIFY PASS $f"; pass=$((pass+1)); else echo "VERIFY FAIL($code) $f"; printf '%s\n' "$out" | tail -5; fail=$((fail+1)); fi
done
echo "VERIFY SUMMARY pass=$pass fail=$fail"
