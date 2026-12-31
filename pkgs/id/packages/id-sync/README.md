# id-sync

Pure decisions for disconnected apps, shared documents and multiplayer state.
Import only the modules you use. The host handles persistence, transport, stream
identity, authorization, receipt validation and resource limits.

For a package next to this one, add `sync: "../id-sync/package.roc"` to its
dependency record. For example, an app can reconcile each editable text field
independently before submitting its next update.

```roc
import sync.Reconcile

save_label = |base, draft, latest| match Reconcile.field(base, draft, latest) {
    Ok(text) => Save(text)
    Err(conflict) => AskUser(conflict.local, conflict.remote)
}
```

## Ordered delivery

Use one **Outbox** per outbound stream and one **Cursor** per incoming stream.
Persist both with their stream identifiers. Sequence numbers start at 1.
A new stream has a committed position of 0.

1. Call `Outbox.restore(0, [], capacity)` or restore a persisted prefix and
   pending list (`Err(Full)` or `Err(Exhausted)`). Capacity counts items.
   Bound payload bytes in the host.
2. Persist successful `enqueue` results before sending (`Err(Full)` or
   `Err(Exhausted)`). On `Full`, apply backpressure. `Outbox.replay(queue, limit)`
   returns a batch with the first ID and consecutive items (`Err(Empty)`,
   `Err(ZeroLimit)`, `Err(Exhausted)`), and `Outbox.replay_after(queue, sent_through, limit)`
   pages past a local send cursor (`Err(BeyondTail)` if `sent_through` exceeds
   the tail). Retries reuse IDs. A send does not remove anything.
3. Run `Cursor.inspect(committed, id)` on receipt. Atomically persist the
   application change and new position on `Apply`. Ignore duplicates. On
   `Gap(needed)`, request the missing prefix. Reject sequence 0. For batches
   of verified sequence IDs, `Cursor.contiguous_through(committed, sequences)`
   and `Cursor.contiguous_in_window(committed, bound, sequences)` compute the
   longest gap-free prefix without skipping gaps or moving backwards.
4. Feed the receiver's validated cumulative position to `Outbox.acknowledge`
   (or `Outbox.acknowledge_sent` to also reject receipts beyond the last sent
   sequence with `BeyondSent`). Use `Outbox.replay_after` to resume replay after
   a known sequence. Stale receipts leave the queue intact. A receipt beyond the
   tail fails with `BeyondTail`.
5. On reconnect, `Cursor.resume(committed, pruned_through, head)` (or
   `Cursor.replay_window` to bound a replay batch) distinguishes retained replay,
   snapshot recovery, a lagging peer and inconsistent bounds; `Cursor` also
   exposes `contiguous_through`, `contiguous_in_window`, and `advance` for
   out-of-order receipt tracking. Installing a snapshot must also install its
   position. Start a fresh stream identity if the sequence space runs out. Never
   wrap or reuse IDs.

## Concurrent edits

**LogicalClock** compares a Lamport tick first and numeric writer ID second
(`zero`, `compare`, `is_before`, `is_after`, `max`). Persist a unique writer ID
and its tick. Use `advance` for a single local event, `reserve` to allocate a
contiguous batch (`EmptyBatch`/`Exhausted`), and `receive` when observing a
remote event. Exhausted clocks return an error. Lamport ticks and contiguous
delivery sequences serve separate purposes.

**Register** (`merge`, `merge_all`, `merge_checked`, `merge_checked_with_limits`)
resolves one field by maximum stamp. Each stamp must identify exactly one write.
For valid histories the merge is associative, commutative and idempotent.
`StampReused` flags conflicting equal stamps when compared.
The register retains only the winning write and cannot audit older collisions.
Retain deletion tombstones until older writes can no longer arrive.

Use **Reconcile** for drafts where diverging values need human resolution.
`resolve` checks the chosen value against the latest remote text again.

See [consumer tests](tests/Consumer.roc) for imports, boundary cases and
exhaustive combinations over small sets. Run `roc test packages/id-sync/tests/package.roc`
from the ID root on a Fleet runner with the pinned compiler.

The [test manifest](tests/package.roc) runs `Consumer`, `ConvergenceModel` and
`SyncFlow2009z`, including backpressure and credit flow checks.

## Merging replica histories

Use `OrderedLog` for immutable operations where identity and display order
differ. Start with an operation ID such as writer plus sequence and a strict
total order such as logical clock, writer, sequence. Include tie breakers.

```roc
import sync.OrderedLog

key = |event| event.id
earlier = |a, b| if a.tick == b.tick { a.unique_rank < b.unique_rank } else { a.tick < b.tick }
local = OrderedLog.normalize(decoded, key, earlier)
incoming = OrderedLog.normalize(peer_a, key, earlier)
updated = OrderedLog.merge(local, incoming, key, earlier)
all = OrderedLog.merge_all([decoded, peer_a, peer_b], key, earlier)
```

- `normalize` takes one decoded history in any order. `merge_all` accepts
  multiple unsorted histories, examines each operation once for identity
  and sorts the unique entries only if needed.
- `merge` expects two normalized histories. It indexes local IDs, filters
  known entries from the incoming stream, then weaves the two sorted lists.
  This takes linear expected work with ordinary hash distribution and linear
  temporary storage.
- `high_water(entries, writer, sequence)` indexes the largest observed
  sequence by writer. Advance a recovered writer past any previous IDs
  before accepting new writes. Gaps can exist, so use `Cursor` for
  contiguous delivery.
- The earliest input copy wins, including when malformed operations reuse
  an ID with a different payload. Verify the source and reject such conflicts
  upstream when required. Convergence under exchange assumes immutable IDs.
  Apply byte and operation limits before decoding untrusted histories.

See [Checklist](../../apps/checklist/core/App.roc) and
[Shared Calendar](../../apps/cal-shared/core/App.roc) for examples that
keep their snapshot and command formats. They opt into a 1 MiB JSON
input budget through `RocJson.decode_bounded`. Larger saves are preserved
unmodified and read-only. `encode_document` retains the whole local model
for storage. The default 64 KiB limit for other callers and the nesting
checks stay in place. Hosts may impose lower transport or storage limits.
Discover the API with
`python3 scripts/roc-kit.py list sync.OrderedLog` from `pkgs/id`.

From `pkgs/id`, exercise both standalone browser guests against a separate
reference implementation, including cold reopen and replay at several sizes.

```sh
bash examples/roc-web-wasm/build-apps.sh checklist cal-shared
node examples/roc-web-wasm/test/ordered-log.mjs
```

Set `ID_LOG_BASELINE` to a directory containing both prior `*-web.wasm` files
to run the same checks against them for smaller inputs. Timings are single
samples for inspection and do not gate correctness.

## Exported functions and nominal types

**Register** resolves one field by maximum stamp (`merge` and `merge_all`).
Each stamp must identify exactly one write. For valid histories the merge is
associative, commutative and idempotent. `StampReused` flags conflicting equal
stamps when compared. The register itself retains only the winning write; to
audit all stamps inside a bounded incoming batch (including stamps older than
the current winner), use `Register.merge_checked(current, changes, limit)`
(hard-capped at 256 changes, returning `Err(TooManyChanges)` or
`Err(StampReused)`) or `Register.merge_checked_with_limits(current, changes, { changes, text_bytes })`
(which also bounds scanned UTF-8 payload bytes with `Err(TextBudgetExceeded)`).

- `Cursor`
  - Functions: `inspect`, `contiguous_through`, `contiguous_in_window`, `advance`, `resume`, `replay_window`, `lag`, `is_caught_up`, `needs_snapshot`, `window_len`, `next_expected` (saturating `committed + 1`), `is_in_window` (inclusive `[first, last]` check), `replay_pages` (ceiling replay page count, `0` when caught up or `limit == 0`), `advance_if_next` (advances `committed` only on the immediate next sequence ID), `remaining_after_window` (events left up to `head` after an inclusive replay window), `retained_count` (retained events after `pruned_through` through `head`, saturating at `0`), `is_pruned` (`Bool.True` when a positive sequence ID is `<= pruned_through`), `gap_size` (missing sequence IDs strictly between `committed` and `incoming`), `sync_progress_permille` (overflow-safe `0..=1000` progress of `committed` toward `head`), `clamp_window` (clamps an inclusive replay window so `last <= head`, returning `{ first: 1, last: 0 }` when empty), `is_valid_bounds`, `can_replay`, `is_window_empty`, `shift_window` (saturating forward shift), `is_ahead_of`, `is_retained`, `windows_overlap`, `intersect_windows`, `is_duplicate`, `is_gap`, `merge_windows`, `split_window`.
- `LogicalClock`
  - Types: `Stamp := { tick : U64, writer : U64 }`.
  - Functions: `zero`, `advance`, `advance_saturating` (saturates at `U64` max), `advance_by` (`Try(Stamp, [Exhausted])`), `advance_by_saturating`, `retreat_saturating` (subtracts `delta`, saturating at `0`), `reserve`, `receive`, `receive_saturating` (merges remote and advances with `U64` saturation), `receive_all` (batch receive strictly after `local` and every remote stamp), `merge` and `merge_all` (adopt highest remote tick without issuing a new local event, preserving `local.writer`), `with_writer` (copy with a new writer ID), `compare`, `is_before`, `is_after`, `precedes_or_equal`, `follows_or_equal`, `max`, `max_all`, `min`, `min_all`, `latest_of`, `earliest_of`, `span` (earliest and latest in one pass; all three return `Err(Empty)` on empty lists), `same_writer`, `has_same_tick` (equal tick regardless of writer), `is_concurrent_tick` (same tick from distinct writers), `is_zero`, `is_exhausted` (`tick == U64` max), `tick_delta`, `remaining_ticks` (ticks left before `U64` exhaustion), `can_reserve` (O(1) pre-flight check matching `reserve`), `clamp` (clamps stamp into `[low, high]`, returning `low` if inverted), `is_between` (inclusive `[low, high]` check under `compare`, false if inverted), `from_tick` (constructs a `Stamp` directly from tick and writer ID), `retreat_by` (`Try(Stamp, [Underflow])`, subtracts `delta` from `local.tick`), `within_ticks` (`Bool.True` when the absolute tick distance is `<= max_skew`), `count_same_writer` (counts stamps in a list issued by `writer`), `receive_all_saturating`, `filter_writer`, `is_strictly_increasing`, `tick_span`, `is_non_decreasing`, `reserve_saturating` (`Try({ first : Stamp, last : Stamp }, [EmptyBatch])`), `is_newer_than_all`.
- `OrderedLog`
  - Functions: `normalize`, `merge`, `merge_all`, `high_water`, `contains_key`, `unique_keys`, `is_sorted`, `has_duplicates`, `find_by_key` (`Try(entry, [NotFound])`), `diff_new`, `is_normalized`.
- `Outbox`
  - Types: `Queue(payload) := { through : U64, pending : List(payload), capacity : U64 }`, `Batch(payload) := { first : U64, items : List(payload) }`, `Entry(payload) := { sequence : U64, item : payload }`.
  - Functions: `empty`, `restore`, `enqueue`, `enqueue_all` (atomic batch enqueue), `replay`, `replay_after`, `acknowledge`, `acknowledge_sent`, `acknowledge_all`, `pending_count`, `is_empty`, `is_full`, `remaining_capacity`, `tail_sequence`, `unsent_count`, `has_unsent`, `peek_oldest`, `peek_newest`, `resize_capacity` (`BelowPending`), `next_sequence` (`tail_sequence + 1` or `Err(Exhausted)`), `get_by_sequence` (read-only 1-based sequence lookup, `Err(AlreadyAcknowledged)` / `Err(BeyondTail)`), `in_flight_count` (items sent `<= sent_through` and unacknowledged, `Err(BeyondTail)`), `can_enqueue` (`Bool` pre-flight check for `count` items against both `capacity` and `U64` sequence space), `contains_sequence` (true when `seq` is currently retained as an unacknowledged pending entry), `is_acknowledged` (true when `seq` is at or below `through`), `oldest_sequence` (`through + 1`, returning `Try(U64, [Empty, Exhausted])`), `utilization_percent` (`0..=100` integer percentage of configured capacity occupied, `100` when `capacity == 0` or full), `drop_unsent_after` (truncates unacknowledged tail entries after `keep_through` without advancing `through`, `Err(BeyondTail)` if past tail), `batch_len`, `batch_last_sequence` (`Try(U64, [Empty, Exhausted])`), `acknowledged_through`, `has_in_flight` (`Try(Bool, [BeyondTail])`).
- `Reconcile`
  - Types: `Conflict := { base : Str, local : Str, remote : Str }`.
  - Functions: `field`, `resolve`, `has_conflict`, `resolve_local`, `resolve_remote`, `fields`.
- `Register`
  - Types: `Entry := { stamp : LogicalClock.Stamp, content : [Present(Str), Deleted] }`.
  - Functions: `present`, `deleted`, `is_deleted`, `is_present`, `value`, `value_or` (returns present text or fallback on tombstone), `text_bytes`, `dominates` (`Bool.True` when `a.stamp` strictly succeeds `b.stamp`), `same_stamp`, `merge`, `merge_all`, `merge_checked` (caps batch size up to 256), `merge_checked_with_limits` (adds UTF-8 `text_bytes` budget check).
- `VectorClock`
  - Types: `Entry := { node : U64, tick : U64 }`.
  - Functions: `u64_max`, `empty`, `tick_of` (`0` when absent), `set_tick` (keeps ascending `node` order and omits zero ticks), `increment` (`Try(List(Entry), [Exhausted])`), `increment_saturating`, `merge` (pointwise maximum), `compare` (`Equal`, `Before`, `After`, or `Concurrent`), `is_concurrent`, `dominates`, `is_descendant_of`, `node_count`, `max_tick`.
- `Watermark`
  - Types: `State := { applied : U64, target : U64 }`.
  - Functions: `init`, `observe_target`, `advance`, `lag`, `is_caught_up`, `merge_floor` (minimum `applied` across two peers), `merge_head` (maximum `target` across two peers), `cluster_floor` (`Try(U64, [EmptyCluster])`), `progress_bps` (`0..=10000`).
- `Snapshot`
  - Types: `Meta`, `Policy`.
  - Functions: `policy`, `record`, `latest`, `latest_sequence`, `lag_since_last`, `should_snapshot`, `retain_latest`, `can_compact_through`.
- `ConflictPolicy`
  - Types: `Candidate`.
  - Functions: `resolve`, `break_tie`, `winner`, `is_exact_tie`, `policy_name`.
- `DeltaBatch`
  - Types: `Entry`, `Batch`.
  - Functions: `empty`, `len`, `is_empty`, `total_bytes`, `remaining_items`, `remaining_bytes`, `is_full`, `push`, `min_seq` (`Try(U64, [Empty])`), `max_seq` (`Try(U64, [Empty])`).
- `Tombstone`
  - Functions: `new`, `is_expired`, `ttl_remaining_ms`, `can_compact`, `supersede`, `count_compactable`, `partition_compactable`.
- `LeaseClock`
  - Types: `State`.
  - Functions: `init`, `expires_at_ms`, `remaining_ms`, `is_expired`, `needs_renewal`, `sync_lag_ms`, `renew`, `mark_synced`, `health` (`[Healthy, RenewSoon, Stale, Expired]`).
- `Backpressure`
  - Types: `State`.
  - Functions: `init`, `is_paused`, `remaining_capacity`, `enqueue`, `drain`, `fill_bps`, `reset`.
- `RetryWindow`
  - Types: `State`.
  - Functions: `init`, `is_exhausted`, `remaining_attempts`, `can_retry_at`, `record_failure`, `record_success`.
- `BatchCursor`
  - Types: `State`.
  - Functions: `init`, `remaining_items`, `is_complete`, `next_limit`, `advance`, `reset`.
- `CheckpointWindow`
  - Types: `State`.
  - Functions: `init`, `advance_committed`, `mark_flushed`, `pending_count`, `is_caught_up`, `needs_flush`, `lag_bps`.
- `CompactionPlan`
  - Types: `State`.
  - Functions: `init`, `with_counts`, `total_entries`, `tombstone_ratio_bps`, `should_compact`, `reclaimable_entries`, `post_compaction_entries`.
- `QuorumVote`
  - Types: `Outcome`, `State`.
  - Functions: `init`, `pending`, `has_quorum`, `is_failed`, `remaining_needed`, `outcome`, `record_ack`, `record_nack`.
- `EpochFence`
  - Types: `State`.
  - Functions: `init`, `current_epoch`, `is_stale`, `is_current`, `accept`, `advance`.
- `ReplicaLag`
  - Types: `Thresholds`, `Health`.
  - Functions: `init`, `lag_of`, `classify`, `is_caught_up`, `is_critical`.
- `AckTracker`
  - Types: `Config`, `State`.
  - Functions: `init`, `empty`, `in_flight`, `available_slots`, `can_send`, `is_caught_up`, `record_sent`, `record_ack`.
- `ChunkProgress`
  - Types: `State`.
  - Functions: `init`, `is_complete`, `remaining_chunks`, `remaining_bytes`, `record_chunks`, `percent_bps`.
- `DeliveryWindow`
  - Types: `State`, `Disposition`.
  - Functions: `init`, `next_expected`, `window_size`, `delivered_count`, `max_acceptable`, `classify`, `advance_in_order`.
- `CausalWindow`
  - Types: `Arrival`, `State`.
  - Functions: `init`, `high_water_mark`, `remaining_buffer`, `classify`, `buffer_out_of_order`, `advance_contiguous`, `flush_buffered`.
- `CreditFlow`
  - Types: `State`.
  - Functions: `init`, `available`, `max_credits`, `in_flight`, `can_send`, `consume`, `replenish`, `reset`.
- `FrontierClock`
  - Types: `State`.
  - Functions: `init`, `unacked_local`, `remote_lag`, `gc_floor`, `is_converged`, `advance_local`, `advance_remote`, `acknowledge`.

## Package export boundary and test entry list

- **Exposed package modules (`package.roc`)**: 27 zero-dependency modules (`LogicalClock`, `Register`, `Cursor`, `Outbox`, `Reconcile`, `OrderedLog`, `Watermark`, `Snapshot`, `VectorClock`, `ConflictPolicy`, `DeltaBatch`, `Tombstone`, `LeaseClock`, `Backpressure`, `RetryWindow`, `BatchCursor`, `CheckpointWindow`, `CompactionPlan`, `QuorumVote`, `EpochFence`, `ReplicaLag`, `AckTracker`, `ChunkProgress`, `DeliveryWindow`, `CausalWindow`, `CreditFlow`, `FrontierClock`).
- **Test entry list (`tests/package.roc`)**: `package [Consumer, ConvergenceModel, SyncFlow2009z] { sync: "../package.roc" }`.
- **Static `expect` inventory (310 total)**: `230` inline `expect`s across the 27 modules plus `80` consumer `expect`s ([`tests/Consumer.roc`](tests/Consumer.roc): `73`, [`tests/ConvergenceModel.roc`](tests/ConvergenceModel.roc): `3`, [`tests/SyncFlow2009z.roc`](tests/SyncFlow2009z.roc): `4`).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
