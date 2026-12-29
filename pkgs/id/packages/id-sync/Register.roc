import LogicalClock

## Merge a single replicated text field, retaining deletions as stamped tombstones.
Register := {}.{
    Entry := { stamp : LogicalClock.Stamp, content : [Present(Str), Deleted] }.{
        is_eq : Entry, Entry -> Bool
        is_eq = |a, b| a.stamp == b.stamp and a.content == b.content
    }

    ## Construct a stamped present-value register entry.
    present : LogicalClock.Stamp, Str -> Entry
    present = |stamp, text| { stamp, content: Present(text) }

    ## Construct a stamped tombstone entry.
    deleted : LogicalClock.Stamp -> Entry
    deleted = |stamp| { stamp, content: Deleted }

    ## Whether the register currently holds a deletion tombstone.
    is_deleted : Entry -> Bool
    is_deleted = |entry| match entry.content {
        Deleted => Bool.True
        Present(_) => Bool.False
    }

    ## Extract the present text value, or `Err(Deleted)` for a tombstone.
    value : Entry -> Try(Str, [Deleted])
    value = |entry| match entry.content {
        Deleted => Err(Deleted)
        Present(text) => Ok(text)
    }

    ## UTF-8 byte count of a register entry's text (`0` for tombstones).
    text_bytes : Entry -> U64
    text_bytes = |entry| match entry.content {
        Deleted => 0
        Present(text) => Str.count_utf8_bytes(text)
    }

    ## Hard upper bound on incoming batch size for checked imports.
    max_batch_changes : U64
    max_batch_changes = 256

    ## Construct a live text entry with the given logical stamp.
    present : LogicalClock.Stamp, Str -> Entry
    present = |stamp, value| { stamp, content: Present(value) }

    ## Construct a stamped deletion tombstone.
    deleted : LogicalClock.Stamp -> Entry
    deleted = |stamp| { stamp, content: Deleted }

    ## Return Bool.True when the entry holds a live text value.
    is_present : Entry -> Bool
    is_present = |entry| match entry.content {
        Present(_) => Bool.True
        Deleted => Bool.False
    }

    ## Return Bool.True when the entry is a deletion tombstone.
    is_deleted : Entry -> Bool
    is_deleted = |entry| match entry.content {
        Deleted => Bool.True
        Present(_) => Bool.False
    }

    ## UTF-8 byte length of the entry payload (0 for tombstones).
    text_bytes : Entry -> U64
    text_bytes = |entry| match entry.content {
        Deleted => 0
        Present(value) => Str.count_utf8_bytes(value)
    }

    ## A stamp must identify exactly one write, including a possible deletion.
    merge : Entry, Entry -> Try(Entry, [StampReused])
    merge = |a, b| match LogicalClock.compare(a.stamp, b.stamp) {
        Earlier => Ok(b)
        Later => Ok(a)
        Same => if a.content == b.content { Ok(a) } else { Err(StampReused) }
    }

    ## Incorporate a batch from a peer into the existing field.
    merge_all : Entry, List(Entry) -> Try(Entry, [StampReused])
    merge_all = |current, changes| merge_at(current, changes, 0)

    ## Validate all stamps in a bounded import, even those older than the
    ## current winner. Same-stamp retries may repeat identical content.
    ## This does not check history outside this batch and current entry.
    merge_checked : Entry, List(Entry), U64 -> Try(Entry, [TooManyChanges, StampReused])
    merge_checked = |current, changes, limit| {
        if List.len(changes) > limit or List.len(changes) > 256 { Err(TooManyChanges) }
        else {
            seen = Dict.from_list([(stamp_key(current.stamp), current.content)])
            checked = List.fold_until(changes, Ok(seen), |progress, item| match progress {
                Err(StampReused) => Break(Err(StampReused))
                Ok(prior) => {
                    key = stamp_key(item.stamp)
                    match Dict.get(prior, key) {
                        Ok(content) => if content == item.content { Continue(Ok(prior)) } else { Break(Err(StampReused)) }
                        Err(_) => Continue(Ok(Dict.insert(prior, key, item.content)))
                    }
                }
            })
            match checked {
                Err(StampReused) => Err(StampReused)
                Ok(_) => match merge_all(current, changes) {
                    Ok(winner) => Ok(winner)
                    Err(StampReused) => Err(StampReused)
                }
            }
        }
    }

    ## Bound incoming UTF-8 text scanned during a checked register import.
    ## Charge repeated payloads separately and no bytes for tombstones.
    ## The already-held winner is not charged; this is not a wire-size limit.
    merge_checked_with_limits : Entry, List(Entry), { changes : U64, text_bytes : U64 } ->
        Try(Entry, [TooManyChanges, TextBudgetExceeded, StampReused])
    merge_checked_with_limits = |current, changes, limits| {
        if List.len(changes) > limits.changes or List.len(changes) > 256 {
            Err(TooManyChanges)
        } else {
            remaining = List.fold_until(changes, Ok(limits.text_bytes), |progress, entry| match progress {
                Err(TextBudgetExceeded) => Break(Err(TextBudgetExceeded))
                Ok(left) => {
                    size = Register.text_bytes(entry)
                    if size > left { Break(Err(TextBudgetExceeded)) } else { Continue(Ok(left - size)) }
                }
            })
            match remaining {
                Err(TextBudgetExceeded) => Err(TextBudgetExceeded)
                Ok(_) => match merge_checked(current, changes, limits.changes) {
                    Ok(winner) => Ok(winner)
                    Err(TooManyChanges) => Err(TooManyChanges)
                    Err(StampReused) => Err(StampReused)
                }
            }
        }
    }

    ## Whether the register currently holds a present text value (not a tombstone).
    is_present : Entry -> Bool
    is_present = |entry| !is_deleted(entry)

    ## Return the present text value, or `fallback` when the register holds a tombstone.
    value_or : Entry, Str -> Str
    value_or = |entry, fallback| match entry.content {
        Present(text) => text
        Deleted => fallback
    }

    ## True when entry `a` carries a strictly newer logical-clock stamp than `b`.
    dominates : Entry, Entry -> Bool
    dominates = |a, b| match LogicalClock.compare(a.stamp, b.stamp) {
        Later => Bool.True
        Earlier => Bool.False
        Same => Bool.False
    }

    ## True when both entries carry the exact same logical-clock stamp.
    same_stamp : Entry, Entry -> Bool
    same_stamp = |a, b| match LogicalClock.compare(a.stamp, b.stamp) {
        Same => Bool.True
        Earlier => Bool.False
        Later => Bool.False
    }

    ## Extract the logical-clock stamp carried by a register entry.
    stamp : Entry -> LogicalClock.Stamp
    stamp = |entry| entry.stamp

    ## Extract the writer identifier from a register entry's stamp.
    writer : Entry -> U64
    writer = |entry| entry.stamp.writer

    ## Extract the logical tick from a register entry's stamp.
    tick : Entry -> U64
    tick = |entry| entry.stamp.tick

    ## True when the entry is a deletion tombstone or holds an empty string.
    is_empty_text : Entry -> Bool
    is_empty_text = |entry| Register.text_bytes(entry) == 0

    ## True when `incoming` would strictly supersede `current` on merge.
    would_overwrite : Entry, Entry -> Bool
    would_overwrite = |current, incoming| Register.dominates(incoming, current)

    ## True when two entries share the exact same stamp with divergent content.
    conflicts_with : Entry, Entry -> Bool
    conflicts_with = |a, b| Register.same_stamp(a, b) and a.content != b.content

    ## True when this register entry holds a deletion tombstone.
    is_deleted : Entry -> Bool
    is_deleted = |entry| match entry.content {
        Deleted => Bool.True
        Present(_) => Bool.False
    }

    ## True when this register entry holds a present text value.
    is_present : Entry -> Bool
    is_present = |entry| match entry.content {
        Present(_) => Bool.True
        Deleted => Bool.False
    }

    ## Return the present text value or `fallback` when the entry is deleted.
    text_or : Entry, Str -> Str
    text_or = |entry, fallback| match entry.content {
        Present(value) => value
        Deleted => fallback
    }

    ## UTF-8 byte length of the entry's text content, or 0 for a tombstone.
    text_bytes : Entry -> U64
    text_bytes = |entry| match entry.content {
        Present(value) => Str.count_utf8_bytes(value)
        Deleted => 0
    }
}

stamp_key = |stamp| Str.concat(Str.concat(stamp.tick.to_str(), ":"), stamp.writer.to_str())

merge_at = |current, changes, index| match List.get(changes, index) {
    Err(_) => Ok(current)
    Ok(change) => match Register.merge(current, change) {
        Err(problem) => Err(problem)
        Ok(next) => merge_at(next, changes, index + 1)
    }
}

expect {
    s1 = { tick: 1, writer: 1 }
    s2 = { tick: 2, writer: 1 }
    live = Register.present(s1, "hello")
    tomb = Register.deleted(s2)
    Register.max_batch_changes == 256
        and Register.is_present(live) == Bool.True
        and Register.is_deleted(live) == Bool.False
        and Register.text_bytes(live) == 5
        and Register.is_present(tomb) == Bool.False
        and Register.is_deleted(tomb) == Bool.True
        and Register.text_bytes(tomb) == 0
}

expect {
    s1 = { tick: 1, writer: 1 }
    s2 = { tick: 2, writer: 1 }
    a = Register.present(s1, "v1")
    b = Register.present(s2, "v2")
    conflict = Register.present(s1, "other")
    Register.merge(a, b) == Ok(b)
        and Register.merge(a, a) == Ok(a)
        and Register.merge(a, conflict) == Err(StampReused)
}

expect {
    s1 = { tick: 1, writer: 1 }
    s2 = { tick: 2, writer: 1 }
    s3 = { tick: 3, writer: 1 }
    base = Register.present(s1, "init")
    tomb = Register.deleted(s2)
    next = Register.present(s3, "ok")
    Register.merge_checked_with_limits(base, [tomb, next], { changes: 4, text_bytes: 2 }) == Ok(next)
        and Register.merge_checked_with_limits(base, [next], { changes: 4, text_bytes: 1 }) == Err(TextBudgetExceeded)
        and Register.merge_checked_with_limits(base, [tomb, next], { changes: 1, text_bytes: 10 }) == Err(TooManyChanges)
}
