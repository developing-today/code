# Sourced immutable helper; no standalone command line. Production calls with
# no arguments. Optional path/UID/GID are only an in-process fixture seam.
# Keep the defaults in sync with override_ledger.py and tmpfiles rules.
agent_rebuild_lock_overrides() {
  local lock_path="${1:-/run/fleet-overrides/activation.lock}"
  local uid="${2:-0}" group="${3:-users}" parent_group="${4:-root}" parent
  parent="${lock_path%/*}"
  # Validate the parent before opening anything: unprivileged users cannot
  # replace the entry or redirect root's read-only open to a FIFO/symlink.
  if [[ -L $parent || ! -d $parent ]] ||
    [[ $(stat -c '%u:%G:%a' -- "$parent") != "$uid:$parent_group:755" ]] ||
    [[ -L $lock_path || ! -f $lock_path ]] ||
    [[ $(stat -c '%u:%G:%a:%h' -- "$lock_path") != "$uid:$group:660:1" ]]; then
    echo 'agent-rebuild-switch: missing or unsafe shared activation lock; refusing rebuild' >&2
    return 1
  fi
  # Linux permits exclusive flock on a read-only descriptor. Never create,
  # truncate, write to, or unlink this root-owned stable inode.
  if ! exec 9<"$lock_path"; then
    echo 'agent-rebuild-switch: shared activation lock could not be opened' >&2
    return 1
  fi
  if [[ ! -f /proc/self/fd/9 ]] ||
    [[ $(stat -Lc '%u:%G:%a:%h' /proc/self/fd/9) != "$uid:$group:660:1" ]]; then
    exec 9<&-
    echo 'agent-rebuild-switch: malformed shared activation lock descriptor' >&2
    return 1
  fi
  if ! flock -n 9; then
    exec 9<&-
    echo 'agent-rebuild-switch: shared activation lock busy; apply/rebuild already running' >&2
    return 1
  fi
  # FD 9 stays open through build, switch, health probes and rollback.
}
