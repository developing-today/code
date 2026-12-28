## Pure GC-safe CRDT tombstone retention, superseding, and compaction helpers.
Tombstone := {}.{
    ## Create a validated tombstone record (`key` must be non-empty).
    new : Str, U64, U64 -> Try({ key : Str, deleted_at_ms : U64, seq : U64 }, [EmptyKey])
    new = |key, deleted_at_ms, seq| {
        if key == "" {
            Err(EmptyKey)
        } else {
            Ok({ key: key, deleted_at_ms: deleted_at_ms, seq: seq })
        }
    }

    ## True when the retention window has elapsed at `now_ms`.
    is_expired : { key : Str, deleted_at_ms : U64, seq : U64 }, U64, U64 -> Bool
    is_expired = |t, now_ms, retention_ms| {
        now_ms >= t.deleted_at_ms and now_ms - t.deleted_at_ms >= retention_ms
    }

    ## Remaining retention time in milliseconds (`0` once expired).
    ttl_remaining_ms : { key : Str, deleted_at_ms : U64, seq : U64 }, U64, U64 -> U64
    ttl_remaining_ms = |t, now_ms, retention_ms| {
        if now_ms < t.deleted_at_ms {
            retention_ms
        } else {
            elapsed = now_ms - t.deleted_at_ms
            if elapsed >= retention_ms {
                0
            } else {
                retention_ms - elapsed
            }
        }
    }

    ## True when a tombstone is safe to garbage-collect: retention has elapsed AND all peers
    ## have acknowledged up through `t.seq` (`synced_seq >= t.seq`).
    can_compact : { key : Str, deleted_at_ms : U64, seq : U64 }, U64, U64, U64 -> Bool
    can_compact = |t, now_ms, retention_ms, synced_seq| {
        is_expired(t, now_ms, retention_ms) and synced_seq >= t.seq
    }

    ## Merge two tombstones for the same key monotonically (higher `seq` wins; ties break by `deleted_at_ms`).
    supersede : { key : Str, deleted_at_ms : U64, seq : U64 }, { key : Str, deleted_at_ms : U64, seq : U64 } -> Try({ key : Str, deleted_at_ms : U64, seq : U64 }, [KeyMismatch])
    supersede = |a, b| {
        if a.key != b.key {
            Err(KeyMismatch)
        } else if b.seq > a.seq {
            Ok(b)
        } else if a.seq > b.seq {
            Ok(a)
        } else if b.deleted_at_ms > a.deleted_at_ms {
            Ok(b)
        } else {
            Ok(a)
        }
    }

    ## Count how many tombstones in `items` are eligible for compaction.
    count_compactable : List({ key : Str, deleted_at_ms : U64, seq : U64 }), U64, U64, U64 -> U64
    count_compactable = |items, now_ms, retention_ms, synced_seq| {
        var $count = 0
        for item in items {
            if can_compact(item, now_ms, retention_ms, synced_seq) {
                $count = $count + 1
            }
        }
        $count
    }

    ## Partition `items` into `{ compactable, retained }` lists preserving input order.
    partition_compactable : List({ key : Str, deleted_at_ms : U64, seq : U64 }), U64, U64, U64 -> { compactable : List({ key : Str, deleted_at_ms : U64, seq : U64 }), retained : List({ key : Str, deleted_at_ms : U64, seq : U64 }) }
    partition_compactable = |items, now_ms, retention_ms, synced_seq| {
        var $compactable = []
        var $retained = []
        for item in items {
            if can_compact(item, now_ms, retention_ms, synced_seq) {
                $compactable = List.append($compactable, item)
            } else {
                $retained = List.append($retained, item)
            }
        }
        { compactable: $compactable, retained: $retained }
    }
}

expect Tombstone.new("", 1000, 1) == Err(EmptyKey)
expect {
    t1 = { key: "doc:1", deleted_at_ms: 1000, seq: 5 }
    t2 = { key: "doc:1", deleted_at_ms: 1500, seq: 8 }
    t3 = { key: "doc:2", deleted_at_ms: 2000, seq: 12 }
    part = Tombstone.partition_compactable([t1, t2, t3], 5000, 3000, 10)
    Tombstone.is_expired(t1, 3999, 3000) == Bool.False
        and Tombstone.is_expired(t1, 4000, 3000) == Bool.True
        and Tombstone.ttl_remaining_ms(t1, 2500, 3000) == 1500
        and Tombstone.can_compact(t1, 4000, 3000, 4) == Bool.False
        and Tombstone.can_compact(t1, 4000, 3000, 5) == Bool.True
        and Tombstone.supersede(t1, t2) == Ok(t2)
        and Tombstone.supersede(t1, t3) == Err(KeyMismatch)
        and Tombstone.count_compactable([t1, t2, t3], 5000, 3000, 10) == 2
        and List.len(part.compactable) == 2
        and List.len(part.retained) == 1
}
