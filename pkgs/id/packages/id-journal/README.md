# id-journal

Pure, typed linked-list journal **request descriptors**, with no platform imports
or compiler reflection. This package does not execute requests or establish
object identity, CBOR validity, authorization, or authenticity.

Import [Journal](Journal.roc) through [package.roc](package.roc). `Journal.open(starting_id, latest_id,
encode_cbor)` returns `Journal.JournalHandle(entry)`; the encoder binds `entry`.
Use `Err(Genesis)` for an empty journal and `Ok(object_id)` for an existing head.
`Journal.append(handle, entry)` returns `Journal.AppendRequest` containing:

- `starting_id`: unchanged journal identity;
- `previous_id`: unchanged latest ID or genesis;
- `entry_cbor`: exactly the bound encoder's output.

`Journal.is_genesis(handle)` returns `Bool.True` when `latest_id` is
`Err(Genesis)`, and `Journal.receipt_matches_handle(handle, receipt)` reports
whether a receipt belongs to `handle`'s journal and continues directly from
`handle.latest_id`. `Journal.request_size(request)` and
`Journal.is_empty_request(request)` inspect an `AppendRequest`'s encoded CBOR
byte length. `Journal.receipt_id_bytes(receipt)` and
`Journal.batch_id_bytes(receipts)` return the UTF-8 byte length of the
identifier fields carried by one `AppendReceipt` or a batch of receipts,
matching the accounting used by `reopen_with_limits`.

Append does not advance the handle. Concurrent requests from the same handle
share an expected predecessor. The host must enforce chain membership,
authority, signatures and conflict handling, then return an authenticated head
before callers open a new handle. IDs are opaque strings, not validated hashes.
Nominal records are not claimed to be unforgeable or field-private.

Run with the [pinned compiler](../../nix/roc-version):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-journal/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-journal/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-journal/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-journal/tests/package.roc
```

The [consumer oracle](tests/package.roc) ([Consumer](tests/Consumer.roc)) runs 36 `expect` assertions — exhaustively checking 1,024 byte/cursor combinations plus a
record codec and immutable cursor behavior — alongside 1 inline `expect` assertion in [Journal.roc](Journal.roc) (37 total). It is also in `scripts/roc-test.sh`.

[Design and remaining scope](../../../../doc/2026-12-11T15-31-00Z_feature_journal_descriptors/2026-12-11T15-31-00Z_feature_journal_descriptors.md).
Graph queries/deltas, schema codegen and host forgery/revocation tests remain
outside this slice of #21986.

`reopen_at_receipt` compares the receipt's journal and predecessor with the
current handle before moving to its acknowledged head. The caller must
authenticate and validate the host response first. A stale or different-journal
receipt does not advance the handle, and no append is performed here.

`reopen_at_receipts(handle, receipts)` applies the same comparison in the
given order to an already authenticated and validated batch. It returns only
the final handle, reports the first mismatch at its zero-based index, and
returns the original handle for an empty batch. A rejected batch yields no
partially advanced handle. It neither authenticates receipts nor replays writes.

Use `append_with_limit(handle, entry, max_bytes)` for an optional byte
budget on the encoded descriptor. An oversized result returns
`EntryTooLarge(size)` without changing the handle. The caller's encoder
still runs first, so this does not bound encoder memory/work, validate
CBOR, or replace host limits and receipt verification. Use
`append_checked(handle, entry, max_bytes)` to also reject 0-byte encodings
with `Err(EmptyEntry)` alongside `Err(EntryTooLarge(size))`.

For bounded batch replay without an expected-head check:

- `reopen_at_receipts_with_limit(handle, receipts, max_receipts)` refuses
  oversized batches with `Err(TooManyReceipts)` before inspecting predecessors
  (otherwise `Err(DifferentJournalAt(index))` or `Err(StalePredecessorAt(index))`).
- `reopen_with_limits(handle, receipts, { receipts, id_bytes })` enforces both
  a receipt count limit (`Err(TooManyReceipts)`) and a total UTF-8 identifier
  byte budget (`Err(IdentifierBudgetExceeded)`), charging repeated IDs each
  time supplied.

For recovery callers that must also verify an independently expected final
head (`Err(UnexpectedHead)` on mismatch, returning no prefix handle):

- `reopen_to_expected_head(handle, receipts, max_receipts, expected)` combines
  `reopen_at_receipts_with_limit` with the final-head check.
- `reopen_to_expected_head_with_limits(handle, receipts, { receipts, id_bytes }, expected)`
  combines `reopen_with_limits` with the final-head check. The caller still
  authenticates the receipts and expected head.

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Journal] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14 `web_*` exports + linear `memory`, `web_abi_version() -> 1`), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
