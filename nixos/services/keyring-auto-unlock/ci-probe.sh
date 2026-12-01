#!/usr/bin/env bash
# ci-probe.sh — lane 0900-HE probe for #17824: can a login.keyring be
# minted headlessly (gnome-keyring-daemon --login) as a non-root user?
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 2
if [ "${PROBE_INNER:-0}" != "1" ]; then
  echo "PROBE_START $(date -u +%FT%TZ) uid=$(id -u)"
  id tester >/dev/null 2>&1 || useradd -m tester
  mkdir -p /tmp/probe-work && cp -r nixos/services/keyring-auto-unlock /tmp/probe-work/ && chmod -R a+rX /tmp/probe-work
  set -o pipefail
  PROBE_INNER=1 nix shell nixpkgs#gnome-keyring nixpkgs#dbus nixpkgs#keyutils nixpkgs#systemd --command bash nixos/services/keyring-auto-unlock/ci-probe.sh 2>&1 | tail -50
  echo "PROBE_RC=${PIPESTATUS[0]}"
  exit 0
fi
# Inner (root in the nix shell): hand off to tester for the daemon work.
SHIM_DIR="$(mktemp -d)"
REAL_DRS="$(command -v dbus-run-session)"
SESSION_CONF="$(cd "$(dirname "${REAL_DRS}")/../share/dbus-1" && pwd)/session.conf"
{
  printf '#!/usr/bin/env bash\n'
  printf 'exec %s --config-file %s "$@"\n' "${REAL_DRS}" "${SESSION_CONF}"
} > "${SHIM_DIR}/dbus-run-session"
chmod 755 "${SHIM_DIR}"
chmod +x "${SHIM_DIR}/dbus-run-session"
GK_SHARE="$(cd "$(dirname "$(command -v gnome-keyring-daemon)")/../share" && pwd)"
cat > /tmp/probe-work/as-tester.sh <<EOF
#!/usr/bin/env bash
set -uo pipefail
export XDG_DATA_DIRS="${GK_SHARE}:\${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export PATH="${SHIM_DIR}:${PATH}"
T="\$(mktemp -d)"
mkdir -p "\${T}/home" "\${T}/run"
chmod 700 "\${T}/run" "\${T}/home"
cat > "\${T}/inner.sh" <<'INNER'
set -uo pipefail
echo "inner uid=\$(id -u) home=\${HOME}"
export G_MESSAGES_DEBUG=all
printf 'probe-password-17824\n' | gnome-keyring-daemon --login --components=secrets >"\${T}/login.out" 2>"\${T}/login.err"; echo "login rc=\$?"
echo "--- login.out ---"; cat "\${T}/login.out"
echo "--- login.err ---"; cat "\${T}/login.err"
echo "--- keyrings dir ---"; ls -la "\${HOME}/.local/share/keyrings/" 2>&1
pkill -f gnome-keyring-daemon || true
sleep 1
gnome-keyring-daemon --foreground --components=secrets >"\${T}/daemon.log" 2>&1 &
sleep 2
COL="\$(busctl --user call org.freedesktop.secrets /org/freedesktop/secrets org.freedesktop.Secret.Service ReadAlias s default 2>/dev/null | sed -n 's/^o \"\(.*\)\"$/\1/p')"
echo "default collection: \${COL}"
echo "locked: \$(busctl --user get-property org.freedesktop.secrets "\${COL}" org.freedesktop.Secret.Collection Locked 2>/dev/null | awk '{print \$2}')"
echo "--- daemon log ---"; cat "\${T}/daemon.log"; echo "--- ps ---"; ps aux | grep -i keyring | grep -v grep; echo "--- runtime tree ---"; ls -laR "\${XDG_RUNTIME_DIR}" 2>&1 | head -20
INNER
env HOME="\${T}/home" XDG_RUNTIME_DIR="\${T}/run" T="\${T}" dbus-run-session -- bash "\${T}/inner.sh"
EOF
chmod +x /tmp/probe-work/as-tester.sh
cp /tmp/probe-work/as-tester.sh "${SHIM_DIR}/as-tester.sh"
su tester -c "bash /tmp/probe-work/as-tester.sh"
echo "PROBE_INNER_DONE"
