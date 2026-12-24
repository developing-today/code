# World journal format and rollback compatibility (#23876)

Issue: [#23876](https://github.com/developing-today/code/issues/23876), remaining reader-side slice of the contract introduced for [#227](https://github.com/developing-today/code/issues/227).
Author: Fleet lane `oc-code-06`, 2026-12-12.

## Intent

A journal header is the compatibility boundary for the entries that follow it. An older binary must refuse a journal whose `Created.version` is outside its supported range before it deserializes any entry payload. In particular, a version-1 reader encountering a version-2 journal containing `ExecutionProfile` must report `unsupported world journal version 2`, not an entry decode error.

## Decision

`FileJournal` checks the first JSONL line's `Created.version` against the reader's supported range before `scan_entries` deserializes any entries. A header refusal is read-only with respect to the journal: it does not truncate a torn tail, rewrite the header, append, compact, or downgrade the file. The test-only supported-version ceiling exercises the same file-open path as production while modeling the old version-1 reader.

Writers keep the existing forward-only contract: before persisting an entry that needs a newer journal format, atomically rewrite the header to that required version, then append the entry. Header versions never move backwards. Readers do not guess at unknown entry semantics, skip entries, repair an incompatible file, or automatically downgrade it.

## Upgrade, rollback, and compatibility limits

- Upgrading to a reader that supports the journal's header permits normal replay, subject to the usual integrity checks.
- Rolling back the executable is safe only while the journal header remains within that binary's supported range. Once a newer-format entry is committed, the bumped header makes older binaries refuse at open, before entry decoding.
- A refused rollback is a fail-closed stop, not data loss or permission to rewrite the journal. Preserve the original bytes; restore from a known-good pre-upgrade backup or run a compatible newer binary. Do not hand-edit or lower the header to force an older reader to proceed.
- Header compatibility does not promise that an old binary can understand a newer format, nor does it make old data convertible. Backups and operator rollback procedures remain necessary for rollback across a format-version boundary.
- Existing version-1 journals remain readable by current binaries. The current writer's bump-on-first-write behavior remains atomic and forward-only.

## Failure behavior

If the first `Created` header has a version below the minimum or above the reader's maximum, opening returns `unsupported world journal version <n>` before entry deserialization or journal mutation. Malformed headers and malformed entries continue through the existing corruption/error path; a torn final entry is repaired only after the header has passed compatibility checking.

## Verification

The observable result is that the actual `FileJournal` open path, with a version-1 reader ceiling, rejects a version-2 header before a deliberately invalid `ExecutionProfile` payload can be decoded and leaves the journal byte-for-byte identical. The focused regression test names its oracle: header-error precedence plus exact byte equality. Existing journal tests cover version-1 reads, current-version reads, and the atomic header bump.
