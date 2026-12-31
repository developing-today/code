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

echo "PASS: test_build_native.sh"
