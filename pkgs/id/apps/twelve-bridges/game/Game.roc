# Twelve Bridges: a crossing duel, hotseat or solo against the CPU (C / cpu).
#
# Nine islands sit in a three by three grid, joined by twelve bridges, each
# painted red, gold or teal. Player A starts top left, player B bottom right.
# Each turn the mover draws a colour card from a shared deck, then crosses one
# bridge from their island, and that bridge burns behind them. A drawn colour
# must be followed when the mover has a bridge of that colour; otherwise any
# bridge will do. Nobody may cross onto the rival's island.
#
# Before each draw the mover is checked: with no bridge left to cross, the
# mover is trapped and loses at once, and no card is drawn for that turn.
# Every turn burns a bridge, so a game lasts at most twelve crossings.
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Tape

Model : {
    seed : U64, colours : List(U64), deck : List(U64), intact : List(U64),
    a : U64, b : U64, cursor : U64, moves : List(U64), outcome : Str, cpu : Bool,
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

seed_count : U64
seed_count = 90

bridge_count : U64
bridge_count = 12

at : List(U64), U64 -> U64
at = |xs, i| List.get(xs, i) ?? 0

put : List(U64), U64, U64 -> List(U64)
put = |xs, i, v| List.set(xs, i, v) ?? xs


Deck : { cards : List(U64), rng : U64 }

shuffle : List(U64), U64 -> Deck
shuffle = |cards, rng| {
    order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
    List.fold(order, { cards: cards, rng: rng }, |prev, i| {
        pick = Rng.park_miller_sample(prev.rng, i + 1)
        j = pick.index
        swapped = put(put(prev.cards, i, at(prev.cards, j)), j, at(prev.cards, i))
        { cards: swapped, rng: pick.rng }
    })
}

## Four bridges and four cards of each colour.
paints : List(U64)
paints = [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2]

## ---- the map ------------------------------------------------------------------

Span : { low : U64, high : U64 }

## Bridges 0 to 5 run east-west, row by row; bridges 6 to 11 run north-south.
ends : U64 -> Span
ends = |e|
    if e < 6 {
        low = (e / 2) * 3 + e % 2
        { low, high: low + 1 }
    } else {
        low = ((e - 6) / 3) * 3 + (e - 6) % 3
        { low, high: low + 3 }
    }

touches : U64, U64 -> Bool
touches = |e, island| {
    s = ends(e)
    s.low == island or s.high == island
}

far_side : U64, U64 -> U64
far_side = |e, island| {
    s = ends(e)
    if s.low == island { s.high } else { s.low }
}

## ---- state --------------------------------------------------------------------

start : U64 -> Model
start = |seed| {
    s = seed % seed_count
    painted = shuffle(paints, s + 1)
    dealt = shuffle(paints, painted.rng)
    {
        seed: s, colours: painted.cards, deck: dealt.cards, intact: List.repeat(1, bridge_count),
        a: 0, b: 8, cursor: 0, moves: [], outcome: "in_progress", cpu: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed)

mover : Model -> Str
mover = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

home : Model -> U64
home = |m| if List.len(m.moves) % 2 == 0 { m.a } else { m.b }

rival_island : Model -> U64
rival_island = |m| if List.len(m.moves) % 2 == 0 { m.b } else { m.a }

## The bridges the mover could cross, ignoring the card.
open_bridges : Model -> List(U64)
open_bridges = |m| {
    here = home(m)
    rival = rival_island(m)
    List.keep_if(RocList.indices(bridge_count), |e| at(m.intact, e) == 1 and touches(e, here) and far_side(e, here) != rival)
}

## The card for the turn being played. A trapped mover never draws one.
card : Model -> U64
card = |m| at(m.deck, List.len(m.moves))

draws : Model -> U64
draws = |m| if m.outcome == "in_progress" { List.len(m.moves) + 1 } else { List.len(m.moves) }

matching : Model -> List(U64)
matching = |m| List.keep_if(open_bridges(m), |e| at(m.colours, e) == card(m))

## Bridges of the drawn colour when there are any, else every open bridge.
choices : Model -> List(U64)
choices = |m| {
    paired = matching(m)
    if List.is_empty(paired) { open_bridges(m) } else { paired }
}

wild : Model -> Bool
wild = |m| List.is_empty(matching(m))

## Burn the bridge, move the mover, then check the next mover before any draw.
cross : Model, U64 -> Model
cross = |m, e| {
    landing = far_side(e, home(m))
    moved = if mover(m) == "A" { { ..m, a: landing } } else { { ..m, b: landing } }
    after = { ..moved, intact: put(m.intact, e, 0), moves: List.append(m.moves, e), cursor: 0 }
    if List.is_empty(open_bridges(after)) {
        winner = if mover(after) == "A" { "B" } else { "A" }
        { ..after, outcome: winner }
    } else { after }
}

## Live score: 100 for crossing the drawn colour, 50 for a wild crossing,
## plus a 300 win bonus. Derived from the tape, so saves need no score field.
score_side : Model, Str -> U64
score_side = |m, side| {
    base = List.fold(RocList.indices(List.len(m.moves)), 0, |acc, i| {
        mine = if i % 2 == 0 { side == "A" } else { side == "B" }
        if mine { acc + (if at(m.colours, at(m.moves, i)) == at(m.deck, i) { 100 } else { 50 }) } else { acc }
    })
    if m.outcome == side { base + 300 } else { base }
}

## CPU (plays B): trap the rival if possible, else leave the rival the
## fewest choices while keeping its own landing island well connected.
cpu_choice : Model -> U64
cpu_choice = |m|
    List.fold(choices(m), { bridge: at(choices(m), 0), value: 0 - 100000.I64 }, |best, e| {
        after = cross(m, e)
        rival_options = List.len(choices(after)).to_i64_wrap()
        landing = far_side(e, home(m))
        degree = List.len(List.keep_if(RocList.indices(bridge_count), |x| at(after.intact, x) == 1 and touches(x, landing))).to_i64_wrap()
        value = if after.outcome == "B" { 100000.I64 } else { degree * 10 - rival_options * 25 }
        if value > best.value { { bridge: e, value } } else { best }
    }).bridge

cpu_reply : Model -> Model
cpu_reply = |m|
    if m.cpu and m.outcome == "in_progress" and mover(m) == "B" {
        cross(m, cpu_choice(m))
    } else { m }

next_game : Model -> Model
next_game = |m| { ..start(m.seed + 1), cpu: m.cpu }

update : Model, U64, Str -> Model
update = |m, pid, raw_key| {
    key = if raw_key == "left" { "a" }
        else if raw_key == "right" { "d" }
        else if raw_key == "cross" or raw_key == "enter" or raw_key == " " { "x" }
        else if raw_key == "cpu" or raw_key == "solo" { "c" }
        else if raw_key == "next" { "n" }
        else { raw_key }
    if pid == 0 { m }
    else if key == "reset" { { ..start(m.seed), cpu: m.cpu } }
    else if key == "n" and m.outcome != "in_progress" { next_game(m) }
    else if key == "c" { cpu_reply({ ..m, cpu: !m.cpu }) }
    else if m.outcome != "in_progress" { m }
    else {
        options = List.len(choices(m))
        if key == "a" { { ..m, cursor: (m.cursor + options - 1) % options } }
        else if key == "d" { { ..m, cursor: (m.cursor + 1) % options } }
        else if key == "x" { cpu_reply(cross(m, at(choices(m), m.cursor))) }
        else { m }
    }
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## ---- view ---------------------------------------------------------------------

colour_name : U64 -> Str
colour_name = |c| if c == 0 { "red" } else if c == 1 { "gold" } else { "teal" }

colour_letter : U64 -> Str
colour_letter = |c| if c == 0 { "r" } else if c == 1 { "g" } else { "t" }

selected : Model -> U64
selected = |m| if m.outcome == "in_progress" { at(choices(m), m.cursor) } else { bridge_count }

island_text : Model, U64 -> Str
island_text = |m, i| if i == m.a { "A" } else if i == m.b { "B" } else { "o" }

## A bridge shows its colour letter, in brackets when it is the one picked.
bridge_mark : Model, U64 -> Str
bridge_mark = |m, e|
    if at(m.intact, e) == 0 { "   " }
    else if e == selected(m) { "[${colour_letter(at(m.colours, e))}]" }
    else { " ${colour_letter(at(m.colours, e))} " }

east_west : Model, U64 -> Str
east_west = |m, e| if at(m.intact, e) == 0 { "     " } else { "-${bridge_mark(m, e)}-" }

island_row : Model, U64 -> Str
island_row = |m, r| " ${island_text(m, r * 3)}${east_west(m, r * 2)}${island_text(m, r * 3 + 1)}${east_west(m, r * 2 + 1)}${island_text(m, r * 3 + 2)}"

north_south : Model, U64 -> Str
north_south = |m, r| Str.join_with(List.map([0, 1, 2], |c| bridge_mark(m, 6 + r * 3 + c)), "   ")

map_text : Model -> Str
map_text = |m| Str.join_with([island_row(m, 0), north_south(m, 0), island_row(m, 1), north_south(m, 1), island_row(m, 2)], "\n")

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.outcome != "in_progress" {
        loser = if m.outcome == "A" { "B" } else { "A" }
        "${loser} is trapped with no bridge left and loses. ${m.outcome} wins!"
    } else if wild(m) {
        "${mover(m)} drew ${colour_name(card(m))}, but has no ${colour_name(card(m))} bridge: cross any bridge."
    } else {
        "${mover(m)} drew ${colour_name(card(m))}: cross a ${colour_name(card(m))} bridge."
    }

burnt : Model -> U64
burnt = |m| List.len(m.moves)

view : Model -> Str
view = |m| {
    mode = if m.cpu { "Solo vs CPU" } else { "Hotseat" }
    head = if m.outcome == "in_progress" { "${mover(m)} to cross" } else { "${m.outcome} wins" }
    danger = if m.outcome == "in_progress" and List.len(choices(m)) == 1 {
        "\nDANGER: ${mover(m)} has only one bridge to cross."
    } else { "" }
    hint = if m.outcome == "in_progress" {
        "[<] [>] [Cross X] [CPU C] [Reset]  A/D or arrows pick, X cross. Bridges burn after crossing."
    } else {
        "[Next N] [CPU C] [Reset]  N next seed, Reset replay this seed."
    }
    "TWELVE BRIDGES  ${mode}  ${head}\nGoal: trap your rival with no bridge to cross.\n${map_text(m)}\nScore A ${score_side(m, "A").to_str()}  B ${score_side(m, "B").to_str()}  Bridges left ${(bridge_count - burnt(m)).to_str()}  Draws ${draws(m).to_str()}\n${notice(m)}${danger}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    summary = if m.outcome == "in_progress" { "Twelve Bridges, ${mover(m)} to cross" } else { "Twelve Bridges, ${m.outcome} wins after ${burnt(m).to_str()} crossings" }
    "{\"turns\":${burnt(m).to_str()},\"draws\":${draws(m).to_str()},\"bridges\":${(bridge_count - burnt(m)).to_str()},\"score_a\":${score_side(m, "A").to_str()},\"score_b\":${score_side(m, "B").to_str()},\"cpu\":${if m.cpu { "true" } else { "false" }},\"app_result\":{\"app_id\":\"twelve-bridges\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}}"
}

## ---- snapshot -----------------------------------------------------------------

# TB2 header holds seed, cursor and the CPU flag; TB1 (legacy, hotseat) is
# still restored. Each later letter is one crossed bridge, a to l. Restore
# replays every crossing, so an illegal tape is refused.
snapshot : Model -> Str
snapshot = |m| {
    tape = RocText.text_of(List.map(m.moves, |e| (e + 97).to_u8_wrap()))
    "TB2${(m.seed + 10).to_str()}${m.cursor.to_str()}${if m.cpu { "1" } else { "0" }}${tape}"
}

replay : Model, List(U8) -> Model
replay = |m, letters| List.fold(letters, m, |state, letter| {
    code = letter.to_u64()
    if state.outcome != "in_progress" or code < 97 or code - 97 >= bridge_count {
        { ..state, outcome: "bad" }
    } else if List.any(choices(state), |c| c == code - 97) {
        cross(state, code - 97)
    } else { { ..state, outcome: "bad" } }
})

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    legacy = List.take_first(bytes, 3) == Str.to_utf8("TB1")
    header = if legacy { 6 } else { 7 }
    if List.len(bytes) < header or List.len(bytes) > header + bridge_count or (!legacy and List.take_first(bytes, 3) != Str.to_utf8("TB2")) {
        init(0)
    } else {
        seed = U64.from_str(RocText.text_of(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        cursor = U64.from_str(RocText.text_of(List.sublist(bytes, { start: 5, len: 1 }))) ?? 9
        cpu = !legacy and List.get(bytes, 6) == Ok(49)
        cpu_ok = legacy or List.get(bytes, 6) == Ok(48) or List.get(bytes, 6) == Ok(49)
        if seed < 10 or seed >= 10 + seed_count or !cpu_ok {
            init(0)
        } else {
            played = replay({ ..start(seed - 10), cpu }, List.drop_first(bytes, header))
            options = if played.outcome == "in_progress" { List.len(choices(played)) } else { 1 }
            back = { ..played, cursor }
            canonical = if legacy { "TB1${(back.seed + 10).to_str()}${back.cursor.to_str()}${RocText.text_of(List.map(back.moves, |e| (e + 97).to_u8_wrap()))}" } else { snapshot(back) }
            if played.outcome == "bad" or cursor >= options or canonical != text { init(0) } else { back }
        }
    }
}

## ---- tests --------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, b| update(state, 1, b))

## Seed 0: A follows the cards straight ahead and is trapped first.
route_b : Str
route_b = "xxxxxx"

## Seed 0: B takes the other bridge on the first turn, and B is trapped.
route_a : Str
route_a = "xdxxxxxx"

expect ends(0) == { low: 0, high: 1 } and ends(5) == { low: 7, high: 8 } and ends(6) == { low: 0, high: 3 } and ends(11) == { low: 5, high: 8 }
expect List.len(List.keep_if(RocList.indices(12), |e| touches(e, 4))) == 4 and List.len(List.keep_if(RocList.indices(12), |e| touches(e, 0))) == 2
expect {
    m = init(0)
    m.colours == [2, 2, 0, 0, 2, 1, 2, 0, 0, 1, 1, 1] and m.deck == [1, 2, 0, 0, 1, 1, 1, 0, 2, 2, 2, 0]
}
expect List.count_if(init(7).colours, |c| c == 1) == 4 and List.count_if(init(7).deck, |c| c == 2) == 4
expect init(90) == init(0) and init(5).deck != init(0).deck
expect {
    m = init(0)
    choices(m) == [0, 6] and wild(m) and card(m) == 1 and Str.contains(view(m), "A drew gold, but has no gold bridge")
}
expect choices(init(5)) == [0, 6] and wild(init(5)) == Bool.False and Str.contains(view(init(5)), "A drew teal: cross a teal bridge.")
expect {
    out = play(init(0), route_b)
    out.moves == [0, 5, 7, 4, 10, 9] and out.outcome == "B" and out.a == 7 and out.b == 3 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_a)
    out.moves == [0, 11, 7, 8, 10, 1, 5] and out.outcome == "A" and out.a == 8 and out.b == 1 and restore(snapshot(out)) == out
}
# The trapped player loses before the next draw: six crossings, six draws.
expect {
    five = play(init(0), "xxxxx")
    out = play(five, "x")
    draws(five) == 6 and draws(out) == 6 and open_bridges(out) == [] and Str.contains(view(out), "A is trapped with no bridge left and loses. B wins!")
}
# Nobody may cross onto the rival's island.
expect {
    m = { ..init(0), a: 1, b: 2 }
    open_bridges(m) == [0, 7] and !List.any(open_bridges(m), |e| e == 1)
}
expect play(init(0), "d").cursor == 1 and play(init(0), "dd").cursor == 0 and play(init(0), "a").cursor == 1 and play(init(0), "dx").a == 3
expect play(init(0), "dx").intact == put(List.repeat(1, 12), 6, 0) and mover(play(init(0), "dx")) == "B"
expect update(play(init(0), route_b), 1, "reset") == init(0) and update(play(init(0), route_b), 1, "x") == play(init(0), route_b)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "q") == init(0)
expect restore(snapshot(play(init(3), "dxax"))) == play(init(3), "dxax") and restore(snapshot(play(init(0), "d"))) == play(init(0), "d")
expect restore("TB110b") == init(0) and restore("TB1105") == init(0) and restore("TB100") == init(0) and restore("bad") == init(0) and restore("TB21009") == init(0)
expect restore("${snapshot(play(init(0), route_b))}a") == init(0)
expect Str.contains(view(init(0)), " A-[t]-o- t -o\n t     r     r \n o- r -o- r -o\n")
expect Str.contains(records(play(init(0), route_a)), "\"outcome\":\"A\"") and Str.contains(records(init(0)), "\"draws\":1")

# Solo CPU: C toggles, B replies inside the same keypress, game completes.
expect {
    solo = play(init(0), "c")
    solo.cpu and mover(solo) == "A"
}
expect {
    after = play(init(0), "cx")
    List.len(after.moves) == 2 and mover(after) == "A" and restore(snapshot(after)) == after
}
expect {
    done = play(init(0), "cxxxxxx")
    done.outcome != "in_progress" and restore(snapshot(done)) == done
}
# Legacy TB1 saves restore as hotseat; TB2 round-trips the CPU flag.
expect restore("TB1100") == init(0) and restore(snapshot(play(init(0), "c"))) == play(init(0), "c")
# Live score and buttons in view; next deals the next seed after a win.
expect score_side(play(init(0), route_a), "A") > score_side(play(init(0), route_a), "B")
expect Str.contains(view(init(0)), "[Cross X]") and Str.contains(view(init(0)), "Score A 0")
expect {
    done = play(init(0), route_a)
    nxt = update(done, 1, "next")
    nxt.seed == 1 and nxt.outcome == "in_progress" and nxt.moves == []
}
expect update(init(0), 1, "right").cursor == 1 and update(init(0), 1, "cpu").cpu
