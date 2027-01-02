# Pebble Sow. Pools 0..2 run right along the bottom, 4..6 left
# along the top. Banks 3 and 7 belong to A and B respectively.
# Solo arcade: you are A, the CPU plays B and replies immediately
# (including its bonus turns), so a quarter buys a full match.
# Next after a match raises the CPU level (deeper lookahead);
# Reset replays at the level you have reached.
import lib.RocText
import primitives.Cohort

Landing : { pools : List(U64), last : U64 }
Model : {
    difficulty : Str,
    pools : List(U64),
    cursor : U64,
    side : Str,
    moves : List(U64),
    outcome : Str,
    note : Str,
    level : U64,
    hints : U64,
    hint_at : U64,
    notice : Str,
}
Pick : { col : U64, value : U64, found : Bool }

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
    difficulty: "normal",
    pools: [2, 2, 2, 0, 2, 2, 2, 0],
    cursor: 1,
    side: "A",
    moves: [],
    outcome: "in_progress",
    note: "Bank last for a bonus turn",
    level: 1,
    hints: 0,
    hint_at: 99,
    notice: "",
}

at : List(U64), U64 -> U64
at = |pools, i| match List.get(pools, i) {
    Ok(n) => n
    Err(_) => 0
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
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
    facing = if i <= 6 { 6 - i } else { 0 }
    if !own {
        land.pools
    } else if at(land.pools, i) == 1 and at(land.pools, facing) > 0 {
        pile = at(land.pools, bank) + 1 + at(land.pools, facing)
        cleared = put(put(land.pools, i, 0), facing, 0)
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
            moves = List.concat(m.moves, [col])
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
            note = if done { "Swept both rows - Next for a harder CPU, Reset to replay" }
                else if land.last == bank { "${m.side} banked last! Sow again" }
                else if caught != land.pools { "${m.side} captured the facing pool" }
                else { "Bank last for a bonus turn" }
            { ..m, pools: pools, cursor: col, moves: moves, side: side, outcome: outcome, note: note }
        }
    }

# CPU (side B) evaluation at level 1: banked pebbles dominate, then
# pebbles still on its row, then keeping the turn by banking last.
cpu_score : Model -> U64
cpu_score = |m| {
    bonus = if m.side == "B" and m.outcome == "in_progress" { 5 } else { 0 }
    at(m.pools, 7) * 20 + total(m.pools, 4) + bonus
}

# Two-sided evaluations for deeper CPU levels and for hints. The
# 1000 bias keeps every subtraction positive: banks and rows hold
# at most 12 pebbles, so the subtrahend never tops 12*20+12+500.
eval_b : Model -> U64
eval_b = |m| {
    bonus = if m.side == "B" and m.outcome == "in_progress" { 5 } else { 0 }
    won = if m.outcome == "B" { 500 } else { 0 }
    lost = if m.outcome == "A" { 500 } else { 0 }
    1000 + at(m.pools, 7) * 20 + total(m.pools, 4) + bonus + won - (at(m.pools, 3) * 20 + total(m.pools, 0) + lost)
}

eval_a : Model -> U64
eval_a = |m| {
    bonus = if m.side == "A" and m.outcome == "in_progress" { 5 } else { 0 }
    won = if m.outcome == "A" { 500 } else { 0 }
    lost = if m.outcome == "B" { 500 } else { 0 }
    1000 + at(m.pools, 3) * 20 + total(m.pools, 0) + bonus + won - (at(m.pools, 7) * 20 + total(m.pools, 4) + lost)
}

# Minimax over sowing columns; the side to move picks its own best.
search : Model, U64 -> U64
search = |m, depth|
    if depth == 0 or m.outcome != "in_progress" {
        eval_b(m)
    } else {
        start = if m.side == "B" { 0 } else { 9999 }
        folded = List.fold([0, 1, 2], { best: start, found: False }, |acc, col| {
            i = if m.side == "A" { col } else { 6 - col }
            if at(m.pools, i) == 0 {
                acc
            } else {
                value = search(commit(m, col), depth - 1)
                better = if m.side == "B" { value > acc.best } else { value < acc.best }
                if !acc.found or better { { best: value, found: True } } else { acc }
            }
        })
        if folded.found { folded.best } else { eval_b(m) }
    }

depth_for : U64 -> U64
depth_for = |level| match level {
    2 => 3
    3 => 4
    4 => 5
    _ => 6
}

cpu_col : Model -> U64
cpu_col = |m|
    if m.level <= 1 {
        List.fold([0, 1, 2], { col: 0, score: 0 }, |best, col|
            if at(m.pools, 6 - col) == 0 {
                best
            } else {
                score = cpu_score(commit(m, col))
                if score > best.score { { col: col, score: score } } else { best }
            }).col
    } else {
        depth = depth_for(m.level)
        List.fold([0, 1, 2], { col: 0, score: 0 }, |best, col|
            if at(m.pools, 6 - col) == 0 {
                best
            } else {
                score = search(commit(m, col), depth - 1)
                if score > best.score { { col: col, score: score } } else { best }
            }).col
    }

# Reply until the turn comes back to A (bonus turns included).
# Fuel bounds the recursion; 8 replies is far past any real chain.
cpu_turn : Model, U64 -> Model
cpu_turn = |m, fuel|
    if fuel == 0 or m.outcome != "in_progress" or m.side != "B" {
        m
    } else {
        cpu_turn(commit(m, cpu_col(m)), fuel - 1)
    }

# One player sow plus the CPU reply. `commit` stays pure so
# snapshot replay (which records both sides' moves) is unchanged.
solo : Model, U64 -> Model
solo = |m, col| { ..cpu_turn(commit(m, col), 8), cursor: col, notice: "" }

fresh : U64 -> Model
fresh = |level| { ..init(0), level: level }

# Reset keeps the level reached; Next (only after a match) raises
# it, capped at 5, where a rematch still starts a fresh board.
reset_match : Model -> Model
reset_match = |m| fresh(m.level)

next_match : Model -> Model
next_match = |m|
    if m.outcome == "in_progress" {
        { ..m, notice: "Finish this match first - Next unlocks a harder CPU (no turn used)." }
    } else {
        fresh(if m.level >= 5 { 5 } else { m.level + 1 })
    }

sow_pit : Model, U64 -> Model
sow_pit = |m, col|
    if m.outcome != "in_progress" {
        { ..m, notice: "Match over - Next for a harder CPU, Reset to replay (no turn used)." }
    } else if at(m.pools, col) == 0 {
        { ..m, cursor: col, notice: "Pit ${(col + 1).to_str()} is empty - pick a pit with pebbles (no turn used)." }
    } else {
        solo(m, col)
    }

move_cursor : Model, Bool -> Model
move_cursor = |m, left|
    if m.outcome != "in_progress" {
        { ..m, notice: "Match over - Next for a harder CPU, Reset to replay (no turn used)." }
    } else if left and m.cursor == 0 {
        { ..m, notice: "Already at Pit 1, the left end (no turn used)." }
    } else if !left and m.cursor >= 2 {
        { ..m, notice: "Already at Pit 3, the right end (no turn used)." }
    } else if left {
        { ..m, cursor: m.cursor - 1, notice: "" }
    } else {
        { ..m, cursor: m.cursor + 1, notice: "" }
    }

# A hint simulates each pit plus the CPU reply and picks the best
# resulting bank/row for A. Three per match, 2 score points each;
# asking again on the same board repeats the paid hint for free.
best_hint : Model -> Pick
best_hint = |m|
    List.fold([0, 1, 2], { col: m.cursor, value: 0, found: False }, |best, col|
        if at(m.pools, col) == 0 {
            best
        } else {
            value = eval_a(solo(m, col))
            if !best.found or value > best.value {
                { col: col, value: value, found: True }
            } else {
                best
            }
        })

use_hint : Model -> Model
use_hint = |m|
    if m.outcome != "in_progress" {
        { ..m, notice: "Match over - no hint needed. Next or Reset (no turn used)." }
    } else if m.hints >= 3 and !(m.hint_at == List.len(m.moves)) {
        { ..m, notice: "Hints used up (3/3) - trust the board (no turn used)." }
    } else {
        pick = best_hint(m)
        if !pick.found {
            { ..m, notice: "No pit can be sown right now (no turn used)." }
        } else {
            pre = commit(m, pick.col)
            gain = if at(pre.pools, 3) >= at(m.pools, 3) { at(pre.pools, 3) - at(m.pools, 3) } else { 0 }
            reason = if pre.outcome == "A" { "it wins the match" }
                else if pre.outcome == "draw" { "it forces at least the draw" }
                else if pre.side == "A" { "it banks last for a bonus turn" }
                else if gain > 1 { "it captures ${(gain - 1).to_str()} opposite plus the last pebble" }
                else if pre.outcome == "B" { "least bad - every line lets the CPU finish ahead" }
                else { "best bank and row after the CPU reply" }
            repeat = m.hint_at == List.len(m.moves) and m.hints > 0
            shown = if repeat { m.hints } else { m.hints + 1 }
            cost = if repeat { "already paid" } else { "-2 score" }
            text = "Hint ${shown.to_str()}/3 (${cost}): sow Pit ${(pick.col + 1).to_str()} - ${reason}. Cursor moved there."
            { ..m, cursor: pick.col, hints: shown, hint_at: List.len(m.moves), notice: text }
        }
    }

# Canonicalise input before it can touch moves or a snapshot:
# lowercase, collapse whitespace and -/_ separators, trim, and
# strip one pair of surrounding brackets, so "[Pit 2]", "PIT  2"
# and "pit-2" are the same command. Anything not on the whitelist
# (unknown words, extra words) is refused with a notice.
canonical_bytes : List(U8) -> List(U8)
canonical_bytes = |bytes| {
    folded = List.fold(bytes, { out: [], spaced: True }, |acc, byte| {
        lowered = if byte >= 65 and byte <= 90 { byte + 32 } else { byte }
        flat = if lowered == 9 or lowered == 10 or lowered == 13 or lowered == 45 or lowered == 95 { 32 } else { lowered }
        if flat == 32 {
            if acc.spaced { acc } else { { out: List.concat(acc.out, [32]), spaced: True } }
        } else {
            { out: List.concat(acc.out, [flat]), spaced: False }
        }
    })
    if folded.spaced and List.len(folded.out) > 0 {
        List.sublist(folded.out, { start: 0, len: List.len(folded.out) - 1 })
    } else {
        folded.out
    }
}

strip_brackets : List(U8) -> List(U8)
strip_brackets = |bytes| {
    size = List.len(bytes)
    if size >= 2 and byte_at(bytes, 0) == 91 and byte_at(bytes, size - 1) == 93 {
        List.sublist(bytes, { start: 1, len: size - 2 })
    } else {
        bytes
    }
}

canonical : Str -> Str
canonical = |key| RocText.text_of(canonical_bytes(strip_brackets(canonical_bytes(Str.to_utf8(key)))))

help_text : Str
help_text = "Help: sow Pit 1-3 (or a/d to move, x to sow). Bank last for a bonus turn. Land alone opposite CPU pebbles to capture them. Most banked at the sweep wins. Hint: 3 per match, -2 score each. Next after a match raises the CPU level; Reset keeps your level."

unknown_notice : Str -> Str
unknown_notice = |cmd|
    if cmd != "" and List.len(Str.to_utf8(cmd)) <= 24 {
        "Not understood: '${cmd}' - no turn used. Try Pit 1, Hint, or Help."
    } else {
        "Not understood - no turn used. Try Pit 1, Hint, or Help."
    }

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, pid, key|
    if pid == 0 {
        m
    } else {
        cmd = canonical(key)
        if cmd == "tick" { m }
        else if cmd == "reset" or cmd == "restart" { reset_match(m) }
        else if cmd == "next" or cmd == "rematch" or cmd == "again" or cmd == "continue" { next_match(m) }
        else if cmd == "help" or cmd == "?" or cmd == "rules" { { ..m, notice: help_text } }
        else if cmd == "hint" or cmd == "tip" { use_hint(m) }
        else if cmd == "a" or cmd == "left" or cmd == "<" { move_cursor(m, True) }
        else if cmd == "d" or cmd == "right" or cmd == ">" { move_cursor(m, False) }
        else if cmd == "x" or cmd == "sow" or cmd == "play" or cmd == "confirm" or cmd == "enter" { sow_pit(m, m.cursor) }
        else if cmd == "1" or cmd == "pit 1" or cmd == "pit1" or cmd == "pool 1" or cmd == "pool1" { sow_pit(m, 0) }
        else if cmd == "2" or cmd == "pit 2" or cmd == "pit2" or cmd == "pool 2" or cmd == "pool2" { sow_pit(m, 1) }
        else if cmd == "3" or cmd == "pit 3" or cmd == "pit3" or cmd == "pool 3" or cmd == "pool3" { sow_pit(m, 2) }
        else { { ..m, notice: unknown_notice(cmd) } }
    }

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${m.side} to sow" }
    else if m.outcome == "draw" { "Draw" }
    else { "${m.outcome} wins" }

row : Model, Str -> Str
row = |m, side|
    List.fold([0, 1, 2], "", |s, col| {
        i = if side == "A" { col } else { 6 - col }
        n = RocText.zero_pad(at(m.pools, i), 2)
        if m.side == side and m.cursor == col and m.outcome == "in_progress" {
            "${s}[${n}]"
        } else {
            "${s} ${n} "
        }
    })

goal_of : Model -> Str
goal_of = |m| {
    a = at(m.pools, 3)
    b = at(m.pools, 7)
    if m.outcome != "in_progress" {
        "${status(m)} - final banks A ${a.to_str()}, B ${b.to_str()}. Next raises the CPU level."
    } else if a > b {
        "you lead ${a.to_str()}-${b.to_str()} - protect it; most banked at the sweep wins."
    } else if a == b {
        "tied ${a.to_str()}-${b.to_str()} - bank one more than the CPU before a row empties."
    } else {
        "you trail ${a.to_str()}-${b.to_str()} - need ${(b - a + 1).to_str()} net banked to lead."
    }
}

# Danger is read off this board: what the CPU could do if it moved
# now, plus sweep and clock pressure. It is a warning to disturb
# the board, not a promise about the reply after your sow.
danger_of : Model -> Str
danger_of = |m|
    if m.outcome != "in_progress" {
        "none - match over. Next for a harder CPU, Reset to replay this level."
    } else {
        threat = List.fold([0, 1, 2], { capture: 0, bonus: False, sweep: False }, |acc, col|
            if at(m.pools, 6 - col) == 0 {
                acc
            } else {
                pre = commit({ ..m, side: "B", outcome: "in_progress" }, col)
                gain = if at(pre.pools, 7) >= at(m.pools, 7) { at(pre.pools, 7) - at(m.pools, 7) } else { 0 }
                captured = if pre.outcome == "in_progress" and gain > 1 and gain > acc.capture { gain } else { acc.capture }
                {
                    capture: captured,
                    bonus: acc.bonus or (pre.outcome == "in_progress" and pre.side == "B"),
                    sweep: acc.sweep or pre.outcome != "in_progress",
                }
            })
        if threat.sweep {
            "CPU can force the sweep on this board - change the rows before it replies."
        } else if threat.capture > 0 {
            "CPU has a capture worth ${threat.capture.to_str()} on this board - sow to disturb it."
        } else if threat.bonus {
            "CPU can bank last for a bonus turn on this board."
        } else if total(m.pools, 0) <= 2 {
            "your row holds only ${total(m.pools, 0).to_str()} - if it empties, the CPU row sweeps to B."
        } else if List.len(m.moves) >= 42 {
            clock = if List.len(m.moves) <= 48 { 48 - List.len(m.moves) } else { 0 }
            "sweep clock: ${clock.to_str()} sows left before both rows bank."
        } else if at(m.pools, 7) > at(m.pools, 3) {
            "CPU leads the banks ${at(m.pools, 7).to_str()}-${at(m.pools, 3).to_str()} - captures swing it fastest."
        } else {
            "none immediate - no CPU capture or bonus is loaded on this board."
        }
    }

# Score: 10 per banked pebble, 25 for a win (10 a draw), 10 per
# CPU level above 1 on a win, minus 2 per hint. Guarded at zero.
score_of : Model -> U64
score_of = |m| {
    result = if m.outcome == "A" { 25 } else if m.outcome == "draw" { 10 } else { 0 }
    level_bonus = if m.outcome == "A" and m.level > 1 { (m.level - 1) * 10 } else { 0 }
    points = at(m.pools, 3) * 10 + result + level_bonus
    cost = m.hints * 2
    if points >= cost { points - cost } else { 0 }
}

grade_of : Model -> Str
grade_of = |m|
    if m.outcome == "in_progress" {
        "in play"
    } else if score_of(m) >= 105 {
        "S"
    } else if score_of(m) >= 85 {
        "A"
    } else if score_of(m) >= 65 {
        "B"
    } else if score_of(m) >= 45 {
        "C"
    } else {
        "D"
    }

buttons_of : Model -> Str
buttons_of = |m|
    if m.outcome == "in_progress" {
        "[Pit 1] [Pit 2] [Pit 3] [Hint] [Reset] [Help]"
    } else {
        "[Next] [Reset] [Help]"
    }

view : Model -> Str
view = |m| {
    banks = "Banks A ${at(m.pools, 3).to_str()}  B ${at(m.pools, 7).to_str()}   Sow ${List.len(m.moves).to_str()}/48"
    scored = if m.outcome == "in_progress" {
        "Score ${score_of(m).to_str()} (provisional, hints ${m.hints.to_str()}/3)"
    } else {
        "Score ${score_of(m).to_str()}  Grade ${grade_of(m)}  Hints ${m.hints.to_str()}/3"
    }
    grid = "B < ${row(m, "B")}\nA > ${row(m, "A")}"
    prompt = if m.notice != "" { "! ${m.notice}" } else { "a/d move   x sow   or type a button label" }
    "PEBBLE SOW   ${status(m)}   Level ${m.level.to_str()}/5\nGOAL: ${goal_of(m)}\nDANGER: ${danger_of(m)}\n${banks}   ${scored}\n${grid}\n${m.note}\n${prompt}\nButtons: ${buttons_of(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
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
    a = at(m.pools, 3)
    b = at(m.pools, 7)
    "{\"turns\":${List.len(m.moves).to_str()},\"a_score\":${a.to_str()},\"b_score\":${b.to_str()},\"level\":${m.level.to_str()},\"hints\":${m.hints.to_str()},\"score\":${score_of(m).to_str()},\"app_result\":{\"app_id\":\"pebble-sow\",\"result_kind\":\"match\",\"players\":[\"A\",\"CPU\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# Two decimal digits per code. The base is the legacy P1 format
# (cursor, then both sides' sowing choices) and is emitted byte
# for byte whenever level/hints are at their defaults, so old
# saves restore unchanged. Non-default setup adds an additive
# X suffix: level, hints used, and the move count of the last
# paid hint (99 = none). The transient notice is not saved.
# Replaying a canonical transcript also validates moves that
# depend on earlier turns and rejects trailing data.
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
    start = "P1${RocText.zero_pad(m.cursor, 2)}"
    base = List.fold(m.moves, start, |s, n| "${s}${RocText.zero_pad(n, 2)}")
    if m.level == 1 and m.hints == 0 and m.hint_at == 99 {
        base
    } else {
        "${base}X${RocText.zero_pad(m.level, 2)}${RocText.zero_pad(m.hints, 2)}${RocText.zero_pad(m.hint_at, 2)}"
    }
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    suffixed = size >= 11 and byte_at(bytes, size - 7) == 88
    base_size = if suffixed { size - 7 } else { size }
    level = if suffixed { number(bytes, size - 6) } else { 1 }
    hints = if suffixed { number(bytes, size - 4) } else { 0 }
    hint_at = if suffixed { number(bytes, size - 2) } else { 99 }
    setup_bad = level < 1 or level > 5 or hints > 3 or (hint_at != 99 and hint_at > 48)
        or (hints == 0 and hint_at != 99) or (hints > 0 and hint_at == 99)
        or (suffixed and level == 1 and hints == 0 and hint_at == 99)
    if base_size < 4 or base_size > 100 or base_size % 2 != 0 or setup_bad {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (base_size - 4) / 2), |_slot, i| number(bytes, 4 + i * 2))
        replay = List.fold(actions, { ..init(0), level: level, hints: hints, hint_at: hint_at }, commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor }
        frozen = List.len(replay.moves) != List.len(actions)
        hint_bad = hint_at != 99 and hint_at > List.len(replay.moves)
        stranded = replay.outcome == "in_progress" and replay.side != "A"
        if cursor >= 3 or frozen or hint_bad or stranded or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, RocText.text_of([byte])))

# Greedy line against the CPU: bank, then sow 2, 0, 1, 2. The CPU
# captures its way to a 7-5 win; the match always terminates.
finish = play("xdxaaxdxdx")

# Winning line at level 1: pits 2, 3, 2, 2 bank last, capture,
# and sweep to an 8-4 win.
win = play("xdxaxx")

leveled = update(finish, 1, "[Next]")

expect finish.outcome == "B" and Str.contains(records(finish), "\"outcome\":\"B\"")
expect finish.pools == [0, 0, 0, 5, 0, 0, 0, 7] and List.len(finish.moves) == 7 and grade_of(finish) == "C"
expect win.outcome == "A" and win.pools == [0, 0, 0, 8, 0, 0, 0, 4] and grade_of(win) == "S"
expect Str.contains(records(win), "\"outcome\":\"A\"") and restore(snapshot(win)) == { ..win, notice: "" }
expect update(finish, 1, "reset") == init(0) and update(win, 1, "[Reset]") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("P19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)
expect play("x").side == "A" and List.len(play("x").moves) == 1
expect play("xax").pools == [1, 2, 4, 1, 2, 0, 0, 2] and play("xax").side == "A"
expect List.len(play("xdx").moves) == 4 and play("xdx").side == "A"
expect {
    before = play("xdx")
    restore(snapshot(before)) == before
}
expect sow([0, 0, 0, 0, 0, 0, 0, 0], 6, 8, 7).pools == [2, 1, 1, 1, 1, 1, 1, 0]
expect restore("P1010101") == init(0)

# Buttons: exact rows per state, and every label works as input.
expect Str.contains(view(init(0)), "Buttons: [Pit 1] [Pit 2] [Pit 3] [Hint] [Reset] [Help]")
expect Str.contains(view(finish), "Buttons: [Next] [Reset] [Help]")
expect Str.contains(view(init(0)), "GOAL: tied 0-0") and Str.contains(view(init(0)), "DANGER: CPU can bank last")
expect update(init(0), 1, "[Pit 1]").cursor == 0 and List.len(update(init(0), 1, "[Pit 1]").moves) == 3
expect update(init(0), 1, "[Pit 2]").cursor == 1 and List.len(update(init(0), 1, "[Pit 2]").moves) == 1
expect update(init(0), 1, "[Pit 3]").cursor == 2 and List.len(update(init(0), 1, "[Pit 3]").moves) == 4
expect update(init(0), 1, "[Hint]").hints == 1 and update(init(0), 1, "[Hint]").cursor == 1
expect Str.contains(update(init(0), 1, "[Hint]").notice, "sow Pit 2")
expect Str.contains(update(init(0), 1, "[Help]").notice, "bonus turn")
expect update(play("xdx"), 1, "[Reset]") == init(0)
expect leveled.level == 2 and leveled.pools == init(0).pools and leveled.hints == 0
expect Str.contains(update(finish, 1, "[Help]").notice, "bonus turn")

# Canonical input: case, brackets, spacing and aliases agree;
# unknown or extra words are refused visibly with no turn used.
expect update(init(0), 1, "[HINT]") == update(init(0), 1, "hint")
expect update(init(0), 1, "  Pit   2 ") == update(init(0), 1, "pit2")
expect update(init(0), 1, "2") == update(init(0), 1, "[Pit 2]")
expect update(init(0), 1, "pit-3") == update(init(0), 1, "[Pit 3]")
expect Str.contains(update(init(0), 1, "bogus").notice, "Not understood")
expect update(init(0), 1, "bogus").moves == [] and update(init(0), 1, "bogus").pools == init(0).pools
expect update(init(0), 1, "hint please").hints == 0
expect Str.contains(update(init(0), 1, "pit 1 extra").notice, "Not understood")
expect List.len(update(init(0), 1, "pit 1 extra").moves) == 0
expect Str.contains(update(play("x"), 1, "x").notice, "empty")
expect update(play("x"), 1, "x").moves == play("x").moves
expect update(play("x"), 1, "x").pools == play("x").pools
expect Str.contains(update(update(init(0), 1, "a"), 1, "a").notice, "Pit 1")

# Dead ends are refused, hints are capped and costed, and the
# same-board hint repeat is free.
expect Str.contains(update(finish, 1, "x").notice, "Match over")
expect update(finish, 1, "x").moves == finish.moves
expect Str.contains(update(init(0), 1, "[Next]").notice, "Finish this match first")
expect update(init(0), 1, "next").level == 1 and update(init(0), 1, "next").moves == []
expect update(finish, 1, "hint").hints == 0
expect update(update(init(0), 1, "hint"), 1, "[Hint]").hints == 1
expect update({ ..init(0), hints: 3, hint_at: 0 }, 1, "hint").hints == 3
expect Str.contains(update({ ..init(0), hints: 3, hint_at: 99 }, 1, "hint").notice, "used up")
expect score_of({ ..finish, hints: 2 }) == score_of(finish) - 4

# Reset preserves the level setup; Next escalates and the deeper
# CPU still replies and hands the turn back.
expect update(leveled, 1, "reset") == leveled
expect update(update(leveled, 1, "[Pit 1]"), 1, "[Reset]").level == 2
expect update(update(leveled, 1, "[Pit 1]"), 1, "[Reset]").pools == init(0).pools
expect update(leveled, 1, "[Pit 1]").side == "A" and update(leveled, 1, "[Pit 1]").outcome == "in_progress"
expect update(update(win, 1, "next"), 1, "reset").level == 2

# Legacy snapshots restore byte-compatibly; the additive X suffix
# carries non-default setup and rejects inconsistent values.
expect snapshot(finish) == "P10201020200000102" and restore("P10201020200000102") == finish
expect restore("P101") == init(0) and restore("P101").level == 1
expect snapshot(leveled) == "P101X020099" and restore("P101X020099") == leveled
expect snapshot(update(init(0), 1, "hint")) == "P101X010100"
expect restore(snapshot(update(init(0), 1, "hint"))) == { ..update(init(0), 1, "hint"), notice: "" }
expect restore("P101X060099") == init(0) and restore("P101X010199") == init(0)
expect restore("P101X010000") == init(0) and restore("P101X01010000") == init(0)
expect restore("P10100") == init(0)

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
