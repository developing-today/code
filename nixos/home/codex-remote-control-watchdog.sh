# codex-remote-control-watchdog — liveness check for the Codex
# app-server daemon (developing-today/code#1845). Run by the
# codex-remote-control-watchdog user timer from
# codex-remote-control.nix.
#
# The daemon is owned by the vendor CLI (see the module header), so
# the oneshot start unit cannot tell systemd when it dies. This
# check probes the CLI's own liveness surface
# (`codex app-server daemon version`): exit 0 means the daemon
# answered. Anything else means it is down, and the check restarts
# `codex-remote-control.service`. The persistent unit owns the daemon's
# cgroup; the watchdog oneshot must not start the detached daemon in its
# own short-lived control group. Every verdict is echoed to stdout/stderr,
# which lands in the journal under the check's unit.
# Usage: codex-remote-control-watchdog <codex-path> (exactly one path).
set -u

if [[ $# -ne 1 || -z $1 ]]; then
  echo "usage: codex-remote-control-watchdog <codex-path>" >&2
  exit 2
fi

codex="$1"

if "$codex" app-server daemon version >/dev/null 2>&1; then
  echo "codex-remote-control-watchdog: daemon up"
  exit 0
fi

echo "codex-remote-control-watchdog: daemon down, restarting codex-remote-control.service"
if systemctl --user restart codex-remote-control.service; then
  echo "codex-remote-control-watchdog: owning service restarted"
else
  echo "codex-remote-control-watchdog: restart FAILED" >&2
  exit 1
fi
