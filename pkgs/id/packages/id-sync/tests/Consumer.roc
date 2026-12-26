import sync.LogicalClock
import sync.Register
import sync.Cursor
import sync.Outbox
import sync.Reconcile
import sync.OrderedLog
import sync.Watermark
import sync.Snapshot
import sync.VectorClock
import sync.ConflictPolicy
import sync.DeltaBatch
import sync.Tombstone
import sync.LeaseClock
import sync.Backpressure
import sync.RetryWindow
import sync.BatchCursor
import sync.CheckpointWindow
import sync.CompactionPlan
import sync.QuorumVote
import sync.EpochFence
import sync.SequenceGap
import sync.ReplicaLag
import sync.AckTracker
import sync.ChunkProgress
import sync.DeliveryWindow
import sync.CausalWindow
import sync.CreditFlow
import sync.FrontierClock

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

## Oracle: replay an unsorted series of inserts, refusing identities we have
## already seen. This small model deliberately uses no sets or library sort.
Event : { id : Str, at : U64, rank : U64 }

event_key : Event -> Str
event_key = |e| e.id

earlier : Event, Event -> Bool
earlier = |a, b| if a.at == b.at { a.rank < b.rank } else { a.at < b.at }

reference_add : List(Event), Event -> List(Event)
reference_add = |log, event| {
    if List.any(log, |e| e.id == event.id) { log }
    else {
        prefix = List.keep_if(log, |e| earlier(e, event))
        List.concat(List.append(prefix, event), List.drop_first(log, List.len(prefix)))
    }
}

histories : List(List(Event))
histories = {
    a = { id: "one", at: 4.U64, rank: 1.U64 }
    b = { id: "two", at: 4.U64, rank: 2.U64 }
    c = { id: "three", at: 1.U64, rank: 3.U64 }
    changed = { ..a, at: 0 }
    [[], [a], [b], [c], [b, a], [a, c], [c, b], [a, b, a], [b, c, a], [a, changed], [changed, c, b, a]]
}

expect List.all(histories, |left| List.all(histories, |right| {
    local = OrderedLog.normalize(left, event_key, earlier)
    remote = OrderedLog.normalize(right, event_key, earlier)
    expected = List.fold(List.concat(left, right), [], reference_add)
    merged = OrderedLog.merge(local, remote, event_key, earlier)
    merged == expected
    and OrderedLog.merge_all([left, right], event_key, earlier) == expected
    and OrderedLog.merge(merged, remote, event_key, earlier) == expected
}))

## Oracle: each of the alternating streams supplies exactly one parity.
## Verify every position, the tail, and duplicate suppression on replay.
expect {
    offsets = List.map_with_index(List.repeat(0.U64, 4096), |_zero, i| i)
    evens = List.map(offsets, |i| i * 2)
    odds = List.map(offsets, |i| i * 2 + 1)
    all = OrderedLog.merge(evens, odds, U64.to_str, |a, b| a < b)
    all == List.map_with_index(List.repeat(0.U64, 8192), |_zero, i| i)
    and OrderedLog.merge(all, odds, U64.to_str, |a, b| a < b) == all
}

## Maximum by writer is independent of delivery order or missing numbers.
expect {
    batch = [{ name: "a", id: 9.U64 }, { name: "b", id: 4 }, { name: "a", id: 2 }, { name: "b", id: 7 }]
    maxima = OrderedLog.high_water(batch, |item| item.name, |item| item.id)
    (match Dict.get(maxima, "a") { Ok(got__) => got__ == 9, _ => Bool.False }) and (match Dict.get(maxima, "b") { Ok(got__) => got__ == 7, _ => Bool.False })
    and (match Dict.get(maxima, "absent") { Err(KeyNotFound) => Bool.True, _ => Bool.False })
}

expect Cursor.contiguous_through(0, [4, 0, 2, 1, 2]) == 2
expect Cursor.contiguous_through(7, [10, 8, 9, 8, 12, 6]) == 10
expect Cursor.contiguous_through(7, [6, 7, 9]) == 7
expect Cursor.contiguous_through(30, []) == 30
expect Cursor.contiguous_through(18446744073709551614, [18446744073709551615, 0]) == 18446744073709551615
expect Cursor.contiguous_through(18446744073709551615, [0, 1]) == 18446744073709551615

expect Cursor.replay_window(3, 3, 9, 2) == Replay({ first: 4, last: 5 })
expect Cursor.replay_window(5, 3, 9, 20) == Replay({ first: 6, last: 9 })
expect Cursor.replay_window(18446744073709551614, 3, 18446744073709551615, 18446744073709551615) ==
    Replay({ first: 18446744073709551615, last: 18446744073709551615 })
expect Cursor.replay_window(3, 3, 9, 0) == EmptyBudget
expect Cursor.replay_window(3, 4, 9, 0) == Snapshot
expect Cursor.replay_window(9, 3, 9, 0) == CaughtUp
expect Cursor.replay_window(10, 3, 9, 0) == PeerBehind
expect Cursor.replay_window(3, 10, 9, 0) == InvalidBounds

expect Cursor.contiguous_in_window(4, 7, [9, 7, 5, 8, 5, 6, 3]) == 7
expect Cursor.contiguous_in_window(4, 7, [9, 5, 7, 5, 8]) == 5
expect Cursor.contiguous_in_window(4, 3, [3, 4, 5]) == 4
expect Cursor.contiguous_in_window(4, 4, [5, 6]) == 4
expect Cursor.contiguous_in_window(18446744073709551614, 18446744073709551615,
    [0, 18446744073709551615]) == 18446744073709551615

## Model a stopped receiver keeping only the verified contiguous cursor.
expect match Cursor.replay_window(4, 1, 12, 3) {
    Replay(first) => {
        before_restart = Cursor.contiguous_in_window(4, first.last, [7, 5, 9, 9, 4])
        match Cursor.replay_window(before_restart, 1, 12, 3) {
            Replay(retry) => {
                after_retry = Cursor.contiguous_in_window(before_restart, retry.last, [9, 7, 6, 8, 7, 5])
                first == { first: 5, last: 7 } and before_restart == 5 and
                    retry == { first: 6, last: 8 } and after_retry == 8 and
                    Cursor.replay_window(after_retry, 1, 12, 9) == Replay({ first: 9, last: 12 })
            }
            _ => Bool.False
        }
    }
    _ => Bool.False
}

expect {
    confirmation_queue = Outbox.restore(10, ["one", "two", "unsent"], 3) ?? crash "valid queue"
    first_send = Outbox.replay(confirmation_queue, 2) ?? crash "two rows"
    sent_through = first_send.first + List.len(first_send.items) - 1
    match (Outbox.acknowledge_sent(confirmation_queue, sent_through, 13), Outbox.acknowledge_sent(confirmation_queue, sent_through, 12)) {
        (Err(BeyondSent), Ok(rest)) => match Outbox.replay(rest, 3) {
            Ok(retry) => confirmation_queue.through == 10 and retry.first == 13 and retry.items == ["unsent"]
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    confirmation_queue = Outbox.restore(10, ["pending"], 1) ?? crash "valid queue"
    match (Outbox.acknowledge_sent(confirmation_queue, 9, 10), Outbox.acknowledge_sent(confirmation_queue, 13, 13)) {
        (Ok(unchanged), Err(BeyondTail)) => unchanged.through == 10 and unchanged.pending == ["pending"]
        _ => Bool.False
    }
}

expect {
    local_batch : LogicalClock.Stamp
    local_batch = { tick: 18446744073709551613, writer: 91 }
    match (LogicalClock.reserve(local_batch, 2), LogicalClock.reserve(local_batch, 3)) {
        (Ok(batch), Err(Exhausted)) =>
            batch.first.tick == 18446744073709551614 and batch.last.tick == 18446744073709551615 and
                batch.first.writer == 91 and batch.last.writer == 91
        _ => Bool.False
    }
}

expect {
    batch_clock : LogicalClock.Stamp
    batch_clock = { tick: 5, writer: 6 }
    match (LogicalClock.reserve(batch_clock, 0), LogicalClock.reserve(batch_clock, 1), LogicalClock.advance(batch_clock)) {
        (Err(EmptyBatch), Ok(batch), Ok(single)) =>
            batch.first.tick == single.tick and batch.last.tick == single.tick and batch.last.writer == single.writer
        _ => Bool.False
    }
}

expect {
    winning : Register.Entry
    winning = { stamp: { tick: 10, writer: 1 }, content: Present("newer") }
    stale_write : Register.Entry
    stale_write = { stamp: { tick: 2, writer: 1 }, content: Present("old") }
    stale_delete : Register.Entry
    stale_delete = { stamp: stale_write.stamp, content: Deleted }
    match (Register.merge_checked(winning, [stale_write, stale_delete], 2),
        Register.merge_checked(winning, [stale_write, stale_write], 2),
        Register.merge_checked(winning, [stale_write, stale_delete], 1)) {
        (Err(StampReused), Ok(repeated), Err(TooManyChanges)) =>
            repeated.stamp.tick == 10 and repeated.content == Present("newer")
        _ => Bool.False
    }
}

expect {
    page_queue = Outbox.restore(10, ["a", "b", "c", "d"], 4) ?? crash "valid queued rows"
    first_page = Outbox.replay_after(page_queue, 10, 2) ?? crash "first page"
    second_page = Outbox.replay_after(page_queue, 12, 1) ?? crash "second page"
    original = Outbox.replay(page_queue, 8) ?? crash "all rows remain"
    first_page.first == 11 and first_page.items == ["a", "b"]
        and second_page.first == 13 and second_page.items == ["c"]
        and original.first == 11 and original.items == ["a", "b", "c", "d"]
}
expect {
    page_queue = Outbox.restore(10, ["a", "b"], 2) ?? crash "valid queued rows"
    match (Outbox.replay_after(page_queue, 8, 5), Outbox.replay_after(page_queue, 12, 1), Outbox.replay_after(page_queue, 13, 1), Outbox.replay_after(page_queue, 10, 0)) {
        (Ok(batch), Err(Empty), Err(BeyondTail), Err(ZeroLimit)) => batch.first == 11 and batch.items == ["a", "b"]
        _ => Bool.False
    }
}
expect {
    page_queue = Outbox.restore(18446744073709551613, ["penultimate", "last"], 2) ?? crash "terminal queue"
    match (Outbox.replay_after(page_queue, 18446744073709551614, 2), Outbox.replay_after(page_queue, 18446744073709551615, 2)) {
        (Ok(batch), Err(Empty)) => batch.first == 18446744073709551615 and batch.items == ["last"]
        _ => Bool.False
    }
}

expect {
    current : Register.Entry
    current = { stamp: { tick: 2, writer: 3 }, content: Present("locally held") }
    edit : Register.Entry
    edit = { stamp: { tick: 3, writer: 3 }, content: Present("é") }
    tombstone : Register.Entry
    tombstone = { stamp: { tick: 4, writer: 3 }, content: Deleted }
    match (Register.merge_checked_with_limits(current, [edit, edit, tombstone], { changes: 3, text_bytes: 4 }),
        Register.merge_checked_with_limits(current, [edit, edit, tombstone], { changes: 3, text_bytes: 3 }),
        Register.merge_checked_with_limits(current, [tombstone], { changes: 1, text_bytes: 0 })) {
        (Ok(winning), Err(TextBudgetExceeded), Ok(deleted)) =>
            winning.content == Deleted and deleted.stamp.tick == 4
        _ => Bool.False
    }
}

expect {
    current : Register.Entry
    current = { stamp: { tick: 9, writer: 3 }, content: Present("locally held") }
    stale_write : Register.Entry
    stale_write = { stamp: { tick: 3, writer: 3 }, content: Present("old") }
    stale_delete : Register.Entry
    stale_delete = { stamp: stale_write.stamp, content: Deleted }
    match (Register.merge_checked_with_limits(current, [stale_write, stale_delete], { changes: 2, text_bytes: 3 }),
        Register.merge_checked_with_limits(current, [stale_write, stale_delete], { changes: 1, text_bytes: 0 })) {
        (Err(StampReused), Err(TooManyChanges)) => Bool.True
        _ => Bool.False
    }
}

replay_page_matches_model : Outbox.Queue(Str), U64, U64 -> Bool
replay_page_matches_model = |queue, cursor, limit| {
    numbered = [(21.U64, "first"), (22.U64, "second"), (23.U64, "third")]
    wanted = List.take_first(List.keep_if(numbered, |(id, _)| id > cursor), limit)
    match Outbox.replay_after(queue, cursor, limit) {
        Ok(page) => match List.first(wanted) {
            Ok((first_id, _)) => page.first == first_id and page.items == List.map(wanted, |(_, payload)| payload)
            Err(_) => Bool.False
        }
        Err(ZeroLimit) => limit == 0
        Err(Empty) => limit > 0 and cursor == 23
        Err(BeyondTail) => limit > 0 and cursor > 23
        Err(Exhausted) => Bool.False
    }
}

expect {
    fixture_queue = Outbox.restore(20, ["first", "second", "third"], 3) ?? crash "valid fixture"
    List.all([0, 19, 20, 21, 22, 23, 24, 18446744073709551615], |cursor|
        List.all([0, 1, 2, 3, 20], |limit| replay_page_matches_model(fixture_queue, cursor, limit)))
}

# Model edits as a set of distinct values different from the saved base.
reconcile_matches_value_set = |base, left, right, actual| {
    edits = List.fold([left, right], Set.empty(), |seen, text|
        if text == base { seen } else { Set.insert(seen, text) })
    match actual {
        Ok(text) => if Set.len(edits) == 0 { text == base }
            else { Set.len(edits) == 1 and Set.contains(edits, text) }
        Err(conflict) => Set.len(edits) == 2 and
            conflict.base == base and conflict.local == left and conflict.remote == right
    }
}

reconcile_values = ["", "draft", "café", "世界"]

expect List.all(reconcile_values, |base| List.all(reconcile_values, |left| List.all(reconcile_values, |right|
    reconcile_matches_value_set(base, left, right, Reconcile.field(base, left, right))
)))

expect {
    conflict = { base: "", local: "draft", remote: "café" }
    List.all(reconcile_values, |chosen| List.all(reconcile_values, |latest|
        reconcile_matches_value_set(conflict.remote, chosen, latest, Reconcile.resolve(conflict, chosen, latest))
    ))
}

## Oracle: zero, is_before, is_after, and max agree with compare's total order.
expect {
    z = LogicalClock.zero(7)
    a : LogicalClock.Stamp
    a = { tick: 4, writer: 1 }
    b : LogicalClock.Stamp
    b = { tick: 4, writer: 2 }
    c : LogicalClock.Stamp
    c = { tick: 5, writer: 0 }
    # Stamps are nominal, so compare their fields.
    same = |x, y| x.tick == y.tick and x.writer == y.writer
    z.tick == 0 and z.writer == 7 and
        LogicalClock.is_before(z, a) and
        LogicalClock.is_before(a, b) and
        LogicalClock.is_before(b, c) and
        LogicalClock.is_after(b, a) and
        !LogicalClock.is_before(a, a) and
        !LogicalClock.is_after(a, a) and
        same(LogicalClock.max(a, b), b) and
        same(LogicalClock.max(b, a), b) and
        same(LogicalClock.max(b, c), c) and
        same(LogicalClock.max(c, c), c)
}

## Watermark: a lagging replica's floor is the cluster's checkpoint, and the
## applied sequence never moves backward.
expect {
    lagging = Watermark.advance(Watermark.observe_target(Watermark.init(0), 40), 10)
    current = Watermark.advance(Watermark.observe_target(Watermark.init(0), 40), 40)
    Watermark.cluster_floor([lagging, current]) == Ok(10)
        and Watermark.is_caught_up(current)
        and Watermark.lag(Watermark.advance(lagging, 5)) == 30
}

## Snapshot refuses an empty history; an empty vector clock knows no nodes.
expect Snapshot.latest([]) == Err(NoSnapshots) and Snapshot.policy(0, 1000, 2) == Err(InvalidPolicy)
expect VectorClock.tick_of(VectorClock.empty, 1) == 0 and VectorClock.node_count(VectorClock.empty) == 0

## ConflictPolicy, DeltaBatch, Tombstone: one public behaviour each, through the package.
expect ConflictPolicy.resolve(PreferLocal, { revision: 1, updated_at_ms: 100, node_rank: 1 }, { revision: 9, updated_at_ms: 900, node_rank: 9 }) == KeepLocal
expect DeltaBatch.empty(0, 1024) == Err(InvalidLimit)
expect Tombstone.new("", 1000, 1) == Err(EmptyKey)

## LeaseClock: one public behaviour each, through the package.
expect LeaseClock.init(0, 1000, 0) == Err(InvalidTtl)

## Backpressure, RetryWindow: one public behaviour each, through the package.
expect Backpressure.init(0, 80, 100) == Err(InvalidWatermarks)
expect RetryWindow.init(0, 10_000, 3) == Err(InvalidConfig)

## BatchCursor, CheckpointWindow: one public behaviour each, through the package.
expect BatchCursor.init(100, 0) == Err(InvalidConfig)
expect CheckpointWindow.init(0) == Err(InvalidMaxLag)

expect CompactionPlan.init(10, 10_001) == Err(InvalidPolicy)

expect QuorumVote.init(3, 4) == Err(InvalidQuorum)

expect EpochFence.accept(EpochFence.init(5), 4) == Err(StaleEpoch)

expect SequenceGap.gap_size(SequenceGap.init(10), 13) == 3

expect ReplicaLag.lag_of(100, 105) == 0

## AckTracker: one public behaviour each, through the package.
expect AckTracker.init(0) == Err(InvalidWindow)

## ChunkProgress: one public behaviour each, through the package.
expect ChunkProgress.init(1024, 0) == Err(InvalidChunkSize)

## DeliveryWindow: one public behaviour each, through the package.
expect DeliveryWindow.init(1, 0) == Err(InvalidWindowSize)

## CausalWindow, CreditFlow, FrontierClock: one public behaviour each, through the package.
expect CausalWindow.init(0, 0) == Err(InvalidWindow)
expect CreditFlow.init(0, 4) == Err(InvalidCap)
expect FrontierClock.init(5, 8, 6) == Err(InvalidFrontier)
