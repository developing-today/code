#!/usr/bin/env bash
# Contract tests for the id Android guard scripts (#23863, #23864).
# Oracle: the guards fail closed — a newline-bearing argument cannot
# forge a verdict line, manifest evasions (sdk permission variants,
# extra exported components, VpnService) fail the structural check,
# a FIFO input fails instead of hanging, an invalid tap-demo mode
# creates nothing, and duplicate/forged host address/capability
# lines are refused before any adb or workflow-command use.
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

if ((failures > 0)); then
  echo "FAIL: $failures id-android guard contract(s) broken"
  exit 1
fi
echo "PASS: id-android guard contracts hold"
