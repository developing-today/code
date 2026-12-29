#!/usr/bin/env bash
# publish-hourly.sh — the hourly id-nav snapshot publisher (#34996).
#
# Runs as root from id-nav-publish.service (system scope: the node's
# event store under /var/lib/id-primary is root-owned). It resolves
# the imported runtime's `id` binary from the store path recorded at
# install time, fetches the Cloudflare account token through the
# Secrets Door as the laptop's user (the broker is user-scoped; the
# value is only ever held in this process's environment), and hands
# off to publish-from-node.sh, which copies the store before
# exporting and never opens the live store.
set -euo pipefail

state_dir="/var/lib/id-nav-publish"
store_path="$(cat "$state_dir/store-path")"
id_bin="$store_path/bin/id"
[ -x "$id_bin" ] || {
  echo "publish-hourly: id binary not executable: $id_bin" >&2
  exit 1
}

export HOME="$state_dir"
export PATH="/etc/profiles/per-user/user/bin:/run/current-system/sw/bin:/nix/var/nix/profiles/default/bin:$PATH"
CLOUDFLARE_API_TOKEN="$(sudo -u user env HOME=/home/user /home/user/.local/bin/fleet secrets get cloudflare.api-token-account-wide)"
export CLOUDFLARE_API_TOKEN

exec "$state_dir/publish-from-node.sh" \
  --id-bin "$id_bin" \
  --data-dir /var/lib/id-primary \
  --work-dir "$state_dir/work"
