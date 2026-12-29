# Preserve two missing historical OpenCode points on private Drive

This is an operator plan and metadata fixture, **not a live copier, job, or
deletion authority**. The scheduled OpenCode writer (`opencode-db-backup.timer`,
inventoried on Surface 2 of [`../../doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md))
is a separate cutover. A new successful backup does not replace two uncopied
historical points.

## Preflight and credential boundaries

1. Capture snapshot inventories once, in a protected/private execution
   environment: R2 source prefix `supabase-backups/restic-opencode-db/`,
   existing dedicated Drive Restic folder of the same name under the fixed
   migration tree, and optionally the former personal Drive Restic repository.
   Use `restic --no-lock --no-cache snapshots --json`; do not publish
   IDs, paths, raw output, content, or credentials. The same-day personal
   candidate is equivalent **data** only if its full Restic tree and both
   known paths actually match. A timestamp alone is not evidence. Do not
   treat it as preserving R2's original historical lineage or target; never
   silently swap the source repo to personal Drive. Current personal history
   equivalence is unresolved and is not needed for this R2-origin plan.
2. Pin the exact pair of full source snapshot IDs in a private approved
   plan. Verify each manifest has the expected OpenCode daily tag and exact
   two database paths; list the selected snapshot files before copy and
   confirm both are present with a plausible size. The planning module
   checks IDs/paths/lineage and leaves any other source points outside the
   proof. It does not open either repository or store secrets.
3. Verify dedicated destination account, owner, existing exact folder
   pin, and inherited/user ACL audience (no public, domain, link, pending
   owner, or broader child audience) before allowing any write. Retain all
   pre-existing destination points. Keep the authorized writer scoped to
   this private destination and verify it did not change account/folder on
   renewal. Do not initialize a repository or grant public access.
4. Prefer an existing short-lived R2 **Object Read** credential scoped to
   `supabase-backups/restic-opencode-db/`; the S3 adapter must support
   prefix listing as well as GET/HEAD and ranged reads. [Cloudflare
   documents prefix-scoped temporary access](https://developers.cloudflare.com/r2/api/s3/temporary-credentials/).
   A names-only search found no explicit backup read-only grant; the old
   backup pair was a writer. Do not use the old shared pair on a hosted
   runner. If no suitable grant exists, stop until authorization or a
   separately vetted private source adapter enforces GET/HEAD plus
   prefix-limited list/range at the HTTP boundary without passing that
   parent credential to Restic. A command-line flag alone is not such a
   credential boundary. No new permissions are provisioned here.
5. Put the copy in a quiet, approved window: no source prune, destination
   maintenance, or competing copy; the fresh scheduled writer remains on
   its normal schedule. Pin and verify a Restic build with source-only
   `--no-lock` behaviour (illustrated by [0.19.1 upstream source](https://github.com/restic/restic/blob/v0.19.1/cmd/restic/cmd_copy.go)).
   This suppresses the source repository lock and leaves the destination
   append lock intact. An incomplete or failed copy cannot authorize
   deletion; restic may have written some encrypted target packs before
   a failed snapshot ends.

## Plan cost, then copy only the reviewed points

Obtain bounded source metadata estimates for exactly the selected points
(Restic restore sizes and, if needed, raw unique blob estimates); calculate
available Drive space, request/egress limits, and token lifetime. Expect a
full encrypted pack read and re-encrypted destination write where already
stored chunk IDs do not cover the selected points; identical chunker
parameters can improve reuse, but never reinitialize existing Drive just
to change them. An estimate is not a wire-byte guarantee. Copy the two
points together to reuse shared blobs unless the approved budget requires
one bounded point at a time. Apply trusted supervisor hard time and
network budgets and collect only aggregate cost. R2 direct egress is free,
but [request charges and Infrequent Access retrieval can still apply](https://developers.cloudflare.com/r2/pricing/);
verify Drive quota/tier as well. Do not select metered runners or use
raw bucket replication as a fallback.

After reviewing the exact command inputs in the protected executor, use the
existing authenticated S3 source, scoped Drive destination, and separate
source/destination password inputs (Restic's `RESTIC_FROM_PASSWORD` and
`RESTIC_PASSWORD` or private password files). An **illustrative only**
invocation is below; source and destination are fixed by the preflight and
passed without credential material, and IDs are not included in workflow logs.

```bash
# Require exactly one or two explicit full IDs; never run an empty copy.
# Use a bounded private wrapper; do not dispatch this shell fragment as-is.
restic --no-lock --no-cache --repo "$PRIVATE_DRIVE_REPO" \
  copy --from-repo "$SCOPED_R2_REPO" "${approved_missing_ids[@]}"
```

If the plan has no missing lineage, do not call copy. If either repository
is unreadable, access expires, an approved point is missing, expectations
change, or a payment/size/time boundary fails, stop with R2 intact and give
an aggregate result. Do not retry blindly or substitute personal Drive.

## Acceptance after copy (not a bucket-retirement receipt)

Re-read both inventories independently and check the R2 snapshot set is
unchanged; the destination has exactly one equivalent immutable lineage per
approved point (copy may assign a new stored snapshot ID); and no
pre-existing Drive point disappeared. Confirm the private target ACL again.
Require separate restore evidence for the migrated points or a pre-approved
checked-byte verification of the applicable data; metadata/Restic check
alone does not reconstruct either SQLite database. Retain R2 until this
and all unrelated prefixes/consumers have their own independent proof.

Fixture: the pure planner tests fake identities and an isolated synthetic
Restic copy between two local repositories. No cloud data or authentication
is used.
