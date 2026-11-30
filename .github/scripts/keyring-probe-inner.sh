#!/usr/bin/env bash
set -uo pipefail
gnome-keyring-daemon --version || true
PW="probe-password-123"
setup_env() {
  export HOME="$1" XDG_RUNTIME_DIR="$2"
  mkdir -p "$HOME" "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
}
locked_state() {
  dbus-run-session -- bash -c '
    gnome-keyring-daemon --foreground --components=secrets >/tmp/gk.log 2>&1 &
    DPID=$!
    for i in $(seq 1 50); do [ -S "$XDG_RUNTIME_DIR/keyring/control" ] && break; sleep 0.2; done
    sleep 1
    COL=$(busctl --user call org.freedesktop.secrets /org/freedesktop/secrets org.freedesktop.Secret.Service ReadAlias s default 2>/dev/null | sed -n "s/^o \"\(.*\)\"$/\1/p")
    echo "default collection: $COL"
    busctl --user get-property org.freedesktop.secrets "$COL" org.freedesktop.Secret.Collection Locked 2>&1
    ls -laR "$HOME/.local/share/keyrings" 2>&1 | head -10
    kill -9 $DPID 2>/dev/null
  '
}
echo "=== A: baseline fresh HOME ==="
setup_env /tmp/A/home /tmp/A/run; locked_state
echo "=== B: --login mint attempt ==="
setup_env /tmp/B/home /tmp/B/run
dbus-run-session -- bash -c "printf '%s' '$PW' | gnome-keyring-daemon --login; echo login-exit=\$?; ls -laR $HOME/.local/share/keyrings 2>&1 | head"
locked_state
echo "=== C: --unlock mint attempt on fresh HOME ==="
setup_env /tmp/C/home /tmp/C/run
dbus-run-session -- bash -c "printf '%s' '$PW' | gnome-keyring-daemon --unlock; echo unlock-exit=\$?; ls -laR $HOME/.local/share/keyrings 2>&1 | head"
locked_state
echo "=== D: what does a fresh daemon write? inspect A keyrings dir after start ==="
setup_env /tmp/D/home /tmp/D/run; locked_state
find /tmp/D/home -type f | head; file /tmp/D/home/.local/share/keyrings/* 2>/dev/null || true
