# A signed session close for a private document

[Presence and participation (#32508)](https://github.com/developing-today/code/issues/32508)
requires one durable summary using [the existing session schema](../../pkgs/id/PROSEMIRROR_STEP_CONTRACT.md#4-session-close).
The host's in-memory termination signal cannot survive restart. A checkpoint
count cannot represent a session with several batches or no checkpoint.

## Storage boundary

The caller must retain the actual authenticated roster over the lifetime
of the session, including readers who have since left. It must recheck
the recorded host and roster against admission evidence before allowing
a close. Neither a directory lookup nor current cursor visibility
establishes participation. No cursor frames, idle information or display
names enter the stored record.

The dedicated document database enforces the classification ceiling.
Use one write transaction for the closing record, signed changelog
entry and retained head. Check the expected batch cursor and the last
verified changelog checkpoint. Re-verify the original authors and
follow the operation chain back to its first batch. An empty session
has a null range. The entry actor is the admitted host. Keep both
the unlisted existence check and the UI's cursor lifecycle separate.

**Verified when** independent tests recover the same signed record after
reopening the database, reproduce the schema-ordered JSON digest, verify
the full per-document chain and distinguish batch counts from step
counts. A stale close racing an edit must fail or prevent that edit.
A retry after a later close must return the same receipt. Tests must
reject a foreign signer, an invalid roster, insufficient clearance,
a corrupted operation or signature, and a truncated changelog.
