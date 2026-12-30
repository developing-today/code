# fleet-converge (laptop pull-based convergence)

User-scope systemd timer and service wrapping [`scripts/laptop_converge.py`](../../scripts/laptop_converge.py) (`#28199`, epic `#25896`). Every 15 minutes (with a 5-minute boot delay, 2-minute randomized jitter, and `Persistent=true`), it evaluates `laptop-service` and `systemd-set` targets in [`deploy/units.json`](../../deploy/units.json) against the local release manifest and installed state.

This directory is registered in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) under Surface 2b (`fleet-converge.timer`, repo-shipped, not yet live-installed).

## Safe Default: Dry-Run vs. Explicit `--apply` Cutover

The shipped [`systemd/fleet-converge.service`](systemd/fleet-converge.service) runs in **dry-run mode** (`--dry-run --format json`): it computes and logs a deterministic convergence plan without downloading artifacts, running an apply hook, or mutating `state.json`.

Cut over to live pulls only after:

1. A verified release manifest producer is writing `~/.local/state/fleet-converge/manifest.json` (with valid 40-hex `sha`, `sha256:...` `asset_digest`, `verified: true`, and `https://` or `file://` `artifact_url`).
2. A local download directory (`--download-dir`) and optional executable apply hook (`--apply-cmd`) are provisioned and tested.
3. The operator explicitly replaces `--dry-run` with `--apply --download-dir <dir> [--apply-cmd <path>]` in a local override drop-in (`systemctl --user edit fleet-converge.service`) or reviewed unit update.

`laptop_converge.py` fails closed with exit `3` whenever any target hits `refuse-unverified-digest`, `refuse-stale-sha`, or `refuse-dirty-target`.

## Files and State Paths

| Path                                            | Purpose                                                                                                      |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `~/.config/systemd/user/fleet-converge.service` | Rendered oneshot unit invoking `scripts/laptop_converge.py`                                                  |
| `~/.config/systemd/user/fleet-converge.timer`   | 15-minute user timer (`OnBootSec=5min`, `OnUnitActiveSec=15min`, `RandomizedDelaySec=2m`, `Persistent=true`) |
| `~/.local/state/fleet-converge/manifest.json`   | Verified release manifest JSON (initialized to `{"units": {}}` only if absent)                               |
| `~/.local/state/fleet-converge/state.json`      | Local installed-state JSON (initialized to `{"units": {}}` only if absent; never clobbered on reinstall)     |

## Installation

Preview without making changes:

```bash
./infra/fleet-converge/systemd/install-units.sh --dry-run
```

Install and enable the timer from the primary checkout:

```bash
./infra/fleet-converge/systemd/install-units.sh
```

Supported flags (strict `#3352` contract — unknown, duplicate, empty, `--opt=value`, and stray positionals exit `2`):

- `--dry-run`: print planned writes and `systemctl --user` commands without mutating anything or calling `systemctl`.
- `--unit-dir <dir>`: override target unit directory (default: `$HOME/.config/systemd/user`).
- `--state-dir <dir>`: override state directory (default: `$HOME/.local/state/fleet-converge`).
- `--repo-root <dir>`: override checkout root substituted for `__FC_ROOT__` (default: resolved checkout root above `infra/fleet-converge/systemd/`).
- `-h`, `--help`: print usage and exit `0`.

## Verification

```bash
systemctl --user list-timers 'fleet-converge*' --no-pager
systemctl --user status fleet-converge.timer fleet-converge.service --no-pager
journalctl --user -u fleet-converge.service -n 50 --no-pager
```

Run the convergence planner manually in dry-run mode:

```bash
/usr/bin/python3 -I scripts/laptop_converge.py \
  --units-json deploy/units.json \
  --manifest ~/.local/state/fleet-converge/manifest.json \
  --state ~/.local/state/fleet-converge/state.json \
  --repo-dir "$(pwd)" \
  --dry-run --format json
```

Run the installer unit tests (no `systemctl` needed):

```bash
bash infra/fleet-converge/systemd/test-install-units.sh
```

## Rollback and Recovery

- **Pause / disable the loop:**
  ```bash
  systemctl --user disable --now fleet-converge.timer
  ```
- **Revert an `--apply` cutover back to dry-run:**
  Remove the local drop-in (`systemctl --user revert fleet-converge.service`), reload (`systemctl --user daemon-reload`), and re-run `install-units.sh` (existing `manifest.json` and `state.json` are preserved).
- **Refused targets (exit `3`):**
  - `refuse-unverified-digest`: verify the manifest's `asset_digest` and downloaded bytes before retrying; never bypass digest checks.
  - `refuse-stale-sha`: confirm the target SHA descends from the installed SHA in git history (or update `ancestor_shas` from the verified release pipeline).
  - `refuse-dirty-target`: inspect and reconcile local dirty state before clearing the `dirty` marker in `state.json`.
