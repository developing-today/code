# Pebble Sow. Pools 0..2 run right along the bottom, 4..6 left
# along the top. Banks 3 and 7 belong to A and B respectively.
Landing : { pools : List(U64), last : U64 }
Model : {
    pools : List(U64),
    cursor : U64,
    side : Str,
    moves : List(U64),
    outcome : Str,
    note : Str,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

init : U64 -> Model
init = |_seed| {
    pools: [2, 2, 2, 0, 2, 2, 2, 0],
    cursor: 1,
    side: "A",
    moves: [],
    outcome: "in_progress",
    note: "Bank last for a bonus turn",
}

at : List(U64), U64 -> U64
at = |pools, i| match List.get(pools, i) {
    Ok(n) => n
    Err(_) => 0
}

put : List(U64), U64, U64 -> List(U64)
put = |pools, i, n| match List.set(pools, i, n) {
    Ok(next) => next
    Err(_) => pools
}

total : List(U64), U64 -> U64
total = |pools, i| at(pools, i) + at(pools, i + 1) + at(pools, i + 2)

# At most twelve pebbles. Even on a second lap we skip the rival bank.
sow : List(U64), U64, U64, U64 -> Landing
sow = |pools, i, left, skip|
    if left == 0 {
        { pools: pools, last: i }
    } else {
        step = (i + 1) % 8
        dst = if step == skip { (step + 1) % 8 } else { step }
        sow(put(pools, dst, at(pools, dst) + 1), dst, left - 1, skip)
    }

# A last pebble alone on your side may take the facing pool.
collect : Landing, U64 -> List(U64)
collect = |land, bank| {
    i = land.last
    own = if bank == 3 { i < 3 } else { i >= 4 and i < 7 }
    if !own {
        land.pools
    } else if at(land.pools, i) == 1 and at(land.pools, 6 - i) > 0 {
        pile = at(land.pools, bank) + 1 + at(land.pools, 6 - i)
        cleared = put(put(land.pools, i, 0), 6 - i, 0)
        put(cleared, bank, pile)
    } else {
        land.pools
    }
}

commit : Model, U64 -> Model
commit = |m, col|
    if col >= 3 or m.outcome != "in_progress" {
        m
    } else {
        a = m.side == "A"
        bank = if a { 3 } else { 7 }
        i = if a { col } else { 6 - col }
        count = at(m.pools, i)
        if count == 0 {
            m
        } else {
            land = sow(put(m.pools, i, 0), i, count, 10 - bank)
            caught = collect(land, bank)
            moves = List.append(m.moves, col)
            low = total(caught, 0)
            high = total(caught, 4)
            done = low == 0 or high == 0 or List.len(moves) >= 48
            pools = if done {
                [0, 0, 0, at(caught, 3) + low, 0, 0, 0, at(caught, 7) + high]
            } else {
                caught
            }
            outcome = if !done { "in_progress" }
                else if at(pools, 3) > at(pools, 7) { "A" }
                else if at(pools, 7) > at(pools, 3) { "B" }
                else { "draw" }
            side = if land.last == bank { m.side } else if a { "B" } else { "A" }
            note = if done { "Swept both rows / reset to replay" }
                else if land.last == bank { "${m.side} banked last! Sow again" }
                else if caught != land.pools { "${m.side} captured the facing pool" }
                else { "Bank last for a bonus turn" }
            { pools: pools, cursor: col, moves: moves, side: side, outcome: outcome, note: note }
        }
    }

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 { m }
    else if key == "reset" { init(0) }
    else if m.outcome != "in_progress" { m }
    else if key == "a" and m.cursor > 0 { { ..m, cursor: m.cursor - 1 } }
    else if key == "d" and m.cursor < 2 { { ..m, cursor: m.cursor + 1 } }
    else if key == "x" { commit(m, m.cursor) }
    else { m }

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${m.side} to sow" }
    else if m.outcome == "draw" { "Draw" }
    else { "${m.outcome} wins" }

row : Model, Str -> Str
row = |m, side|
    List.fold([0, 1, 2], "", |s, col| {
        i = if side == "A" { col } else { 6 - col }
        n = pair(at(m.pools, i))
        if m.side == side and m.cursor == col and m.outcome == "in_progress" {
            "${s}[${n}]"
        } else {
            "${s} ${n} "
        }
    })

view : Model -> Str
view = |m| {
    banks = "Banks A ${at(m.pools, 3).to_str()}  B ${at(m.pools, 7).to_str()}   Sow ${List.len(m.moves).to_str()}/48"
    high = row(m, "B")
    low = row(m, "A")
    grid = "B < ${high}\nA > ${low}"
    i = if m.side == "A" { m.cursor } else { 6 - m.cursor }
    hint = if m.outcome != "in_progress" { "Most pebbles wins" }
        else if at(m.pools, i) == 0 { "Empty pool / a d to move" }
        else { "a d select   x sow" }
    "PEBBLE SOW   ${status(m)}\n${banks}\n${grid}\n${m.note}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    a = at(m.pools, 3)
    b = at(m.pools, 7)
    "{\"turns\":${List.len(m.moves).to_str()},\"a_score\":${a.to_str()},\"b_score\":${b.to_str()},\"app_result\":{\"app_id\":\"pebble-sow\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# Two decimal digits per code. Replaying a canonical transcript also
# validates moves that depend on earlier turns and rejects trailing data.
pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

snapshot : Model -> Str
snapshot = |m| {
    start = "P1${pair(m.cursor)}"
    List.fold(m.moves, start, |s, n| "${s}${pair(n)}")
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(as_text(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if size < 4 or size > 100 or size % 2 != 0 {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (size - 4) / 2), |_slot, i| number(bytes, 4 + i * 2))
        replay = List.fold(actions, init(0), commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor }
        frozen = replay.outcome != "in_progress" and replay != candidate
        if cursor >= 3 or frozen or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, as_text([byte])))

finish = play("xaxdxdxaxxdx")

expect finish.outcome == "A" and Str.contains(records(finish), "\"outcome\":\"A\"")
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("P19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

# A sows five from the right pool, captures six plus the landing
# pebble, and empties the row. The remaining two sweep to B.
expect finish.pools == [0, 0, 0, 9, 0, 0, 0, 3] and List.len(finish.moves) == 7
expect play("x").side == "A" and play("xx") == play("x")
expect play("xax").pools == [0, 1, 4, 1, 2, 2, 2, 0]
expect {
    before = play("xaxdxdxaxx")
    before.pools == [0, 0, 5, 1, 0, 0, 5, 1] and restore(snapshot(before)) == before
}
expect sow([0, 0, 0, 0, 0, 0, 0, 0], 6, 8, 7).pools == [2, 1, 1, 1, 1, 1, 1, 0]
expect restore("P1010101") == init(0)
