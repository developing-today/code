#!/usr/bin/env bash
# test-pinned-binaries.sh — stubbed tests for pinned-binaries.sh
# (#18344 U5 pinned-source-table slice). No network, no real seat
# binaries: a stub bin dir prints canned version output.
# Oracle: this script exits 0 with every case PASS.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TOOL="${TOOL:-$HERE/pinned-binaries.sh}"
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
check "report-no-pending-stage" "binary=bws pin=2.1.0 running=2.1.0 status=match pending=none pending_status=not-checked" "$out" 0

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

# --- case 8: verified artifacts stage without changing live binaries ----
FIXTURES="$WORK/fixtures"
mkdir -p "$FIXTURES/ts/tailscale_1.2.3_amd64" "$FIXTURES/live"
printf '#!/bin/sh\necho "tailscale 1.2.3"\n' >"$FIXTURES/ts/tailscale_1.2.3_amd64/tailscale"
printf '#!/bin/sh\necho "tailscaled 1.2.3"\n' >"$FIXTURES/ts/tailscale_1.2.3_amd64/tailscaled"
tar -czf "$FIXTURES/tailscale_1.2.3_amd64.tgz" -C "$FIXTURES/ts" tailscale_1.2.3_amd64
python3 - "$FIXTURES/bws-1.2.3.zip" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1], "w") as archive:
    archive.writestr("bws-x86_64/bws", "#!/bin/sh\necho 'bws 1.2.3'\n")
PY
python3 - "$FIXTURES/bws-mismatch.zip" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1], "w") as archive:
    archive.writestr("bws-x86_64/bws", "#!/bin/sh\necho 'bws 9.9.9'\n")
PY
python3 - "$FIXTURES/restic-1.2.3.bz2" <<'PY'
import bz2
import sys
with open(sys.argv[1], "wb") as output:
    output.write(bz2.compress(b"#!/bin/sh\necho 'restic 1.2.3'\n"))
PY
TS_SHA=$(sha256sum "$FIXTURES/tailscale_1.2.3_amd64.tgz" | cut -d' ' -f1)
BWS_SHA=$(sha256sum "$FIXTURES/bws-1.2.3.zip" | cut -d' ' -f1)
RESTIC_SHA=$(sha256sum "$FIXTURES/restic-1.2.3.bz2" | cut -d' ' -f1)
printf 'binary\tversion\turl\tsha256\tformat\tversion_args\n' >"$WORK/stage.tsv"
printf 'tailscale\t1.2.3\thttps://example.invalid/tailscale_1.2.3_amd64.tgz\t%s\ttgz\t--version\n' "$TS_SHA" >>"$WORK/stage.tsv"
printf 'tailscaled\t1.2.3\thttps://example.invalid/tailscale_1.2.3_amd64.tgz\t%s\ttgz\t--version\n' "$TS_SHA" >>"$WORK/stage.tsv"
printf 'bws\t1.2.3\thttps://example.invalid/bws-1.2.3.zip\t%s\tzip\t--version\n' "$BWS_SHA" >>"$WORK/stage.tsv"
printf 'restic\t1.2.3\thttps://example.invalid/restic-1.2.3.bz2\t%s\tbz2\tversion\n' "$RESTIC_SHA" >>"$WORK/stage.tsv"
printf 'op\t-\t-\t-\t-\t--version\n' >>"$WORK/stage.tsv"
mkdir -p "$WORK/fakebin"
cat >"$WORK/fakebin/curl" <<'SH'
#!/bin/sh
out=
url=
while [ "$#" -gt 0 ]; do
  case "$1" in
  -o) out=$2; shift 2 ;;
  -*) shift ;;
  *) url=$1; shift ;;
  esac
done
cp "$FIXTURES/$(basename "$url")" "$out"
if [ -n "${RACE_DEST:-}" ]; then
  mkdir "$RACE_DEST" 2>/dev/null || true
fi
SH
chmod +x "$WORK/fakebin/curl"
printf 'live-restic-before\n' >"$FIXTURES/live/restic"
out="$(FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" "$TOOL" --stage --stage-dir "$WORK/staged" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "verified-artifacts-stage" "staged verified binaries" "$out" "$rc"
for binary in tailscale tailscaled bws restic; do
  if [ -x "$WORK/staged/$binary" ]; then
    echo "PASS staged-executable-$binary"
  else
    echo "FAIL staged-executable-$binary"
    fails=$((fails + 1))
  fi
done
op_staged=1
[ -e "$WORK/staged/op" ] || op_staged=0
check_rc "unpinned-op-not-staged" 0 "$op_staged"
live_rc=1
cmp -s "$FIXTURES/live/restic" <(printf 'live-restic-before\n') && live_rc=0
check_rc "live-binary-untouched" 0 "$live_rc"

# The census can expose the version in a separately verified stage while
# keeping installed state separate. It reports a mismatch instead of hiding it.
out="$("$TOOL" --report --bin-dir "$WORK/empty" --stage-dir "$WORK/staged" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "report-pending-stage-version" "binary=bws pin=1.2.3 running=none status=missing pending=1.2.3 pending_status=pin-match" "$out" "$rc"
check "stage-manifest-created" "$(sha256sum "$WORK/staged/bws" | awk '{print $1}')$(printf '\t')bws" "$(cat "$WORK/staged/.pinned-binaries.sha256")" 0
check "report-unpinned-stage" "binary=op pin=unpinned running=none status=unpinned pending=none pending_status=unpinned" "$out" 0

# A staged executable modified after publication must not be trusted merely
# because it still prints the pinned version. The census must detect bytes
# differing from the stage-time digest before executing the candidate.
cat >"$WORK/staged/bws" <<SH
#!/bin/sh
touch "$WORK/stage-executed"
echo 'bws 1.2.3'
SH
chmod +x "$WORK/staged/bws"
out="$("$TOOL" --report --bin-dir "$WORK/empty" --stage-dir "$WORK/staged" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "report-pending-stage-modified-bytes" "binary=bws pin=1.2.3 running=none status=missing pending=none pending_status=integrity-mismatch" "$out" "$rc"
stage_executed=1
[ ! -e "$WORK/stage-executed" ] && stage_executed=0
check_rc "modified-stage-not-executed" 0 "$stage_executed"

mkdir -p "$WORK/mismatched-stage"
cat >"$WORK/mismatched-stage/bws" <<'SH'
#!/bin/sh
echo "bws 9.9.9"
SH
chmod +x "$WORK/mismatched-stage/bws"
printf '%s\tbws\n' "$(sha256sum "$WORK/mismatched-stage/bws" | awk '{print $1}')" >"$WORK/mismatched-stage/.pinned-binaries.sha256"
out="$("$TOOL" --report --bin-dir "$WORK/empty" --stage-dir "$WORK/mismatched-stage" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "report-pending-stage-version-mismatch" "binary=bws pin=1.2.3 running=none status=missing pending=9.9.9 pending_status=mismatch" "$out" "$rc"
mkdir -p "$WORK/unverified-stage"
cp "$WORK/staged/tailscale" "$WORK/unverified-stage/bws"
out="$("$TOOL" --report --bin-dir "$WORK/empty" --stage-dir "$WORK/unverified-stage" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "report-stage-without-manifest-unverified" "binary=bws pin=1.2.3 running=none status=missing pending=none pending_status=unverified" "$out" "$rc"
mkdir -p "$WORK/empty-stage"
out="$("$TOOL" --report --stage-dir "$WORK/empty-stage" --bin-dir "$WORK/empty" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "report-pending-stage-missing" "binary=bws pin=1.2.3 running=none status=missing pending=none pending_status=missing" "$out" "$rc"

# A stage may contain an executable whose version probe fails or is unknown.
# It remains visible as unreadable, never as a pending candidate.
mkdir -p "$WORK/unreadable-stage"
cat >"$WORK/unreadable-stage/bws" <<'SH'
#!/bin/sh
echo 'bws version unavailable'
exit 1
SH
chmod +x "$WORK/unreadable-stage/bws"
printf '%s\tbws\n' "$(sha256sum "$WORK/unreadable-stage/bws" | awk '{print $1}')" >"$WORK/unreadable-stage/.pinned-binaries.sha256"
out="$("$TOOL" --report --stage-dir "$WORK/unreadable-stage" --bin-dir "$WORK/empty" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check "report-pending-stage-unreadable" "binary=bws pin=1.2.3 running=none status=missing pending=none pending_status=unreadable" "$out" "$rc"

# A bad artifact leaves no partial stage directory.
sed "s/$BWS_SHA/$(printf '%064d' 0)/" "$WORK/stage.tsv" >"$WORK/bad-stage.tsv"
FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" "$TOOL" --stage --stage-dir "$WORK/bad-staged" --table "$WORK/bad-stage.tsv" >/dev/null 2>&1
check_rc "stage-checksum-failure" 1 $?
partial_stage=0
[ -e "$WORK/bad-staged" ] && partial_stage=1
check_rc "checksum-failure-no-partial-directory" 0 "$partial_stage"

# A correctly checksummed artifact that disagrees with its declared version
# must not be published as a valid stage.
BWS_MISMATCH_SHA=$(sha256sum "$FIXTURES/bws-mismatch.zip" | cut -d' ' -f1)
printf 'binary\tversion\turl\tsha256\tformat\tversion_args\n' >"$WORK/version-mismatch.tsv"
printf 'bws\t1.2.3\thttps://example.invalid/bws-mismatch.zip\t%s\tzip\t--version\n' "$BWS_MISMATCH_SHA" >>"$WORK/version-mismatch.tsv"
FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" \
  "$TOOL" --stage --stage-dir "$WORK/version-mismatch-stage" --table "$WORK/version-mismatch.tsv" >/dev/null 2>&1
check_rc "stage-version-mismatch" 1 $?
version_mismatch_published=0
[ -e "$WORK/version-mismatch-stage" ] && version_mismatch_published=1
check_rc "version-mismatch-no-published-stage" 0 "$version_mismatch_published"

# Checksum-valid archives without the requested member fail with a stable,
# named diagnostic and never publish a partial stage.
python3 - "$FIXTURES/bws-missing-member.zip" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1], "w") as archive:
    archive.writestr("unrelated/readme.txt", "not the bws executable")
PY
mkdir -p "$FIXTURES/tar-missing-member"
printf 'not the bws executable\n' >"$FIXTURES/tar-missing-member/unrelated.txt"
tar -czf "$FIXTURES/bws-missing-member.tgz" -C "$FIXTURES/tar-missing-member" unrelated.txt
ZIP_MISSING_SHA=$(sha256sum "$FIXTURES/bws-missing-member.zip" | cut -d' ' -f1)
printf 'binary\tversion\turl\tsha256\tformat\tversion_args\n' >"$WORK/zip-missing-member.tsv"
printf 'bws\t1.2.3\thttps://example.invalid/bws-missing-member.zip\t%s\tzip\t--version\n' "$ZIP_MISSING_SHA" >>"$WORK/zip-missing-member.tsv"
out="$(FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" \
  "$TOOL" --stage --stage-dir "$WORK/zip-missing-member-stage" --table "$WORK/zip-missing-member.tsv" 2>&1)"
rc=$?
check_rc "stage-missing-zip-member-exits-1" 1 "$rc"
printf '%s' "$out" | grep -qF 'expected one bws member in zip'
check_rc "stage-missing-zip-member-named-error" 0 $?
zip_missing_published=0
[ -e "$WORK/zip-missing-member-stage" ] && zip_missing_published=1
check_rc "stage-missing-zip-member-no-published-directory" 0 "$zip_missing_published"

TGZ_MISSING_SHA=$(sha256sum "$FIXTURES/bws-missing-member.tgz" | cut -d' ' -f1)
printf 'binary\tversion\turl\tsha256\tformat\tversion_args\n' >"$WORK/tar-missing-member.tsv"
printf 'bws\t1.2.3\thttps://example.invalid/bws-missing-member.tgz\t%s\ttgz\t--version\n' "$TGZ_MISSING_SHA" >>"$WORK/tar-missing-member.tsv"
out="$(FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" \
  "$TOOL" --stage --stage-dir "$WORK/tar-missing-member-stage" --table "$WORK/tar-missing-member.tsv" 2>&1)"
rc=$?
check_rc "stage-missing-tar-member-exits-1" 1 "$rc"
printf '%s' "$out" | grep -qF 'expected one bws member in tarball'
check_rc "stage-missing-tar-member-named-error" 0 $?
tar_missing_published=0
[ -e "$WORK/tar-missing-member-stage" ] && tar_missing_published=1
check_rc "stage-missing-tar-member-no-published-directory" 0 "$tar_missing_published"

# Existing destinations are never overwritten.
mkdir "$WORK/existing-stage"
printf 'preserve\n' >"$WORK/existing-stage/marker"
FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" "$TOOL" --stage --stage-dir "$WORK/existing-stage" --table "$WORK/stage.tsv" >/dev/null 2>&1
check_rc "stage-destination-must-be-new" 1 $?
preserved_rc=1
grep -q '^preserve$' "$WORK/existing-stage/marker" && preserved_rc=0
check_rc "existing-stage-preserved" 0 "$preserved_rc"

# A destination created during download must not be replaced at publication.
# The oracle is the destination's unchanged empty state and the nonzero result.
RACE_DEST="$WORK/raced-stage" FIXTURES="$FIXTURES" PATH="$WORK/fakebin:$PATH" \
  "$TOOL" --stage --stage-dir "$WORK/raced-stage" --table "$WORK/stage.tsv" >/dev/null 2>&1
check_rc "stage-raced-empty-destination" 1 $?
raced_contents=1
[ ! -e "$WORK/raced-stage/tailscale" ] && raced_contents=0
check_rc "raced-empty-destination-preserved" 0 "$raced_contents"

"$TOOL" --stage >/dev/null 2>&1
check_rc "stage-requires-directory" 2 $?
"$TOOL" --validate --stage-dir "$WORK/wrong-mode" >/dev/null 2>&1
check_rc "stage-directory-forbidden-with-validate" 2 $?
"$TOOL" --report --stage-dir "$WORK/missing-stage" >/dev/null 2>&1
check_rc "report-stage-directory-must-exist" 1 $?

# --- #24011: symlinked invocation must not read decoy pin table ---
mkdir -p "$WORK/decoy"
printf 'bogus\theader\n' >"$WORK/decoy/pinned-binaries.tsv"
ln -s "$(cd "$(dirname "$TOOL")" && pwd)/$(basename "$TOOL")" "$WORK/decoy/pinned-binaries.sh"
out="$("$WORK/decoy/pinned-binaries.sh" --validate 2>&1)"
check_rc "symlink-decoy-table-ignored" 0 $?

# --- #24180: empty mktemp results in --stage fail by name, closed ---
mkdir -p "$WORK/shims"
printf '#!/bin/sh\nexit 0\n' >"$WORK/shims/mktemp"
chmod +x "$WORK/shims/mktemp"
out="$(PATH="$WORK/shims:$PATH" "$TOOL" --stage --stage-dir "$WORK/empty-mktemp-stage" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check_rc "empty-mktemp-staging-exits-1" 1 "$rc"
printf '%s' "$out" | grep -q 'mktemp -d failed creating the staging directory'
check_rc "empty-mktemp-staging-fails-by-name" 0 $?
empty_stage_published=0
[ -e "$WORK/empty-mktemp-stage" ] && empty_stage_published=1
check_rc "empty-mktemp-staging-not-published" 0 "$empty_stage_published"
# Second mktemp empty (the download archive): first delegates to real.
real_mktemp="$(command -v mktemp)"
cat >"$WORK/shims/mktemp" <<SHIM
#!/bin/sh
count=0
[ -f "$WORK/mktemp-count" ] && count=\$(cat "$WORK/mktemp-count")
count=\$((count + 1))
printf '%s' "\$count" >"$WORK/mktemp-count"
if [ "\$count" -eq 1 ]; then exec "$real_mktemp" "\$@"; fi
exit 0
SHIM
chmod +x "$WORK/shims/mktemp"
out="$(FIXTURES="$FIXTURES" PATH="$WORK/shims:$WORK/fakebin:$PATH" "$TOOL" --stage --stage-dir "$WORK/empty-archive-stage" --table "$WORK/stage.tsv" 2>&1)"
rc=$?
check_rc "empty-mktemp-archive-exits-1" 1 "$rc"
printf '%s' "$out" | grep -q 'mktemp failed creating the download temp file'
check_rc "empty-mktemp-archive-fails-by-name" 0 $?
empty_archive_published=0
[ -e "$WORK/empty-archive-stage" ] && empty_archive_published=1
check_rc "empty-mktemp-archive-not-published" 0 "$empty_archive_published"

if [ "$fails" -eq 0 ]; then
  echo "ALL PASS"
  exit 0
fi
echo "$fails case(s) FAILED"
exit 1
