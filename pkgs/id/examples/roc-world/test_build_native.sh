#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$SCRIPT_DIR/build-native.sh"
# ABI reference: tests `./build-native.sh`, which builds `targets/x64musl/libhost.a`
# from `./host/src/native_worker.zig` (framed stdin/stdout worker
# implementing the 8-callback Plaza ABI v1 in `./ABI.md` for `./platform.roc`).

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 1. Rejects unexpected arguments with exit 2
set +e
OUT="$(bash "$TARGET" --unexpected 2>&1)"
RC=$?
set -e
[ "$RC" -eq 2 ] || {
  echo "FAIL: expected exit 2 on unexpected arg, got $RC" >&2
  exit 1
}
printf '%s\n' "$OUT" | grep -q "unexpected argument" || {
  echo "FAIL: missing offender message: $OUT" >&2
  exit 1
}

# 2. Fails early when ZIG is unavailable
set +e
OUT="$(ZIG="$TMP/no-such-zig" bash "$TARGET" 2>&1)"
RC=$?
set -e
[ "$RC" -eq 1 ] || {
  echo "FAIL: expected exit 1 on missing ZIG, got $RC" >&2
  exit 1
}

# Create isolated copy of roc-world script + host source to avoid touching repo targets/
WORK="$TMP/work"
mkdir -p "$WORK/host/src"
cp "$TARGET" "$WORK/build-native.sh"
cp "$SCRIPT_DIR/../roc-native-archive.sh" "$TMP/"
printf '// stub\n' >"$WORK/host/src/native_worker.zig"

# 3. Fails cleanly when MUSL_PIECES is missing one of the four required files
BAD_PIECES="$TMP/bad-pieces"
mkdir -p "$BAD_PIECES"
touch "$BAD_PIECES/crt1.o" "$BAD_PIECES/libc.a"
FAKE_ZIG="$TMP/fake-zig"
ZIG_LOG="$TMP/zig.log"
cat >"$FAKE_ZIG" <<EOF
#!/bin/sh
printf '%s\n' "\$*" >>"$ZIG_LOG"
if [ "\$1" = ar ]; then
  case "\$2" in
    t) printf '/build/abc/clone.o\\n/build/def/clone.o\\n/build/ghi/worker.o\\n' ;;
    x) printf 'last' >clone.o; printf 'end' >worker.o ;;
    pP) case "\$4" in
      /build/abc/clone.o) printf 'first' ;;
      /build/def/clone.o) printf 'last' ;;
      *) exit 12 ;;
    esac ;;
    qcDs) dest=\$3; shift 3; cat "\$@" >"\$dest" ;;
    *) exit 13 ;;
  esac
  exit 0
fi
for arg in "\$@"; do
  case "\$arg" in
    -femit-bin=*)
      out="\${arg#-femit-bin=}"
      printf 'archive-bytes' >"\$out"
      ;;
  esac
done
exit 0
EOF
chmod +x "$FAKE_ZIG"

set +e
OUT="$(ZIG="$FAKE_ZIG" MUSL_PIECES="$BAD_PIECES" bash "$WORK/build-native.sh" 2>&1)"
RC=$?
set -e
[ "$RC" -eq 1 ] || {
  echo "FAIL: expected exit 1 on incomplete MUSL_PIECES, got $RC" >&2
  exit 1
}
printf '%s\n' "$OUT" | grep -q "libzigc.a" || {
  echo "FAIL: expected libzigc.a in error: $OUT" >&2
  exit 1
}
[ ! -s "$ZIG_LOG" ] || {
  echo "FAIL: zig should not run when MUSL_PIECES is incomplete" >&2
  exit 1
}

# 4. With valid MUSL_PIECES, skips `zig cc` and builds libhost.a
GOOD_PIECES="$TMP/good-pieces"
mkdir -p "$GOOD_PIECES"
for f in crt1.o libc.a libzigc.a libcompiler_rt.a; do
  printf 'piece-%s' "$f" >"$GOOD_PIECES/$f"
done
ZIG="$FAKE_ZIG" MUSL_PIECES="$GOOD_PIECES" bash "$WORK/build-native.sh" >/dev/null
if grep -q '^cc ' "$ZIG_LOG"; then
  echo "FAIL: zig cc should be skipped when MUSL_PIECES is set" >&2
  exit 1
fi
grep -q '^build-lib ' "$ZIG_LOG" || {
  echo "FAIL: zig build-lib was not invoked" >&2
  exit 1
}
# Oracle: Roc x64musl links static-PIE executables, so libhost.a must be built with -fPIC.
grep -q '^build-lib .*-fPIC' "$ZIG_LOG" || {
  echo "FAIL: zig build-lib was not invoked with -fPIC" >&2
  exit 1
}
[ -s "$WORK/targets/x64musl/libhost.a" ] || {
  echo "FAIL: expected non-empty libhost.a" >&2
  exit 1
}

# Oracle: both distinct clone.o members survive in their original order.
[[ $(cat "$WORK/targets/x64musl/libhost.a") == firstlastend ]]
for f in crt1.o libc.a libzigc.a libcompiler_rt.a; do
  cmp "$GOOD_PIECES/$f" "$WORK/targets/x64musl/$f"
done

# 5. Fails if zig build-lib exits 0 without producing non-empty libhost.a
EMPTY_ZIG="$TMP/empty-zig"
cat >"$EMPTY_ZIG" <<'EOF'
#!/bin/sh
exit 0
EOF
chmod +x "$EMPTY_ZIG"
rm -f "$WORK/targets/x64musl/libhost.a"
set +e
OUT="$(ZIG="$EMPTY_ZIG" MUSL_PIECES="$GOOD_PIECES" bash "$WORK/build-native.sh" 2>&1)"
RC=$?
set -e
[ "$RC" -eq 1 ] || {
  echo "FAIL: expected exit 1 on empty/missing libhost.a, got $RC" >&2
  exit 1
}

# 6. Stages musl pieces from isolated ZIG_GLOBAL_CACHE_DIR even when TMPDIR contains spaces
# Oracle: build-native.sh must stage rcrt1.o (as crt1.o) and the musl archives from an isolated
# ZIG_GLOBAL_CACHE_DIR when TMPDIR contains spaces, selecting deterministically across duplicate
# cache entries without splitting paths on whitespace.
TMPDIR_WITH_SPACES="$TMP/tmp dir with spaces"
mkdir -p "$TMPDIR_WITH_SPACES"
CACHE_ZIG="$TMP/cache-zig"
CACHE_ZIG_LOG="$TMP/cache-zig.log"
cat >"$CACHE_ZIG" <<EOF
#!/bin/sh
printf '%s\n' "\$*" >>"$CACHE_ZIG_LOG"
if [ "\$1" = cc ]; then
  mkdir -p "\$ZIG_GLOBAL_CACHE_DIR/o/a47fe086bd1729c850d80c80e091d403"
  mkdir -p "\$ZIG_GLOBAL_CACHE_DIR/o/d3bacef392d81a8b3b2cb4dbaa87fdfe"
  mkdir -p "\$ZIG_GLOBAL_CACHE_DIR/o/11111111111111111111111111111111"
  mkdir -p "\$ZIG_GLOBAL_CACHE_DIR/o/22222222222222222222222222222222"
  mkdir -p "\$ZIG_GLOBAL_CACHE_DIR/o/33333333333333333333333333333333"
  printf 'rcrt1-sorted-first' >"\$ZIG_GLOBAL_CACHE_DIR/o/a47fe086bd1729c850d80c80e091d403/rcrt1.o"
  printf 'rcrt1-sorted-second' >"\$ZIG_GLOBAL_CACHE_DIR/o/d3bacef392d81a8b3b2cb4dbaa87fdfe/rcrt1.o"
  printf 'libc-bytes' >"\$ZIG_GLOBAL_CACHE_DIR/o/11111111111111111111111111111111/libc.a"
  printf 'libzigc-bytes' >"\$ZIG_GLOBAL_CACHE_DIR/o/22222222222222222222222222222222/libzigc.a"
  printf 'libcompiler_rt-bytes' >"\$ZIG_GLOBAL_CACHE_DIR/o/33333333333333333333333333333333/libcompiler_rt.a"
  exit 0
fi
if [ "\$1" = ar ]; then
  case "\$2" in
    t) printf 'member.o\\n' ;;
    x) printf 'normalized' >member.o ;;
    pP) printf 'normalized' ;;
    qcDs) dest=\$3; shift 3; cat "\$@" >"\$dest" ;;
    *) exit 13 ;;
  esac
  exit 0
fi
for arg in "\$@"; do
  case "\$arg" in
    -femit-bin=*)
      out="\${arg#-femit-bin=}"
      printf 'host-bytes' >"\$out"
      ;;
  esac
done
exit 0
EOF
chmod +x "$CACHE_ZIG"
rm -rf "$WORK/targets"
TMPDIR="$TMPDIR_WITH_SPACES" ZIG="$CACHE_ZIG" env -u MUSL_PIECES bash "$WORK/build-native.sh" >/dev/null
grep -q '^cc .*-static-pie -fPIE' "$CACHE_ZIG_LOG" || {
  echo "FAIL: zig cc was not invoked with -static-pie -fPIE" >&2
  exit 1
}
[[ $(cat "$WORK/targets/x64musl/crt1.o") == "rcrt1-sorted-first" ]] || {
  echo "FAIL: expected crt1.o staged from deterministic sorted rcrt1.o" >&2
  exit 1
}
for f in libc.a libzigc.a libcompiler_rt.a libhost.a; do
  [[ $(cat "$WORK/targets/x64musl/$f") == "normalized" ]] || {
    echo "FAIL: expected normalized archive for $f" >&2
    exit 1
  }
done

# 7. Failing zig cc preserves stderr diagnostics instead of swallowing them
# Oracle: when zig cc exits non-zero during musl staging, build-native.sh must exit non-zero
# and let zig cc's stderr message reach the caller's stderr verbatim.
FAIL_CC_ZIG="$TMP/fail-cc-zig"
cat >"$FAIL_CC_ZIG" <<'EOF'
#!/bin/sh
if [ "$1" = cc ]; then
  echo "zig cc diagnostic: simulated link failure" >&2
  exit 1
fi
exit 0
EOF
chmod +x "$FAIL_CC_ZIG"
set +e
ERR_FILE="$TMP/fail-cc.stderr"
TMPDIR="$TMPDIR_WITH_SPACES" ZIG="$FAIL_CC_ZIG" env -u MUSL_PIECES bash "$WORK/build-native.sh" >/dev/null 2>"$ERR_FILE"
RC=$?
set -e
[ "$RC" -ne 0 ] || {
  echo "FAIL: expected non-zero exit when zig cc fails" >&2
  exit 1
}
grep -q "zig cc diagnostic: simulated link failure" "$ERR_FILE" || {
  echo "FAIL: zig cc stderr was swallowed (got: $(cat "$ERR_FILE"))" >&2
  exit 1
}

echo "PASS: test_build_native.sh"
