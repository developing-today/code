#!/usr/bin/env bash
# Verify the backup systemd wrappers anchor on the resolved script
# path, not the invocation path (#24250).
# Oracle: invoking install-units.sh through a symlink placed in a
# decoy tree installs units baked with the REAL tree's path (and the
# real templates), never the decoy's; and every production wrapper in
# the four backup families resolves "$0" with readlink -f before
# anchoring, with no `dirname "$0"` anchor left.
# Command line: no arguments.
if [[ $# -ne 0 ]]; then
  printf 'Unknown argument: %q\n' "$1" >&2
  printf 'Usage: %s\n' "$0" >&2
  exit 2
fi
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# --- static sweep: every production wrapper resolves before anchoring
wrappers=(
  infra/fleet-queue-backup/systemd/install-units.sh
  infra/fleet-queue-backup/systemd/run-export.sh
  infra/fleet-queue-backup/systemd/run-export-d1.sh
  infra/fleet-queue-backup/systemd/run-d1-home-export.sh
  infra/fleet-queue-backup/systemd/update-checkout.sh
  infra/github-backup/systemd/install-units.sh
  infra/github-backup/systemd/run-freshness.sh
  infra/github-backup/systemd/run-r2.sh
  infra/github-backup/systemd/run-rehost.sh
  infra/github-backup/systemd/drain-wrapper.sh
  infra/laptop-db-backup/systemd/install-units.sh
  infra/laptop-db-backup/systemd/run-fleet-metadata-import.sh
  infra/laptop-db-backup/systemd/run-pm-projector-import.sh
  infra/laptop-db-backup/systemd/run-ready-for-agent-import.sh
  infra/laptop-db-backup/systemd/run-t3code-statev2-import.sh
  infra/laptop-db-backup/systemd/run-user-prompts-import.sh
  infra/laptop-db-backup/systemd/update-checkout.sh
  infra/worktree-reaper/systemd/install-units.sh
)
for rel in "${wrappers[@]}"; do
  f="$repo/$rel"
  if ! grep -q 'readlink -f -- "\$0"' "$f"; then
    printf 'FAIL: %s does not resolve $0 with readlink -f\n' "$rel" >&2
    exit 1
  fi
  if grep -q 'cd "$(dirname "\$0")' "$f"; then
    printf 'FAIL: %s still anchors on dirname "$0"\n' "$rel" >&2
    exit 1
  fi
done

# --- behavioural decoy probe: github-backup install-units.sh
real="$tmp/real"
decoy="$tmp/decoy"
home="$tmp/home"
bin="$tmp/bin"
mkdir -p "$real/systemd" "$decoy/systemd" "$home" "$bin"
cp "$here/install-units.sh" "$real/systemd/install-units.sh"
units=(
  github-backup-fetch.service github-backup-fetch.timer
  github-backup-reconcile.service github-backup-reconcile.timer
  github-backup-drain.service github-backup-drain.timer
  github-backup-r2.service github-backup-r2.timer
  github-backup-mirror.service github-backup-mirror.timer
  github-backup-rehost.service github-backup-rehost.timer
  github-backup-freshness.service github-backup-freshness.timer
)
for u in "${units[@]}"; do
  printf 'REAL ExecStart=__GB_DIR__/systemd/run.sh\n' >"$real/systemd/$u"
  printf 'DECOY ExecStart=__GB_DIR__/systemd/run.sh\n' >"$decoy/systemd/$u"
done
ln -s "$real/systemd/install-units.sh" "$decoy/systemd/install-units.sh"
cat >"$bin/systemctl" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$HOME/systemctl.calls"
EOF
chmod +x "$bin/systemctl"

HOME="$home" PATH="$bin:$PATH" bash "$decoy/systemd/install-units.sh" >/dev/null

installed="$home/.config/systemd/user/github-backup-fetch.service"
real_anchor="$(cd "$real" && pwd -P)"
if [[ ! -f $installed ]]; then
  printf 'FAIL: no unit installed via the symlinked installer\n' >&2
  exit 1
fi
if ! grep -q "REAL ExecStart=$real_anchor/systemd/run.sh" "$installed"; then
  printf 'FAIL: installed unit is not anchored on the real tree (%s):\n' "$real_anchor" >&2
  cat "$installed" >&2
  exit 1
fi
if grep -q 'DECOY' "$installed"; then
  printf 'FAIL: installed unit came from the decoy tree:\n' >&2
  cat "$installed" >&2
  exit 1
fi
for retired in github-backup-r2 github-backup-freshness; do
  if grep -q "$retired.timer" "$home/systemctl.calls" ||
    [[ -e "$home/.config/systemd/user/$retired.timer" ]]; then
    printf 'FAIL: installer provisioned retired timer %s\n' "$retired" >&2
    exit 1
  fi
done
echo 'test-symlink-decoy-anchor.sh: all checks passed'
