# OpenCode: checked-byte recovery receipt (not a restore receipt)

The daily OpenCode producer uses SQLite `VACUUM INTO` to capture consistent
images under its staging lock, then checks each staged image with SQLite
`integrity_check`. This change adds a producer feature gated by
`OPENCODE_DB_STREAM_RECEIPT=1`. It is **off by default**; no current
timer, retention, restore, or wire transfer is activated by this change
(the daily `opencode-db-backup.timer` schedule is tracked on Surface 2 of
[`../../doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)).

When explicitly enabled after coordinating the reader, the same locked
producer requires both `opencode.db` and `opencode-local.db`. It makes
an extra sequential local read of both staged images (mostly the ~57 GB
primary), checks for a local concurrent change while reading, and
atomically stages `opencode-sqlite-receipt.json`. Its versioned
`opencode.sqlite-checked-snapshot.v1` schema records both fixed
filenames, decoded byte counts, SHA-256 digests, and SQLite `ok` verdicts.
Restic takes the receipt and both database files in a single encrypted
snapshot. The unencrypted local completion record contains only the schema
name, not hashes; no receipt is uploaded as a separate artifact.

The extra source path changes Restic parent grouping by default. The
first receipt-bearing run may reread old data; the backend still deduplicates
identical content it already has. Existing local retention groups may remain
separate, and the dedicated Drive historical snapshots must not be compacted
or reclassified based on the receipt. Older snapshots have no receipt and
cannot pass this protocol. A nonzero Restic backup can leave a partial
snapshot: such a snapshot is not a successful producer run, and a reader
must require all three file entries, not just their declared source paths. Deploy a reader that recognizes the third fixed
source path before enabling this producer switch; the original bounded
small-only reader expects exactly two paths.

## Optional future reader, not implemented or dispatched here

Require the pinned private Drive folder and an attested read-only grant.
Select a fresh, exact immutable snapshot ID. Read only its strict-schema
receipt (bounded to a few KiB) and verify the covered paths, known file
sizes, and checked status are complete. Stream the exact primary file
directly from **the same snapshot**, count and hash decoded bytes without
a file, abort before or on crossing the approved byte or wall-clock bound,
and require normal exit plus exact length and SHA-256 equality. No retry
or alternate snapshot is permitted without explicit approval. The result
would establish that the selected encrypted snapshot yields exactly the
producer's SQLite-checked bytes. It is **not independent scratch SQLite
validation**, not proof that the old R2 history is covered, and not
authority to retire data.

This avoids a 57 GB scratch file, **not** the full logical transfer. At
the observed 57.16 GB primary size, a one-hour OAuth grant requires roughly
15.1 MiB/s decoded throughput before accounting for setup/check overhead.
GitHub's [six-hour hosted job limit](https://docs.github.com/en/actions/reference/limits)
requires roughly 2.53 MiB/s decoded, but the default short-lived Drive token
still expires sooner. Restic encryption, compression, and backend pack
reads mean wire bytes and published upload throughput are not a substitute
for a measured decoded stream. Do not run this operation without an approved
time/byte/billing budget, an appropriate sustained throughput measurement or
a carefully reviewed same-scope token renewal, and evidence the private
restore target is correct. A paid runner or repeated partial downloads is
not an automatic fallback.
