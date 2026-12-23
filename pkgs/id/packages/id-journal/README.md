# id-journal

Pure, typed linked-list journal **request descriptors**, with no platform imports
or compiler reflection. This package does not execute requests or establish
object identity, CBOR validity, authorization, or authenticity.

Import `Journal` through `package.roc`. `Journal.open(starting_id, latest_id,
encode_cbor)` returns `Journal.JournalHandle(entry)`; the encoder binds `entry`.
Use `Err(Genesis)` for an empty journal and `Ok(object_id)` for an existing head.
`Journal.append(handle, entry)` returns `Journal.AppendRequest` containing:

- `starting_id`: unchanged journal identity;
- `previous_id`: unchanged latest ID or genesis;
- `entry_cbor`: exactly the bound encoder's output.

Append does not advance the handle. Concurrent requests from the same handle
share an expected predecessor. The host must enforce chain membership,
authority, signatures and conflict handling, then return an authenticated head
before callers open a new handle. IDs are opaque strings, not validated hashes.
Nominal records are not claimed to be unforgeable or field-private.

Run with the [pinned compiler](../../nix/roc-version):

```sh
roc test pkgs/id/packages/id-journal/tests/package.roc
```

The consumer oracle exhaustively checks 1,024 byte/cursor combinations plus a
record codec and immutable cursor behavior. It is also in `scripts/roc-test.sh`.

[Design and remaining scope](../../../../doc/2026-12-11T15-31-00Z_feature_journal_descriptors/2026-12-11T15-31-00Z_feature_journal_descriptors.md).
Graph queries/deltas, schema codegen and host forgery/revocation tests remain
outside this slice of #21986.

`Journal.is_genesis(handle)` reports whether `latest_id` is `Err(Genesis)`, and
`Journal.receipt_id_bytes(receipt)` sums the UTF-8 byte lengths of
`AppendReceipt` (`starting_id`, `previous_id`, `appended_id`).

`reopen_at_receipt(handle, receipt)` compares the receipt's journal and
predecessor with the current handle (`DifferentJournal`, `StalePredecessor`)
before moving to `appended_id`. The caller must authenticate and validate the
host response first. A stale or different-journal receipt does not advance the
handle, and no append is performed here.

`reopen_at_receipts(handle, receipts)` applies the same comparison in the
given order to an already authenticated and validated batch. It returns only
the final handle, reports the first mismatch at its zero-based index
(`DifferentJournalAt(index)`, `StalePredecessorAt(index)`), and returns the
original handle for an empty batch. A rejected batch yields no partially
advanced handle. It neither authenticates receipts nor replays writes.

Use `append_with_limit(handle, entry, max_bytes)` for an optional byte
budget on the encoded descriptor (`EntryTooLarge(size)`), or
`append_checked(handle, entry, max_bytes)` to also reject empty encoded
payloads (`EmptyEntry`, `EntryTooLarge(size)`) without changing the handle.
The caller's encoder still runs first, so this does not bound encoder
memory/work, validate CBOR, or replace host limits and receipt verification.

Bounded recovery helpers enforce limits before inspecting the chain:

- `reopen_at_receipts_with_limit(handle, receipts, max_receipts)` adds
  `TooManyReceipts`.
- `reopen_with_limits(handle, receipts, { receipts, id_bytes })` enforces
  both receipt count (`TooManyReceipts`) and total UTF-8 identifier bytes
  (`IdentifierBudgetExceeded`), charging repeated IDs on each receipt.
- `reopen_to_expected_head(handle, receipts, max_receipts, expected)` checks
  receipt count and an independently expected final cursor (`UnexpectedHead`).
- `reopen_to_expected_head_with_limits(handle, receipts, { receipts, id_bytes }, expected)`
  combines both budgets with the `UnexpectedHead` check. An incomplete prefix
  returns no replay handle. The caller still authenticates the receipts and
  expected head.
