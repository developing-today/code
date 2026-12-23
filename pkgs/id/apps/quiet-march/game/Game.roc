# Quiet March's bounded, deterministic simultaneous-plan rules.
# Each side submits two destinations before resolution. Cell 3 is the bridge.

Plan : { moves : List(U64), bid : U64 }
Resolution : { valid : Bool, first_moves : List(U64), second_moves : List(U64), bridge : Str }

Game := {}.{
    State : Resolution

    program : {
        init : U64 -> Resolution,
        update : Resolution, U64, Str -> Resolution,
        view : Resolution -> Str,
        layout : Resolution, U64, U64 -> Str,
        records : Resolution -> Str,
        wants : Resolution -> Str,
        snapshot : Resolution -> Str,
        restore : Str -> Resolution,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

empty : Resolution
empty = { valid: False, first_moves: [], second_moves: [], bridge: "" }

valid_plan : Plan -> Bool
valid_plan = |plan| List.len(plan.moves) == 2 and List.all(plan.moves, |cell| cell < 7)

# Resolve both immutable plans together. Only contention at the central bridge
# is adjudicated by bids; a tie deliberately leaves it unoccupied.
resolve : Plan, Plan -> Resolution
resolve = |first, second|
    if !valid_plan(first) or !valid_plan(second) {
        empty
    } else {
        first_bridge = List.any(first.moves, |cell| cell == 3)
        second_bridge = List.any(second.moves, |cell| cell == 3)
        bridge = if first_bridge and second_bridge {
            if first.bid > second.bid { "A" }
            else if second.bid > first.bid { "B" }
            else { "" }
        } else if first_bridge { "A" }
        else if second_bridge { "B" }
        else { "" }
        { valid: True, first_moves: first.moves, second_moves: second.moves, bridge: bridge }
    }

init : U64 -> Resolution
init = |_seed| empty

update : Resolution, U64, Str -> Resolution
update = |state, _player, _event| state

view : Resolution -> Str
view = |state| if state.valid { "Quiet March bridge=${state.bridge}" } else { "Quiet March: submit two moves per caravan" }

layout : Resolution, U64, U64 -> Str
layout = |state, _width, _height| view(state)

records : Resolution -> Str
records = |_state| ""

wants : Resolution -> Str
wants = |_state| ""

snapshot : Resolution -> Str
snapshot = |_state| ""

restore : Str -> Resolution
restore = |_snapshot| empty

# Independent decision table: expected bridge results are literal outcomes,
# not computed by duplicating resolve's bid comparison.
bridge_cases : List({ first : Plan, second : Plan, expected : Str })
bridge_cases = [
    { first: { moves: [2, 3], bid: 4 }, second: { moves: [3, 4], bid: 4 }, expected: "" },
    { first: { moves: [2, 3], bid: 5 }, second: { moves: [3, 4], bid: 2 }, expected: "A" },
    { first: { moves: [2, 3], bid: 1 }, second: { moves: [3, 4], bid: 6 }, expected: "B" },
    { first: { moves: [1, 2], bid: 0 }, second: { moves: [3, 4], bid: 99 }, expected: "B" },
]

expect List.all(bridge_cases, |case| resolve(case.first, case.second).bridge == case.expected)
expect {
    a = { moves: [2, 3], bid: 4 }
    b = { moves: [3, 4], bid: 4 }
    once = resolve(a, b)
    twice = resolve(a, b)
    once == twice and once.bridge == "" and once.first_moves == [2, 3] and once.second_moves == [3, 4]
}
expect !resolve({ moves: [2], bid: 4 }, { moves: [3, 4], bid: 4 }).valid
expect !resolve({ moves: [2, 7], bid: 4 }, { moves: [3, 4], bid: 4 }).valid
expect !resolve({ moves: [2, 3], bid: 4 }, { moves: [3, 4, 5], bid: 4 }).valid
