import sync.OrderedLog

ConvergenceModel := {}.{}

Event : { id : U64, tick : U64, value : U64 }

event : U64, U64 -> Event
event = |seed, id| { id, tick: (id * seed + 7) % 13, value: (id + 11 * seed) % 157 }

ids : U64 -> List(U64)
ids = |count| List.map_with_index(List.repeat(0.U64, count), |_, i| i)

key : Event -> Str
key = |e| U64.to_str(e.id)

before : Event, Event -> Bool
before = |a, b| if a.tick == b.tick { a.id < b.id } else { a.tick < b.tick }

## Reference replay visits each tick bucket and its fixed identity list in
## numeric order. No insertion, visited set, sort, or production comparator.
expected : U64, U64 -> List(Event)
expected = |seed, count| {
    originals = List.map(ids(count), |id| event(seed, id))
    List.fold(ids(13), [], |ordered, tick| {
        List.concat(ordered, List.keep_if(originals, |e| e.tick == tick))
    })
}

verify_small : U64 -> Bool
verify_small = |seed| {
    four = ids(4)
    sorted = expected(seed, 4)
    List.all(four, |a| List.all(four, |b| List.all(four, |c| List.all(four, |d| {
        if a == b or a == c or a == d or b == c or b == d or c == d { Bool.True }
        else {
            first = [event(seed, a), event(seed, b), event(seed, a)]
            second = [event(seed, c), event(seed, d), event(seed, b)]
            OrderedLog.merge_all([first, second], key, before) == sorted and
                OrderedLog.merge_all([second, first], key, before) == sorted
        }
    }))))
}

verify_large : U64, U64 -> Bool
verify_large = |seed, step| {
    count = 31.U64
    # Prime count and nonzero step give a reproducible permutation.
    shuffle = List.map(ids(count), |i| event(seed, (i * step + seed) % count))
    prefix = List.take_first(shuffle, 19)
    suffix = List.drop_first(shuffle, 12)
    sorted = expected(seed, count)
    left = OrderedLog.normalize(prefix, key, before)
    right = OrderedLog.normalize(suffix, key, before)
    OrderedLog.merge(left, right, key, before) == sorted and
        OrderedLog.merge(right, left, key, before) == sorted and
        OrderedLog.merge_all([suffix, prefix, suffix], key, before) == sorted
}

seeds : List(U64)
seeds = [1, 3, 5, 7, 11, 13, 29]

expect List.all(seeds, verify_small)
expect List.all(seeds, |seed| List.all([3.U64, 5.U64, 7.U64, 17.U64], |step| verify_large(seed, step)))

# If copies of an identity conflict, call order is an explicit policy:
# earlier histories win. The convergence corpus uses identical retransmits.
expect {
    one = event(3, 1)
    changed = { ..one, value: one.value + 1 }
    OrderedLog.merge_all([[one], [changed]], key, before) == [one] and
        OrderedLog.merge_all([[changed], [one]], key, before) == [changed]
}
