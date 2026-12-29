# NixOS Home Manager User Timers (`nixos/home/`)

Home Manager modules in this directory declare laptop user-systemd timers
tracked in `doc/fleet-schedule-registry.md` Surface 2b (laptop systemd user timers).

## Audited Timer Modules (Exact Nix Specs)

| Module                                    | User Timer Unit(s)                    | Cadence & Jitter (`systemd.user.timers`)                                         | Notes / Refs                                                                                                                                  |
| ----------------------------------------- | ------------------------------------- | -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `nixos/home/id-host-drill.nix`            | `id-host-drill.timer`                 | `OnCalendar=Mon,Thu *-*-* 03:00:00`, `Persistent=true`, `RandomizedDelaySec=15m` | Runs `id host drill-all ~/.local/share/id/host`, gated by `ConditionPathExists=${cfg.dataRoot}/host.json` (`#13744`).                         |
| `nixos/home/lane-share-daily.nix`         | `lane-share-daily.timer`              | `OnCalendar=*-*-* 05:50:00`, `Persistent=true`                                   | Writes the eight-day broker lane-share report to the keep-the-four-repos-healthy goal workspace before the morning readout (`#1657`).         |
| `nixos/home/queue-coverage-reconcile.nix` | `queue-coverage-reconcile.timer`      | `OnCalendar=*-*-* *:41:00`, `Persistent=true`, `RandomizedDelaySec=5m`           | Runs `scripts/fleet/queue-reconcile/check_coverage.py` in `--observe` mode by default (`~/.config/queue-reconcile/mode`, `#7016` / `#14929`). |
| `nixos/home/cloudflare-quota-export.nix`  | `cloudflare-quota-export.timer`       | `OnCalendar=*:0/15`, `Persistent=true`, `RandomizedDelaySec=20`                  | Periodic Cloudflare quota export.                                                                                                             |
| `nixos/home/codex-remote-control.nix`     | `codex-remote-control-watchdog.timer` | `OnBootSec=2m`, `OnUnitActiveSec=cfg.watchdogInterval`                           | Watchdog timer for Codex remote control.                                                                                                      |
| `nixos/home/dashboard-backup.nix`         | `dashboard-backup.timer`              | `OnCalendar=*-*-* 04:30:00`, `Persistent=true`                                   | Nightly dashboard backup (`dashboard-backup.sh`).                                                                                             |
| `nixos/home/laptop-drift-census.nix`      | `laptop-drift-census.timer`           | `OnCalendar=*-*-* 07:30:00`, `Persistent=true`, `RandomizedDelaySec=10m`         | Daily NixOS drift census reporting to `#14134`.                                                                                               |
| `nixos/home/laptop-repo-keeper.nix`       | `laptop-repo-keeper.timer`            | `OnCalendar=cfg.onCalendar`, `Persistent=true`, `RandomizedDelaySec=5m`          | Laptop repo hygiene (`laptop-repo-keeper.sh`).                                                                                                |
| `nixos/home/laptop-scratch-sweep.nix`     | `laptop-scratch-sweep.timer`          | `OnCalendar=*-*-* 05:35:00`, `Persistent=true`, `RandomizedDelaySec=15m`         | Daily scratch sweep (`laptop-scratch-sweep.sh`).                                                                                              |
| `nixos/home/oc-password-sync.nix`         | `oc-password-sync-retry.timer`        | `OnBootSec=5min`, `OnUnitActiveSec=15min`                                        | Periodic OpenChamber upstream password sync check (`#11140` / `#17395`).                                                                      |
| `nixos/home/worktree-reaper.nix`          | `worktree-reaper.timer`               | `OnCalendar=hourly`, `Persistent=true`, `RandomizedDelaySec=10m`                 | Hourly stale worktree cleanup.                                                                                                                |

Multi-timer backup modules (`nixos/home/github-backup.nix`,
`nixos/home/laptop-autocommit.nix`, and `nixos/home/laptop-backups.nix`)
declare additional backup and autocommit timers; see
`nixos/home/laptop-state-backup.md` and `doc/fleet-schedule-registry.md`
Surface 2b for their full per-unit specs. Laptop system-scope systemd timers
(`pm-stack-follow-main.timer` in `nixos/services/pm-stack/default.nix` and
`pm-apps-health.timer` in `nixos/services/pm-apps/default.nix`) live under
`nixos/services/` rather than Home Manager (Surface 2d in
`doc/fleet-schedule-registry.md`; note `pm-apps-health.timer` is still listed
under Surface 2b pending registry recategorization).

## CI & Test Coverage

- `.github/workflows/nix-ci.yml` (nightly `17 8 * * *` / 08:17 UTC +
  `workflow_dispatch`) runs the shell contract tests in `nixos/home/*.test.sh`
  (mirrored in `.github/workflows/proxy-port-fallbacks.yml`).
- `.github/workflows/scripts-test.yml` (nightly `17 7 * * *` / 07:17 UTC +
  `workflow_dispatch`) runs `turso_mesh_verify_snapshots_test.py` and
  `turso_mesh_replicate_drive_test.py`.
- Note: `nixos/home/id-host-drill.test.sh` and
  `nixos/home/fleet-runtime.test.sh` are currently not invoked by
  `.github/workflows/nix-ci.yml`; run them locally with
  `bash nixos/home/id-host-drill.test.sh` until wired into CI.
