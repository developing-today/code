#!/usr/bin/env bash
# publish-via-sudo.sh — user-service entry for the hourly id-nav
# snapshot publish (#34996).
#
# The publisher itself must run as root (the node's event store
# under /var/lib/id-primary is not readable by the user account),
# and this laptop's NixOS configuration owns the system unit space,
# so the hourly cadence lives in a user timer whose service crosses
# to root with the account's own vaulted password: the same
# `fleet secrets get user@amd | sudo -S` route the laptop's root
# work already uses. The password transits a pipe only; it is never
# written to disk or logged. This grants the user account nothing
# it cannot already do interactively with the same vaulted secret.
set -euo pipefail

export PATH="$HOME/.local/bin:/etc/profiles/per-user/user/bin:/run/wrappers/bin:/run/current-system/sw/bin:$PATH"

# Output goes to the user journal (journalctl --user -u
# id-nav-publish.service); the root side's state dir is not
# writable by this account, so no log file redirect here.
fleet secrets get user@amd \
  | sudo -S -p '' /var/lib/id-nav-publish/publish-hourly.sh
