#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET="$SCRIPT_DIR/install-signer.sh"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 1. Rejects unexpected arguments with exit 2 and single-line quoted offender
set +e
OUT="$(bash "$TARGET" $'extra\nPASS' 2>&1)"
RC=$?
set -e
[ "$RC" -eq 2 ] || {
  echo "FAIL: expected exit 2 on extra arg, got $RC" >&2
  exit 1
}
printf '%s\n' "$OUT" | grep -q "unexpected argument" || {
  echo "FAIL: missing offender message: $OUT" >&2
  exit 1
}

# 2. Rejects unset or whitespace-padded HOME with exit 2
set +e
OUT="$(HOME="  " ANDROID_BUILD_TOOLS="$TMP" bash "$TARGET" 2>&1)"
RC=$?
set -e
[ "$RC" -eq 2 ] || {
  echo "FAIL: expected exit 2 on padded HOME, got $RC" >&2
  exit 1
}

# 3. Rejects missing ANDROID_BUILD_TOOLS executables with explicit tool name
TOOLS="$TMP/build-tools"
mkdir -p "$TOOLS"
printf '#!/bin/sh\nexit 0\n' >"$TOOLS/aapt"
chmod +x "$TOOLS/aapt"
FAKE_HOME="$TMP/home"
mkdir -p "$FAKE_HOME"
set +e
OUT="$(HOME="$FAKE_HOME" ANDROID_BUILD_TOOLS="$TOOLS" bash "$TARGET" 2>&1)"
RC=$?
set -e
[ "$RC" -eq 1 ] || {
  echo "FAIL: expected exit 1 on missing zipalign, got $RC" >&2
  exit 1
}
printf '%s\n' "$OUT" | grep -q "zipalign" || {
  echo "FAIL: expected zipalign in error: $OUT" >&2
  exit 1
}
[ ! -e "$FAKE_HOME/.local/share/id-launchpad-signer" ] || {
  echo "FAIL: created signer dir before preflight passed" >&2
  exit 1
}

# 4. Stubbed happy path installs scripts, units, symlink, and invokes systemctl
for bin in zipalign apksigner; do
  printf '#!/bin/sh\nexit 0\n' >"$TOOLS/$bin"
  chmod +x "$TOOLS/$bin"
done
FAKE_BIN="$TMP/bin"
mkdir -p "$FAKE_BIN"
SYS_LOG="$TMP/systemctl.log"
cat >"$FAKE_BIN/systemctl" <<EOF
#!/bin/sh
printf '%s\n' "\$*" >>"$SYS_LOG"
exit 0
EOF
chmod +x "$FAKE_BIN/systemctl"

HOME="$FAKE_HOME" ANDROID_BUILD_TOOLS="$TOOLS" PATH="$FAKE_BIN:$PATH" bash "$TARGET"

[ -L "$FAKE_HOME/.local/share/id-launchpad-signer/build-tools" ] || {
  echo "FAIL: missing build-tools symlink" >&2
  exit 1
}
[ -x "$FAKE_HOME/.local/share/id-launchpad-signer/sign-apk.sh" ] || {
  echo "FAIL: missing installed sign-apk.sh" >&2
  exit 1
}
[ -x "$FAKE_HOME/.local/share/id-launchpad-signer/publish.py" ] || {
  echo "FAIL: missing installed publish.py" >&2
  exit 1
}
[ -f "$FAKE_HOME/.config/systemd/user/id-launchpad-release.service" ] || {
  echo "FAIL: missing service unit" >&2
  exit 1
}
[ -f "$FAKE_HOME/.config/systemd/user/id-launchpad-release.timer" ] || {
  echo "FAIL: missing timer unit" >&2
  exit 1
}
grep -q -- "--user daemon-reload" "$SYS_LOG" || {
  echo "FAIL: systemctl daemon-reload not called" >&2
  exit 1
}
grep -q -- "--user enable --now id-launchpad-release.timer" "$SYS_LOG" || {
  echo "FAIL: systemctl enable not called" >&2
  exit 1
}

echo "PASS: test_install_signer.sh"
