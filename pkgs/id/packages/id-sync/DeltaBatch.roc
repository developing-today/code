## Pure bounded sync delta batch accumulator for framing sync deltas within item and byte budgets.
DeltaBatch := {}.{
    Entry := {
        seq : U64,
        bytes : U64,
        id : Str,
    }.{}

    Batch := {
        max_items : U64,
        max_bytes : U64,
        total_bytes : U64,
        entries : List(Entry),
    }.{}

    ## Create an empty batch with positive `max_items` and `max_bytes` limits.
    empty : U64, U64 -> Try(Batch, [InvalidLimit])
    empty = |max_items, max_bytes| {
        if max_items == 0 or max_bytes == 0 {
            Err(InvalidLimit)
        } else {
            Ok({
                max_items: max_items,
                max_bytes: max_bytes,
                total_bytes: 0,
                entries: [],
            })
        }
    }

    ## Number of queued delta entries.
    len : Batch -> U64
    len = |batch| List.len(batch.entries)

    ## True when no entries have been queued.
    is_empty : Batch -> Bool
    is_empty = |batch| List.is_empty(batch.entries)

    ## Total accumulated payload bytes in the batch.
    total_bytes : Batch -> U64
    total_bytes = |batch| batch.total_bytes

    ## Remaining item slots before `max_items` is reached.
    remaining_items : Batch -> U64
    remaining_items = |batch| {
        count = len(batch)
        if count >= batch.max_items { 0 } else { batch.max_items - count }
    }

    ## Remaining byte budget before `max_bytes` is reached.
    remaining_bytes : Batch -> U64
    remaining_bytes = |batch| {
        if batch.total_bytes >= batch.max_bytes { 0 } else { batch.max_bytes - batch.total_bytes }
    }

    ## True when either the item limit or byte limit is completely full.
    is_full : Batch -> Bool
    is_full = |batch| remaining_items(batch) == 0 or remaining_bytes(batch) == 0

    ## Append `entry` if its `id` is non-empty, its `bytes` fit within `max_bytes`, and budget remains.
    push : Batch, Entry -> Try(Batch, [EmptyId, OversizedEntry, BatchFull])
    push = |batch, entry| {
        if Str.is_empty(Str.trim(entry.id)) {
            Err(EmptyId)
        } else if entry.bytes > batch.max_bytes {
            Err(OversizedEntry)
        } else if remaining_items(batch) == 0 or entry.bytes > remaining_bytes(batch) {
            Err(BatchFull)
        } else {
            Ok({
                max_items: batch.max_items,
                max_bytes: batch.max_bytes,
                total_bytes: batch.total_bytes + entry.bytes,
                entries: List.append(batch.entries, entry),
            })
        }
    }

    ## Smallest `seq` across queued entries, or `Err(Empty)`.
    min_seq : Batch -> Try(U64, [Empty])
    min_seq = |batch| {
        match List.first(batch.entries) {
            Err(_) => Err(Empty)
            Ok(first) => {
                best = List.fold(batch.entries, first.seq, |acc, e| if e.seq < acc { e.seq } else { acc })
                Ok(best)
            }
        }
    }

    ## Largest `seq` across queued entries, or `Err(Empty)`.
    max_seq : Batch -> Try(U64, [Empty])
    max_seq = |batch| {
        match List.first(batch.entries) {
            Err(_) => Err(Empty)
            Ok(first) => {
                best = List.fold(batch.entries, first.seq, |acc, e| if e.seq > acc { e.seq } else { acc })
                Ok(best)
            }
        }
    }

    ## Drain all queued entries and return a reset empty batch with the same limits.
    drain : Batch -> { entries : List(Entry), next : Batch }
    drain = |batch| {
        entries: batch.entries,
        next: {
            max_items: batch.max_items,
            max_bytes: batch.max_bytes,
            total_bytes: 0,
            entries: [],
        },
    }
}

expect DeltaBatch.empty(0, 1024) == Err(InvalidLimit)
expect DeltaBatch.empty(10, 0) == Err(InvalidLimit)
expect {
    match DeltaBatch.empty(2, 100) {
        Ok(b0) => {
            match DeltaBatch.push(b0, { seq: 10, bytes: 60, id: "e-10" }) {
                Ok(b1) => {
                    match DeltaBatch.push(b1, { seq: 15, bytes: 40, id: "e-15" }) {
                        Ok(b2) => {
                            DeltaBatch.is_full(b2)
                                and DeltaBatch.min_seq(b2) == Ok(10)
                                and DeltaBatch.max_seq(b2) == Ok(15)
                                and DeltaBatch.push(b2, { seq: 16, bytes: 1, id: "e-16" }) == Err(BatchFull)
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
expect {
    match DeltaBatch.empty(4, 50) {
        Ok(b0) => DeltaBatch.push(b0, { seq: 1, bytes: 51, id: "huge" }) == Err(OversizedEntry)
        Err(_) => Bool.False
    }
}
expect {
    match DeltaBatch.empty(4, 100) {
        Ok(b0) => {
            match DeltaBatch.push(b0, { seq: 7, bytes: 20, id: "e-7" }) {
                Ok(b1) => {
                    drained = DeltaBatch.drain(b1)
                    List.len(drained.entries) == 1 and DeltaBatch.is_empty(drained.next)
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
