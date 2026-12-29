# Private Hatch HOME archive

This offline planner neither contacts services nor runs Restic. The one fixed
source is `supabase-backups/restic-sandbox-home/`. Preserve it in the new
owner-only Drive Restic archive `hatch-home-r2-retirement-archive-v1`, never by
overlaying prior Drive history. Config, OpenCode and other seats keep distinct
repositories. Archiving proves the repository was preserved, not the identity
of a future bootstrap seat.

The historical audit observed 2,309 R2 snapshots and 5,276 older Drive
snapshots with no exact metadata, tree or ID/origin overlap. Seal an actual
private inventory before copying; this count does not reconstruct IDs, establish
bytes transferred, or authorize discarding anything on inventory drift.

## Authorized preflight, not run by this helper

- Confirm owner-only Drive ACLs and an isolated sole writer. Pin the same
  source repository ID and a distinct newly reviewed destination repository
  ID. Bootstrap the empty archive separately with matching Restic chunker
  parameters and a distinct password in the approved secret store.
- The [Cloudflare Temporary Credentials API](https://developers.cloudflare.com/api/r2/temporary-credentials/methods/create/)
  supports a fixed bucket, `permission: object-read-only`, and
  `prefixes: ["restic-sandbox-home/"]`. Mint in the trusted same-owner account
  using a suitable parent key that never reaches the runner. Pass only the three
  expiring S3 credential values. Validate scoped listing, intended config GET,
  and denial of a known outside-prefix metadata read without any write probes.
  Abort on scope failure. Never fall back to bucket-wide or admin credentials.
- Use an ordinary GitHub-hosted Fleet runner from a protected reviewed ref,
  no Blacksmith or paid fallback. Check remaining quotas, Drive capacity, API
  budget and deadline first. Let each batch expire before its temporary
  credentials, with time to stop safely (for example 25 vs 45 minutes).
  Prevent source prune/forget during reads, and keep current backups covered.
  No laptop data staging, artifact uploads, or public verbose logs.

## Receipts and batches

1. On the protected runner capture both Restic configs and complete JSON
   snapshot catalogs into 0600 files in a 0700 work directory. Use
   `hatch_home_plan.py seal` with those private inputs and retain the reviewed
   manifest and printed checksum in private operator storage. Do not commit
   or publish configs, IDs, paths, credentials, or backup contents.
2. Re-read the catalogs and use `plan` with the reviewed checksum and a fresh
   private batch filename. It fails closed on drift or unrelated archive
   entries. It emits at most 32 IDs by default, and a smaller limit can
   be selected. Bound duration and cost separately; count is not a byte bound.
3. A separately reviewed migration wrapper passes only these explicit IDs
   to `restic copy`; never run with an empty argument list. Pinned
   [Restic v0.19.1](https://github.com/restic/restic/blob/v0.19.1/cmd/restic/cmd_copy.go)
   uses no source lock in no-lock mode, but still takes a destination append
   lock. Keep raw process output private, report only aggregate progress, and
   resume from new Drive readback and the same sealed manifest. No raw sync,
   forgetting, pruning, or deleting is part of the copy procedure.
4. Use `verify` to require exact copied origins, trees, paths, timestamps,
   host and metadata. Independently verify archive data and scratch restores
   before considering retirement. Freeze the old writer, review a cumulative
   manifest for any final delta, and confirm new backups cover the handoff.
   Keep source data if any selected scope is unverified. Separately prove
   seat identity before redirecting a live writer or bootstrap.

## Protected profile rehearsal follow-up

No production rehearsal workflow is installed: the dedicated GitHub environment
`hatch-home-archive-rehearsal` and protected leaf grants have not been verified.
A workflow reference alone can auto-create an unprotected environment. The
[repository owner must precreate and protect it](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments):
require an independent reviewer, prevent self-review and admin bypass, and
select exactly the `main` branch, not a tag. Check environment/branch-policy
GET metadata with `check_profile_gate.py`, and inspect bypass and grants
separately. Do not enable the job using repo-level or long-lived R2 secrets.

After those checks, wire a reviewed workflow on protected main with manual
dispatch only (remaining outside Surface 4 of
[`../../doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
unless a `schedule:` trigger is later added under its same-pass maintenance
rule), contents read only, an ordinary GitHub-hosted Linux runner,
a single non-canceling archive writer group, short deadline, and no artifacts,
cache uploads, or paid fallback. The copy child receives only the temporary
prefix-scoped R2 read session (including session token), the private
passwords, and a reviewed leaf grant for the already-initialized pinned Drive
archive. Rclone root-folder parameters are path constraints, not auth
boundaries. No initialization, R2 mutation, retention, or seat bootstrap.
Confirm budgets and sufficiently long remaining lease lifetime before copying.

Seal exactly one or two approved full snapshot IDs in a private profile
manifest. The profile may resume only these IDs and must stop if the archive
contains any others. Capture fresh configs/catalogs before and after, attempt
only a nonempty backlog, and re-enter using fresh Drive readback so the retry
is a zero-write no-op or copies only outstanding IDs. Measure actual elapsed
time and bytes if observable; don't extrapolate total costs from packed
additions. Verify a representative scratch restore before larger batches.
The synthetic Fleet test exercises two small generated repositories only;
it is not a production permission, archive restore, or spend proof.
