#!/usr/bin/env bash
# test-pinned-binaries.sh — stubbed tests for pinned-binaries.sh
# (#18344 U5 pinned-source-table slice). No network, no real seat
# binaries: a stub bin dir prints canned version output.
# Oracle: this script exits 0 with every case PASS.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TOOL="$HERE/pinned-binaries.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
fails=0

check() { # check <name> <expected-substring> <actual-output> <rc>
  local name=$1 want=$2 out=$3 rc=$4
  if [ "$rc" -eq 0 ] && printf '%s' "$out" | grep -qF "$want"; then
    echo "PASS $name"
  else
    echo "FAIL $name (rc=$rc, wanted '$want')"
    printf '%s\n' "$out"
    fails=$((fails + 1))
  fi
}

check_rc() { # check_rc <name> <expected-rc> <actual-rc>
  local name=$1 want=$2 rc=$3
  if [ "$rc" -eq "$want" ]; then
    echo "PASS $name"
  else
    echo "FAIL $name (rc=$rc, wanted rc=$want)"
    fails=$((fails + 1))
  fi
}

# --- stub binaries ---------------------------------------------------
BIN="$WORK/bin"
mkdir -p "$BIN"
mkstub() { # mkstub <name> <version-output>
  printf '#!/bin/sh\necho "%s"\n' "$2" >"$BIN/$1"
  chmod +x "$BIN/$1"
}
mkstub tailscale "1.104.7"
mkstub tailscaled "1.104.7"
mkstub bws "bws 2.1.0"
mkstub restic "restic 0.20.0 compiled with go1.23.0 on linux/amd64"
mkstub op "2.31.1"

# --- case 1: the shipped table validates -----------------------------
out="$("$TOOL" --validate 2>&1)"
check_rc "shipped-table-validates" 0 $?

# --- case 2: report against matching stubs ---------------------------
out="$("$TOOL" --report --bin-dir "$BIN" 2>&1)"
rc=$?
check "report-bws-match" "binary=bws pin=2.1.0 running=2.1.0 status=match" "$out" "$rc"
check "report-restic-match" "binary=restic pin=0.20.0 running=0.20.0 status=match" "$out" 0
check "report-tailscaled-match" "binary=tailscaled pin=1.104.7 running=1.104.7 status=match" "$out" 0
check "report-op-unpinned" "binary=op pin=unpinned running=2.31.1 status=unpinned" "$out" 0

# --- case 3: drift is reported, not hidden ---------------------------
mkstub bws "bws 9.9.9"
out="$("$TOOL" --report --bin-dir "$BIN" 2>&1)"
check "report-bws-drift" "binary=bws pin=2.1.0 running=9.9.9 status=drift" "$out" 0

# --- case 4: missing binary ------------------------------------------
mkdir -p "$WORK/empty"
out="$("$TOOL" --report --bin-dir "$WORK/empty" 2>&1)"
check "report-missing" "binary=restic pin=0.20.0 running=none status=missing" "$out" 0

# --- case 5: a corrupt table fails validation -------------------------
sed 's/f59ee150/ZZZZe150/' "$HERE/pinned-binaries.tsv" >"$WORK/bad.tsv"
"$TOOL" --validate --table "$WORK/bad.tsv" >/dev/null 2>&1
check_rc "bad-sha-rejected" 1 $?

# --- case 6: repeated headers fail closed ------------------------------
header="$(awk -F '\t' '$1 == "binary" { print; exit }' "$HERE/pinned-binaries.tsv")"
data="$(awk -F '\t' '$1 != "binary" && $0 !~ /^#/ && NF { print }' "$HERE/pinned-binaries.tsv")"
{ printf '%s\n' "$header" "$header" "$data"; } >"$WORK/repeated-header.tsv"
"$TOOL" --validate --table "$WORK/repeated-header.tsv" >/dev/null 2>&1
check_rc "repeated-header-rejected" 1 $?

{ printf '%s\n' "${header/version/versioned}" "$data"; } >"$WORK/malformed-header.tsv"
"$TOOL" --validate --table "$WORK/malformed-header.tsv" >/dev/null 2>&1
check_rc "malformed-header-rejected" 1 $?

printf '%s\n' "$data" >"$WORK/missing-header.tsv"
"$TOOL" --validate --table "$WORK/missing-header.tsv" >/dev/null 2>&1
check_rc "missing-header-rejected" 1 $?

# A blank interior field plus a seventh column can be collapsed by Bash's
# whitespace IFS and misread as a valid six-column row.
{
  printf '%s\n' "$header"
  printf '%s\n' $'tailscale\t\t1.104.7\thttps://example.invalid/tailscale.tgz\te56693ff74a64f2591b7e819c280635a100aae1ddfb0ef058fcd052b7cd8d16c\ttgz\t--version'
} >"$WORK/shifted-empty-column.tsv"
"$TOOL" --validate --table "$WORK/shifted-empty-column.tsv" >/dev/null 2>&1
check_rc "empty-column-and-extra-field-rejected" 1 $?

# --- case 7: usage errors exit 2 ---------------------------------------
"$TOOL" >/dev/null 2>&1
check_rc "no-mode-is-usage-error" 2 $?
"$TOOL" --report --bogus >/dev/null 2>&1
check_rc "unknown-flag-is-usage-error" 2 $?

if [ "$fails" -eq 0 ]; then
  echo "ALL PASS"
  exit 0
fi
echo "$fails case(s) FAILED"
exit 1
