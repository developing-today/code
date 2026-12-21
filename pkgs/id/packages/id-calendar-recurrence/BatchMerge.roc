import Journal
import Merge

## Bounded, side-effect-free three-way reconciliation of calendar event
## snapshots. Inputs are trusted Journal events, at most 128 per snapshot.
## Outputs use lexical UTF-8 ID order; no Unicode normalization is implied.
BatchMerge := {}.{
    EventConflict := { id : Str, reason : Merge.Conflict }.{}
    Failure := [OverLimit, DuplicateId(Str), Conflicts(List(EventConflict))].{}

    reconcile : List(Journal.Event), List(Journal.Event), List(Journal.Event) -> Try(List(Journal.Event), Failure)
    reconcile = |base, left, right| {
        if List.len(base) > 128 or List.len(left) > 128 or List.len(right) > 128 {
            Err(Failure.OverLimit)
        } else {
            streams = { base: ordered(base), left: ordered(left), right: ordered(right) }
            repeated = minimum(duplicate(streams.base, 0), minimum(duplicate(streams.left, 0), duplicate(streams.right, 0)))
            match repeated {
                Ok(item) => Err(Failure.DuplicateId(item.event.id))
                Err(_) => merge_streams(streams, { base: 0, left: 0, right: 0 }, [], [])
            }
        }
    }
}

Keyed : { event : Journal.Event, bytes : List(U8) }
Streams : { base : List(Keyed), left : List(Keyed), right : List(Keyed) }
Positions : { base : U64, left : U64, right : U64 }
Advance : { next : U64, snapshot : Merge.Snapshot }

ordered : List(Journal.Event) -> List(Keyed)
ordered = |events| List.sort_with(
    List.map(events, |event| { event, bytes: Str.to_utf8(event.id) }),
    |first, second| lexical(first.bytes, second.bytes, 0),
)

lexical : List(U8), List(U8), U64 -> [Before, Same, After]
lexical = |first, second, index| match List.get(first, index) {
    Err(_) => match List.get(second, index) {
        Err(_) => Same
        Ok(_) => Before
    }
    Ok(a) => match List.get(second, index) {
        Err(_) => After
        Ok(b) =>
            if a < b { Before } else if a > b { After } else { lexical(first, second, index + 1) }
    }
}

at : List(Keyed), U64 -> Try(Keyed, {})
at = |items, index| match List.get(items, index) {
    Err(_) => Err({})
    Ok(item) => Ok(item)
}

duplicate : List(Keyed), U64 -> Try(Keyed, {})
duplicate = |items, index| match at(items, index) {
    Err(_) => Err({})
    Ok(first) => match at(items, index + 1) {
        Err(_) => Err({})
        Ok(second) =>
            if first.event.id == second.event.id { Ok(first) } else { duplicate(items, index + 1) }
    }
}

minimum : Try(Keyed, {}), Try(Keyed, {}) -> Try(Keyed, {})
minimum = |first, second| match first {
    Err(_) => second
    Ok(a) => match second {
        Err(_) => first
        Ok(b) => match lexical(a.bytes, b.bytes, 0) {
            After => second
            _ => first
        }
    }
}

advance : Try(Keyed, {}), U64, Str -> Advance
advance = |head, index, id| match head {
    Err(_) => { next: index, snapshot: Merge.Snapshot.Missing }
    Ok(item) =>
        if item.event.id == id {
            { next: index + 1, snapshot: Merge.Snapshot.Present(item.event) }
        } else {
            { next: index, snapshot: Merge.Snapshot.Missing }
        }
}

merge_streams : Streams, Positions, List(Journal.Event), List(BatchMerge.EventConflict) -> Try(List(Journal.Event), BatchMerge.Failure)
merge_streams = |streams, offsets, events, conflicts| {
    base_head = at(streams.base, offsets.base)
    left_head = at(streams.left, offsets.left)
    right_head = at(streams.right, offsets.right)
    match minimum(base_head, minimum(left_head, right_head)) {
        Err(_) =>
            if List.is_empty(conflicts) { Ok(events) } else { Err(BatchMerge.Failure.Conflicts(conflicts)) }
        Ok(earliest) => {
            id = earliest.event.id
            base = advance(base_head, offsets.base, id)
            left = advance(left_head, offsets.left, id)
            right = advance(right_head, offsets.right, id)
            next = { base: base.next, left: left.next, right: right.next }
            match Merge.reconcile(base.snapshot, left.snapshot, right.snapshot) {
                Ok(Merge.Snapshot.Missing) => merge_streams(streams, next, events, conflicts)
                Ok(Merge.Snapshot.Present(event)) => merge_streams(streams, next, List.append(events, event), conflicts)
                Err(reason) => merge_streams(streams, next, events, List.append(conflicts, { id, reason }))
            }
        }
    }
}

fixture : Str, Str, U64 -> Journal.Event
fixture = |id, title, day| {
    id, title, schedule: Journal.Schedule.OneOff({ year: 2026, month: 12, day }),
}

shared : List(Journal.Event)
shared = [fixture("z", "Deleted", 1), fixture("a", "Original", 2)]

first_branch : List(Journal.Event)
first_branch = [fixture("é", "Left addition", 3), fixture("a", "Renamed", 2)]

second_branch : List(Journal.Event)
second_branch = [fixture("z", "Deleted", 1), fixture("aa", "Right addition", 4), fixture("a", "Original", 5)]

merged_ok : Try(List(Journal.Event), BatchMerge.Failure) -> Bool
merged_ok = |result| match result {
    Err(_) => Bool.False
    Ok(events) =>
        List.map(events, |event| event.id) == ["a", "aa", "é"] and
        List.map(events, |event| event.title) == ["Renamed", "Right addition", "Left addition"] and
        List.map(events, |event| match event.schedule {
            Journal.Schedule.OneOff(date) => date.day
            _ => 0
        }) == [5, 4, 3]
}

expect merged_ok(BatchMerge.reconcile(shared, first_branch, second_branch)) and
    merged_ok(BatchMerge.reconcile(shared, second_branch, first_branch))

conflict_base : List(Journal.Event)
conflict_base = [fixture("z", "Original z", 1), fixture("a", "Original a", 1)]

conflict_left : List(Journal.Event)
conflict_left = [fixture("z", "Left z", 1), fixture("a", "Left a", 1), fixture("m", "Left creation", 1), fixture("b", "Can merge", 1)]

conflict_right : List(Journal.Event)
conflict_right = [fixture("m", "Right creation", 1), fixture("a", "Right a", 1)]

conflict_code : Merge.Conflict -> U64
conflict_code = |reason| match reason {
    Merge.Conflict.TitleConflict => 1
    Merge.Conflict.CompetingCreation => 2
    Merge.Conflict.DeleteVsEdit => 3
    _ => 0
}

conflicts_match : Try(List(Journal.Event), BatchMerge.Failure) -> Bool
conflicts_match = |result| match result {
    Err(BatchMerge.Failure.Conflicts(items)) =>
        List.map(items, |item| item.id) == ["a", "m", "z"] and
        List.map(items, |item| conflict_code(item.reason)) == [1, 2, 3]
    _ => Bool.False
}

expect conflicts_match(BatchMerge.reconcile(conflict_base, conflict_left, conflict_right)) and
    conflicts_match(BatchMerge.reconcile(conflict_base, conflict_right, conflict_left))

duplicate_is : Try(List(Journal.Event), BatchMerge.Failure), Str -> Bool
duplicate_is = |result, expected| match result {
    Err(BatchMerge.Failure.DuplicateId(id)) => id == expected
    _ => Bool.False
}

expect duplicate_is(BatchMerge.reconcile([fixture("a", "Twice", 1), fixture("a", "Twice", 1)], [], []), "a")
expect {
    z = [fixture("z", "First", 1), fixture("a", "Intervening", 1), fixture("z", "Second", 1)]
    m = [fixture("m", "First", 1), fixture("m", "Second", 1)]
    duplicate_is(BatchMerge.reconcile([], z, m), "m") and duplicate_is(BatchMerge.reconcile([], m, z), "m")
}
expect match BatchMerge.reconcile([], List.repeat(fixture("x", "Too many", 1), 129), []) {
    Err(BatchMerge.Failure.OverLimit) => Bool.True
    _ => Bool.False
}
expect match BatchMerge.reconcile([], [], []) {
    Err(_) => Bool.False
    Ok(events) => List.is_empty(events)
}
