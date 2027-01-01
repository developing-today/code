# laptop-backups — the laptop's backup system of record, declared in the
# flake (Drew, 2026-10-27; developing-today/code#1516, dezren39/nix#976).
#
# Home-manager module: import it from the host config that manages the
# laptop user's services (the NixOS config in developing-today/code does)
# and set `services.laptop-backups.enable = true`.
#
# Relocated 2026-10-28 from dezren39/nix (Drew's Darwin flake) into
# this flake, per Drew's rule that all laptop services are made by
# the code flake (code#1723).
#
# Jobs:
# - pm-dashboard-backup (daily ~04:30): the PM dashboard / orchestration
#   state set as a dated tar.zst with a sha256 manifest to the local
#   backup dir, the dedicated backup Drive (0x111dev; the R2
#   supabase-backups bucket until the R2 → Drive migration) and
#   Google Drive
#   (Cloud/cold-store/db-backups/pm-aggregator/<date>/), every copy
#   sha256-verified, 30-day retention. Runs the code#1514 DB-dump script
#   first when it exists at ~/tools/pm-stack-db-backup.sh, and its dumps
#   ride the same archive. Script: ./pm-dashboard-backup.sh (vendored
#   here; credentials from Bitwarden by name at runtime, never in the
#   store).
# - repo-archive-backup (daily ~05:15): opt in the verified existing
#   local + dedicated Drive Restic repositories with repoArchive.driveRepo.
#   Until configured the existing operator script remains the entry point.
# - laptop-state-backup (daily ~05:40): the small irreplaceable laptop
#   state no other routine covers (code#1849) — ~/.local/state/opencode,
#   ~/secrets/*.sops.yaml, ~/.ssh — as restic snapshots to a dedicated
#   restic-laptop-state repository on each backend (local + backup
#   Drive + Drive), same password key as repo-archive, independent
#   retention/listing. Script: ./laptop-state-backup.sh (vendored here;
#   same Bitwarden-at-runtime credential pattern).
# - opencode-db-backup (daily ~06:05): the OpenCode session database
#   (~/.local/share/opencode/opencode.db, ~25G and the fleet's working
#   memory; code#10297) snapshotted with a consistent sqlite snapshot (VACUUM INTO; .backup restarts indefinitely on this write-hot DB)
#   against the running server), integrity-checked, then restic-backed
#   up to local + R2 + Drive (restic-opencode-db repositories),
#   keep-last 7 / keep-daily 7 / keep-weekly 4 / keep-monthly 12.
#   Script: ./opencode-db-backup.sh (vendored here; same
#   Bitwarden-at-runtime credential pattern).
# - openclaw-backup (daily ~04:05): the OpenClaw state dir (~/.openclaw,
#   minus the tmp/ and cache/ scratch trees) as a dated tar.zst with a
#   sha256 manifest to the local backup dir, the backup Drive
#   (supabase-backups tree, openclaw/<date>/) and Google Drive
#   (Cloud/cold-store/db-backups/
#   openclaw/<date>/), every copy sha256-verified, 30-day retention.
#   The agent state DB is snapshotted with sqlite3 .backup so the
#   archived copy is transaction-consistent. Script:
#   ./openclaw-backup.sh (vendored here; same credential pattern).
# - atlas-backup (daily ~04:47): the canonical local atlas.db
#   (~/atlas/turso-atlas/data/atlas.db) snapshotted with sqlite3
#   .backup, gzipped deterministically, and filed to the local backup
#   dir, R2 (supabase-backups, atlas/<date>/) and Google Drive
#   (Cloud/cold-store/db-backups/local-atlas/), every copy
#   sha256-verified, content-hash dedupe against the backup log,
#   7/7/4 retention (laptop/R2 dates, Drive archives). Migrated from
#   the sandbox cron 2026-10-30 per Drew's laptop-only execution rule
#   (code#1515). Script: ./atlas-backup.sh (vendored here; credentials
#   from Bitwarden by name at runtime, never in the store). Since
#   code#14129 the unit runs the shell script's port in the fleet
#   binary (`fleet search backup`) instead of the vendored script;
#   the script stays as the rollback path until one nightly cycle
#   has run on the verb.
# - cold-store-nightly (daily 03:12): the cold-store reaper's nightly
#   backup set (D1 exports, Turso exports) to Google Drive. The
#   fleet-managed wrapper materializes credentials and then refreshes a
#   dedicated checkout from origin/main before running the job script;
#   it never reads the nightly script from the shared mutable checkout
#   (code#6581, code#1723).
# - cold-store-drill (monthly, day 1, 05:12; the script self-gates to
#   Jan/Apr/Jul/Oct): restore drill for the cold-store backups.
#   Script: ~/tools/cold-store-drill.sh (code#1723).
#
# - laptop-backups-watchdog (a few times daily): the freshness check
#   from code#1841 (design dezren39/nix#1024 phase 3, implementation
#   ported from dezren39/nix#1026) — read-only, attempts no repair.
#   It names a stopped backup: pm-dashboard-backup's durable run
#   record (.last-run.json, written on every exit path by its script)
#   must be complete and fresher than services.laptop-backups.
#   watchdog.maxAgeHours, and both backup timers must have triggered
#   within the same threshold; any violation exits non-zero naming
#   the job/timer. laptop-state-backup is covered via its timer's
#   last-trigger time AND its success marker
#   (~/backups/restic/.laptop-state-last-success-epoch, written only
#   after all three backends succeed) — code#10294: its 12-day stall
#   was silent because the watchdog did not name this job.
#   repo-archive-backup is covered via its timer's
#   last-trigger time ONLY: its script (~/tools/repo-archive-
#   backup.sh) and its restic credentials live outside this repo, so
#   no run record is required of it. With fleetQueueBackup.enable
#   (code#16990), the fleet-queue backup export is covered via
#   its timer, its service's last Result, and its own run record
#   (~/backups/fleet-queue/.last-run.json, written by
#   infra/fleet-queue-backup's export wrapper on every exit path).
#   The units covered are the live D1 -> D1 leg
#   (fleet-queue-backup-export-d1; the Turso leg retired with
#   CF-3, code#14943).
#   With watchdog.meshClassBEnable, it reads the latest daily class-B
#   cohort run record and names failed/retrying databases. With
#   watchdog.meshEnable (code#13463), it also reads restore-verification
#   records: one per leg x store pair under ~/backups/mesh/restore-verification,
#   each successful and no older than watchdog.meshMaxAgeHours (a quarter).
#
# Pruning discipline: each job prunes only the dated directories it
# created itself. The sandbox's backup job writes into its own tree under
# ~/backups on this host; nothing here rotates files it did not create.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.laptop-backups;
  home = config.home.homeDirectory;
  pmAggregator = pkgs.callPackage ../../pkgs/pm-aggregator/package.nix { };
  dashboardPkg = pkgs.writeShellScriptBin "pm-dashboard-backup" (
    builtins.readFile ./pm-dashboard-backup.sh
  );
  repoArchivePkg = pkgs.writeShellScriptBin "repo-archive-backup" (
    builtins.readFile ./repo-archive-backup.sh
  );
  repoArchiveManaged = cfg.repoArchive.driveRepo != null;
  openclawPkg = pkgs.writeShellScriptBin "openclaw-backup" (builtins.readFile ./openclaw-backup.sh);
  # The atlas job runs the fleet binary's `fleet search backup` verb
  # (code#14129); atlas-backup.sh stays in the tree as the rollback script
  # (run it by hand) rather than as a packaged ExecStart.
  # The same root-flake Fleet output that serves the laptop CLI and
  # brokers (U3 of #14134). Runtime NixOS switches must not create a
  # second Fleet derivation from the host's unrelated nixpkgs pin.
  inherit (cfg) fleetPackage;
  statePkg = pkgs.writeShellScriptBin "laptop-state-backup" (
    builtins.readFile ./laptop-state-backup.sh
  );
  opencodeDbPkg = pkgs.writeShellScriptBin "opencode-db-backup" (
    builtins.readFile ./opencode-db-backup.sh
  );
  watchdogPkg = pkgs.writeShellScriptBin "laptop-backups-watchdog" (
    builtins.readFile ./laptop-backups-watchdog.sh
  );
  coldStoreNightlyLauncher = pkgs.writeShellScriptBin "cold-store-nightly-launcher" (
    builtins.readFile ../../pkgs/cold-store-reaper/scripts/nightly-from-main.sh
  );
  coldStoreNightlyPkg = pkgs.writeShellScriptBin "cold-store-nightly" (
    builtins.readFile ./cold-store-nightly.sh
  );
  # The watchdog checks only the jobs that are enabled: a disabled job
  # has no run record and no timer, so requiring them would fail the
  # watchdog forever in a supported configuration.
  watchdogJobs = lib.concatStringsSep "," (
    (lib.optional cfg.dashboard.enable "dashboard")
    ++ (lib.optional cfg.repoArchive.enable "repo-archive")
    ++ (lib.optional cfg.state.enable "state")
    ++ (lib.optional cfg.opencodeDb.enable "opencode-db")
    ++ (lib.optional cfg.coldStoreNightly.enable "cold-store")
    ++ (lib.optional cfg.fleetQueueBackup.enable "fleet-queue")
    ++ (lib.optional cfg.watchdog.meshClassBEnable "mesh-class-b")
    ++ (lib.optional cfg.watchdog.meshEnable "mesh")
  );
  watchdogWanted = cfg.watchdog.enable && watchdogJobs != "";
  servicePath = lib.makeBinPath [
    pkgs.coreutils
    pkgs.findutils
    pkgs.gnutar
    pkgs.zstd
    pkgs.python3
    pkgs.rclone
    pkgs.sqlite
    pkgs.util-linux
    pkgs.systemd
  ];
in
{
  options.services.laptop-backups = {
    enable = lib.mkEnableOption "the laptop backup jobs (dashboard, repo archive, openclaw, cold-store, atlas)";
    fleetPackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ../../pkgs/fleet { doCheck = false; };
      description = "Root flake Fleet package used by Fleet-backed backup jobs.";
    };

    dashboard = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily PM dashboard backup to local dir + backup Drive + Google Drive (code#1516).";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "04:30";
        description = "Daily run time (local) for the dashboard backup.";
      };
    };

    repoArchive = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily restic repo-archive backup (pre-existing script, unit declared here).";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "05:15";
        description = "Daily run time (local) for the repo-archive backup.";
      };
      script = lib.mkOption {
        type = lib.types.str;
        default = "${home}/tools/repo-archive-backup.sh";
        description = "Legacy script path used until an existing dedicated Drive repo is configured.";
      };
      driveRepo = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = "Existing Restic repository on the dedicated rclone backupdrive remote. Setting this opts into the managed writer; no automatic init.";
      };
      applyRetention = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Opt in to the previous tagged 7 last, 7 daily, 4 weekly policy only after restoring and verifying history.";
      };
    };

    openclaw = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily OpenClaw state backup (~/.openclaw) to local dir + backup Drive + Google Drive.";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "04:05";
        description = "Daily run time (local) for the OpenClaw backup.";
      };
    };

    atlas = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily atlas.db backup to local dir + R2 + Google Drive (code#1515).";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "04:47";
        description = "Daily run time (local) for the atlas backup.";
      };
    };

    state = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily restic backup of the small irreplaceable laptop state (opencode state, secrets, ssh) to local + backup Drive + Drive (code#1849).";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "05:40";
        description = "Daily run time (local) for the laptop-state backup.";
      };
    };

    opencodeDb = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily restic backup of the OpenCode session database (sqlite VACUUM INTO snapshot, local + dedicated backup Drive) (code#10297).";
      };
      fullCopyEnable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Also transfer a full zstd image daily; normally use deduplicated Restic instead.";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "06:05";
        description = "Daily run time (local) for the opencode-db backup.";
      };
    };

    coldStoreNightly = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Daily cold-store nightly backup set to Google Drive (code#1723).";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "03:12";
        description = "Daily run time (local) for the cold-store nightly backup.";
      };
      reuseUnchangedTurso = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Use verified dated Drive references for unchanged Turso payloads. Enable only on the sole writer/pruner with one local manifest and compatible restore readers.";
      };
      script = lib.mkOption {
        type = lib.types.str;
        default = "${coldStoreNightlyPkg}/bin/cold-store-nightly";
        description = "Fleet-managed wrapper: materialize credentials, then run the nightly script from a dedicated origin/main checkout.";
      };
    };

    coldStoreDrill = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Monthly cold-store restore drill; the script self-gates to Jan/Apr/Jul/Oct (code#1723).";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "*-*-01 05:12:00";
        description = "Monthly run time (local, day 1) for the cold-store restore drill.";
      };
      script = lib.mkOption {
        type = lib.types.str;
        default = "${home}/tools/cold-store-drill.sh";
        description = "Path of the cold-store drill wrapper script to run.";
      };
    };

    # The fleet-queue backup export is not managed by this
    # module: its units are installed from infra/fleet-queue-backup
    # (code#8584). This flag only tells the watchdog the export runs
    # on this host, so its freshness is checked (code#16990); a host
    # without the export leaves it off and is not failed for the
    # missing record. The export as it runs today is the D1 -> D1
    # leg (fleet-queue-backup-export-d1, since CF-3 code#14943);
    # the Turso leg is retired.
    fleetQueueBackup = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "The fleet-queue backup export (infra/fleet-queue-backup, code#8584; the live D1 -> D1 leg, fleet-queue-backup-export-d1, since CF-3 code#14943) runs on this host; adds the fleet-queue job to the watchdog (code#16990).";
      };
    };

    watchdog = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Freshness watchdog for the laptop backups (code#1841): names a stopped or failing backup.";
      };
      maxAgeHours = lib.mkOption {
        type = lib.types.ints.positive;
        default = 26;
        description = "Maximum age (hours) of pm-dashboard-backup's last complete run record and of the enabled backup timers' last triggers (pm-dashboard-backup is the sole dashboard backup since #21059) before the watchdog fails naming the job.";
      };
      onCalendar = lib.mkOption {
        type = lib.types.str;
        default = "*-*-* 06,12,18:30:00";
        description = "Times of day the watchdog runs (systemd calendar).";
      };
      meshClassBEnable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Check the daily class-B runner result, failed cohort outcomes, and per-database snapshot age without enabling the separate quarterly restore-verification matrix.";
      };
      meshClassBMaxSnapshotAgeHours = lib.mkOption {
        type = lib.types.ints.positive;
        default = 384;
        description = "Maximum age in hours for a class-B database's last successful snapshot (16 days allows the 14-day rotation, one retry night, and schedule jitter).";
      };
      meshEnable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Also report the backup mesh's quarterly restore-verification matrix (code#13463): every leg x store pair under ~/backups/mesh/restore-verification must have a successful record no older than a quarter. The daily class-B run/failure check is controlled separately by meshClassBEnable.";
      };
      meshLegs = lib.mkOption {
        type = lib.types.addCheck (lib.types.listOf (
          lib.types.enum [
            "class-a"
            "class-b"
            "replicate"
            "class-d"
            "class-e"
            "embeds"
          ]
        )) (values: values != [ ]);
        default = [
          "class-a"
          "class-b"
          "replicate"
          "class-d"
          "class-e"
          "embeds"
        ];
        description = "Nonempty list of mesh legs whose restore-verification records the watchdog requires. Defaults to the complete topology; an explicit pilot scope does not enable mesh checking by itself.";
      };
      meshStores = lib.mkOption {
        type = lib.types.addCheck (lib.types.listOf (
          lib.types.enum [
            "r2"
            "laptop"
            "drive"
          ]
        )) (values: values != [ ]);
        default = [
          "r2"
          "laptop"
          "drive"
        ];
        description = "Nonempty list of mesh stores whose restore-verification records the watchdog requires for every selected leg. Defaults to all stores; meshEnable remains the activation switch.";
      };
      meshMaxAgeHours = lib.mkOption {
        type = lib.types.ints.positive;
        default = 2200;
        description = "Maximum age (hours) of a leg x store restore-verification record before the watchdog names it (default 2200h, a little over a quarter).";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services = lib.mkMerge [
      (lib.mkIf cfg.dashboard.enable {
        pm-dashboard-backup = {
          Unit.Description = "Daily PM dashboard backup - local + backup Drive + Drive (code#1516, nix#976)";
          Service = {
            Type = "oneshot";
            ExecStart = "${dashboardPkg}/bin/pm-dashboard-backup";
            Environment = [
              "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin"
              "PM_AGG_STORE_BACKEND=turso"
              "PM_AGG_TURSO_EXPORT_BIN=${pmAggregator}/bin/pm-aggregator-export-turso-stores"
            ];
          };
        };
      })
      (lib.mkIf cfg.repoArchive.enable {
        repo-archive-backup = {
          Unit.Description =
            if repoArchiveManaged then
              "Daily repo-archive backup (Restic: local + dedicated backup Drive)"
            else
              "Daily repo-archive backup (legacy operator script)";
          Service = {
            Type = "oneshot";
            ExecStart =
              if repoArchiveManaged then "${repoArchivePkg}/bin/repo-archive-backup" else cfg.repoArchive.script;
          }
          // lib.optionalAttrs repoArchiveManaged {
            Environment = [
              "PATH=${
                lib.makeBinPath [
                  fleetPackage
                  pkgs.restic
                ]
              }:${servicePath}:/run/current-system/sw/bin"
              "REPO_ARCHIVE_DRIVE_REPO=${cfg.repoArchive.driveRepo}"
              "REPO_ARCHIVE_APPLY_RETENTION=${if cfg.repoArchive.applyRetention then "1" else "0"}"
            ];
          };
        };
      })
      (lib.mkIf cfg.openclaw.enable {
        openclaw-backup = {
          Unit.Description = "Daily OpenClaw state backup - local + backup Drive + Drive";
          Service = {
            Type = "oneshot";
            ExecStart = "${openclawPkg}/bin/openclaw-backup";
            Environment = "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin";
          };
        };
      })
      (lib.mkIf cfg.atlas.enable {
        atlas-backup = {
          Unit.Description = "Daily atlas backup - local + backup Drive + Drive (code#1515)";
          Service = {
            Type = "oneshot";
            # code#14129/#30782: backupdrive replaces the old R2 leg;
            # Atlas DB and extracts are independently verified and deduped.
            # atlas-backup.sh is a DB-only rollback path; it never writes R2.
            ExecStart = "${fleetPackage}/bin/fleet search backup";
            Environment = "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin";
            TimeoutStartSec = "90m";
          };
        };
      })
      (lib.mkIf cfg.state.enable {
        laptop-state-backup = {
          Unit.Description = "Daily small-state restic backup - local + backup Drive + Drive (code#1849)";
          Service = {
            Type = "oneshot";
            ExecStart = "${statePkg}/bin/laptop-state-backup";
            Environment = "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin";
            TimeoutStartSec = "90m";
          };
        };
      })
      (lib.mkIf cfg.opencodeDb.enable {
        opencode-db-backup = {
          Unit.Description = "Daily OpenCode session DB backup - sqlite snapshot + restic local + backup Drive (code#10297)";
          Service = {
            Type = "oneshot";
            ExecStart = "${opencodeDbPkg}/bin/opencode-db-backup";
            Environment = [
              "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin"
              "OPENCODE_DB_FULL_COPY=${if cfg.opencodeDb.fullCopyEnable then "1" else "0"}"
            ];
            # 240m: the snapshot alone copies ~25G, then integrity_check
            # plus two restic legs, each with backup and check.
            TimeoutStartSec = "240m";
          };
        };
      })
      (lib.mkIf cfg.coldStoreNightly.enable {
        cold-store-nightly = {
          Unit.Description = "Cold-store nightly backup set (D1 + Turso exports to Drive) (code#1723)";
          Service = {
            Type = "oneshot";
            ExecStart = cfg.coldStoreNightly.script;
            # code#6581: the job launcher comes from the nix store and
            # refreshes its own origin/main checkout, so a scheduled run
            # never inherits the shared development checkout's branch.
            Environment = [
              "COLD_STORE_LAUNCHER=${coldStoreNightlyLauncher}/bin/cold-store-nightly-launcher"
              "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin"
            ]
            ++ lib.optional cfg.coldStoreNightly.reuseUnchangedTurso "TURSO_BACKUP_REUSE_UNCHANGED=1";
            # 360m, not 120m: on 2026-11-20 the atlas Turso dump
            # (past 10 GB) was still downloading when the 120m
            # timeout killed the run, and nothing after it was
            # filed. export-turso.sh now keeps itself inside a 3h
            # budget (TURSO_EXPORT_DEADLINE_SECONDS) and exports
            # atlas last; this leaves room for that plus the D1
            # backup, prune, manifest sync and status steps.
            # Earlier: 30m -> 120m after 2026-11-08/09/10
            # (darwin-nix#373).
            TimeoutStartSec = "360m";
          };
        };
      })
      (lib.mkIf cfg.coldStoreDrill.enable {
        cold-store-drill = {
          Unit.Description = "Cold-store restore drill (quarterly months; script self-gates) (code#1723)";
          Service = {
            Type = "oneshot";
            ExecStart = cfg.coldStoreDrill.script;
            TimeoutStartSec = "15m";
          };
        };
      })
      (lib.mkIf watchdogWanted {
        laptop-backups-watchdog = {
          Unit.Description = "Freshness watchdog for the laptop backups - names a stopped backup (code#1841)";
          Service = {
            Type = "oneshot";
            ExecStart = "${watchdogPkg}/bin/laptop-backups-watchdog ${toString cfg.watchdog.maxAgeHours} ${watchdogJobs}";
            # LAPTOP_BACKUPS_OFFSITE_CHECK (#3914): the watchdog also
            # asserts the dashboard backup's date dir exists on the backup Drive.
            # servicePath carries rclone and ~/tools/bin carries bws.
            Environment = [
              "PATH=${servicePath}:${home}/tools/bin:/run/current-system/sw/bin"
              "LAPTOP_BACKUPS_OFFSITE_CHECK=1"
              "OPENCODE_DB_FULL_COPY=${if cfg.opencodeDb.fullCopyEnable then "1" else "0"}"
              "LAPTOP_BACKUPS_MESH_MAX_AGE_HOURS=${toString cfg.watchdog.meshMaxAgeHours}"
              "LAPTOP_BACKUPS_MESH_CLASS_B_LAST_SUCCESS_RECORD=${home}/backups/mesh/class-b-last-success.json"
              "LAPTOP_BACKUPS_MESH_CLASS_B_MAX_SNAPSHOT_AGE_HOURS=${toString cfg.watchdog.meshClassBMaxSnapshotAgeHours}"
              "LAPTOP_BACKUPS_MESH_LEGS=${lib.concatStringsSep "," cfg.watchdog.meshLegs}"
              "LAPTOP_BACKUPS_MESH_STORES=${lib.concatStringsSep "," cfg.watchdog.meshStores}"
            ];
          };
        };
      })
    ];

    systemd.user.timers = lib.mkMerge [
      (lib.mkIf cfg.dashboard.enable {
        pm-dashboard-backup = {
          Unit.Description = "Run the PM dashboard backup daily (code#1516)";
          Timer = {
            OnCalendar = cfg.dashboard.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.repoArchive.enable {
        repo-archive-backup = {
          Unit.Description = "Run the repo-archive backup daily";
          Timer = {
            OnCalendar = cfg.repoArchive.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.openclaw.enable {
        openclaw-backup = {
          Unit.Description = "Run the OpenClaw backup daily";
          Timer = {
            OnCalendar = cfg.openclaw.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.atlas.enable {
        atlas-backup = {
          Unit.Description = "Run the atlas backup daily (code#1515)";
          Timer = {
            OnCalendar = cfg.atlas.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.state.enable {
        laptop-state-backup = {
          Unit.Description = "Run the laptop-state backup daily (code#1849)";
          Timer = {
            OnCalendar = cfg.state.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.opencodeDb.enable {
        opencode-db-backup = {
          Unit.Description = "Run the OpenCode session DB backup daily (code#10297)";
          Timer = {
            OnCalendar = cfg.opencodeDb.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.coldStoreNightly.enable {
        cold-store-nightly = {
          Unit.Description = "Run the cold-store nightly backup daily";
          Timer = {
            OnCalendar = cfg.coldStoreNightly.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf cfg.coldStoreDrill.enable {
        cold-store-drill = {
          Unit.Description = "Run the cold-store restore drill monthly (script self-gates to quarterly months)";
          Timer = {
            OnCalendar = cfg.coldStoreDrill.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "15m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
      (lib.mkIf watchdogWanted {
        laptop-backups-watchdog = {
          Unit.Description = "Run the laptop-backups freshness watchdog a few times daily (code#1841)";
          Timer = {
            OnCalendar = cfg.watchdog.onCalendar;
            Persistent = true;
            RandomizedDelaySec = "10m";
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })
    ];
  };
}
