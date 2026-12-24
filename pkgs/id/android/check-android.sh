#!/usr/bin/env bash
# Slice-1 Android gate for the id-client facade (#7938 child #13403).
# Pass/fail: host tests (unit + dependency boundary + authenticated
# session), then the Android arm64-v8a target resolve.
#
# Toolchain notes (verified 2026-11-23 on this host):
# - Host checks use the ambient `cargo` (nix 1.99.0 here) with NO `RUSTC`
#   override: exporting a mismatched `RUSTC` poisons proc-macro reuse
#   (E0514) by mixing the ambient cargo with another toolchain's rustc.
# - The Android check uses `rustup run <toolchain> cargo` with an
#   explicit RUSTC scoped to that invocation only: the bare `rustc` on
#   PATH belongs to a different sysroot and reports the android target
#   as missing (E0463). The user-wide sccache wrapper
#   (~/.cargo/config.toml `build.rustc-wrapper`) is bypassed there via
#   a passthrough wrapper so the 1.99.1 target build never shares cache
#   entries with the ambient 1.99.0 host build.
# - The `ring`/`aws-lc-sys` build scripts need the NDK clang:
#   ANDROID_NDK_HOME must point at an installed NDK (e.g.
#   ~/.local/share/android-sdk/ndk/27.0.12077973); cc-rs derives
#   `aarch64-linux-android<api>-clang` from it. Without it the target
#   check fails at C compilation, not at Rust resolution.
# Argument contract (#3352): this gate takes no arguments. Any
# argument is a usage error naming the offender (exit 2), checked
# before any subprocess, network, or file write.
set -euo pipefail

if [ "$#" -gt 0 ]; then
  echo "usage: check-android.sh (takes no arguments)" >&2
  # %q keeps a newline-bearing argument on one line: echoing it raw
  # would let it forge a PASS/FAIL verdict line in CI output (#23863).
  printf 'check-android.sh: usage error: unexpected argument: %q\n' "$1" >&2
  exit 2
fi

cd "$(dirname "$0")/.."

TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.99.1}"
# Validate the environment seam before any subprocess (#23936): a
# padded toolchain/NDK/RUSTC otherwise fails obscurely inside rustup
# or path construction, and an unset HOME crashed the NDK probe under
# `set -u` — after the full host test run had already been spent.
if ! [[ $TOOLCHAIN =~ ^[A-Za-z0-9][A-Za-z0-9._+-]*$ ]]; then
  printf 'check-android.sh: usage error: RUSTUP_TOOLCHAIN is not a plain toolchain name: %q\n' "$TOOLCHAIN" >&2
  exit 2
fi
for seam in ANDROID_NDK_HOME RUSTC; do
  seam_value="${!seam:-}"
  case $seam_value in
  [[:space:]]* | *[[:space:]])
    printf 'check-android.sh: usage error: %s must not be whitespace-padded: %q\n' "$seam" "$seam_value" >&2
    exit 2
    ;;
  esac
done

# Resolve the NDK up front so a missing one fails before host tests.
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  case ${HOME:-} in
  '' | [[:space:]]* | *[[:space:]])
    echo "FAIL: ANDROID_NDK_HOME is unset and HOME is unset or whitespace-padded, so no NDK can be probed under ~/.local/share/android-sdk/ndk/"
    echo 'install one with: sdkmanager --install "ndk;27.0.12077973"'
    exit 1
    ;;
  esac
  for candidate in "$HOME/.local/share/android-sdk/ndk/"*/; do
    if [ -x "${candidate}toolchains/llvm/prebuilt/linux-x86_64/bin/clang" ]; then
      export ANDROID_NDK_HOME="$candidate"
      break
    fi
  done
fi
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  echo "FAIL: ANDROID_NDK_HOME is unset and no NDK found under ~/.local/share/android-sdk/ndk/"
  echo 'install one with: sdkmanager --install "ndk;27.0.12077973"'
  exit 1
fi
# %q: an interior newline in ANDROID_NDK_HOME (the padded check
# above only rejects leading/trailing whitespace) would otherwise
# forge a PASS verdict line before validation refuses it (#24163).
printf 'NDK: %q\n' "$ANDROID_NDK_HOME"
# An explicitly set ANDROID_NDK_HOME pointing at a non-NDK directory
# (or a nonexistent RUSTC) otherwise passes this seam and fails only
# at clang/cargo use, after the full host test run (#23982). Validate
# the exact tools the Android check will invoke, before any cargo.
NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
for ndk_tool in aarch64-linux-android21-clang aarch64-linux-android21-clang++ llvm-ar; do
  if [ ! -x "$NDK_BIN/$ndk_tool" ]; then
    printf 'check-android.sh: usage error: ANDROID_NDK_HOME is not an installed NDK (missing executable %s): %q\n' "$ndk_tool" "$ANDROID_NDK_HOME" >&2
    exit 2
  fi
done
if [ -n "${RUSTC:-}" ]; then
  # A wrapper-with-args spelling (RUSTC="sccache rustc") is not a
  # single executable: name it instead of misreporting it as
  # not-on-PATH / not-an-executable-file (#24084). Cargo treats RUSTC
  # as one compiler path, and this gate deliberately bypasses the
  # rustc wrapper for the Android check (passthrough below) while
  # host tests run with RUSTC unset, so splitting and accepting the
  # wrapper would break the cache-isolation contract. A real
  # executable path that merely contains spaces stays accepted.
  case $RUSTC in
  *[[:space:]]*)
    if [ ! -x "$RUSTC" ]; then
      printf 'check-android.sh: usage error: RUSTC must be a single compiler executable, not a wrapper command with arguments (point RUSTC at rustc itself): %q\n' "$RUSTC" >&2
      exit 2
    fi
    ;;
  esac
  case $RUSTC in
  */*)
    if [ ! -x "$RUSTC" ]; then
      printf 'check-android.sh: usage error: RUSTC is not an executable file: %q\n' "$RUSTC" >&2
      exit 2
    fi
    ;;
  *)
    if ! command -v "$RUSTC" >/dev/null 2>&1; then
      printf 'check-android.sh: usage error: RUSTC is not on PATH: %q\n' "$RUSTC" >&2
      exit 2
    fi
    ;;
  esac
fi

echo "== host: id-client tests (boundary + session) =="
env -u RUSTC cargo test -p id-client

echo "== android target resolve: aarch64-linux-android =="
# cc-rs (used by ring/aws-lc-sys build scripts) does not derive the NDK
# clang from ANDROID_NDK_HOME; it needs CC/CXX/AR for the target triple.
# API 21 is the arm64-v8a minimum and keeps slice 1 compatible with the
# widest device range.
export TARGET_CC="$NDK_BIN/aarch64-linux-android21-clang"
export TARGET_CXX="$NDK_BIN/aarch64-linux-android21-clang++"
export TARGET_AR="$NDK_BIN/llvm-ar"
# Passthrough wrapper: `exec`s the real compiler with no caching, so the
# Android-target build under toolchain $TOOLCHAIN cannot read or write
# sccache entries owned by the ambient host toolchain.
ID_CLIENT_PASSTHROUGH="$(mktemp)"
# An empty mktemp result must never be used as a write/chmod target,
# and the wrapper must be removed on every exit — a failing cargo
# check previously leaked it because `set -e` skipped the final rm.
if [ -z "$ID_CLIENT_PASSTHROUGH" ] || [ ! -f "$ID_CLIENT_PASSTHROUGH" ]; then
  echo "FAIL: mktemp did not create the passthrough wrapper" >&2
  exit 1
fi
trap 'rm -f "$ID_CLIENT_PASSTHROUGH"' EXIT
printf '#!/usr/bin/env bash\nexec "$@"\n' >"$ID_CLIENT_PASSTHROUGH"
chmod +x "$ID_CLIENT_PASSTHROUGH"
# Isolated target dir: the 1.99.1 android-resolve build (including its
# host proc-macros) must not share target/ with the ambient 1.99.0 host
# build — sharing produces E0514 cross-version reuse errors in both
# directions and confuses sccache. Verified 2026-11-23.
export CARGO_TARGET_DIR="$PWD/target/android-check"
export RUSTC="${RUSTC:-$(rustup which --toolchain "$TOOLCHAIN" rustc)}"
CARGO_BUILD_RUSTC_WRAPPER="$ID_CLIENT_PASSTHROUGH" \
  rustup run "$TOOLCHAIN" cargo check -p id-client --target aarch64-linux-android
