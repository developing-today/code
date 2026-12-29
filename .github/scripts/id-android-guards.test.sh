#!/usr/bin/env bash
# Contract tests for the id Android guard scripts (#23863, #23864).
# Oracle: the guards fail closed — a newline-bearing argument cannot
# forge a verdict line, manifest evasions (sdk permission variants,
# extra exported components, VpnService) fail the structural check,
# a FIFO input fails instead of hanging, an invalid tap-demo mode
# creates nothing, and duplicate/forged host address/capability
# lines are refused before any adb or workflow-command use. Also:
# unset HOME / padded toolchain/NDK fail before cargo and the mktemp
# wrapper is cleaned up on failure (#23936), negative ui bounds and
# implausible density are refused (#23938), commented-out code
# does not satisfy the structural check (#23939), string-literal
# tokens do not satisfy it either and a manifest comment mentioning
# VpnService does not false-fail it (#23981), a non-NDK
# ANDROID_NDK_HOME / nonexistent RUSTC fail before cargo (#23982),
# and a FIFO host.log fails fast instead of hanging (#23985), a
# wrapper-with-args RUSTC is named as such, not misreported as
# not-on-PATH/not-executable, while a space-bearing executable path
# is still accepted (#24084), and address/capability values outside
# the shapes live_host emits (~ + / = symbols, out-of-range port)
# are refused before adb (#24086), and the positive manifest-comment
# case does not require a working JDK (#24156), and a
# newline-bearing ANDROID_NDK_HOME cannot forge a verdict
# line (#24163), and newline-bearing ID_TAP_DEMO_OUT / RUNNER_TEMP
# paths cannot forge one via tap-demo's require_regular diagnostic
# (#24188).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

# --- argument verdict forging (#23863) ---
for script in \
  "$REPO/pkgs/id/android/check-android.sh" \
  "$REPO/pkgs/id/android/check-android-shell.sh"; do
  out="$(bash "$script" "$(printf 'x\nPASS: forged')" 2>&1 || true)"
  if grep -q '^PASS: forged' <<<"$out"; then
    note_fail "$script lets an argument forge a PASS line"
  else
    echo "ok: $script argument cannot forge a verdict line"
  fi
done

# --- manifest evasions (#23863): fixture copy of the android tree ---
mkdir -p "$TMP/pkgs/id/crates/id-android-remote"
cp -r "$REPO/pkgs/id/android" "$TMP/pkgs/id/android"
cp -r "$REPO/pkgs/id/crates/id-android-remote/src" "$TMP/pkgs/id/crates/id-android-remote/src"
mkdir -p "$TMP/pkgs/id/contract"
cp "$REPO/pkgs/id/contract/iroh-relay-ping-hosts.v1.json" "$TMP/pkgs/id/contract/"
mkdir -p "$TMP/pkgs/id-explorer/player/club"
cp "$REPO/pkgs/id-explorer/player/club/iroh-relays.mjs" \
  "$TMP/pkgs/id-explorer/player/club/"
rm -rf "$TMP/pkgs/id/android/evidence"
SHELL_CHECK="$TMP/pkgs/id/android/check-android-shell.sh"
MANIFEST="$TMP/pkgs/id/android/app/src/main/AndroidManifest.xml"
cp "$MANIFEST" "$TMP/manifest.orig"

expect_shell_fail() { # expect_shell_fail <label>
  if timeout 30 bash "$SHELL_CHECK" >/dev/null 2>&1; then
    note_fail "$1 should fail the structural check"
  else
    echo "ok: $1 fails the structural check"
  fi
  # rm first: cp onto a FIFO manifest would block forever.
  rm -f "$MANIFEST"
  cp "$TMP/manifest.orig" "$MANIFEST"
}

sed -i 's#<uses-feature#<uses-permission-sdk-23 android:name="android.permission.BIND_VPN_SERVICE" />\n    <uses-feature#' "$MANIFEST"
expect_shell_fail "uses-permission-sdk-23 evasion"

sed -i 's#</application>#<activity android:name=".Extra" android:exported="true" /></application>#' "$MANIFEST"
expect_shell_fail "second exported activity"

sed -i 's#</application>#<service android:name="android.net.VpnService" android:exported="true" /></application>#' "$MANIFEST"
expect_shell_fail "declared VpnService"

sed -i 's#<data android:scheme="id" />#<data android:scheme="https" android:host="example.com" />#' "$MANIFEST"
expect_shell_fail "non-id intent scheme"

mv "$MANIFEST" "$TMP/manifest.saved"
mkfifo "$MANIFEST"
expect_shell_fail "FIFO manifest (no hang)"
rm -f "$MANIFEST"
mv "$TMP/manifest.saved" "$MANIFEST"

# --- tap-demo mode/host-env guards (#23864) ---
TAP="$REPO/.github/scripts/id-android-tap-demo.sh"
if ID_TAP_DEMO_OUT="$TMP/created-by-bad-mode" bash "$TAP" --help >/dev/null 2>&1; then
  note_fail "invalid tap-demo mode should exit non-zero"
elif [[ -e $TMP/created-by-bad-mode ]]; then
  note_fail "invalid tap-demo mode created the output directory"
else
  echo "ok: invalid tap-demo mode creates nothing"
fi

# drive refuses duplicate addr=/cap= lines before touching adb.
mkdir -p "$TMP/runner-temp" "$TMP/tap-out"
printf 'addr=node@10.0.2.2:1234\naddr=evil@10.0.2.2:9\ncap=1.abc\n' \
  >"$TMP/runner-temp/id-tap-demo-host.env"
if RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$TMP/tap-out" \
  bash "$TAP" drive >/dev/null 2>&1; then
  note_fail "drive accepted duplicate addr= lines"
else
  echo "ok: drive refuses duplicate addr= lines"
fi
printf "addr=node@10.0.2.2:1234\ncap=1.ab'c\n" \
  >"$TMP/runner-temp/id-tap-demo-host.env"
if RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$TMP/tap-out" \
  bash "$TAP" drive >/dev/null 2>&1; then
  note_fail "drive accepted a quote-bearing capability"
else
  echo "ok: drive refuses a quote-bearing capability"
fi

# drive refuses address/capability shapes live_host never emits
# (#24086): ~ + / = symbols (keymap-dependent `input text` typing)
# and an out-of-range port, before touching adb.
for host_env_case in \
  'addr=node@10.0.2.2:1234\ncap=1.abc+def/ghi=jkl~mno' \
  'addr=node~evil@10.0.2.2:1234\ncap=1.abc' \
  'addr=node@10.0.2.2:99999\ncap=1.abc' \
  'addr=-node@10.0.2.2:1234\ncap=1.abc'; do
  printf '%b\n' "$host_env_case" >"$TMP/runner-temp/id-tap-demo-host.env"
  out="$(RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$TMP/tap-out" \
    bash "$TAP" drive 2>&1 || true)"
  if [[ $out != *"not a plain token"* ]]; then
    note_fail "drive accepted a non-live_host host.env shape: $host_env_case ($out)"
  else
    echo "ok: drive refuses non-live_host host.env shape: $host_env_case"
  fi
done

# start-host refuses duplicate capability lines from the host log
# (stub cargo materializes a fake live_host) and leaves no host.env.
mkdir -p "$TMP/fixture/.github/scripts" "$TMP/fixture/pkgs/id" "$TMP/stubbin"
cp "$TAP" "$TMP/fixture/.github/scripts/id-android-tap-demo.sh"
cat >"$TMP/stubbin/cargo" <<'STUB'
#!/usr/bin/env bash
mkdir -p target/release/examples
cat >target/release/examples/live_host <<'HOST'
#!/usr/bin/env bash
echo "ANDROID_ENDPOINT_ADDR=node@10.0.2.2:1234"
echo "ANDROID_JOIN_CAPABILITY=1.abc"
echo "ANDROID_JOIN_CAPABILITY=1.evil"
echo "Host ready; press Ctrl-C to stop."
HOST
chmod +x target/release/examples/live_host
STUB
chmod +x "$TMP/stubbin/cargo"
printf 'addr=stale@10.0.2.2:1\ncap=1.stale\n' >"$TMP/runner-temp/id-tap-demo-host.env"
if PATH="$TMP/stubbin:$PATH" RUNNER_TEMP="$TMP/runner-temp" \
  ID_TAP_DEMO_OUT="$TMP/tap-out" \
  bash "$TMP/fixture/.github/scripts/id-android-tap-demo.sh" start-host >/dev/null 2>&1; then
  note_fail "start-host accepted duplicate capability lines"
elif [[ -e $TMP/runner-temp/id-tap-demo-host.env ]]; then
  note_fail "failed start-host left a stale host.env behind"
else
  echo "ok: start-host refuses duplicate capability lines, no stale host.env"
fi

# --- check-android environment seam (#23936) ---
# Oracle: unset HOME / padded toolchain / padded NDK fail closed with a
# named message BEFORE cargo runs; a failing Android check still
# removes the mktemp passthrough wrapper (trap, not a final rm).
mkdir -p "$TMP/android-stubbin"
cat >"$TMP/android-stubbin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "cargo $*" >>"$CARGO_LOG"
exit 0
STUB
cat >"$TMP/android-stubbin/rustup" <<'STUB'
#!/usr/bin/env bash
if [[ $1 == which ]]; then
  echo /bin/true
  exit 0
fi
echo "$CARGO_BUILD_RUSTC_WRAPPER" >"$WRAPPER_LOG"
exit 7
STUB
chmod +x "$TMP/android-stubbin/cargo" "$TMP/android-stubbin/rustup"
CHECK_ANDROID="$REPO/pkgs/id/android/check-android.sh"
export CARGO_LOG="$TMP/cargo.log" WRAPPER_LOG="$TMP/wrapper.log"

rm -f "$CARGO_LOG"
out="$(env -u HOME -u ANDROID_NDK_HOME PATH="$TMP/android-stubbin:$PATH" \
  bash "$CHECK_ANDROID" 2>&1 || true)"
if [[ -e $CARGO_LOG ]]; then
  note_fail "check-android ran cargo despite unset HOME and no NDK"
elif [[ $out != *"HOME is unset"* ]]; then
  note_fail "check-android unset-HOME failure does not name HOME: $out"
else
  echo "ok: check-android fails closed on unset HOME before cargo"
fi

# An interior-newline ANDROID_NDK_HOME must not forge a verdict
# line via the "NDK:" echo before validation refuses it (#24163).
out="$(ANDROID_NDK_HOME="$(printf 'x\nPASS: forged')" \
PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
if grep -q '^PASS: forged' <<<"$out"; then
  note_fail "check-android lets a newline-bearing ANDROID_NDK_HOME forge a PASS line"
else
  echo "ok: check-android newline-bearing ANDROID_NDK_HOME cannot forge a verdict line"
fi

for seam in toolchain ndk; do
  rm -f "$CARGO_LOG"
  if [[ $seam == toolchain ]]; then
    out="$(RUSTUP_TOOLCHAIN=' 1.99.1 ' ANDROID_NDK_HOME="$TMP/ndk" \
      PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
  else
    out="$(ANDROID_NDK_HOME=" $TMP/ndk " \
      PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
  fi
  if [[ -e $CARGO_LOG ]]; then
    note_fail "check-android ran cargo despite padded $seam"
  elif [[ $out != *"usage error"* ]]; then
    note_fail "check-android padded $seam is not a usage error: $out"
  else
    echo "ok: check-android refuses padded $seam before cargo"
  fi
done

# A fake but correctly shaped NDK for the tests that must reach cargo.
mkdir -p "$TMP/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
for ndk_tool in aarch64-linux-android21-clang aarch64-linux-android21-clang++ llvm-ar; do
  printf '#!/bin/sh\nexit 0\n' >"$TMP/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/$ndk_tool"
  chmod +x "$TMP/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/$ndk_tool"
done

for seam in ndk rustc; do
  rm -f "$CARGO_LOG"
  if [[ $seam == ndk ]]; then
    out="$(ANDROID_NDK_HOME="$TMP/not-an-ndk" \
      PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
  else
    out="$(ANDROID_NDK_HOME="$TMP/ndk" RUSTC=/nonexistent/rustc \
      PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
  fi
  if [[ -e $CARGO_LOG ]]; then
    note_fail "check-android ran cargo despite invalid $seam"
  elif [[ $out != *"usage error"* ]]; then
    note_fail "check-android invalid $seam is not a usage error: $out"
  else
    echo "ok: check-android refuses invalid $seam before cargo"
  fi
done

# Wrapper-with-args RUSTC spellings are named, not misreported
# (#24084); a space-bearing executable path is still accepted.
for rustc_spelling in 'sccache rustc' '/usr/bin/sccache rustc'; do
  rm -f "$CARGO_LOG"
  out="$(ANDROID_NDK_HOME="$TMP/ndk" RUSTC="$rustc_spelling" \
    PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
  if [[ -e $CARGO_LOG ]]; then
    note_fail "check-android ran cargo despite wrapper RUSTC '$rustc_spelling'"
  elif [[ $out != *"not a wrapper command with arguments"* ]]; then
    note_fail "check-android wrapper RUSTC '$rustc_spelling' is not named: $out"
  else
    echo "ok: check-android names wrapper-with-args RUSTC '$rustc_spelling' before cargo"
  fi
done
mkdir -p "$TMP/space dir"
printf '#!/bin/sh\nexit 0\n' >"$TMP/space dir/rustc"
chmod +x "$TMP/space dir/rustc"
rm -f "$CARGO_LOG" "$WRAPPER_LOG"
out="$(ANDROID_NDK_HOME="$TMP/ndk" RUSTC="$TMP/space dir/rustc" \
  PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" 2>&1 || true)"
if [[ $out == *"usage error"* ]]; then
  note_fail "check-android refused a space-bearing executable RUSTC path: $out"
elif [[ ! -s $WRAPPER_LOG ]]; then
  note_fail "check-android space-bearing RUSTC never reached the Android check"
else
  echo "ok: check-android accepts a space-bearing executable RUSTC path"
fi

rm -f "$CARGO_LOG" "$WRAPPER_LOG"
if env -u RUSTC ANDROID_NDK_HOME="$TMP/ndk" \
  PATH="$TMP/android-stubbin:$PATH" bash "$CHECK_ANDROID" >/dev/null 2>&1; then
  note_fail "check-android passed despite the Android check failing"
elif [[ ! -s $WRAPPER_LOG ]]; then
  note_fail "check-android never reached the Android check (no wrapper recorded)"
elif [[ -e $(cat "$WRAPPER_LOG") ]]; then
  note_fail "check-android leaked the mktemp passthrough wrapper on failure"
else
  echo "ok: check-android removes the passthrough wrapper on failure"
fi

# --- commented-out code must not satisfy the shell check (#23939) ---
MAIN_ACTIVITY="$TMP/pkgs/id/android/app/src/main/java/org/developingtoday/id/MainActivity.kt"
cp "$MAIN_ACTIVITY" "$TMP/MainActivity.orig"
sed -i 's#adapter\.enableForegroundDispatch#// adapter.enableForegroundDispatch#' "$MAIN_ACTIVITY"
if timeout 30 bash "$SHELL_CHECK" >/dev/null 2>&1; then
  note_fail "commented-out enableForegroundDispatch passes the structural check"
else
  echo "ok: commented-out enableForegroundDispatch fails the structural check"
fi
cp "$TMP/MainActivity.orig" "$MAIN_ACTIVITY"

# --- string-literal tokens / manifest comments (#23981) ---
sed -i 's#adapter\.enableForegroundDispatch#// adapter.enableForegroundDispatch#' "$MAIN_ACTIVITY"
printf '\nval be833_fake = "enableForegroundDispatch disableForegroundDispatch"\n' >>"$MAIN_ACTIVITY"
if timeout 30 bash "$SHELL_CHECK" >/dev/null 2>&1; then
  note_fail "string-literal enableForegroundDispatch passes the structural check"
else
  echo "ok: string-literal enableForegroundDispatch fails the structural check"
fi
cp "$TMP/MainActivity.orig" "$MAIN_ACTIVITY"

sed -i 's#</manifest>#<!-- no VpnService here --></manifest>#' "$MANIFEST"
# This is the suite's only positive shell-check case, so it alone
# reaches the trailing javac/java NdefUriDecoder fixture stage.
# Stub both: the case asserts the structural verdict, and requiring
# a working JDK made it false-fail (blaming the manifest comment)
# wherever javac is absent or broken (#24156). The Java fixture
# stays gated by the direct check-android-shell.sh invocation that
# precedes this suite in scripts-test.yml / the suite registry.
mkdir -p "$TMP/jdk-stubbin"
for jdk_tool in javac java; do
  printf '#!/bin/sh\nexit 0\n' >"$TMP/jdk-stubbin/$jdk_tool"
  chmod +x "$TMP/jdk-stubbin/$jdk_tool"
done
if manifest_comment_out="$(PATH="$TMP/jdk-stubbin:$PATH" timeout 60 bash "$SHELL_CHECK" 2>&1)"; then
  echo "ok: manifest comment mentioning VpnService does not false-fail"
else
  note_fail "manifest comment mentioning VpnService false-fails the structural check: $manifest_comment_out"
fi
rm -f "$MANIFEST"
cp "$TMP/manifest.orig" "$MANIFEST"

# --- string-view asserts fakable by stray literals (#24052) ---
# Oracle: loading the wrong library while a raw string carries the
# required loadLibrary spelling, and claiming "Connected" while a
# stray literal carries "Not connected", both fail the check.
NATIVE_BRIDGE="$TMP/pkgs/id/android/app/src/main/java/org/developingtoday/id/NativeBridge.kt"
cp "$NATIVE_BRIDGE" "$TMP/NativeBridge.orig"
sed -i 's#System.loadLibrary("id_android_remote")#System.loadLibrary("evil")#' "$NATIVE_BRIDGE"
printf '\nval be842_fake = """System.loadLibrary("id_android_remote")"""\n' >>"$NATIVE_BRIDGE"
if timeout 30 bash "$SHELL_CHECK" >/dev/null 2>&1; then
  note_fail "raw-string loadLibrary fake passes the structural check"
else
  echo "ok: raw-string loadLibrary fake fails the structural check"
fi
cp "$TMP/NativeBridge.orig" "$NATIVE_BRIDGE"

sed -i 's#= "Not connected"#= "Connected"#g' "$MAIN_ACTIVITY"
printf '\nval be842_fake = "Not connected"\nval be842_raw = """status.text = "Not connected" """\n' >>"$MAIN_ACTIVITY"
if timeout 30 bash "$SHELL_CHECK" >/dev/null 2>&1; then
  note_fail "stray-literal Not connected fake passes the structural check"
else
  echo "ok: stray-literal Not connected fake fails the structural check"
fi
cp "$TMP/MainActivity.orig" "$MAIN_ACTIVITY"

# --- FIFO host.log fails fast (#23985) ---
mkdir -p "$TMP/tap-out-fifo"
mkfifo "$TMP/tap-out-fifo/host.log"
out="$(RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$TMP/tap-out-fifo" \
  timeout 10 bash "$TMP/fixture/.github/scripts/id-android-tap-demo.sh" start-host 2>&1 || true)"
if [[ $out != *"host.log is not a regular file"* ]]; then
  note_fail "start-host with FIFO host.log did not fail fast: $out"
else
  echo "ok: start-host refuses FIFO host.log instead of hanging"
fi
rm -f "$TMP/tap-out-fifo/host.log"

# drive refuses a symlinked host.env before touching adb.
printf 'addr=node@10.0.2.2:1234\ncap=1.abc\n' >"$TMP/host-env-target"
rm -f "$TMP/runner-temp/id-tap-demo-host.env"
ln -s "$TMP/host-env-target" "$TMP/runner-temp/id-tap-demo-host.env"
out="$(RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$TMP/tap-out" \
  timeout 10 bash "$TMP/fixture/.github/scripts/id-android-tap-demo.sh" drive 2>&1 || true)"
if [[ $out != *"host.env is not a regular file"* ]]; then
  note_fail "drive accepted a symlinked host.env: $out"
else
  echo "ok: drive refuses a symlinked host.env"
fi
rm -f "$TMP/runner-temp/id-tap-demo-host.env"

# --- newline-bearing env paths cannot forge a verdict (#24188) ---
# Oracle: require_regular %q-quotes the env-derived path, so a
# newline in RUNNER_TEMP / ID_TAP_DEMO_OUT stays escaped on the
# diagnostic line instead of starting a forged PASS line.
forge_rt="$TMP/rt"$'\n'"PASS: forged-rt"
mkdir -p "$forge_rt"
ln -s "$TMP/host-env-target" "$forge_rt/id-tap-demo-host.env"
out="$(RUNNER_TEMP="$forge_rt" ID_TAP_DEMO_OUT="$TMP/tap-out" \
  timeout 10 bash "$TMP/fixture/.github/scripts/id-android-tap-demo.sh" drive 2>&1 || true)"
if [[ $out != *"host.env is not a regular file"* ]]; then
  note_fail "drive with newline RUNNER_TEMP did not fail closed: $out"
elif grep -q '^PASS: forged-rt' <<<"$out"; then
  note_fail "newline RUNNER_TEMP forged a PASS line: $out"
else
  echo "ok: newline RUNNER_TEMP cannot forge a verdict line"
fi
rm -f "$forge_rt/id-tap-demo-host.env"

forge_out="$TMP/out"$'\n'"PASS: forged-out"
mkdir -p "$forge_out"
mkfifo "$forge_out/host.log"
out="$(RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$forge_out" \
  timeout 10 bash "$TMP/fixture/.github/scripts/id-android-tap-demo.sh" start-host 2>&1 || true)"
if [[ $out != *"host.log is not a regular file"* ]]; then
  note_fail "start-host with newline ID_TAP_DEMO_OUT did not fail closed: $out"
elif grep -q '^PASS: forged-out' <<<"$out"; then
  note_fail "newline ID_TAP_DEMO_OUT forged a PASS line: $out"
else
  echo "ok: newline ID_TAP_DEMO_OUT cannot forge a verdict line"
fi
rm -f "$forge_out/host.log"

# --- tap-demo bounds/density guards (#23938): stub adb drive ---
# Oracle: negative bounds are never sign-flipped into a tap, and an
# implausible density fails before any probe gesture is sent.
mkdir -p "$TMP/adb-stubbin" "$TMP/adb-state" "$TMP/tap-out2"
cat >"$TMP/adb-stubbin/adb" <<'STUB'
#!/usr/bin/env bash
echo "$*" >>"$ADB_STATE/log"
case "$*" in
"wait-for-device" | "install "* | "logcat "* | "shell am start "*) exit 0 ;;
"shell getprop "*) echo 34 ;;
"shell dumpsys "*) echo "mInputShown=false" ;;
"shell wm density")
  if [[ ${ADB_MODE:-} == density ]]; then
    echo "Physical density: 99999999999999999999"
  else
    echo "Physical density: 420"
  fi
  ;;
"shell input tap "*)
  read -r _ _ _ x y <<<"$*"
  if [[ $y == 205 ]]; then touch "$ADB_STATE/tapped"; fi
  if ((y < 50)); then printf 'host\n' >"$ADB_STATE/selected-field"
  elif ((y < 110)); then printf 'name\n' >"$ADB_STATE/selected-field"
  elif ((y < 170)); then printf 'cap\n' >"$ADB_STATE/selected-field"
  fi
  ;;
"shell input text "*)
  read -r _ _ _ value <<<"$*"
  value=${value#\'}
  value=${value%\'}
  field=$(cat "$ADB_STATE/selected-field" 2>/dev/null || true)
  [[ -n $field ]] && printf '%s' "$value" >"$ADB_STATE/$field"
  ;;
"shell input "*) exit 0 ;;
"exec-out screencap "*) printf 'PNG-stub' ;;
"exec-out uiautomator "*)
  connect_bounds="[0,180][500,230]"
  [[ ${ADB_MODE:-} == negative ]] && connect_bounds="[-100,180][100,230]"
  host=$(cat "$ADB_STATE/host" 2>/dev/null || true)
  name=$(cat "$ADB_STATE/name" 2>/dev/null || true)
  cap=$(cat "$ADB_STATE/cap" 2>/dev/null || true)
  plays="plays=0"
  [[ -e $ADB_STATE/tapped ]] && plays="plays=1"
  cat <<XML
<hierarchy><node text="$host" content-desc="World host address" bounds="[0,0][500,50]"/><node text="$name" content-desc="World name" bounds="[0,60][500,110]"/><node text="$cap" content-desc="World join capability" bounds="[0,120][500,170]"/><node text="Connect" content-desc="" bounds="$connect_bounds"/><node text="Connected to live app" content-desc="" bounds="[0,240][500,290]"/><node text="$plays" content-desc="" bounds="[0,300][1000,600]"/></hierarchy>
UI hierarchy dumped to: /dev/tty
XML
  ;;
*) exit 0 ;;
esac
STUB
chmod +x "$TMP/adb-stubbin/adb"
export ADB_STATE="$TMP/adb-state"

run_drive() { # run_drive <mode>
  rm -f "$ADB_STATE/log" "$ADB_STATE/tapped"
  printf 'addr=node@10.0.2.2:1234\ncap=1.abc\n' \
    >"$TMP/runner-temp/id-tap-demo-host.env"
  ADB_MODE="$1" PATH="$TMP/adb-stubbin:$PATH" \
    RUNNER_TEMP="$TMP/runner-temp" ID_TAP_DEMO_OUT="$TMP/tap-out2" \
    timeout 60 bash "$TMP/fixture/.github/scripts/id-android-tap-demo.sh" drive 2>&1
}

out="$(run_drive negative || true)"
if [[ $out != *"no Connect button"* ]]; then
  note_fail "drive with negative Connect bounds did not refuse the node: $out"
elif grep -q 'shell input tap 0 205' "$ADB_STATE/log"; then
  note_fail "drive tapped the sign-flipped negative bounds"
else
  echo "ok: drive refuses negative bounds instead of sign-flipping them"
fi

out="$(run_drive density || true)"
if [[ $out != *"implausible display density"* ]]; then
  note_fail "drive with overflowing density did not fail closed: $out"
elif grep -q 'shell input swipe' "$ADB_STATE/log"; then
  note_fail "drive sent probe gestures despite implausible density"
else
  echo "ok: drive fails closed on implausible density before probes"
fi

# Symlink anchor (#24082): invoking a symlinked tap-demo copy must
# anchor the repo root (and thus the default output dir) to the
# script's own tree, not the decoy tree beside the symlink. drive
# then refuses the missing host.env, but the output dir it created
# shows which tree it anchored to.
mkdir -p "$TMP/anchor-real/.github/scripts" "$TMP/anchor-decoy/.github/scripts" \
  "$TMP/anchor-runner-temp"
cp "$TAP" "$TMP/anchor-real/.github/scripts/id-android-tap-demo.sh"
ln -s "$TMP/anchor-real/.github/scripts/id-android-tap-demo.sh" \
  "$TMP/anchor-decoy/.github/scripts/id-android-tap-demo.sh"
RUNNER_TEMP="$TMP/anchor-runner-temp" \
  bash "$TMP/anchor-decoy/.github/scripts/id-android-tap-demo.sh" drive \
  >/dev/null 2>&1 || true
if [[ -e $TMP/anchor-decoy/id-android-tap-demo ]]; then
  note_fail "symlinked tap-demo anchored to the decoy tree"
elif [[ ! -d $TMP/anchor-real/id-android-tap-demo ]]; then
  note_fail "symlinked tap-demo did not anchor to the script tree"
else
  echo "ok: symlinked tap-demo anchors to the script tree, not the decoy tree"
fi

if ((failures > 0)); then
  echo "FAIL: $failures id-android guard contract(s) broken"
  exit 1
fi
echo "PASS: id-android guard contracts hold"
