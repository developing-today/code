# Laptop state backup set — inventory (developing-today/code#10298)

The set definition is `laptop-state-backup.sh` (restic, daily `05:40` local with
`Persistent=true` and `RandomizedDelaySec=15m` in `nixos/home/laptop-backups.nix`).
Verified 2026-11-17 by names, paths and sizes only;
acceptance evidence re-verified 2026-11-23 (see gap 3, resolved).
No secret contents were read, printed or archived to produce this note.

## Backed-up sources (in the set)

| Path                               | Disposition                                                                                                                                                                  |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `~/.local/state/opencode`          | backed up directly                                                                                                                                                           |
| `~/.local/state/opencode-claimant` | backed up directly (added #10298). Kept: `mode`, config, `fires.jsonl`, probe/poll/shadow JSON history. Excluded: per-run `*.out` / `*.err` logs (disposable, most of ~11M). |
| `~/secrets/*.sops.yaml`            | backed up directly (ciphertext only)                                                                                                                                         |
| `~/.ssh`                           | backed up directly                                                                                                                                                           |
| `~/.config/sops/age/keys.txt`      | backed up directly (added #10295; sops age private key — restic repo is encrypted, so the key at rest is protected by restic encryption)                                     |

## Rendered and local files in `~/pm-stack` and `~/secrets`

Disposition: **direct** = in the set above; **sops** = rebuildable by
`deploy.sh` / `install.sh` from `~/secrets/pm-stack.sops.yaml`; **vault** =
recoverable from the Bitwarden entry named; **repo** = in git; **gap** = no
recovery source found.

| File                                                                              | Disposition                          | Recovery source (name only)                                                                          |
| --------------------------------------------------------------------------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `pm-stack/tunnel.token`                                                           | vault                                | `cloudflare.tunnel.amd-6-pm-stack-token` (verified present; also sops key `cloudflare_tunnel_token`) |
| `pm-stack/tunnel.env`                                                             | sops                                 | rendered from `secrets/pm-stack.sops.yaml` (`cloudflare_tunnel_token`)                               |
| `pm-stack/.env`                                                                   | sops                                 | rendered by `deploy.sh` from `secrets/pm-stack.sops.yaml`                                            |
| `pm-stack/grist/.env`                                                             | sops                                 | `secrets/pm-stack.sops.yaml` (`grist` keys); Bitwarden `grist.*`                                     |
| `pm-stack/pad/.env`                                                               | sops                                 | `secrets/pm-stack.sops.yaml`; Bitwarden `pad.*`                                                      |
| `pm-stack/dispatch/.env`                                                          | vault + sops                         | `DISPATCH_API_TOKEN` from `pm-dispatch.api-token`; GitHub App key from `secrets/pm-stack.sops.yaml`  |
| `secrets/dispatch.env` (+ two `.bak-*`)                                           | vault                                | `pm-dispatch.api-token` (README: restore from vault before `install.sh`)                             |
| `pm-stack/retired-2026-10-27/aggregator-deployed-copy/.env`                       | retired                              | not restored; no recovery needed (retired tree)                                                      |
| `pm-stack/dispatch/` source, `compose.yml`, `deploy.sh`, `pad/`, `grist/` scripts | repo                                 | in git (`developing-today/code`)                                                                     |
| `pm-stack/ready-for-agent/repos/code.git` (bare mirror)                           | rebuildable (**untested inference**) | `git clone --mirror https://github.com/developing-today/code.git`; not yet tested per audit          |
| `pm-stack/aggregator-backup-*.tar.gz`, `grist/*.grist.bak-*`                      | not in set                           | one-off archives; explicitly unbacked, low value; recorded as known gap                              |
| `pm-stack/__pycache__`, `dispatch/node_modules`, `deploy.log`                     | regenerable                          | none needed                                                                                          |

Docker data stores (Kaneo Postgres, Grist sqlite, Pad sqlite + attachments

- keys) are covered by `pm-stack-backup.sh` (`~/backups/pm-stack/`, not the
  restic set).

## Gaps (flagged, not fixed)

1. **sops age key vault copy** — `~/.config/sops/age/keys.txt` now rides the
   restic set (this change; #10295 slice 1), so a disk loss is recoverable
   from the encrypted restic snapshots. A named Bitwarden vault copy
   (`sops.age-private-key-laptop` or equivalent) is still missing — vault
   holds only `sops.age-private-key-sandbox` (verified by name only,
   2026-11-23). Storing the laptop private key needs the dedicated secrets
   flow (key file piped directly to the vault, value never printed); left
   for the next slice.
2. **Bare mirror rebuild** is an untested inference, per the 2026-11-14 audit.
3. **Snapshot evidence** (acceptance 1): RESOLVED 2026-11-23. The deployed
   unit's nix-store script includes the claimant source, the daily run's
   last-success marker reads 2026-11-22 05:44:57 CST, and local restic
   snapshot `bbbcb3d6` (2026-11-22 05:44:05 -0600, tag `laptop-state-daily`)
   was listed back with `restic ls`: its paths include
   `/home/user/.local/state/opencode-claimant/mode` and `fires.jsonl`
   (names only; no contents read).

## Projector boundary

`projector.db` (`~/.local/state/pm-projector/projector.db`) remains outside the
daily restic `laptop-state-backup` set; `pmp_links` continues to be exported
daily by `pm-dashboard-backup` (`nixos/home/laptop-backups.nix`). Since #13474,
`projector.db` is backed up weekly by the backup-mesh class-E leg
`laptop-db-backup-pm-projector.timer` (`OnCalendar=Sun *-*-* 05:40:00`,
`RandomizedDelaySec=30m`, `Persistent=true`, `TimeoutStartSec=2h`) into the
Turso home `laptop-backup-pm-projector` (see `infra/laptop-db-backup/README.md`
and the [fleet schedule registry](../../doc/fleet-schedule-registry.md)).

## Scope discipline

No vault entries were created, no secrets rotated, and no values read.
Names above were checked with `bws secret list`, printing key names only.
