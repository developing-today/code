#!/usr/bin/env bash
set -u
cd "$(dirname "$0")"
command -v zstd || echo "VERIFY INNER zstd STILL MISSING"
pass=0; fail=0
for f in nixos/home/*.test.sh; do
  out=$(timeout 300 bash "$f" 2>&1)
  code=$?
  if [ $code -eq 0 ]; then echo "VERIFY PASS $f"; pass=$((pass+1)); else echo "VERIFY FAIL($code) $f"; printf '%s\n' "$out" | tail -5; fail=$((fail+1)); fi
done
echo "VERIFY SUMMARY pass=$pass fail=$fail"
