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
   pending list. Capacity counts items. Bound payload bytes in the host.
2. Persist successful `enqueue` results before sending. On `Full`, apply
   backpressure. `replay(queue, limit)` returns a batch with the first ID and
   consecutive items. Retries reuse IDs. A send does not remove anything.
3. Run `Cursor.inspect(committed, id)` on receipt. Atomically persist the
   application change and new position on `Apply`. Ignore duplicates. On
   `Gap(needed)`, request the missing prefix. Reject sequence 0.
4. Feed the receiver's validated cumulative position to `Outbox.acknowledge`.
   Stale receipts leave the queue intact. A receipt beyond the tail fails.
5. On reconnect, `Cursor.resume(committed, pruned_through, head)` distinguishes
   retained replay, snapshot recovery, a lagging peer and inconsistent bounds.
   Installing a snapshot must also install its position. Start a fresh stream
   identity if the sequence space runs out. Never wrap or reuse IDs.

## Concurrent edits

**LogicalClock** compares a Lamport tick first and numeric writer ID second.
Persist a unique writer ID and its tick. Use `advance` for a new local event and
`receive` when observing a remote event. Exhausted clocks return an error.
Lamport ticks and contiguous delivery sequences serve separate purposes.

**Register** resolves one field by maximum stamp. Each stamp must identify
exactly one write. For valid histories the merge is associative, commutative
and idempotent. `StampReused` flags conflicting equal stamps when compared.
The register retains only the winning write and cannot audit older collisions.
Retain deletion tombstones until older writes can no longer arrive.

Use **Reconcile** for drafts where diverging values need human resolution.
`resolve` checks the chosen value against the latest remote text again.

See [consumer tests](tests/Consumer.roc) for imports, boundary cases and
exhaustive combinations over small sets. Run `roc test packages/id-sync/tests/package.roc`
from the ID root on a Fleet runner with the pinned compiler.
