# Eight rounds for each of four seats. Five dice, the first roll and up
# to two re-rolls holding any dice, then the hand stands as a poker hand.
# GOAL: highest total after eight hands each (the final round scores
# double, so a lead is never safe). DANGER: the CPU table sharpens in
# the run-in, and Hint/Auto assists are limited to three per match.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    dice : List(U64), rolls : U64, mask : U64, cursor : U64, turn : U64, assists : U64,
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

seats : List(U64)
seats = [1, 2, 3, 4]

rounds : U64
rounds = 8

last_turn : U64
last_turn = rounds * 4 - 1

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

faces : List(U64)
faces = [1, 2, 3, 4, 5, 6]

slots : List(U64)
slots = [0, 1, 2, 3, 4]

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [0, 0, 0, 0], path: "", notice: "Eight hands each. Best total wins. Final round scores double; 3 Hint/Auto assists.", done: Bool.False,
    dice: [], rolls: 0, mask: 0, cursor: 0, turn: 0, assists: 3,
}

seat_name : Model, U64 -> Str
seat_name = |m, p| if p > m.humans { "C${p.to_str()}" } else { "P${p.to_str()}" }

level_name : U64 -> Str
level_name = |d| if d == 1 { "Easy" } else if d == 2 { "Normal" } else { "Hard" }

# Warnings ride in the notice only: no path, score or die ever changes,
# so a warned state snapshots exactly like the state before the bad key.
warn : Model, Str -> Model
warn = |m, msg| { ..m, notice: msg }

bit : U64 -> U64
bit = |i| (List.get([1, 2, 4, 8, 16], i) ?? 0)

marked : U64, U64 -> Bool
marked = |mask, i| (mask / bit(i)) % 2 == 1

toggle : U64, U64 -> U64
toggle = |mask, i| if marked(mask, i) { mask - bit(i) } else { mask + bit(i) }

count : List(U64), U64 -> U64
count = |dice, value| List.len(List.keep_if(dice, |die| die == value))

high : List(U64) -> U64
high = |values| List.fold(values, 0, |a, b| if a > b { a } else { b })

# Hands from 0, no pattern, to 7, five of a kind. A straight is 1-5 or 2-6.
category : List(U64) -> U64
category = |dice| {
    freq = List.map(faces, |f| count(dice, f))
    top = high(freq)
    pairs = List.len(List.keep_if(freq, |n| n == 2))
    distinct = List.len(List.keep_if(freq, |n| n > 0))
    straight = distinct == 5 and ((List.get(freq, 0) ?? 0) == 0 or (List.get(freq, 5) ?? 0) == 0)
    if List.len(dice) != 5 { 0 }
    else if top == 5 { 7 }
    else if top == 4 { 6 }
    else if top == 3 and pairs == 1 { 5 }
    else if straight { 4 }
    else if top == 3 { 3 }
    else if pairs == 2 { 2 }
    else if pairs == 1 { 1 }
    else { 0 }
}

hand_name : U64 -> Str
hand_name = |c| match List.get(["Bust", "One Pair", "Two Pair", "Three of a Kind", "Straight", "Full House", "Four of a Kind", "Five of a Kind"], c) {
    Ok(label) => label
    Err(_) => ""
}

points : U64 -> U64
points = |c| (List.get([0, 2, 4, 6, 8, 10, 14, 20], c) ?? 0)

# The final round (turns 28-31, and the finished state at turn 32)
# scores double: the climax where a trailing seat can still steal it.
multiplier : Model -> U64
multiplier = |m| if m.turn >= 28 { 2 } else { 1 }

gain_for : Model, U64 -> U64
gain_for = |m, c| points(c) * multiplier(m)

# Each unheld die is one Park-Miller draw, so every face is equally likely.
# Held dice never consume a draw.
roll : Model, U64 -> Model
roll = |m, mask| {
    initial = { rng: m.rng, dice: [] }
    drawn = List.fold(slots, initial, |prev, i| {
        if marked(mask, i) { { ..prev, dice: List.append(prev.dice, (List.get(m.dice, i) ?? 0)) } }
        else {
            sample_die = Rng.park_miller_sample(prev.rng, 6)
            { rng: sample_die.rng, dice: List.append(prev.dice, sample_die.index + 1) }
        }
    })
    code = 10 + mask
    hand = category(drawn.dice)
    verb = if m.rolls == 0 { "rolled" } else { "re-rolled" }
    msg =
        if m.rolls + 1 >= 3 {
            "${seat_name(m, m.seat)} ${verb} ${hand_name(hand)} +${gain_for(m, hand).to_str()} - no re-rolls left, F stand"
        } else {
            "${seat_name(m, m.seat)} ${verb} ${hand_name(hand)} +${gain_for(m, hand).to_str()} - ${(2 - m.rolls).to_str()} re-roll(s) left; hold dice, X re-roll or F stand"
        }
    {
        ..m, dice: drawn.dice, rng: drawn.rng, mask: mask, rolls: m.rolls + 1,
        cursor: 0, path: "${m.path}${code.to_str()}", notice: msg,
    }
}

# The final stand keeps its dice, so its notice can be recomputed
# exactly from the finished state: a key pressed after the match
# re-derives this same notice instead of replacing it with a warning
# the snapshot tape cannot reproduce, and restore lands on it too.
final_notice : Model -> Str
final_notice = |m|
    if List.len(m.dice) == 5 {
        hand = category(m.dice)
        total = (List.get(m.scores, m.seat - 1) ?? 0)
        "${seat_name(m, m.seat)}  ${hand_name(hand)} +${gain_for(m, hand).to_str()}  (total ${total.to_str()}) - Match over - [Next match], [Rematch] or [Reset]"
    } else {
        "Match over - [Next match], [Rematch] or [Reset]"
    }

stand : Model -> Model
stand = |m| {
    hand = category(m.dice)
    gain = gain_for(m, hand)
    seat = m.seat - 1
    scores = put(m.scores, seat, (List.get(m.scores, seat) ?? 0) + gain)
    finished = m.turn == last_turn
    total = (List.get(scores, seat) ?? 0)
    notice =
        if finished { final_notice({ ..m, scores: scores }) }
        else { "${seat_name(m, m.seat)}  ${hand_name(hand)} +${gain.to_str()}  (total ${total.to_str()})" }
    {
        ..m, done: finished, scores: scores, notice: notice, turn: m.turn + 1,
        seat: if finished { m.seat } else { m.seat % 4 + 1 }, path: "${m.path}42",
        dice: if finished { m.dice } else { [] }, mask: 0, cursor: 0, rolls: 0,
    }
}

# Codes 10 to 41 roll with a hold mask, and 42 stands. A first roll holds
# nothing. Cursor moves and unrolled holds never reach the tape.
restore_move : Model, U64 -> Model
restore_move = |m, code|
    if code >= 10 and code <= 40 and m.rolls < 3 and (m.rolls != 0 or code == 10) { roll(m, code - 10) }
    else if code == 42 and m.rolls > 0 { stand(m) }
    else { m }

position : Model, U64, U64 -> Model
position = |m, locks, cursor|
    if m.done or cpu(m) or m.rolls == 0 or locks < 10 or locks > 41 or cursor > 4 { m }
    else if m.rolls == 3 { { ..m, cursor: cursor } }
    else { { ..m, mask: locks - 10, cursor: cursor } }

# One die of each face in the better straight window, if four are there.
straight_draw : List(U64) -> U64
straight_draw = |dice| {
    low = List.len(List.keep_if([1, 2, 3, 4, 5], |f| count(dice, f) > 0))
    upper = List.len(List.keep_if([2, 3, 4, 5, 6], |f| count(dice, f) > 0))
    skip = if low >= upper { 6 } else { 1 }
    held = List.fold(slots, { mask: 0, seen: [] }, |acc, i| {
        die = (List.get(dice, i) ?? 0)
        if die == skip or List.any(acc.seen, |s| s == die) { acc }
        else { { mask: acc.mask + bit(i), seen: List.append(acc.seen, die) } }
    })
    if high([low, upper]) >= 4 { held.mask } else { 0 }
}

# Normal keeps every repeated face, or the highest die with none. Hard
# also chases a straight when it holds no three of a kind.
plan : Model -> U64
plan = |m| {
    freq = List.map(faces, |f| count(m.dice, f))
    top = high(freq)
    best = List.fold(m.dice, 0, |a, b| if b > a { b } else { a })
    draw = straight_draw(m.dice)
    if m.difficulty == 3 and top < 3 and category(m.dice) < 2 and draw != 0 { draw }
    else {
        held = List.fold(slots, { mask: 0, any: Bool.False }, |acc, i| {
            if count(m.dice, (List.get(m.dice, i) ?? 0)) >= 2 { { mask: acc.mask + bit(i), any: Bool.True } } else { acc }
        })
        if held.any { held.mask }
        else {
            first = List.fold(slots, 5, |found, i| if found == 5 and (List.get(m.dice, i) ?? 0) == best { i } else { found })
            bit(first)
        }
    }
}

# The CPU table sharpens in the run-in (round 5 on): its effective
# level rises by one, capped at Hard. A human's Auto assist plays at
# the table level as set, never the sharpened one.
effective_level : Model -> U64
effective_level = |m|
    if cpu(m) and m.turn >= 16 and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }

auto_move : Model -> Model
auto_move = |m|
    if m.rolls == 0 { roll(m, 0) }
    else if effective_level(m) == 1 or m.rolls == 3 or category(m.dice) >= 4 { stand(m) }
    else {
        mask = plan({ ..m, difficulty: effective_level(m) })
        if mask == 31 { stand(m) } else { roll(m, mask) }
    }

# Hint and Auto share three assists per match, so neither can play
# the whole game for a human. Hint applies the computer plan to the
# hold mask for a human who can still re-roll, and names the held
# dice by their 1-based positions. A
# made straight, full house or five of a kind is told to stand instead:
# the bare plan would hold one die of a straight and throw it away.
# Four of a kind still re-rolls the kicker, chasing the five.
hint_move : Model -> Model
hint_move = |m|
    if m.done {
        warn(m, final_notice(m))
    } else if cpu(m) {
        warn(m, "CPU turn - [Advance CPU] plays every CPU seat, [Step] one decision")
    } else if m.rolls == 0 {
        warn(m, "Roll first - X rolls all five dice, then ask for a hint")
    } else if m.rolls >= 3 {
        warn(m, "No re-rolls left - F stands on ${hand_name(category(m.dice))} +${gain_for(m, category(m.dice)).to_str()}")
    } else if m.assists == 0 {
        warn(m, "No assists left - Hint and Auto are spent for this match; hold dice yourself with A/D + Z")
    } else if category(m.dice) == 4 or category(m.dice) == 5 or category(m.dice) == 7 {
        { ..m, mask: 31, assists: m.assists - 1, notice: "Hint: stand on ${hand_name(category(m.dice))} +${gain_for(m, category(m.dice)).to_str()} - re-rolling can only hurt (${(m.assists - 1).to_str()} assist(s) left)" }
    } else {
        mask = plan(m)
        held = Str.join_with(List.map(List.keep_if(slots, |i| marked(mask, i)), |i| (i + 1).to_str()), ", ")
        if mask == 31 {
            { ..m, mask: mask, assists: m.assists - 1, notice: "Hint: hold all five dice and F stand (+${gain_for(m, category(m.dice)).to_str()}) (${(m.assists - 1).to_str()} assist(s) left)" }
        } else {
            { ..m, mask: mask, assists: m.assists - 1, notice: "Hint: hold dice ${held}, then X re-roll (${(m.assists - 1).to_str()} assist(s) left)" }
        }
    }

# Advance plays every computer seat in a row, until a human is to play
# or the match ends, so one press clears the whole CPU table. Three
# seats need at most twelve decisions (three rolls and a stand each);
# the fold is bounded at sixteen regardless. The single-step "c" key
# stays as it was, since restore replays one decision per tape code.
advance_cpu : Model -> Model
advance_cpu = |m|
    if !cpu(m) {
        m
    } else {
        List.fold(List.repeat("", 16), m, |acc, _v|
            if cpu(acc) { auto_move(acc) } else { acc })
    }

# Every button label, its lowercase word, and the obvious synonyms all
# canonicalise to one key, so [Roll], "roll", "throw" and "x" agree.
# Known keys in the wrong phase warn in the notice and change nothing
# else; unknown typed commands warn too. Only host ticks stay silent.
update : Model, U64, Str -> Model
update = |m, _pid, key| {
    cmd = match key {
        "roll" => "x"
        "Roll" => "x"
        "throw" => "x"
        "Throw" => "x"
        "reroll" => "x"
        "Reroll" => "x"
        "re-roll" => "x"
        "Re-roll" => "x"
        "stand" => "f"
        "Stand" => "f"
        "pass" => "f"
        "Pass" => "f"
        "bank" => "f"
        "Bank" => "f"
        "hold" => "z"
        "Hold" => "z"
        "keep" => "z"
        "Keep" => "z"
        "release" => "z"
        "Release" => "z"
        "toggle" => "z"
        "Toggle" => "z"
        "left" => "a"
        "Left" => "a"
        "prev" => "a"
        "Prev" => "a"
        "previous" => "a"
        "Previous" => "a"
        "right" => "d"
        "Right" => "d"
        "auto" => "b"
        "Auto" => "b"
        "humans" => "u"
        "Humans" => "u"
        "level" => "v"
        "Level" => "v"
        "difficulty" => "v"
        "Difficulty" => "v"
        "hint" => "hint"
        "Hint" => "hint"
        "tip" => "hint"
        "Tip" => "hint"
        "suggest" => "hint"
        "Suggest" => "hint"
        "Advance CPU" => "advance"
        "advance cpu" => "advance"
        "advance" => "advance"
        "Advance" => "advance"
        "cpu" => "advance"
        "cpus" => "advance"
        "computer" => "advance"
        "Computer" => "advance"
        "step" => "c"
        "Step" => "c"
        "Next match" => "next"
        "next match" => "next"
        "next" => "next"
        "Next" => "next"
        "rematch" => "rematch"
        "Rematch" => "rematch"
        "reset" => "reset"
        "Reset" => "reset"
        "restart" => "reset"
        "Restart" => "reset"
        "again" => "reset"
        "Again" => "reset"
        "X" => "x"
        "F" => "f"
        "A" => "a"
        "D" => "d"
        "Z" => "z"
        "B" => "b"
        "C" => "c"
        "U" => "u"
        "V" => "v"
        _ => key
    }
    if cmd == "tick" or cmd == "" { m }
    else if cmd == "reset" {
        # Reset keeps the table (humans + difficulty) but deals fresh
        # dice on the next seed, so a memorised seed cannot be farmed.
        { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty,
            notice: "Fresh match, same table (${m.humans.to_str()} human(s), ${level_name(m.difficulty)}). Eight hands each; final round double." }
    }
    else if cmd == "next" or cmd == "rematch" {
        if !m.done {
            warn(m, "Finish the match first - the winner is decided after eight hands each")
        } else if cmd == "next" {
            { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty }
        } else {
            # Rematch escalates: the CPU table steps up a level (capped
            # at Hard) on a fresh seed, keeping the human seats.
            raised = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
            fresh = { ..init(m.seed + 1), humans: m.humans, difficulty: raised }
            msg =
                if m.humans == 4 { "Rematch! Same four humans, fresh dice. Eight hands each." }
                else if m.difficulty < 3 { "Rematch! CPU difficulty up to ${level_name(raised)}. Eight hands each." }
                else { "Rematch at Hard, the top table. Eight hands each." }
            { ..fresh, notice: msg }
        }
    }
    else if m.done { warn(m, final_notice(m)) }
    else if cmd == "hint" { hint_move(m) }
    else if cmd == "advance" {
        if cpu(m) { advance_cpu(m) } else { warn(m, "Your turn - no CPU seat is waiting") }
    }
    else if cmd == "c" {
        if cpu(m) { auto_move(m) } else { warn(m, "Your turn - [Step] only moves a CPU seat") }
    }
    else if cmd == "u" {
        if m.path == "" { { ..m, humans: m.humans % 4 + 1 } }
        else { warn(m, "Human seats are locked once play starts - [Reset] to change the table") }
    }
    else if cmd == "v" {
        if m.path == "" { { ..m, difficulty: m.difficulty % 3 + 1 } }
        else { warn(m, "Difficulty is locked once play starts - win, then [Rematch] to raise it") }
    }
    else if cpu(m) { warn(m, "CPU turn - [Advance CPU] plays every CPU seat, [Step] one decision") }
    else if cmd == "b" {
        if m.assists == 0 { warn(m, "No assists left - Hint and Auto are spent for this match; play this hand yourself") }
        else { auto_move({ ..m, assists: m.assists - 1 }) }
    }
    else if cmd == "x" {
        if m.rolls >= 3 { warn(m, "No re-rolls left - F stands on ${hand_name(category(m.dice))} +${gain_for(m, category(m.dice)).to_str()}") }
        else if m.mask == 31 { warn(m, "All five dice are held - release one with Z, or F stand") }
        else { roll(m, m.mask) }
    }
    else if m.rolls == 0 {
        if cmd == "f" { warn(m, "Roll before standing - X rolls all five dice") }
        else if cmd == "z" or cmd == "1" or cmd == "2" or cmd == "3" or cmd == "4" or cmd == "5" { warn(m, "Roll before holding - X rolls all five dice") }
        else if cmd == "a" or cmd == "d" { warn(m, "Roll first - then A/D picks a die to hold") }
        else { warn(m, "Unknown command - use the Buttons row below (X roll, U humans, V level)") }
    }
    else if cmd == "f" { stand(m) }
    else if cmd == "a" { { ..m, cursor: (m.cursor + 4) % 5 } }
    else if cmd == "d" { { ..m, cursor: (m.cursor + 1) % 5 } }
    else if cmd == "z" {
        if m.rolls < 3 { { ..m, mask: toggle(m.mask, m.cursor) } }
        else { warn(m, "No re-rolls left - F stands on ${hand_name(category(m.dice))} +${gain_for(m, category(m.dice)).to_str()}") }
    }
    else if cmd == "1" or cmd == "2" or cmd == "3" or cmd == "4" or cmd == "5" {
        # Digits hold/release that die directly (and move the cursor).
        picked = if cmd == "1" { 0 } else if cmd == "2" { 1 } else if cmd == "3" { 2 } else if cmd == "4" { 3 } else { 4 }
        if m.rolls < 3 { { ..m, cursor: picked, mask: toggle(m.mask, picked) } }
        else { warn(m, "No re-rolls left - F stands on ${hand_name(category(m.dice))} +${gain_for(m, category(m.dice)).to_str()}") }
    }
    else { warn(m, "Unknown command - use the Buttons row below (A/D pick, Z or 1-5 hold, X re-roll, F stand)") }
}

outcome : Model -> Str
outcome = |m|
    if !m.done { "in_progress" }
    else {
        best = high(m.scores)
        leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
        if List.len(leaders) > 1 { "draw" } else { "p${(List.get(leaders, 0) ?? 0).to_str()}" }
    }

cpu : Model -> Bool
cpu = |m| !m.done and m.seat > m.humans

standings : Model -> Str
standings = |m| Str.join_with(List.map(seats, |p|
    "${seat_name(m, p)} ${(List.get(m.scores, p - 1) ?? 0).to_str()}"
), "   ")

settings : Model -> Str
settings = |m|
    if m.done { "Match over  /  [Next match] same table  /  [Rematch] harder CPU  /  [Reset] same table, fresh dice" }
    else if cpu(m) { "${seat_name(m, m.seat)} CPU to play  /  Advance clears every CPU seat  /  Step = one decision" }
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level_name(m.difficulty)}  Assists ${m.assists.to_str()} (Hint/Auto)" }
    else if m.turn >= 28 { "${seat_name(m, m.seat)} to play  /  FINAL ROUND - points double  /  Assists ${m.assists.to_str()}" }
    else if m.turn >= 16 { "${seat_name(m, m.seat)} to play  /  run-in: CPU table sharpened  /  Assists ${m.assists.to_str()}" }
    else { "${seat_name(m, m.seat)} to play  /  Assists ${m.assists.to_str()} (Hint/Auto)" }

leader_line : Model -> Str
leader_line = |m| {
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    names = Str.join_with(List.map(leaders, |p| seat_name(m, p)), ", ")
    mine = (List.get(m.scores, m.seat - 1) ?? 0)
    if best == 0 { "Leader: all tied at 0" }
    else if mine == best and List.len(leaders) > 1 { "Leader: ${names} tied at ${best.to_str()}  /  ${seat_name(m, m.seat)} shares the lead" }
    else if mine == best { "Leader: ${names} at ${best.to_str()}  /  ${seat_name(m, m.seat)} is leading" }
    else { "Leader: ${names} at ${best.to_str()}  /  ${seat_name(m, m.seat)} is ${(best - mine).to_str()} behind" }
}

# Live goal for the seat to play: the score to catch, the points needed
# to tie it, the best total still reachable, and a DANGER warning when
# catching the leader is impossible or only a perfect run can tie.
goal_line : Model -> Str
goal_line = |m| {
    best = high(m.scores)
    mine = (List.get(m.scores, m.seat - 1) ?? 0)
    left = rounds - m.turn / 4
    # A perfect run is +20 a hand, +40 in the doubled final round.
    perfect = if m.turn >= 28 { 40 } else { 20 * (left - 1) + 40 }
    reach = mine + perfect
    if m.done { "Goal: highest total after eight hands each - decided" }
    else if best > 0 and reach < best { "DANGER: ${seat_name(m, m.seat)} cannot catch ${best.to_str()} (max ${reach.to_str()}) - playing for grade and place" }
    else if best > 0 and reach == best and mine < best { "DANGER: ${seat_name(m, m.seat)} can only tie ${best.to_str()} now - every remaining hand must be perfect" }
    else if best == 0 { "Goal: highest total after 8 hands  /  ${seat_name(m, m.seat)} can reach ${reach.to_str()} (${left.to_str()} hands left incl. this one)" }
    else if mine >= best { "Goal: stay on top of ${best.to_str()}  /  ${seat_name(m, m.seat)} can reach ${reach.to_str()} (${left.to_str()} hands left incl. this one)" }
    else if m.turn >= 28 { "Goal: catch ${best.to_str()}  /  ${seat_name(m, m.seat)} needs +${(best - mine + 1).to_str()} this final hand to lead (max +40)" }
    else { "Goal: catch ${best.to_str()}  /  ${seat_name(m, m.seat)} needs +${(best - mine).to_str()} to tie, can reach ${reach.to_str()}" }
}

# Grade for the winning total: S is a table-topping run, D a washout.
grade : U64 -> Str
grade = |total|
    if total >= 80 { "S" } else if total >= 64 { "A" } else if total >= 48 { "B" }
    else if total >= 32 { "C" } else { "D" }

result_line : Model -> Str
result_line = |m| {
    best = high(m.scores)
    leaders = List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == best)
    names = Str.join_with(List.map(leaders, |p| seat_name(m, p)), ", ")
    winner = (List.get(leaders, 0) ?? 0)
    suffix =
        if List.len(leaders) > 1 { " - honours shared, [Rematch] to break it" }
        else if m.humans == 1 and winner == 1 { " - you win!" }
        else if winner > m.humans { " - the CPU table takes it" }
        else { " - a human seat wins" }
    if List.len(leaders) > 1 {
        "DRAW at ${best.to_str()} - ${names} share the title${suffix}  Grade ${grade(best)}"
    } else {
        "WINNER ${names} at ${best.to_str()}${suffix}  Grade ${grade(best)}"
    }
}

view : Model -> Str
view = |m| {
    round = if m.done { rounds } else { m.turn / 4 + 1 }
    table =
        if m.humans == 4 { "4 humans, no CPU" }
        else { "${m.humans.to_str()} human(s) vs ${(4 - m.humans).to_str()} CPU, ${level_name(m.difficulty)}" }
    title = "POKER DICE  Round ${round.to_str()}/8  /  ${table}"
    dice = if m.rolls == 0 { "- - - - -" } else { Str.join_with(List.map(m.dice, |die| die.to_str()), " ") }
    holds = Str.join_with(List.map(slots, |i| if marked(m.mask, i) { "H" } else { "." }), " ")
    picked = (List.get(m.dice, m.cursor) ?? 0)
    held_word = if marked(m.mask, m.cursor) { "held" } else { "free" }
    rerolls = if m.rolls == 0 { 2 } else { 3 - m.rolls }
    line =
        if m.rolls == 0 { "Die  ${(m.cursor + 1).to_str()}   Rolls  0/3   Re-rolls after this: 2" }
        else { "Die  ${(m.cursor + 1).to_str()} shows ${picked.to_str()} (${held_word})   Rolls  ${m.rolls.to_str()}/3   Re-rolls left  ${rerolls.to_str()}" }
    hand = category(m.dice)
    preview =
        if m.done { result_line(m) }
        else if m.rolls == 0 { "${seat_name(m, m.seat)} to roll  /  five of a kind +${(20 * multiplier(m)).to_str()}, bust +0" }
        else if m.rolls >= 3 { "Hand: ${hand_name(hand)} +${gain_for(m, hand).to_str()}   F stand - no re-rolls left" }
        else { "Hand: ${hand_name(hand)} +${gain_for(m, hand).to_str()}   F stand or re-roll" }
    tip =
        if m.done { "Final scores above - [Next match], [Rematch] or [Reset]" }
        else if cpu(m) { "${seat_name(m, m.seat)} is CPU - [Advance CPU] plays every CPU seat" }
        else if m.rolls == 3 or m.mask == 31 { "All set - F stands on this hand" }
        else if m.rolls == 0 and m.path == "" { "Set humans (U) and level (V), then X roll" }
        else if m.rolls == 0 { "X roll all five dice" }
        else { "A/D pick die  Z hold/release  X re-roll the free dice" }
    # Declared verbatim, state-aware: every label is a command update
    # accepts as-is, and no button is offered in a phase where it can
    # only warn (no Roll with all dice held or none left, no Hint/Auto
    # once the assists are spent).
    buttons =
        if m.done { "Buttons: [Next match] [Rematch] [Reset]" }
        else if cpu(m) { "Buttons: [Advance CPU] [Step] [Reset]" }
        else if m.path == "" {
            if m.assists > 0 { "Buttons: [Roll] [Auto] [Humans] [Level] [Reset]" }
            else { "Buttons: [Roll] [Humans] [Level] [Reset]" }
        }
        else if m.rolls == 0 {
            if m.assists > 0 { "Buttons: [Roll] [Auto] [Reset]" } else { "Buttons: [Roll] [Reset]" }
        }
        else if m.rolls >= 3 { "Buttons: [Stand] [Reset]" }
        else if m.mask == 31 {
            if m.assists > 0 { "Buttons: [Left] [Right] [Hold] [Stand] [Hint] [Auto] [Reset]" }
            else { "Buttons: [Left] [Right] [Hold] [Stand] [Reset]" }
        }
        else if m.assists > 0 { "Buttons: [Left] [Right] [Hold] [Roll] [Stand] [Hint] [Auto] [Reset]" }
        else { "Buttons: [Left] [Right] [Hold] [Roll] [Stand] [Reset]" }
    "${title}\n${standings(m)}\n${leader_line(m)}\n${goal_line(m)}\nDice  ${dice}\nHolds  ${holds}\n${line}\n${preview}\n${m.notice}\n${tip}\n${settings(m)}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    phase = outcome(m)
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Poker Dice ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"poker-dice\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    grade_str = if m.done { grade(high(m.scores)) } else { "-" }
    totals = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${totals},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"turns\":${m.turn.to_str()},\"assists\":${m.assists.to_str()},\"grade\":\"${grade_str}\",\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# The tape keeps only rolls and stands. Restore replays it from the seed,
# so every die and score is recomputed, then demands an exact round trip:
# a forged snapshot can only land on a state reachable by real play.
# P2 adds one header digit for the assists left; legacy P1 snapshots
# still restore, with the assists spent (so converting a P2 snapshot
# back to P1 cannot refill them).
snapshot_fmt : Model, Bool -> Str
snapshot_fmt = |m, legacy| {
    seed = m.seed + 10000000000
    head = "${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.mask).to_str()}${m.cursor.to_str()}"
    if legacy { "P1${head}${m.path}" } else { "P2${head}${m.assists.to_str()}${m.path}" }
}

snapshot : Model -> Str
snapshot = |m| snapshot_fmt(m, Bool.False)

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    legacy = Str.starts_with(s, "P1")
    header = if legacy { 18 } else { 19 }
    if ((!legacy) and !Str.starts_with(s, "P2")) or n < header or n > header + 8 * 32 or (n - header) % 2 == 1 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        assists = if legacy { 0 } else { number(bytes, 18, 1) }
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3
            or assists > 3 or (!legacy and n == header and assists != 3) {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty, assists: assists }
            steps = List.map_with_index(List.repeat("", (n - header) / 2), |_v, i| i)
            replay = List.fold(steps, ready, |m, i| {
                code = number(bytes, header + i * 2, 2)
                if m.done { m }
                else if cpu(m) { update(m, 1, "c") }
                else { restore_move(m, code) }
            })
            candidate = position(replay, number(bytes, 15, 2), number(bytes, 17, 1))
            if snapshot_fmt(candidate, legacy) == s { candidate } else { init(0) }
        }
    }
}

# Hands, setup, holds, the re-roll limit, CPU turns and restore oracles.
expect category([1, 1, 1, 1, 1]) == 7 and category([2, 2, 5, 2, 2]) == 6 and category([3, 6, 3, 6, 3]) == 5
expect category([5, 4, 3, 2, 1]) == 4 and category([2, 3, 4, 5, 6]) == 4 and category([1, 2, 3, 4, 6]) == 0
expect category([4, 4, 1, 4, 2]) == 3 and category([5, 2, 5, 2, 1]) == 2 and category([6, 1, 6, 2, 3]) == 1
expect category([]) == 0 and points(7) == 20 and hand_name(4) == "Straight"
expect {
    base = init(3)
    poked = play(base, "uuuvvv?zfadc")
    poked.humans == 4 and poked.difficulty == 2 and poked.path == "" and poked.scores == base.scores
        and Str.contains(poked.notice, "Your turn")
        and play(base, "uuuvvv") == { ..base, humans: 4, difficulty: 2 }
}
expect restore(snapshot(play(init(3), "uuv"))) == play(init(3), "uuv")
expect restore("bad") == init(0) and restore("P1100000000001229100") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.starts_with(wants(init(4)), "{")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect {
    base = init(4)
    outcome({ ..base, done: Bool.True, scores: [2, 4, 4, 1] }) == "draw" and
        outcome({ ..base, done: Bool.True, scores: [2, 3, 6, 1] }) == "p3"
}
expect {
    first = play(init(11), "x")
    held = play(init(11), "xzddzx")
    List.len(first.dice) == 5 and List.all(first.dice, |d| d >= 1 and d <= 6) and
        held.rolls == 2 and held.mask == 5 and (List.get(held.dice, 0) ?? 0) == (List.get(first.dice, 0) ?? 0) and
        (List.get(held.dice, 2) ?? 0) == (List.get(first.dice, 2) ?? 0) and Str.contains(view(play(init(11), "xzddz")), "Holds  H . H . .")
}
expect {
    third = play(init(11), "xxx")
    warned = play(third, "xz")
    third.rolls == 3 and warned.dice == third.dice and warned.path == third.path and
        warned.scores == third.scores and Str.contains(warned.notice, "No re-rolls left") and
        restore(snapshot(third)) == third and
        restore_move(third, 10) == third and Str.contains(view(third), "F stand")
}
expect {
    all = play(init(11), "xzdzdzdzdz")
    warned = play(all, "x")
    all.mask == 31 and warned.mask == 31 and warned.path == all.path and warned.dice == all.dice and
        Str.contains(warned.notice, "All five dice are held") and restore(snapshot(all)) == all
}
expect {
    rolled = play(init(11), "x")
    hand = category(rolled.dice)
    stood = play(rolled, "f")
    poked = play(stood, "fxbuvz")
    stood.scores == [points(hand), 0, 0, 0] and stood.seat == 2 and cpu(stood) and stood.rolls == 0 and
        poked.seat == stood.seat and poked.scores == stood.scores and poked.path == stood.path and
        Str.contains(poked.notice, "CPU turn") and restore(snapshot(stood)) == stood and
        Str.contains(records(stood), "\"cpu\":true") and Str.contains(stood.notice, hand_name(hand))
}
expect {
    base = init(0)
    m = { ..base, dice: [6, 2, 6, 3, 2], rolls: 1 }
    plan(m) == 31 - bit(3) and plan({ ..m, dice: [1, 3, 6, 4, 2] }) == bit(2)
}
expect {
    base = init(0)
    m = { ..base, dice: [1, 3, 6, 4, 2], rolls: 1, difficulty: 3 }
    plan(m) == 31 - bit(2) and straight_draw([6, 5, 3, 2, 2]) == 15 and straight_draw([1, 1, 6, 6, 3]) == 0
}
expect {
    base = init(0)
    easy = auto_move({ ..base, dice: [6, 1, 2, 3, 2], rolls: 1, difficulty: 1 })
    easy.scores == [2, 0, 0, 0] and easy.seat == 2
}
expect {
    pos = play(init(7), "xzdd")
    restore(snapshot(pos)) == pos and pos.cursor == 2 and restore("${snapshot(pos)}4") == init(0)
}

# Every seat plays eight hands. Each state on the way restores exactly.
Trail : { m : Model, ok : Bool }
walk : U64, Str -> Trail
walk = |seed, setup| List.fold(List.repeat("", 160), { m: play(init(seed), setup), ok: Bool.True }, |acc, _v| {
    next = update(acc.m, 1, if cpu(acc.m) { "c" } else if acc.m.rolls == 0 { "x" } else { "f" })
    { m: next, ok: acc.ok and restore(snapshot(next)) == next }
})

finish = walk(2147483645, "v")
expect finish.ok and finish.m.done and !cpu(finish.m) and finish.m.turn == 32
expect {
    poked = play(finish.m, "wxsdcvbf")
    poked.done and poked.scores == finish.m.scores and poked.path == finish.m.path and
        Str.contains(poked.notice, "Match over")
        and update(finish.m, 1, "reset").humans == finish.m.humans
        and update(finish.m, 1, "reset").difficulty == finish.m.difficulty
        and update(finish.m, 1, "reset").seed != finish.m.seed
        and !update(finish.m, 1, "reset").done
}
expect restore("${snapshot(finish.m)}10") == init(0) and outcome(finish.m) != "in_progress"
expect Str.contains(records(finish.m), "poker-dice") and Str.contains(view(finish.m), "Final scores")
expect {
    hotseat = walk(42, "uuuvv")
    hotseat.ok and hotseat.m.done and hotseat.m.humans == 4 and hotseat.m.difficulty == 1 and
        List.all(hotseat.m.scores, |n| n <= 7 * 20 + 40)
}

# Word commands, hint, advance, next match, and the button/leader lines.
expect {
    words = List.fold(
        ["humans", "humans", "level", "roll", "right", "right", "hold", "left", "hold", "roll", "stand"],
        init(11),
        |m, c| update(m, 1, c)
    )
    words == play(init(11), "uuvxddzazxf")
        and update(init(11), 1, "auto") == update(init(11), 1, "b")
        and update(init(11), 1, "difficulty") == update(init(11), 1, "level")
}
expect {
    rolled = play(init(11), "x")
    hinted = update(rolled, 1, "hint")
    (hinted.mask == plan(rolled) or hinted.mask == 31) and Str.contains(hinted.notice, "Hint:")
        and hinted.dice == rolled.dice and hinted.rolls == rolled.rolls
        and Str.contains(update(init(11), 1, "hint").notice, "Roll first")
        and update(init(11), 1, "hint").path == ""
}
expect {
    stood = play(init(11), "xf")
    advanced = update(stood, 1, "advance")
    cpu(stood) and advanced.seat == 1 and advanced.turn == 4 and advanced.rolls == 0
        and update(stood, 1, "cpu") == advanced
        and update(stood, 1, "step") == update(stood, 1, "c")
        and Str.contains(update(init(11), 1, "advance").notice, "Your turn")
        and update(init(11), 1, "advance").path == ""
}
expect {
    done_game = { ..init(41), humans: 3, difficulty: 1, done: Bool.True }
    nxt = update(done_game, 1, "next")
    nxt.seed == 42 and nxt.humans == 3 and nxt.difficulty == 1 and !nxt.done
        and nxt.turn == 0 and nxt.scores == [0, 0, 0, 0]
        and Str.contains(update(init(41), 1, "next").notice, "Finish the match first")
        and update(init(41), 1, "next").path == ""
        and update(finish.m, 1, "next").humans == finish.m.humans
        and update(finish.m, 1, "next").difficulty == finish.m.difficulty
        and !update(finish.m, 1, "next").done
}
expect Str.contains(view(init(1)), "Buttons: [Roll] [Auto] [Humans] [Level] [Reset]")
    and Str.contains(view(init(1)), "Leader:")
    and Str.contains(view(init(1)), "Goal: highest total after 8 hands")
    and Str.contains(view(play(init(11), "x")), "Buttons: [Left] [Right] [Hold] [Roll] [Stand] [Hint] [Auto] [Reset]")
    and Str.contains(view(play(init(11), "xf")), "Buttons: [Advance CPU] [Step] [Reset]")
    and Str.contains(view(finish.m), "Buttons: [Next match] [Rematch] [Reset]")
    and !Str.contains(view(finish.m), "[Roll]")

# Aliases: button labels, synonyms and single keys all agree; a whole
# match played only in words (auto + advance) reaches a result, then a
# rematch escalates the CPU level and that match also plays out.
expect {
    words = List.fold(
        ["Throw", "Right", "keep", "prev", "release", "reroll", "bank"],
        init(11),
        |m, c| update(m, 1, c)
    )
    words == play(init(11), "xdzazxf")
        and update(init(11), 1, "Roll") == update(init(11), 1, "x")
        and update(play(init(11), "x"), 1, "tip") == update(play(init(11), "x"), 1, "hint")
        and update(init(11), 1, "restart").seed == 12
        and update(init(11), 1, "restart").humans == 1
}
expect {
    played = List.fold(List.repeat("", 40), init(9), |m, _v|
        if m.done { m } else if cpu(m) { update(m, 1, "Advance CPU") }
        else if m.rolls == 0 { update(m, 1, "Roll") } else { update(m, 1, "Stand") })
    again = update(played, 1, "rematch")
    replayed = List.fold(List.repeat("", 40), again, |m, _v|
        if m.done { m } else if cpu(m) { update(m, 1, "Advance CPU") }
        else if m.rolls == 0 { update(m, 1, "Roll") } else { update(m, 1, "Stand") })
    played.done and played.turn == 32 and outcome(played) != "in_progress"
        and restore(snapshot(played)) == played
        and again.difficulty == 3 and again.seed == 10 and !again.done
        and Str.contains(again.notice, "difficulty up to Hard")
        and replayed.done and replayed.turn == 32 and restore(snapshot(replayed)) == replayed
}
expect {
    hard = { ..init(5), difficulty: 3, done: Bool.True, scores: [10, 30, 20, 0] }
    capped = update(hard, 1, "Rematch")
    capped.difficulty == 3 and Str.contains(capped.notice, "top table")
        and Str.contains(view(hard), "WINNER C2 at 30")
        and Str.contains(view(hard), "the CPU table takes it")
        and Str.contains(view({ ..hard, scores: [30, 30, 0, 0] }), "DRAW at 30")
        and Str.contains(view({ ..hard, scores: [40, 30, 0, 0] }), "you win!")
}
expect {
    base = init(0)
    straight = { ..base, dice: [2, 3, 4, 5, 6], rolls: 1 }
    hinted = update(straight, 1, "hint")
    hinted.mask == 31 and Str.contains(hinted.notice, "stand on Straight +8")
        and update(hinted, 1, "f").scores == [8, 0, 0, 0]
}
expect {
    early = update(init(3), 1, "stand")
    locked = play(init(3), "xu")
    Str.contains(early.notice, "Roll before standing") and early.path == ""
        and Str.contains(locked.notice, "locked once play starts") and locked.humans == 1
        and Str.contains(view(locked), "Goal:")
}
expect {
    chase = { ..init(0), scores: [4, 18, 0, 0], turn: 4, seat: 1 }
    Str.contains(goal_line(chase), "needs +14 to tie")
        and Str.contains(leader_line(chase), "Leader: C2 at 18")
        and Str.contains(goal_line(chase), "can reach 164")
}

# Assists are finite, reset keeps the table on fresh dice, unknown and
# uppercase/digit commands answer, and the final round scores double.
expect {
    rolled = play(init(11), "x")
    spent = update(update(update(rolled, 1, "Hint"), 1, "Hint"), 1, "Hint")
    refused = update(spent, 1, "Hint")
    spent.assists == 0 and Str.contains(refused.notice, "No assists left")
        and refused.mask == spent.mask and refused.path == spent.path
        and update(init(11), 1, "Auto").assists == 2
        and Str.contains(update({ ..init(11), assists: 0 }, 1, "Auto").notice, "No assists left")
        and update({ ..init(11), assists: 0 }, 1, "Auto").path == ""
        and !Str.contains(view({ ..rolled, assists: 0 }), "[Hint]")
}
expect {
    setup = play(init(11), "uuv")
    fresh = update(setup, 1, "Reset")
    fresh.seed == 12 and fresh.humans == 3 and fresh.difficulty == 3 and fresh.assists == 3
        and fresh.path == "" and Str.contains(fresh.notice, "same table")
        and Str.contains(update(init(11), 1, "bogus").notice, "Unknown command")
        and update(init(11), 1, "bogus").path == ""
        and update(init(11), 1, "X") == update(init(11), 1, "x")
        and play(init(11), "x3").mask == 4 and play(init(11), "x3").cursor == 2
        and play(init(11), "x33").mask == 0
}
expect {
    final_hand = { ..init(0), turn: 28, dice: [6, 6, 6, 6, 6], rolls: 1, path: "10" }
    stood = update(final_hand, 1, "Stand")
    sharpened = auto_move({ ..init(0), seat: 2, difficulty: 1, turn: 16, dice: [6, 1, 2, 3, 2], rolls: 1 })
    early_easy = auto_move({ ..init(0), seat: 2, difficulty: 1, turn: 0, dice: [6, 1, 2, 3, 2], rolls: 1 })
    stood.scores == [40, 0, 0, 0] and Str.contains(stood.notice, "+40")
        and sharpened.rolls == 2 and sharpened.seat == 2
        and early_easy.seat == 3 and grade(80) == "S" and grade(10) == "D"
        and Str.contains(goal_line({ ..init(0), scores: [0, 100, 0, 0], turn: 28 }), "DANGER")
}
expect {
    legacy = restore("P11000000000333100")
    legacy.seed == 3 and legacy.humans == 3 and legacy.difficulty == 3 and legacy.assists == 0
        and restore("P210000000003331002") == init(0)
        and restore("P21000000001112100910") == init(0)
        and Str.contains(view(play(init(11), "xxx")), "Buttons: [Stand] [Reset]")
        and !Str.contains(view(play(init(11), "xxx")), "[Roll]")
        and update(play(init(11), "xf"), 1, "Advance CPU") == update(play(init(11), "xf"), 1, "advance")
        and update(finish.m, 1, "Next match") == update(finish.m, 1, "next")
}

# Button-only play to completion: a full match, then a forced win and
# a forced loss in the doubled final round, all via verbatim labels.
expect {
    full = List.fold(List.repeat("", 40), init(9), |m, _v|
        if m.done { m } else if cpu(m) { update(m, 1, "Advance CPU") }
        else if m.rolls == 0 { update(m, 1, "Roll") } else { update(m, 1, "Stand") })
    full.done and full.turn == 32 and outcome(full) != "in_progress"
        and restore(snapshot(full)) == full
}
expect {
    won = List.fold(List.repeat("", 12), { ..init(7), scores: [100, 0, 0, 0], turn: 28 }, |m, _v|
        if m.done { m } else if cpu(m) { update(m, 1, "Advance CPU") }
        else if m.rolls == 0 { update(m, 1, "Roll") } else { update(m, 1, "Stand") })
    lost = List.fold(List.repeat("", 12), { ..init(7), scores: [0, 100, 0, 0], turn: 28 }, |m, _v|
        if m.done { m } else if cpu(m) { update(m, 1, "Advance CPU") }
        else if m.rolls == 0 { update(m, 1, "Roll") } else { update(m, 1, "Stand") })
    won.done and outcome(won) == "p1" and Str.contains(view(won), "WINNER P1")
        and Str.contains(view(won), "Grade S") and Str.contains(view(won), "you win!")
        and lost.done and outcome(lost) == "p2" and Str.contains(view(lost), "WINNER C2")
        and Str.contains(view(lost), "the CPU table takes it")
}

# Oracle (R4.16): records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
}
