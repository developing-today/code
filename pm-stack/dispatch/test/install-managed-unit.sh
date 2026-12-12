#!/usr/bin/env bash
# Regression test for #23342: install.sh must be safe when
# pm-dispatch.service is Nix/Home Manager-managed (unit path is a
# symlink into the read-only Nix store) and must keep the fallback
# hand-unit install on unmanaged hosts.
#
# Run: bash pm-stack/dispatch/test/install-managed-unit.sh
# Offline: systemctl/bun/curl are stubbed; HOME is a temp fixture.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
INSTALL_SRC="$HERE/../install.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

make_fixture() { # $1 = case name; echoes fixture root
  local root="$TMP/$1"
  mkdir -p "$root/home" "$root/repo/pm-stack/dispatch/src" \
    "$root/repo/pm-stack/dispatch/test" "$root/repo/pm-stack/dispatch/examples" \
    "$root/repo/pm-stack/systemd" "$root/bin"
  cp "$INSTALL_SRC" "$root/repo/pm-stack/dispatch/install.sh"
  echo '{"name":"dispatch"}' >"$root/repo/pm-stack/dispatch/package.json"
  echo 'lock' >"$root/repo/pm-stack/dispatch/bun.lock"
  echo '{}' >"$root/repo/pm-stack/dispatch/tsconfig.json"
  echo 'readme' >"$root/repo/pm-stack/dispatch/README.md"
  echo 'export {}' >"$root/repo/pm-stack/dispatch/src/index.ts"
  echo 'hand-written unit' >"$root/repo/pm-stack/systemd/pm-dispatch.service"

  cat >"$root/bin/systemctl" <<'STUB'
#!/usr/bin/env bash
echo "$*" >>"$SYSTEMCTL_LOG"
case "$*" in *is-active*) echo active ;; esac
exit 0
STUB
  cat >"$root/bin/bun" <<'STUB'
#!/usr/bin/env bash
if [ "${1:-}" = "-e" ]; then cat >/dev/null; echo "$FIXTURE_VERSION"; fi
exit 0
STUB
  cat >"$root/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo "{\"version\":\"$FIXTURE_VERSION\"}"
STUB
  chmod +x "$root/bin/"*
  : >"$root/systemctl.log"
  (cd "$root/repo" && git init -q && git config user.email t@t && git config user.name t \
    && git add -A && git commit -qm fixture)
  echo "$root"
}

run_install() { # $1 = fixture root
  local root="$1"
  HOME="$root/home" PATH="$root/bin:$PATH" \
    SYSTEMCTL_LOG="$root/systemctl.log" \
    FIXTURE_VERSION="$(git -C "$root/repo" rev-parse HEAD)" \
    bash "$root/repo/pm-stack/dispatch/install.sh" >"$root/install.out" 2>&1 \
    || { cat "$root/install.out" >&2; fail "install.sh failed in $root"; }
}

# --- Managed host: unit path is a symlink to a read-only store file ---
root="$(make_fixture managed)"
mkdir -p "$root/home/.config/systemd/user" "$root/store"
echo 'nix-managed unit' >"$root/store/pm-dispatch.service"
chmod 444 "$root/store/pm-dispatch.service"
ln -s "$root/store/pm-dispatch.service" \
  "$root/home/.config/systemd/user/pm-dispatch.service"
run_install "$root"
[ "$(cat "$root/store/pm-dispatch.service")" = 'nix-managed unit' ] \
  || fail 'managed unit target was mutated'
[ -L "$root/home/.config/systemd/user/pm-dispatch.service" ] \
  || fail 'managed unit symlink was replaced'
[ -f "$root/home/pm-stack/dispatch/.env" ] || fail 'env not rendered (managed)'
grep -q 'restart pm-dispatch.service' "$root/systemctl.log" \
  || fail 'managed service not restarted after change'
if grep -q 'enable pm-dispatch.service' "$root/systemctl.log"; then
  fail 'managed unit must not be systemctl-enabled by install.sh'
fi

# Changed tree on the managed host refreshes the service again.
echo '// change' >>"$root/repo/pm-stack/dispatch/src/index.ts"
(cd "$root/repo" && git add -A && git commit -qm change)
run_install "$root"
[ "$(grep -c 'restart pm-dispatch.service' "$root/systemctl.log")" -eq 2 ] \
  || fail 'managed service not restarted after second change'
[ "$(cat "$root/store/pm-dispatch.service")" = 'nix-managed unit' ] \
  || fail 'managed unit target mutated on second run'

# --- Fallback host: no managed unit; hand unit installed + enabled ---
root="$(make_fixture fallback)"
run_install "$root"
dst="$root/home/.config/systemd/user/pm-dispatch.service"
[ -f "$dst" ] && [ ! -L "$dst" ] || fail 'fallback unit not installed as file'
[ "$(cat "$dst")" = 'hand-written unit' ] || fail 'fallback unit content wrong'
grep -q 'enable pm-dispatch.service' "$root/systemctl.log" \
  || fail 'fallback unit not enabled'
grep -q 'restart pm-dispatch.service' "$root/systemctl.log" \
  || fail 'fallback service not restarted'

echo 'install-managed-unit: ok (managed + fallback)'
