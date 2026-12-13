import sync.LogicalClock
import sync.Register
import sync.Cursor
import sync.Outbox
import sync.Reconcile

Consumer := {}.{}

ceiling : U64
ceiling = 18446744073709551615

## Oracle: each receive increments the larger tick, retaining the local writer.
ticks : List(U64)
ticks = [0, 1, 2, 15, 255, 256, 65535, ceiling - 1, ceiling]

clock_pair : U64, U64 -> Bool
clock_pair = |a, b| {
    left : LogicalClock.Stamp
    left = { tick: a, writer: 1 }
    right : LogicalClock.Stamp
    right = { tick: b, writer: 2 }
    match LogicalClock.receive(left, right) {
        Err(Exhausted) => a == ceiling or b == ceiling
        Ok(next) => next.writer == 1 and next.tick > a and next.tick > b and
            (next.tick - 1 == a or next.tick - 1 == b)
    }
}

expect List.all(ticks, |a| List.all(ticks, |b| clock_pair(a, b)))
expect match LogicalClock.advance({ tick: ceiling, writer: 0 }) {
    Err(Exhausted) => Bool.True
    _ => Bool.False
}

## Oracle: maximum stamp wins in all permutations, duplicates and groupings.
versions : List(Register.Entry)
versions = [
    { stamp: { tick: 1, writer: 5 }, content: Present("a") },
    { stamp: { tick: 2, writer: 1 }, content: Present("") },
    { stamp: { tick: 2, writer: 2 }, content: Deleted },
    { stamp: { tick: 3, writer: 1 }, content: Present("b") },
]

same_entry : Register.Entry, Register.Entry -> Bool
same_entry = |a, b| a.stamp.tick == b.stamp.tick and a.stamp.writer == b.stamp.writer and a.content == b.content

check_merge : Register.Entry, Register.Entry, Register.Entry -> Bool
check_merge = |a, b, c| match (Register.merge_all(a, [b, c, c]), Register.merge(c, b)) {
    (Ok(left), Ok(pair)) => match Register.merge(pair, a) {
        Ok(right) => same_entry(left, right) and
            LogicalClock.compare(left.stamp, a.stamp) != Earlier and
            LogicalClock.compare(left.stamp, b.stamp) != Earlier and
            LogicalClock.compare(left.stamp, c.stamp) != Earlier
        _ => Bool.False
    }
    _ => Bool.False
}

expect List.all(versions, |a| List.all(versions, |b| List.all(versions, |c| check_merge(a, b, c))))
expect match Register.merge(
    { stamp: { tick: 4, writer: 2 }, content: Deleted },
    { stamp: { tick: 4, writer: 1 }, content: Present("old") },
) {
    Ok(winner) => winner.content == Deleted
    _ => Bool.False
}
expect match Register.merge(
    { stamp: { tick: 1, writer: 5 }, content: Deleted },
    { stamp: { tick: 1, writer: 5 }, content: Present("") },
) {
    Err(StampReused) => Bool.True
    _ => Bool.False
}

## Oracle: contiguous consumption advances exactly once and never skips a gap.
cursor_pair : U64, U64 -> Bool
cursor_pair = |current, incoming| match Cursor.inspect(current, incoming) {
    InvalidSequence => incoming == 0
    Duplicate => incoming > 0 and incoming <= current
    Apply(next) => next == incoming and next > 0 and next - 1 == current
    Gap(needed) => needed > 0 and needed - 1 == current and needed < incoming
}

expect List.all(ticks, |a| List.all(ticks, |b| cursor_pair(a, b)))
expect Cursor.resume(2, 3, 7) == Snapshot and Cursor.resume(3, 3, 7) == ReplayFrom(4)
expect Cursor.resume(ceiling, ceiling, ceiling) == CaughtUp
expect Cursor.resume(9, 2, 8) == PeerBehind and Cursor.resume(0, 2, 1) == InvalidBounds

## Oracle: a cumulative ack removes exactly the prefix, preserving IDs on retries.
queued : Outbox.Queue(Str)
queued = { through: 10, pending: ["a", "b"], capacity: 3 }

expect match Outbox.enqueue(queued, "c") {
    Ok(full) => match (Outbox.replay(full, 2), Outbox.acknowledge(full, 11), Outbox.enqueue(full, "d")) {
        (Ok(batch), Ok(partial), Err(Full)) => match Outbox.acknowledge(partial, 10) {
            Ok(again) => match Outbox.replay(again, 9) {
                Ok(retry) => batch.first == 11 and batch.items == ["a", "b"] and
                    retry.first == 12 and retry.items == ["b", "c"] and queued.pending == ["a", "b"]
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}
expect match (Outbox.acknowledge(queued, 13), Outbox.replay(queued, 0)) {
    (Err(BeyondTail), Err(ZeroLimit)) => Bool.True
    _ => Bool.False
}
expect match Outbox.restore(ceiling - 1, ["last"], 2) {
    Ok(queue) => match (Outbox.enqueue(queue, "next"), Outbox.acknowledge(queue, ceiling)) {
        (Err(Exhausted), Ok(done)) => match Outbox.replay(done, 1) {
            Err(Empty) => done.through == ceiling
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}
expect match Outbox.restore(ceiling, [1], 1) {
    Err(Exhausted) => Bool.True
    _ => Bool.False
}

## Oracle: no divergence is silently overwritten, even during conflict resolution.
expect match Reconcile.field("a", "mine", "theirs") {
    Err(conflict) => match (Reconcile.resolve(conflict, "both", "theirs"), Reconcile.resolve(conflict, "both", "new")) {
        (Ok("both"), Err(next)) => next.local == "both" and next.base == "theirs" and next.remote == "new"
        _ => Bool.False
    }
    _ => Bool.False
}
expect match (Reconcile.field("a", "a", ""), Reconcile.field("a", "b", "a"), Reconcile.field("a", "b", "b")) {
    (Ok(""), Ok("b"), Ok("b")) => Bool.True
    _ => Bool.False
}
