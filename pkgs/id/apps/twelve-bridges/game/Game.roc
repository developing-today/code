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
# Solo toggles only before the first crossing; reset forfeits the A-win
# streak for a fresh seed rather than replaying a memorised deck, while
# next after an A win raises the streak and the win bonus with it.
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, colours : List(U64), deck : List(U64), intact : List(U64),
    a : U64, b : U64, cursor : U64, moves : List(U64), outcome : Str, cpu : Bool,
    streak : U64,
    difficulty : Str,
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

## Wide seed space: a deck cannot be memorised from a small seed table.
seed_count : U64
seed_count = 9000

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
    { difficulty: "normal",
        seed: s, colours: painted.cards, deck: dealt.cards, intact: List.repeat(1, bridge_count),
        a: 0, b: 8, cursor: 0, moves: [], outcome: "in_progress", cpu: Bool.False, streak: 0,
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
## plus a win bonus that escalates with the A-win streak carried into the
## game (300, then +50 per streak level, capped by the streak cap of 9).
## Derived from the tape and streak, so saves need no score field.
win_bonus : Model -> U64
win_bonus = |m| 300 + 50 * m.streak

score_side : Model, Str -> U64
score_side = |m, side| {
    base = List.fold(RocList.indices(List.len(m.moves)), 0, |acc, i| {
        mine = if i % 2 == 0 { side == "A" } else { side == "B" }
        if mine { acc + (if at(m.colours, at(m.moves, i)) == at(m.deck, i) { 100 } else { 50 }) } else { acc }
    })
    if m.outcome == side { base + win_bonus(m) } else { base }
}

## Winner's grade. Bands are spaced by the 50-point scoring step, so every
## band holds attainable totals (seed 0 alone yields S for A and B for B).
grade : Model -> Str
grade = |m| {
    total = score_side(m, m.outcome)
    if m.outcome == "in_progress" { "" }
    else if total >= 650 { "S" }
    else if total >= 550 { "A" }
    else if total >= 450 { "B" }
    else { "C" }
}

## CPU (plays B): trap the rival if possible, else judge each crossing by
## the rival's best reply, so it never picks a bridge that lets the rival
## trap it on the very next turn just because the rival had few choices.
cpu_value : Model, U64 -> I64
cpu_value = |m, e| {
    after = cross(m, e)
    if after.outcome == "B" { 100000.I64 }
    else {
        landing = far_side(e, home(m))
        degree = List.len(List.keep_if(RocList.indices(bridge_count), |x| at(after.intact, x) == 1 and touches(x, landing))).to_i64_wrap()
        worst_reply = List.fold(choices(after), 100000.I64, |worst, r| {
            replied = cross(after, r)
            reply_value = if replied.outcome == "A" { 0 - 50000.I64 }
                else { List.len(choices(replied)).to_i64_wrap() * 25 }
            if reply_value < worst { reply_value } else { worst }
        })
        degree * 10 - List.len(choices(after)).to_i64_wrap() * 25 + worst_reply
    }
}

cpu_choice : Model -> U64
cpu_choice = |m|
    List.fold(choices(m), { bridge: at(choices(m), 0), value: 0 - 100000.I64 }, |best, e| {
        value = cpu_value(m, e)
        if value > best.value { { bridge: e, value } } else { best }
    }).bridge

cpu_reply : Model -> Model
cpu_reply = |m|
    if m.cpu and m.outcome == "in_progress" and mover(m) == "B" {
        cross(m, cpu_choice(m))
    } else { m }

## Next seed after a finished game. An A win carries the streak up (capped
## at 9, so the win bonus keeps escalating); a B win breaks it back to 0,
## so losing never raises the stakes.
next_game : Model -> Model
next_game = |m| {
    streak = if m.outcome == "A" and m.streak < 9 { m.streak + 1 }
        else if m.outcome == "A" { 9 }
        else { 0 }
    { ..start(m.seed + 1), cpu: m.cpu, streak }
}

## Reset is a forfeit, not a replay: it jumps to a fresh seed and drops the
## streak, so a deck seen once can never be farmed for a memorised win.
reset_game : Model -> Model
reset_game = |m| { ..start(m.seed + 7919), cpu: m.cpu }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, pid, raw_key| {
    key = if raw_key == "left" { "a" }
        else if raw_key == "right" { "d" }
        else if raw_key == "cross" or raw_key == "enter" or raw_key == " " { "x" }
        else if raw_key == "cpu" or raw_key == "solo" { "c" }
        else if raw_key == "next" { "n" }
        else { raw_key }
    if pid == 0 { m }
    # Reset only once a crossing is on the tape (or the game is over): a
    # fresh board cannot be seed-shopped, and reset never replays a seed.
    else if key == "reset" and !List.is_empty(m.moves) { reset_game(m) }
    else if key == "n" and m.outcome != "in_progress" { next_game(m) }
    # Solo toggles only before the first crossing or after the game, so a
    # losing side can never be handed to (or taken from) the CPU mid-game.
    else if key == "c" and (List.is_empty(m.moves) or m.outcome != "in_progress") { cpu_reply({ ..m, cpu: !m.cpu }) }
    else if m.outcome != "in_progress" { m }
    else {
        options = List.len(choices(m))
        if options == 0 { m }
        else if key == "a" and options > 1 { { ..m, cursor: (m.cursor + options - 1) % options } }
        else if key == "d" and options > 1 { { ..m, cursor: (m.cursor + 1) % options } }
        else if key == "x" { cpu_reply(cross(m, at(choices(m), m.cursor))) }
        else { m }
    }
}

wants : Model -> Str
wants = |_m| "{}"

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

## Verbatim, state-aware buttons: every label is a command exactly as typed
## in the text box or terminal, and only currently-valid commands appear.
buttons : Model -> Str
buttons = |m| {
    labels = if m.outcome != "in_progress" { ["next", "cpu", "reset"] }
        else {
            pick = if List.len(choices(m)) > 1 { ["a", "d"] } else { [] }
            cpu_btn = if List.is_empty(m.moves) { ["cpu"] } else { [] }
            reset_btn = if List.is_empty(m.moves) { [] } else { ["reset"] }
            List.concat(List.concat(pick, ["x"]), List.concat(cpu_btn, reset_btn))
        }
    "Buttons: ${Str.join_with(List.map(labels, |label| "[${label}]"), " ")}"
}

view : Model -> Str
view = |m| {
    mode = if m.cpu { "Solo vs CPU" } else { "Hotseat" }
    head = if m.outcome == "in_progress" { "${mover(m)} to cross" } else { "${m.outcome} wins" }
    # DANGER only when the sole crossing does not itself win the game.
    danger = if m.outcome == "in_progress" and List.len(choices(m)) == 1 and cross(m, at(choices(m), 0)).outcome == "in_progress" {
        "\nDANGER: ${mover(m)} has only one bridge to cross."
    } else { "" }
    grade_text = if m.outcome == "in_progress" { "" } else { "  Grade ${grade(m)}" }
    help = if m.outcome != "in_progress" {
        "next deals the next seed (the streak carries only after an A win); reset forfeits the streak for a fresh seed; cpu toggles solo for the next game."
    } else if List.is_empty(m.moves) {
        "a/d pick a bridge, x crosses the bracketed one; cpu toggles solo play before the first crossing. Bridges burn after crossing."
    } else if List.len(choices(m)) > 1 {
        "a/d pick a bridge, x crosses the bracketed one; reset forfeits the streak for a fresh seed. Bridges burn after crossing."
    } else {
        "x crosses the only bridge available; reset forfeits the streak for a fresh seed. Bridges burn after crossing."
    }
    "TWELVE BRIDGES  ${mode}  ${head}\nGOAL: trap your rival with no bridge left to cross.\n${map_text(m)}\nScore A ${score_side(m, "A").to_str()}  B ${score_side(m, "B").to_str()}  Bridges left ${(bridge_count - burnt(m)).to_str()}  Draws ${draws(m).to_str()}  Streak ${m.streak.to_str()}  Win bonus ${win_bonus(m).to_str()}${grade_text}\n${notice(m)}${danger}\n${buttons(m)}\n${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score_a\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    summary = if m.outcome == "in_progress" { "Twelve Bridges, ${mover(m)} to cross" } else { "Twelve Bridges, ${m.outcome} wins after ${burnt(m).to_str()} crossings" }
    "{\"turns\":${burnt(m).to_str()},\"draws\":${draws(m).to_str()},\"bridges\":${(bridge_count - burnt(m)).to_str()},\"score_a\":${score_side(m, "A").to_str()},\"score_b\":${score_side(m, "B").to_str()},\"streak\":${m.streak.to_str()},\"grade\":\"${grade(m)}\",\"cpu\":${if m.cpu { "true" } else { "false" }},\"app_result\":{\"app_id\":\"twelve-bridges\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}}"
}

## ---- snapshot -----------------------------------------------------------------

# TB3 header holds a four-digit seed, cursor, the CPU flag and the streak.
# TB2 (two-digit seed, no streak) and TB1 (legacy hotseat) are still
# restored, additively. Each later letter is one crossed bridge, a to l.
# Restore replays every crossing, so an illegal tape is refused; in a CPU
# game every B crossing must also be the move the CPU itself would make,
# so a hand-played tape cannot be relabelled as a solo win.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    tape = RocText.text_of(List.map(m.moves, |e| (e + 97).to_u8_wrap()))
    "TB3${(m.seed + 1000).to_str()}${m.cursor.to_str()}${if m.cpu { "1" } else { "0" }}${m.streak.to_str()}${tape}"
}

replay : Model, List(U8) -> Model
replay = |m, letters| List.fold(letters, m, |state, letter| {
    code = letter.to_u64()
    if state.outcome != "in_progress" or code < 97 or code - 97 >= bridge_count {
        { ..state, outcome: "bad" }
    } else if List.any(choices(state), |c| c == code - 97) and (!state.cpu or mover(state) == "A" or code - 97 == cpu_choice(state)) {
        cross(state, code - 97)
    } else { { ..state, outcome: "bad" } }
})

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    legacy1 = List.take_first(bytes, 3) == Str.to_utf8("TB1")
    legacy2 = List.take_first(bytes, 3) == Str.to_utf8("TB2")
    legacy = legacy1 or legacy2
    header = if legacy1 { 6 } else if legacy2 { 7 } else { 10 }
    if List.len(bytes) < header or List.len(bytes) > header + bridge_count or (!legacy and List.take_first(bytes, 3) != Str.to_utf8("TB3")) {
        init(0)
    } else {
        seed_raw = U64.from_str(RocText.text_of(List.sublist(bytes, { start: 3, len: if legacy { 2 } else { 4 } }))) ?? 0
        seed_ok = if legacy { seed_raw >= 10 and seed_raw < 100 } else { seed_raw >= 1000 and seed_raw < 1000 + seed_count }
        seed = if legacy and seed_raw >= 10 { seed_raw - 10 } else if !legacy and seed_raw >= 1000 { seed_raw - 1000 } else { 0 }
        cursor_at = if legacy { 5 } else { 7 }
        cursor = U64.from_str(RocText.text_of(List.sublist(bytes, { start: cursor_at, len: 1 }))) ?? 9
        cpu_at = if legacy2 { 6 } else { 8 }
        cpu = !legacy1 and List.get(bytes, cpu_at) == Ok(49)
        cpu_ok = legacy1 or List.get(bytes, cpu_at) == Ok(48) or List.get(bytes, cpu_at) == Ok(49)
        streak = if legacy { 0 } else { U64.from_str(RocText.text_of(List.sublist(bytes, { start: 9, len: 1 }))) ?? 9 }
        if !seed_ok or !cpu_ok {
            init(0)
        } else {
            played = replay({ ..start(seed), cpu, streak }, List.drop_first(bytes, header))
            options = if played.outcome == "in_progress" { List.len(choices(played)) } else { 1 }
            back = { ..played, cursor }
            tape = RocText.text_of(List.map(back.moves, |e| (e + 97).to_u8_wrap()))
            canonical = if legacy1 {
                Tape.write_seed("TB1", back.seed, "${back.cursor.to_str()}${tape}")
            } else if legacy2 {
                Tape.write_seed("TB2", back.seed, "${back.cursor.to_str()}${if back.cpu { "1" } else { "0" }}${tape}")
            } else {
                snapshot(back)
            }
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
expect init(9000) == init(0) and init(90).seed == 90 and init(5).deck != init(0).deck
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
# Reset forfeits to a fresh seed instead of replaying a memorised deck, and
# a fresh board cannot be reset (or seed-shopped) at all.
expect update(play(init(0), route_b), 1, "reset").seed == 7919 and update(play(init(0), route_b), 1, "reset").moves == []
expect update(init(0), 1, "reset") == init(0) and update(play(init(0), route_b), 1, "x") == play(init(0), route_b)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "q") == init(0) and update(init(0), 1, "X") == init(0) and update(init(0), 1, "next") == init(0)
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
# Legacy TB1/TB2 saves restore; TB3 round-trips CPU flag and streak.
expect restore("TB1100") == init(0) and restore("TB21000") == init(0) and restore(snapshot(play(init(0), "c"))) == play(init(0), "c")
expect snapshot(init(0)) == "TB31000000" and restore("TB3100000x") == init(0) and restore("TB1000") == init(0)
# A hand-played tape relabelled as a CPU game is refused: after A crosses
# bridge a on seed 0 the CPU's B choices f and l tie in value and its fold
# keeps the first, f, so the A-win tape starting a-l is not a CPU game.
# The a-f tape is the CPU's own line (then e and j are forced) and restores.
expect restore("TB31000010alhikb") == init(0) and restore("TB21001alhikb") == init(0)
expect restore("TB31000010afhekj") == play(init(0), "cxxxxxx")
# Nonempty historical tapes still replay to the exact modern state.
expect restore("TB1100a") == play(init(0), "x")
expect restore("TB21001afhekj") == play(init(0), "cxxxxxx")
# Live score, grades and verbatim state-aware buttons in view.
expect score_side(play(init(0), route_a), "A") == 650 and score_side(play(init(0), route_b), "B") == 500
expect Str.contains(view(play(init(0), route_a)), "Grade S") and Str.contains(view(play(init(0), route_b)), "Grade B")
expect Str.contains(view(init(0)), "GOAL: trap your rival") and Str.contains(view(init(0)), "Score A 0")
expect Str.contains(view(init(0)), "Buttons: [a] [d] [x] [cpu]") and !Str.contains(view(init(0)), "[reset]") and !Str.contains(view(init(0)), "[Cross")
# After three crossings B's sole bridge does not end the game, so DANGER
# shows with only [x] [reset]; after five, B's sole bridge traps A and
# wins, so the mover is not in danger and DANGER is suppressed.
expect {
    three = play(init(0), "xxx")
    five = play(init(0), "xxxxx")
    Str.contains(view(three), "DANGER: B has only one bridge") and Str.contains(view(three), "Buttons: [x] [reset]")
    and !Str.contains(view(five), "DANGER") and Str.contains(view(five), "Buttons: [x] [reset]")
}
expect {
    done = play(init(0), route_a)
    Str.contains(view(done), "Buttons: [next] [cpu] [reset]") and !Str.contains(view(done), "[x]")
}
# Next deals the next seed and escalates after an A win; a B win breaks the
# streak, and reset after a win forfeits it instead of replaying the seed.
expect {
    done = play(init(0), route_a)
    nxt = update(done, 1, "next")
    nxt.seed == 1 and nxt.outcome == "in_progress" and nxt.moves == [] and nxt.streak == 1 and win_bonus(nxt) == 350 and restore(snapshot(nxt)) == nxt
}
expect update(play(init(0), route_b), 1, "next").streak == 0 and update(play(init(0), route_a), 1, "reset").streak == 0
# Solo cannot be toggled mid-game; button commands alone finish a solo game.
expect update(play(init(0), "x"), 1, "cpu") == play(init(0), "x") and update(play(init(0), "cx"), 1, "reset").cpu
expect {
    done = List.fold(RocList.indices(6), update(init(0), 1, "cpu"), |state, _i| update(state, 1, "x"))
    done.outcome != "in_progress" and restore(snapshot(done)) == done
}
expect update(init(0), 1, "right").cursor == 1 and update(init(0), 1, "cpu").cpu

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score_a\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score_a\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score_a\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score_a\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
