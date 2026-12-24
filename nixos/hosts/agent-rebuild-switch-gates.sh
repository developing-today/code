# Helpers shared by the NixOS activation path and its oracle tests.
# Caller provides `say` and `run_logged`.

agent_rebuild_inside_window() {
  local now minutes
  now="$(date +%H%M)" || return 2
  [[ $now =~ ^[0-9]{4}$ ]] || return 2
  minutes=$((10#${now:0:2} * 60 + 10#${now:2:2}))
  ((minutes >= 240 && minutes <= 360))
}

agent_rebuild_has_property() {
  local properties="$1" expected="$2" line
  while IFS= read -r line; do
    [[ $line == "$expected" ]] && return 0
  done <<<"$properties"
  return 1
}

agent_rebuild_has_active_interactive_session() {
  local sessions session properties
  sessions="$(loginctl list-sessions --no-legend 2>/dev/null)" || return 2
  while read -r session _; do
    [[ $session =~ ^[0-9]+$ ]] || continue
    properties="$(loginctl show-session "$session" -p Active -p Remote -p Type -p Class 2>/dev/null)" || return 2
    agent_rebuild_has_property "$properties" 'Active=yes' || continue
    agent_rebuild_has_property "$properties" 'Class=user' || continue
    if agent_rebuild_has_property "$properties" 'Type=tty' ||
      agent_rebuild_has_property "$properties" 'Type=x11' ||
      agent_rebuild_has_property "$properties" 'Type=wayland'; then
      return 0
    fi
  done <<<"$sessions"
  return 1
}

agent_rebuild_health_probes() {
  local unit
  for unit in \
    nix-daemon.service \
    dhcpcd.service \
    tailscaled.service \
    systemd-logind.service \
    display-manager.service; do
    if ! systemctl is-active --quiet "$unit"; then
      say "agent-rebuild-switch: post-switch health probe failed: $unit is not active"
      return 1
    fi
    say "agent-rebuild-switch: post-switch health probe passed: $unit"
  done
}

# Resolve main's revision into agent_rebuild_locked_rev. The fetch
# downloads the whole repository tarball, and a long transfer is cut off
# often enough ("Failure when receiving data from the peer") to fail an
# hourly run outright, so a failed resolve is retried twice before the
# run gives up. A retry only re-reads main; nothing is built or switched
# until a full revision is in hand.
agent_rebuild_resolve_main() {
  local flake_url="$1" attempt rev
  agent_rebuild_locked_rev=
  for attempt in 1 2 3; do
    if rev="$(nix flake metadata --json --refresh "$flake_url" | jq -er '.locked.rev')" &&
      [[ $rev =~ ^[a-f0-9]{40}$ ]]; then
      agent_rebuild_locked_rev="$rev"
      return 0
    fi
    if ((attempt < 3)); then
      say "agent-rebuild-switch: resolving main failed (attempt $attempt of 3); retrying"
      sleep "${AGENT_REBUILD_RESOLVE_RETRY_SECONDS:-30}"
    fi
  done
  return 1
}

agent_rebuild_run() {
  local flake_url="$1" gate_rc before_system after_system switch_rc locked_rev flake_ref

  if agent_rebuild_inside_window; then
    :
  else
    gate_rc=$?
    if ((gate_rc == 1)); then
      say "agent-rebuild-switch: outside the 04:00–06:00 America/Chicago window; deferring to the next maintenance window"
      return 0
    fi
    say "agent-rebuild-switch: could not read the local maintenance-window clock; leaving the running generation untouched"
    return 1
  fi

  if agent_rebuild_has_active_interactive_session; then
    say "agent-rebuild-switch: policy keep-active-session-guard: an active interactive session is present; deferring the system switch to the next maintenance window"
    return 0
  else
    gate_rc=$?
    if ((gate_rc != 1)); then
      say "agent-rebuild-switch: could not determine active interactive sessions; leaving the running generation untouched"
      return 1
    fi
  fi

  if ! agent_rebuild_override_guard; then
    say "agent-rebuild-switch: override ledger hold or validation failure; leaving the running generation untouched"
    return 1
  fi

  # Resolve main only after the time and session gates pass, then use that
  # exact commit for build, dry activation, and switch. A main update during
  # the run cannot make the activated flake differ from the tested one.
  if ! agent_rebuild_resolve_main "$flake_url"; then
    say "agent-rebuild-switch: could not resolve a full main revision; leaving the running generation untouched"
    return 1
  fi
  locked_rev="$agent_rebuild_locked_rev"
  flake_ref="github:developing-today/code/$locked_rev#amd"

  say "agent-rebuild-switch: building $flake_ref before activation"
  if ! run_logged nixos-rebuild build --accept-flake-config --flake "$flake_ref"; then
    say "agent-rebuild-switch: pre-switch build failed; the running generation is unchanged"
    return 1
  fi
  if ! run_logged nixos-rebuild dry-activate --accept-flake-config --flake "$flake_ref"; then
    say "agent-rebuild-switch: pre-switch dry activation failed; the running generation is unchanged"
    return 1
  fi

  if ! before_system="$(readlink -f /run/current-system)" || [[ -z $before_system ]]; then
    say "agent-rebuild-switch: could not identify the current generation; refusing to switch"
    return 1
  fi
  # Re-read after the build: an override may have been recorded while it ran.
  # The outer production wrapper holds the shared apply/activation lock.
  if ! agent_rebuild_override_guard; then
    say "agent-rebuild-switch: override ledger changed or could not be validated before switch; refusing activation"
    return 1
  fi
  if run_logged nixos-rebuild switch --accept-flake-config --flake "$flake_ref"; then
    :
  else
    switch_rc=$?
    if after_system="$(readlink -f /run/current-system)" &&
      [[ -n $after_system && $after_system != "$before_system" ]]; then
      say "agent-rebuild-switch: switch failed after changing the generation; restoring the previous generation"
      if run_logged nixos-rebuild switch --rollback; then
        say "agent-rebuild-switch: previous generation restored after switch failure"
      else
        say "agent-rebuild-switch: rollback failed after switch failure; inspect the system journal"
      fi
    else
      say "agent-rebuild-switch: switch failed before changing the active generation; current generation remains in place"
    fi
    return "$switch_rc"
  fi

  if ! agent_rebuild_health_probes; then
    say "agent-rebuild-switch: rolling back after a failed post-switch health probe"
    if run_logged nixos-rebuild switch --rollback; then
      say "agent-rebuild-switch: previous generation restored after the health failure"
    else
      say "agent-rebuild-switch: rollback failed after the health failure; inspect the system journal"
    fi
    return 1
  fi

  say "agent-rebuild-switch: $flake_ref passed post-switch health probes"
}
