#!/usr/bin/env bash
# Regression test for code#26797: recovery must run through the persistent
# owning service, not inside the watchdog oneshot's control group.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
BIN="$WORK/bin"
STATE="$WORK/daemon-alive"
SYSTEMCTL_LOG="$WORK/systemctl.log"
CODEX_LOG="$WORK/codex.log"
mkdir -p "$BIN"

cat >"$BIN/codex" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf '%s|%s\n' "${CODEX_SERVICE_OWNER:-watchdog}" "$*" >>"$CODEX_LOG"
case "$*" in
  "app-server daemon version")
    [[ -f "$CODEX_STATE" ]]
    ;;
  "remote-control start")
    if [[ "${CODEX_SERVICE_OWNER:-}" != "codex-remote-control.service" ]]; then
      echo "daemon start was not delegated to the owning service" >&2
      exit 70
    fi
    : >"$CODEX_STATE"
    ;;
  *)
    echo "unexpected codex invocation: $*" >&2
    exit 64
    ;;
esac
STUB

cat >"$BIN/systemctl" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$SYSTEMCTL_LOG"
if [[ "$*" != "--user restart codex-remote-control.service" ]]; then
  echo "unexpected systemctl invocation: $*" >&2
  exit 64
fi
if [[ "${SYSTEMCTL_FAIL:-0}" == 1 ]]; then
  echo "simulated owning-service restart failure" >&2
  exit 1
fi
CODEX_SERVICE_OWNER=codex-remote-control.service "$FAKE_CODEX" remote-control start
STUB
chmod +x "$BIN/codex" "$BIN/systemctl"

export CODEX_LOG CODEX_STATE="$STATE" SYSTEMCTL_LOG FAKE_CODEX="$BIN/codex"
run_watchdog() {
  PATH="$BIN:$PATH" bash "$HERE/codex-remote-control-watchdog.sh" "$FAKE_CODEX"
}
failures=0
fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# The declared one-argument command line rejects missing and extra paths
# before invoking either external command.
if PATH="$BIN:$PATH" bash "$HERE/codex-remote-control-watchdog.sh" >"$WORK/usage-missing.log" 2>&1; then
  fail "missing codex path returned success"
fi
if PATH="$BIN:$PATH" bash "$HERE/codex-remote-control-watchdog.sh" "$FAKE_CODEX" extra >"$WORK/usage-extra.log" 2>&1; then
  fail "extra positional argument returned success"
fi
if [[ -e $SYSTEMCTL_LOG || -e $CODEX_LOG ]]; then
  fail "invalid arguments invoked a subprocess"
fi

# A down daemon is recovered through the persistent unit; after the watchdog
# exits, a fresh liveness probe observes the replacement still running.
if ! run_watchdog >"$WORK/recovery.log" 2>&1; then
  fail "watchdog recovery exited non-zero: $(cat "$WORK/recovery.log")"
fi
if ! grep -Fxq -- "--user restart codex-remote-control.service" "$SYSTEMCTL_LOG"; then
  fail "watchdog did not restart codex-remote-control.service"
fi
if ! grep -Fxq -- "codex-remote-control.service|remote-control start" "$CODEX_LOG"; then
  fail "remote-control start did not run under the owning service"
fi
if ! "$FAKE_CODEX" app-server daemon version; then
  fail "replacement daemon did not remain alive after watchdog exit"
fi
if ! grep -q 'owning service restarted' "$WORK/recovery.log"; then
  fail "successful recovery was not reported to the journal stream"
fi

# A later healthy probe must not restart the unit again.
if ! run_watchdog >"$WORK/healthy.log" 2>&1; then
  fail "healthy watchdog run exited non-zero: $(cat "$WORK/healthy.log")"
fi
if [[ "$(wc -l <"$SYSTEMCTL_LOG")" -ne 1 ]]; then
  fail "healthy follow-up probe triggered another service restart"
fi

# Failed recovery remains visible on stderr and returns failure to systemd.
rm -f "$STATE"
if SYSTEMCTL_FAIL=1 run_watchdog >"$WORK/failed.log" 2>&1; then
  fail "failed owning-service restart returned success"
fi
if ! grep -q 'restart FAILED' "$WORK/failed.log"; then
  fail "failed recovery was not visible on the journal stream"
fi

if ((failures > 0)); then
  echo "codex-remote-control-watchdog tests: $failures failure(s)" >&2
  exit 1
fi
echo "codex-remote-control-watchdog tests: all passed"
