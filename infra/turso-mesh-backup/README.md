# turso-mesh-backup — mesh class-A restic leg (#13455 slice 2, #14247)

The runner is
`pkgs/cold-store-reaper/scripts/turso-mesh-restic-runner.py`: per
class-A database (`fleet-queue`, `fleet-platform`, `atlas`) it runs
the export seam (the `export-turso.sh` proven path with its repair
filter), builds the slice-1 export manifest, streams the dump through
zstd, and takes one restic snapshot — compressed dump + manifest
together — tagged `class-a`, `mesh=turso-mesh`, `db=<name>` against
the dedicated repository `restic-turso-mesh` (live: the R2
`supabase-backups` bucket). Retention after each run: keep-daily 7 /
keep-weekly 8 / keep-monthly 12 with `--prune` (design §5).

`systemd/` holds the templated service `turso-mesh-restic@.service`
and one timer per database implementing the slice-1 stagger plan
(`turso-mesh-class-a.py plan`): atlas Saturday, fleet-platform
Sunday, fleet-queue Monday, all 05:10 + `RandomizedDelaySec=30m`.

The service's export seam is
`pkgs/cold-store-reaper/scripts/turso-mesh-export-one.sh --db NAME
--dump PATH --sqlite PATH`. It strictly accepts one class-A database,
then invokes `export-turso.sh` with the named Turso platform token. The
existing repair, dedupe, vector-index and truncation checks run before
the repaired SQL dump and verified SQLite file are handed back to the
Restic runner; this mode does not call `cold-store put-backup`. The
runner locks and reuses one stable stage path per database so Restic
retention groups snapshots by the database's source path. It removes
the stage after each Restic run, including on failure, so later cycles
neither upload stale artifacts nor accumulate prior dump files.

The service `EnvironmentFile` is local-only and must be mode 0600. It
contains the R2 URL, `RESTIC_PASSWORD`, R2 access-key variables and
`TURSO_PLATFORM_API_TOKEN`, each materialized through `fleet secrets`
by name; it is never committed or copied into the Nix store.

Secrets are by name only: the repository URL and the NAME of the
restic password variable arrive through the unit's EnvironmentFile,
materialized from Bitwarden at install time. No live export, R2
write, or credential access happens in this slice — live first light
is the follow-on slice under #13455.

Restic re-encrypts snapshot metadata when copying between repositories, so a
copied snapshot receives a new storage ID. Its `original` field retains the
source snapshot ID. Mesh verification compares these lineage IDs and rejects
missing, extra, or duplicate lineages without removing destination snapshots.
