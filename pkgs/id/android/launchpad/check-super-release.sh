#!/usr/bin/env bash
# Manual regression check for #28041, not invoked by CI.
# Use a fresh KVM AVD and a standalone local HTML WebView probe (not Chrome).
# Download:
# https://github.com/developing-today/code/releases/download/id-launchpad-v0.10.1/ID-Launchpad-0.10.1.apk
# Requires adb, apksigner, sha256sum, and curl on PATH.
# Invoke with bash; leave signed-in accounts and public interactions untouched.
set -euo pipefail
if [[ $# != 2 || ! $1 =~ ^emulator-[0-9]+$ ]]; then
  echo 'Usage: verify.sh emulator-SERIAL pinned-release.apk' >&2
  exit 2
fi
serial=$1
apk=$2
pkg=today.developing.id.launchpad
expected=8ac18c10788a8fcc48eb53197eb5fb4c1d93ac08931a35a37405e7be0121c4c5
[[ -r /dev/kvm && -w /dev/kvm ]] || {
  echo 'KVM unavailable; not trying software rendering'
  exit 3
}
adbq() { adb -s "$serial" "$@"; }
[[ "$(adbq shell getprop ro.kernel.qemu | tr -d '\r')" == 1 ]] || exit 3
actual=$(sha256sum -- "$apk")
[[ ${actual%% *} == "$expected" ]] || {
  echo 'APK digest mismatch'
  exit 4
}
apksigner verify "$apk"
if adbq shell pm path "$pkg" | grep '^package:' >/dev/null; then
  echo 'Refusing a previously installed package; start a clean AVD'
  exit 3
fi
printf 'Android API %s; ' "$(adbq shell getprop ro.build.version.sdk | tr -d '\r')"
adbq shell dumpsys webviewupdate | grep 'Current WebView package'
printf 'Worker before: '
curl -fsS https://id-launchpad.developing-today.workers.dev/version
echo
read -r -p 'Did the standalone local HTML WebView probe visibly render? Type PROBE_PASS: ' probe
[[ $probe == PROBE_PASS ]] || {
  echo 'Standalone renderer baseline unverified'
  exit 5
}
adbq install "$apk"
package_info=$(adbq shell dumpsys package "$pkg" | tr -d '\r')
grep -E 'versionCode=11([[:space:]]|$)' <<<"$package_info"
grep -E 'versionName=0\.10\.1$' <<<"$package_info"
adbq shell am start -W -n "$pkg/.LaunchpadActivity"
read -r -p 'Search “Super”, select its native tile, and check that it says Launch (not View in store). Tap Launch and inspect Reception. Type RECEPTION_PASS only after observing it: ' verdict
[[ $verdict == RECEPTION_PASS ]] || {
  echo 'Super Reception unverified'
  exit 6
}
adbq shell dumpsys activity activities | grep -E 'topResumedActivity=.*today\.developing\.id\.launchpad/\.HostedActivity' >/dev/null
printf 'Worker after: '
curl -fsS https://id-launchpad.developing-today.workers.dev/version
echo
echo 'Emulated native Launch → hosted Reception verified (not physical-device proof).'
