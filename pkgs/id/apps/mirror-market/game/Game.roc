# Mirror Market: trade reflections until your row of stalls mirrors the north row.
#
# A street market has a row of stalls on each side. Every stall hangs a sign
# with its ware (a letter) and the way the sign faces (< or >). Your south row
# must be the reflection of the north row: the same stalls read right to left,
# with every sign turned the other way.
#
# A trade picks two stalls and mirrors the span between them: the stalls in it
# swap ends and every sign in it turns around. Picking the same stall twice
# turns just that one sign. Trading the same pair twice puts the display back.
#
# The Tutorial is a four-stall street, two trades from solved, dealt in
# eight seed variants (seed 0 is the original street; the ware rotation,
# facings, and the two mixing spans all turn with the seed). Normal
# (five stalls) and Hard (six) are dealt from the seed: the north row is
# shuffled, the south row starts as its reflection and is mixed by Par random
# trades, more if it would end one trade from solved. Mixing by trades is the
# proof that every street has a legal solution.
#
# GOAL: match the Mirror row within the trade limit (twice par plus two);
# running out of trades loses the street. Every trade ever made counts
# toward the limit and the score, even one taken back with Undo, a hint
# costs 50 points (at most two on the Tutorial, three otherwise, and
# re-asking for the hint already staged is free; hint debt survives
# Reset, a loss, and a snapshot, so peeking then resetting cannot shed
# it), and each Reset is a new
# attempt costing 100 points on a solve, so none of them can be farmed for
# a clean record. Winning deals the next seed one level harder via Next.
#
# Stall values are the ware times two plus the facing: 0 for < and 1 for >.
import kit.Tape
import rng.Rng
import lib.RocText
import lib.RocList
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, north : List(U64), south : List(U64), goal : List(U64),
    par : U64, cursor : U64, pick : U64, stack : List(U64), phase : Str, path : Str, hints : U64,
    spent : U64, resets : U64, hint_pick : U64, note : Str,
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

max_path : U64
max_path = 600

seed_count : U64
seed_count = 90


## ---- reflections ---------------------------------------------------------------

## Turn a sign around.
turn : U64 -> U64
turn = |v| if v % 2 == 0 { v + 1 } else { v - 1 }

## Mirror the stalls from lo to hi: they swap ends and every sign turns.
mirror_span : List(U64), U64, U64 -> List(U64)
mirror_span = |row, lo, hi| List.map_with_index(row, |v, k| if k >= lo and k <= hi { turn(List.get(row, lo + hi - k) ?? 0) } else { v })

## The north row read right to left with every sign turned.
target_of : List(U64) -> List(U64)
target_of = |north| {
    n = List.len(north)
    List.map_with_index(north, |_v, i| turn(List.get(north, n - 1 - i) ?? 0))
}

## One trade from the goal.
near : List(U64), List(U64) -> Bool
near = |row, goal| {
    n = List.len(row)
    List.any(RocList.indices(n), |i| List.any(RocList.indices(n), |j| j >= i and mirror_span(row, i, j) == goal))
}

## ---- dealing --------------------------------------------------------------------

Dealt : { rng : U64, row : List(U64) }

shuffle : List(U64), U64, List(U64) -> Dealt
shuffle = |pool, rng, acc|
    if List.is_empty(pool) {
        { rng, row: acc }
    } else {
        d = Rng.park_miller_sample(rng, List.len(pool))
        picked = List.get(pool, d.index) ?? 0
        rest = List.concat(List.take_first(pool, d.index), List.drop_first(pool, d.index + 1))
        shuffle(rest, d.rng, List.append(acc, picked))
    }

face : List(U64), U64, U64, List(U64) -> Dealt
face = |wares, i, rng, acc|
    if i >= List.len(wares) {
        { rng, row: acc }
    } else {
        d = Rng.park_miller_sample(rng, 2)
        face(wares, i + 1, d.rng, List.append(acc, (List.get(wares, i) ?? 0) * 2 + d.index))
    }

Scrambled : { row : List(U64), used : U64 }

## Random trades, never the same pair twice in a row, until `left` are used and
## the row is neither solved nor one trade from solved.
scramble : List(U64), List(U64), U64, U64, U64, U64 -> Scrambled
scramble = |row, goal, rng, left, last_lo, last_hi|
    if left == 0 and row != goal and !near(row, goal) {
        { row, used: 0 }
    } else {
        n = List.len(row)
        a = Rng.park_miller_sample(rng, n)
        b = Rng.park_miller_sample(a.rng, n)
        lo = if a.index < b.index { a.index } else { b.index }
        hi = if a.index < b.index { b.index } else { a.index }
        if lo == last_lo and hi == last_hi {
            scramble(row, goal, b.rng, left, last_lo, last_hi)
        } else {
            rest = scramble(mirror_span(row, lo, hi), goal, b.rng, if left > 0 { left - 1 } else { 0 }, lo, hi)
            { row: rest.row, used: rest.used + 1 }
        }
    }

Deal : { north : List(U64), south : List(U64), par : U64 }

tutorial_north : List(U64)
tutorial_north = [1, 2, 5, 6]

## Tutorial mixing spans by seed % 8, each pair packed as
## ((inner_lo * 4 + inner_hi) * 4 + outer_lo) * 4 + outer_hi. Every pair's
## composition differs from every single mirror span (wares are distinct),
## so no variant starts solved or one trade from solved. Seed 0 packs the
## original (1, 2) then (0, 3) and deals tutorial_north unchanged.
tutorial_spans : List(U64)
tutorial_spans = [99, 27, 39, 19, 179, 35, 115, 22]

deal : U64, U64 -> Deal
deal = |seed, difficulty|
    if difficulty == 1 {
        north = List.map(RocList.indices(4), |i| ((i + seed) % 4) * 2 + (1 + i + seed) % 2)
        code = List.get(tutorial_spans, seed % 8) ?? 99
        goal = target_of(north)
        inner = mirror_span(goal, code / 64, (code / 16) % 4)
        { north, south: mirror_span(inner, (code / 4) % 4, code % 4), par: 2 }
    } else {
        n = if difficulty == 2 { 5 } else { 6 }
        k = if difficulty == 2 { 3 } else { 5 }
        wares = shuffle(RocList.indices(n), seed * 3 + difficulty + 1, [])
        faced = face(wares.row, 0, wares.rng, [])
        goal = target_of(faced.row)
        mixed = scramble(goal, goal, faced.rng, k, n, n)
        { north: faced.row, south: mixed.row, par: mixed.used }
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    dealt = deal(s, difficulty)
    {
        seed: s, difficulty, north: dealt.north, south: dealt.south, goal: target_of(dealt.north),
        par: dealt.par, cursor: 0, pick: List.len(dealt.north), stack: [], phase: "in_progress", path: "", hints: 0,
        spent: 0, resets: 0, hint_pick: 0, note: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules ------------------------------------------------------------------------

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Tutorial" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

stalls : Model -> U64
stalls = |m| List.len(m.south)

## Trades ever made this attempt, including ones Undo took back: undoing
## restores the row, never the trade count, limit, score, or grade.
trades : Model -> U64
trades = |m| m.spent

## Solve within this many trades or the street is lost. Par is a legal
## solution length, so twice par plus two is generous but reachable.
trade_limit : Model -> U64
trade_limit = |m| 2 * m.par + 2

trades_left : Model -> U64
trades_left = |m| if m.spent >= trade_limit(m) { 0 } else { trade_limit(m) - m.spent }

hint_limit : Model -> U64
hint_limit = |m| if m.difficulty == 1 { 2 } else { 3 }

## The level may change only before any trade or hint, so it cannot be
## used to walk away from a spoiled attempt (resets are kept across it).
can_level : Model -> Bool
can_level = |m| m.phase == "in_progress" and m.spent == 0 and m.hints == 0

picking : Model -> Bool
picking = |m| m.pick < stalls(m)

matching : Model -> U64
matching = |m| List.count_if(RocList.indices(stalls(m)), |i| List.get(m.south, i) == List.get(m.goal, i))

## ---- play -------------------------------------------------------------------------

## Record a canonical key and its feedback note, unless the tape is full
## (a full tape is already won or lost, and Reset/Next still work there).
## Every note is set by a key on the tape, so a replay shows the same note.
noted : Model, Str, Str -> Model
noted = |m, key, note|
    if Str.count_utf8_bytes(m.path) >= max_path { m } else { { ..m, path: "${m.path}${key}", note } }

step : Model, Str -> Model
step = |m, key| {
    n = stalls(m)
    cursor = if key == "a" { (m.cursor + n - 1) % n } else { (m.cursor + 1) % n }
    { ..m, cursor, hint_pick: 0, note: "", path: "${m.path}${key}" }
}

## Hint: pick the span whose mirror leaves the most stalls matching
## (smallest span on ties) and stage it: pick/cursor set, Trade makes it.
## A hint costs 50 points in the recorded score; asking again for the span
## already staged by a hint is free, and hints run out (see hint_limit).
hint : Model -> Model
hint = |m| {
    n = stalls(m)
    best = List.fold(RocList.indices(n), { lo: 0, hi: 0, gain: 0 - 1.I64 }, |acc, lo|
        List.fold(RocList.indices(n), acc, |inner, hi|
            if hi < lo {
                inner
            } else {
                gain = List.count_if(RocList.indices(n), |i| List.get(mirror_span(m.south, lo, hi), i) == List.get(m.goal, i)).to_i64_wrap()
                if gain > inner.gain { { lo, hi, gain } } else { inner }
            }))
    gain = best.gain.to_u64_wrap()
    if m.hints >= hint_limit(m) {
        noted(m, "h", "NOTICE: No hints left on this street (${hint_limit(m).to_str()} used). Trade, Undo, or Reset.")
    } else if m.hint_pick == 1 and picking(m) and m.pick == best.lo and m.cursor == best.hi {
        noted(m, "h", "That hint is already staged: Trade mirrors stalls ${(best.lo + 1).to_str()}-${(best.hi + 1).to_str()}. No extra charge.")
    } else {
        warn = if gain <= matching(m) { " No single trade improves matching; this is the least-bad span." } else { "" }
        { ..m, pick: best.lo, cursor: best.hi, hints: m.hints + 1, hint_pick: 1, path: "${m.path}h",
            note: "Hint (-50 pts): Trade stalls ${(best.lo + 1).to_str()}-${(best.hi + 1).to_str()} to match ${gain.to_str()} of ${n.to_str()}.${warn} Undo lets go." }
    }
}

## Trade picks one end of a span; Trade again mirrors the span to the
## cursor and spends one trade, win or lose checked on that trade.
choose : Model -> Model
choose = |m|
    if !picking(m) {
        { ..m, pick: m.cursor, hint_pick: 0, path: "${m.path}x",
            note: "Picked stall ${(m.cursor + 1).to_str()}. Move, then Trade the other end (same stall turns one sign). Undo lets go." }
    } else {
        lo = if m.pick < m.cursor { m.pick } else { m.cursor }
        hi = if m.pick < m.cursor { m.cursor } else { m.pick }
        south = mirror_span(m.south, lo, hi)
        spent = m.spent + 1
        traded = { ..m, south, spent, pick: stalls(m), hint_pick: 0, stack: List.append(m.stack, lo * 16 + hi), path: "${m.path}x", note: "" }
        if south == m.goal {
            { ..traded, phase: "won", note: "Every stall mirrors the north row. Trade done! Solved in ${spent.to_str()} trades. Next deals a harder street; Reset replays this one." }
        } else if spent >= trade_limit(m) {
            { ..traded, phase: "lost", note: "Out of trades (${trade_limit(m).to_str()} spent) with ${matching(traded).to_str()} of ${stalls(m).to_str()} matching. Street lost - Reset retries the same street." }
        } else {
            { ..traded, note: "Traded stalls ${(lo + 1).to_str()}-${(hi + 1).to_str()}: ${matching(traded).to_str()} of ${stalls(m).to_str()} match, ${trades_left(traded).to_str()} trades left." }
        }
    }

## Undo drops a picked end, else trades the last span again, which takes
## it back. The spent trade is never refunded.
undo : Model -> Model
undo = |m|
    if picking(m) {
        { ..m, pick: stalls(m), hint_pick: 0, path: "${m.path}u", note: "Let go of stall ${(m.pick + 1).to_str()}. No trade spent." }
    } else if List.is_empty(m.stack) {
        noted(m, "u", "NOTICE: Nothing to undo yet. Trade a span first.")
    } else {
        top = List.last(m.stack) ?? 0
        back = { ..m, south: mirror_span(m.south, top / 16, top % 16), stack: List.drop_last(m.stack, 1), hint_pick: 0, path: "${m.path}u", note: "" }
        { ..back, note: "Took back stalls ${(top / 16 + 1).to_str()}-${(top % 16 + 1).to_str()}: ${matching(back).to_str()} of ${stalls(m).to_str()} match. The trade still counts (${m.spent.to_str()} spent)." }
    }

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## One `r` on the tape per reset, so the attempt count (and its 100-point
## cost on a solve) survives a snapshot and cannot be cycled away: Level
## keeps the resets, only Next to a new street clears them.
reset_path : U64 -> Str
reset_path = |n| if n == 0 { "" } else { "r${reset_path(n - 1)}" }

reset_note : U64 -> Str
reset_note = |resets| "Attempt ${(resets + 1).to_str()} on this street. Each reset costs 100 pts on a solve."

## Hint debt on the tape: one `!` per hint already spent, after the `r`
## codes, so a snapshot replay rebuilds the carried debt exactly and
## Reset (or a loss then Reset) never refreshes the hint allowance.
## Debt is capped by hint_limit, since hints themselves are.
debt_path : U64 -> Str
debt_path = |n| if n == 0 { "" } else { "!${debt_path(n - 1)}" }

debt_note : U64, U64 -> Str
debt_note = |resets, hints| "Attempt ${(resets + 1).to_str()} on this street: ${hints.to_str()} hint(s) of debt carried over (-50 pts each; Reset does not refresh hints)."

restart : Model, U64, U64 -> Model
restart = |m, seed, difficulty|
    { ..start(seed, difficulty), resets: m.resets, hints: m.hints, path: "${reset_path(m.resets)}${debt_path(m.hints)}",
        note: if m.hints > 0 { debt_note(m.resets, m.hints) } else if m.resets == 0 { "" } else { reset_note(m.resets) } }

reset : Model -> Model
reset = |m|
    if m.resets >= 90 {
        noted(m, "~", "NOTICE: Reset limit reached on this street. Solve it, or Next after a win.")
    } else {
        k = m.resets + 1
        { ..start(m.seed, m.difficulty), resets: k, hints: m.hints, path: "${reset_path(k)}${debt_path(m.hints)}",
            note: if m.hints > 0 { debt_note(k, m.hints) } else { reset_note(k) } }
    }

help_note : Model -> Str
help_note = |m| "GOAL: make Yours match Mirror within ${trade_limit(m).to_str()} trades. Left/Right move, Trade picks then mirrors a span, Hint stages a span (-50, debt survives Reset), Undo takes back a trade (it still counts), Level before any trade/hint, Reset is a new attempt (-100 on a solve), Next after a win. Grades S-F; a loss is F."

## Buttons, the text box, and the Quake terminal all send the same words:
## matching is case-insensitive and trimmed, and every alias canonicalises
## onto one tape key, so a snapshot replays exactly what was played.
## Unknown and blocked commands answer with a note instead of silence.
update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    word = if raw_key == " " { "x" } else { RocText.lowercase(RocText.trim(raw_key)) }
    key = if word == "a" or word == "left" or word == "<" { "a" }
        else if word == "d" or word == "right" or word == ">" { "d" }
        else if word == "x" or word == "trade" or word == "pick" or word == "enter" or word == "confirm" or word == "action" or word == "space" or word == "select" { "x" }
        else if word == "u" or word == "undo" or word == "back" { "u" }
        else if word == "h" or word == "hint" { "h" }
        else if word == "v" or word == "level" or word == "difficulty" { "v" }
        else if word == "n" or word == "next" or word == "continue" { "n" }
        else if word == "r" or word == "reset" or word == "restart" or word == "retry" { "r" }
        else if word == "g" or word == "help" or word == "goal" or word == "?" { "g" }
        else if word == "~" and m.resets >= 90 { "~" }
        else if word == "!" and m.phase == "in_progress" and m.resets > 0 and m.spent == 0 and !picking(m) and List.is_empty(m.stack) and m.hints < hint_limit(m) { "!" }
        else { "q" }
    if key == "r" or key == "~" { reset(m) }
    else if key == "!" { capped({ ..m, hints: m.hints + 1, path: "${m.path}!", note: debt_note(m.resets, m.hints + 1) }) }
    else if key == "g" { capped(noted(m, "g", help_note(m))) }
    else if key == "q" { capped(noted(m, "q", "ERROR: Unknown command. Use Left, Right, Trade, Hint, Undo, Level, Reset, Next, or Help (A/D/X/H/U/V/R/N/G).")) }
    else if key == "n" and m.phase == "won" { start(m.seed + 1, if m.difficulty < 3 { m.difficulty + 1 } else { 3 }) }
    else if key == "n" { capped(noted(m, "n", "NOTICE: Next opens after a win. Solve within ${trade_limit(m).to_str()} trades, or Reset to retry.")) }
    else if m.phase != "in_progress" {
        capped(noted(m, key, if m.phase == "won" { "NOTICE: Street already solved. Next deals a harder street; Reset replays this one." } else { "NOTICE: Street already lost. Reset retries the same street." }))
    }
    else if key == "v" and can_level(m) { restart(m, m.seed, 1 + m.difficulty % 3) }
    else if key == "v" { capped(noted(m, "v", "NOTICE: Level locks after the first trade or hint. Reset retries this street at this level.")) }
    else if key == "a" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(choose(m)) }
    else if key == "u" { capped(undo(m)) }
    else if key == "h" { capped(hint(m)) }
    else { m }
}

wants : Model -> Str
wants = |_m| "{}"

## Recorded score: 500 for a solve, plus 25 for every trade under twice
## the par, minus 50 per hint and 100 per reset, floored at 100 so a win
## always beats a loss (0). Hints and resets are never free.
points : Model -> U64
points = |m| {
    bonus = if trades(m) >= 2 * m.par { 0 } else { 25 * (2 * m.par - trades(m)) }
    gross = 500 + bonus
    cost = m.hints * 50 + m.resets * 100
    if m.phase != "won" { 0 } else if gross > cost + 100 { gross - cost } else { 100 }
}

## Live score while playing: 100 per matching stall, -25 per trade over
## par, -50 per hint, -100 per reset (floored at 0). On a win it is the
## recorded score; on a loss it is 0.
live_score : Model -> U64
live_score = |m| {
    over = if trades(m) > m.par { (trades(m) - m.par) * 25 } else { 0 }
    base = matching(m) * 100
    cost = over + m.hints * 50 + m.resets * 100
    if m.phase == "won" { points(m) }
    else if m.phase == "lost" { 0 }
    else if base > cost { base - cost } else { 0 }
}

## S-F, both ends reachable: S is a clean par solve, D/E/F are solves
## after 3-4 / 5-9 / 10+ resets, and a loss is F.
grade : Model -> Str
grade = |m|
    if m.phase == "lost" { "F" }
    else if m.phase != "won" { "-" }
    else if trades(m) <= m.par and m.hints == 0 and m.resets == 0 { "S" }
    else if trades(m) <= m.par + 1 and m.hints <= 1 and m.resets == 0 { "A" }
    else if trades(m) <= 2 * m.par and m.resets <= 1 { "B" }
    else if m.resets <= 2 { "C" }
    else if m.resets <= 4 { "D" }
    else if m.resets <= 9 { "E" }
    else { "F" }

## ---- view -------------------------------------------------------------------------

sign : U64 -> Str
sign = |v| {
    arrow = if v % 2 == 1 { ">" } else { "<" }
    "  ${arrow}${RocText.text_of([(v / 2).to_u8_wrap() + 65])}"
}

row_text : Str, List(U64) -> Str
row_text = |label, row| "${label}${Str.join_with(List.map(row, sign), "")}"

in_span : Model, U64 -> Bool
in_span = |m, i| picking(m) and ((i >= m.pick and i <= m.cursor) or (i >= m.cursor and i <= m.pick))

marker_text : Model -> Str
marker_text = |m| {
    cells = List.map(RocList.indices(stalls(m)), |i|
        if i == m.cursor { "  ^^" }
        else if picking(m) and i == m.pick { "  **" }
        else if in_span(m, i) { "  --" }
        else { "    " })
    "        ${Str.join_with(cells, "")}"
}

match_text : Model -> Str
match_text = |m| {
    cells = List.map(RocList.indices(stalls(m)), |i| if List.get(m.south, i) == List.get(m.goal, i) { "  ok" } else { "  .." })
    "Match   ${Str.join_with(cells, "")}"
}

stall_text : Model -> Str
stall_text = |m| {
    cells = List.map(RocList.indices(stalls(m)), |i| "   ${(i + 1).to_str()}")
    "Stall   ${Str.join_with(cells, "")}"
}

## The message line is the note the last command left, or a hint worked
## out from the state; either way a replay shows the same line.
notice : Model -> Str
notice = |m|
    if m.note != "" { m.note }
    else if m.phase == "won" { "Every stall mirrors the north row. Trade done! Grade ${grade(m)}." }
    else if m.phase == "lost" { "Out of trades. Reset retries the same street." }
    else if picking(m) { "Now Trade the other end of the span to mirror it. Undo lets go." }
    else if m.spent == 0 and m.hints == 0 { "Make Yours match Mirror: the north row read right to left, every sign turned. Level changes difficulty before any trade or hint." }
    else { "A trade swaps the ends of a span and turns every sign in it. Trading it again puts it back, but still spends a trade." }

## Declared controls, verbatim for the default-controls deck: every label
## is a command update accepts exactly as typed, in the phase shown.
## Undo appears only when there is a pick or a trade to take back, Level
## only before the first trade/hint, Reset once an attempt is under way,
## Hint only while hints remain.
buttons : Model -> Str
buttons = |m|
    if m.phase == "won" { "Buttons: [Next] [Reset] [Help]" }
    else if m.phase == "lost" { "Buttons: [Reset] [Help]" }
    else {
        undo_btn = if picking(m) or !List.is_empty(m.stack) { " [Undo]" } else { "" }
        hint_btn = if m.hints < hint_limit(m) { " [Hint]" } else { "" }
        level_btn = if can_level(m) { " [Level]" } else { "" }
        reset_btn = if m.spent > 0 or m.hints > 0 or m.resets > 0 { " [Reset]" } else { "" }
        "Buttons: [Left] [Right] [Trade]${hint_btn}${undo_btn}${level_btn}${reset_btn} [Help]"
    }

danger : Model -> Str
danger = |m|
    if m.phase != "in_progress" { "" }
    else if trades_left(m) <= 2 { "  DANGER: trades left ${trades_left(m).to_str()} of ${trade_limit(m).to_str()}" }
    else if trades(m) > m.par { "  DANGER: over par, score and grade falling" }
    else if m.hints >= hint_limit(m) { "  DANGER: no hints left" }
    else { "" }

view : Model -> Str
view = |m| {
    lines = [
        "MIRROR MARKET  ${level_name(m)}  Score ${live_score(m).to_str()} pts  Grade ${grade(m)}",
        "GOAL: make Yours match Mirror within ${trade_limit(m).to_str()} trades (par ${m.par.to_str()}). Out of trades loses the street.",
        stall_text(m),
        row_text("North   ", m.north),
        row_text("Mirror  ", m.goal),
        row_text("Yours   ", m.south),
        marker_text(m),
        match_text(m),
        "Trades ${trades(m).to_str()}/${trade_limit(m).to_str()}  Par ${m.par.to_str()}  Hints ${m.hints.to_str()}/${hint_limit(m).to_str()}  Resets ${m.resets.to_str()}  Matching ${matching(m).to_str()} of ${stalls(m).to_str()}${danger(m)}",
        notice(m),
        buttons(m),
        "Keys: A/D or Left/Right move, X/Trade pick+mirror, H Hint, U Undo, V Level, R Reset, N Next, G Help. Case-insensitive.",
    ]
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level_name(m)
    ar_pts = points(m).to_str()
    ar_trades = trades(m)
    ar_elig_json = if m.hints == 0 { "true" } else { "false" }
    ar_summary = "Mirror Market ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"mirror-market\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${ar_trades.to_str()},\"hints\":${m.hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"trades\":${ar_trades.to_str()},\"par\":${m.par.to_str()},\"limit\":${trade_limit(m).to_str()},\"stalls\":${stalls(m).to_str()},\"hints\":${m.hints.to_str()},\"resets\":${m.resets.to_str()},\"matching\":${matching(m).to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ---------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

commands : Model, List(Str) -> Model
commands = |m, words| List.fold(words, m, |acc, word| update(acc, 1, word))

# The header holds the seed and the level; the tape holds every accepted
# input as one canonical key, so restore deals the same street and replays
# every trade. Legacy MM1 tapes (only a/d/x/u/h keys) restore unchanged;
# q/g/v/n/r/~ are additive codes for unknown, help, blocked level/next,
# reset attempts, and the reset cap; ! is the carried hint-debt code,
# accepted only on a fresh attempt after a reset, so it can only ever
# add debt, never shed it.
snapshot : Model -> Str
snapshot = |m| Tape.write("MM1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "MM1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests ------------------------------------------------------------------------

## Seed 0 on Normal: mirror stalls 1 to 4, then 2 to 3, then turn stall 2.
route_zero : Str
route_zero = "dxdddxaaxdxaxx"

## The tutorial, reached with V twice before play: mirror all four, then the middle two.
route_tutorial : Str
route_tutorial = "vvxdddxaaxdx"

## Seed 0 on Hard, five trades.
route_hard : Str
route_hard = "vxxxddddxaaxdddxaaaxdxdxx"

expect turn(0) == 1 and turn(7) == 6 and mirror_span([1, 2, 5, 6], 0, 3) == [7, 4, 3, 0] and mirror_span([1, 2, 5, 6], 2, 2) == [1, 2, 4, 6]
expect target_of(tutorial_north) == [7, 4, 3, 0] and near([1, 2, 5, 6], [7, 4, 3, 0]) and !near([1, 4, 3, 6], [7, 4, 3, 0])
expect {
    tut = start(0, 1)
    tut.north == tutorial_north and tut.south == [1, 4, 3, 6] and tut.par == 2 and deal(1, 1) == deal(41, 1) and deal(0, 1) != deal(1, 1)
}
expect {
    m = init(0)
    m.north == [4, 3, 7, 0, 8] and m.south == [9, 4, 7, 2, 0] and m.goal == [9, 1, 6, 2, 5] and m.par == 3 and matching(m) == 2
}
expect init(5).north == [4, 0, 6, 9, 2] and init(5).south == [0, 8, 7, 2, 5] and init(5).par == 4
expect {
    h = start(0, 3)
    h.north == [7, 0, 4, 3, 9, 11] and h.south == [2, 0, 6, 9, 11, 5] and h.par == 5
}
expect start(1, 3).north == [1, 6, 5, 3, 8, 11] and start(1, 3).south == [10, 0, 8, 4, 2, 6]
# Every dealt street is unsolved and at least two trades away.
expect List.all(RocList.indices(seed_count), |s| {
    d = deal(s, 2)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par >= 3
})
expect List.all(RocList.indices(seed_count), |s| {
    d = deal(s, 3)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par == 5
})
expect List.count_if(RocList.indices(seed_count), |s| deal(s, 2).par == 4) == 5
expect {
    out = play(init(0), route_zero)
    out.phase == "won" and trades(out) == 3 and points(out) == 575 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_tutorial)
    out.phase == "won" and out.difficulty == 1 and trades(out) == 2 and points(out) == 550 and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), route_hard)
    out.phase == "won" and out.difficulty == 3 and trades(out) == 5 and points(out) == 625
}
# Trading the same pair twice puts the display back.
expect {
    twice = play(init(0), "xdxaxdx")
    twice.south == init(0).south and trades(twice) == 2 and play(init(0), "xxxx").south == init(0).south
}
expect play(init(0), "xx").south == [8, 4, 7, 2, 0] and trades(play(init(0), "xx")) == 1
expect {
    back = play(init(0), "xdxu")
    back.south == init(0).south and back.stack == [] and trades(back) == 1 and play(init(0), "xu").pick == 5 and play(init(0), "u").path == "u" and Str.contains(play(init(0), "u").note, "Nothing to undo")
}
expect play(init(0), "xddda").pick == 0 and in_span(play(init(0), "xddd"), 2) and !in_span(play(init(0), "xddd"), 4)
expect play(init(0), "dddddddd").cursor == 3 and play(init(0), "a").cursor == 4 and play(init(0), "dq").path == "dq" and Str.contains(play(init(0), "dq").note, "Unknown command")
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and stalls(harder) == 6 and play(harder, "dv").difficulty == 1 and play(init(0), "vvv") == init(0) and play(init(0), "xxv").difficulty == 2 and Str.contains(play(init(0), "xxv").note, "Level locks")
}
expect Str.contains(view(init(0)), "North     <C  >B  >D  <A  <E\nMirror    >E  >A  <D  <B  >C\nYours     >E  <C  >D  <B  <A\n          ^^")
expect Str.contains(view(init(0)), "Match     ok  ..  ..  ok  ..\nTrades 0/8  Par 3  Hints 0/3  Resets 0  Matching 2 of 5")
expect Str.contains(view(play(init(0), "xdd")), "          **  --  ^^") and Str.contains(view(play(init(0), "x")), "Undo lets go")
expect update(play(init(0), route_zero), 1, "Reset").resets == 1 and update(play(init(0), route_zero), 1, "Reset").south == init(0).south and Str.contains(update(play(init(0), route_zero), 1, "x").note, "already solved")
expect update(play(init(0), "vvx"), 1, "reset").difficulty == 1 and update(play(init(0), "vvx"), 1, "reset").resets == 1 and update(play(init(0), "vvx"), 1, "reset").south == start(0, 1).south
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxdxu"))) == play(init(5), "vxdxu")
expect restore("${snapshot(play(init(0), "x"))}q") == play(init(0), "xq") and restore("${snapshot(play(init(0), "x"))}z") == init(0)
expect restore("MM1104") == init(0) and restore("MM1002") == init(0) and restore("MM1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":575") and Str.contains(view(play(init(0), route_zero)), "Trade done!")

# Hint stages the best span, costs score, and replays through the snapshot.
expect {
    hinted = play(init(0), "h")
    hinted.hints == 1 and picking(hinted) and restore(snapshot(hinted)) == hinted
}
expect {
    solved = play(init(0), "hxhxhx")
    solved.phase == "won" and trades(solved) == 3 and points(solved) == 425 and grade(solved) == "B"
}
# Live score is nonzero before the solve; buttons declared in view.
expect live_score(init(0)) == 200 and Str.contains(view(init(0)), "Buttons: [Left] [Right] [Trade] [Hint] [Level] [Help]") and Str.contains(view(init(0)), "GOAL: make Yours match Mirror within 8 trades")
# Next after a win deals the next seed one level harder; aliases work.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.seed == 1 and nxt.difficulty == 3 and nxt.phase == "in_progress" and grade(won) == "S"
}
expect update(init(0), 1, "Right").cursor == 1 and update(init(0), 1, " HINT ").hints == 1 and update(init(0), 1, ">").cursor == 1 and update(init(0), 1, "<").cursor == 4

# Win to completion through the declared Buttons labels exactly as typed,
# and through upper-case single letters; both canonicalise to the same tape.
expect {
    by_buttons = commands(init(0), ["Right", "Trade", "Right", "Right", "Right", "Trade", "Left", "Left", "Trade", "Right", "Trade", "Left", "Trade", "Trade"])
    by_buttons.phase == "won" and points(by_buttons) == 575 and by_buttons == play(init(0), route_zero) and play(init(0), "DXDDDXAAXDXAXX") == by_buttons
}
expect Str.contains(view(play(init(0), route_zero)), "Buttons: [Next] [Reset] [Help]")
# Lose to completion: eight single-stall trades spend the whole limit.
expect {
    lost = play(init(0), "xxxxxxxxxxxxxxxx")
    lost.phase == "lost" and trades(lost) == 8 and trade_limit(lost) == 8 and points(lost) == 0 and live_score(lost) == 0 and restore(snapshot(lost)) == lost and Str.contains(view(lost), "Buttons: [Reset] [Help]") and Str.contains(view(lost), "Street lost")
}
expect {
    lost = play(init(0), "xxxxxxxxxxxxxxxx")
    retry = update(lost, 1, "Reset")
    retry.seed == 0 and retry.difficulty == 2 and retry.resets == 1 and retry.south == init(0).south and retry.phase == "in_progress" and Str.contains(update(lost, 1, "Help").note, "GOAL") and Str.contains(update(lost, 1, "Trade").note, "already lost")
}
# Solving on the very last trade still wins (Tutorial limit is six).
expect {
    out = play(init(0), "vvxxxxxxxxxdddxaaxdx")
    out.phase == "won" and trades(out) == 6 and trade_limit(out) == 6 and points(out) == 500 and grade(out) == "C" and restore(snapshot(out)) == out
}
expect Str.contains(view(play(init(0), "xxxxxxxx")), "DANGER: over par") and Str.contains(view(play(init(0), "xxxxxxxxxxxx")), "DANGER: trades left 2 of 8")
# Undo restores the row but never refunds the spent trade: redoing the
# same span (a steps the cursor back to stall 1 first) lands on the
# pre-undo row, but both trades count.
expect {
    redone = play(init(0), "xdxuaxdx")
    redone.south == play(init(0), "xdx").south and redone.south == [5, 8, 7, 2, 0] and trades(redone) == 2 and Str.contains(play(init(0), "xdxu").note, "still counts")
}
# Hints: re-asking for the staged span is free, hints run out, cost is real.
expect play(init(0), "hh").hints == 1 and Str.contains(play(init(0), "h").note, "Trade stalls 2-5 to match 3 of 5") and Str.contains(play(init(0), "hh").note, "No extra charge")
expect {
    capped_hints = play(init(0), "huhuhuh")
    capped_hints.hints == 3 and Str.contains(capped_hints.note, "No hints left") and restore(snapshot(capped_hints)) == capped_hints
}
# Reset farming: a reset solve pays 100 and caps the grade, and cycling
# Level after a reset cannot shed the attempt count.
expect {
    out = play(init(0), "r${route_zero}")
    out.phase == "won" and out.resets == 1 and points(out) == 475 and grade(out) == "B" and restore(snapshot(out)) == out
}
expect {
    out = play(init(0), "rvvv${route_zero}")
    out.phase == "won" and out.difficulty == 2 and out.resets == 1 and points(out) == 475 and restore(snapshot(out)) == out
}
# Blocked and unknown commands answer, and replay through the snapshot.
expect {
    out = commands(init(0), ["bogus", "Help", "Next"])
    out.path == "qgn" and Str.contains(commands(init(0), ["bogus"]).note, "Unknown command") and Str.contains(out.note, "Next opens after a win") and restore(snapshot(out)) == out
}
# Legacy MM1 tapes restore; Next escalates and then holds at Hard.
expect restore("MM1102${route_zero}").phase == "won" and points(restore("MM1102${route_zero}")) == 575 and points(restore("MM1102hxhxhx")) == 425
expect {
    hard_won = play(init(0), route_hard)
    nxt = update(hard_won, 1, "Next")
    nxt.seed == 1 and nxt.difficulty == 3 and nxt.resets == 0 and nxt.phase == "in_progress"
}
# Buttons track the phase: Undo/Reset appear once there is something to
# take back or retry, Level disappears after the first trade.
expect Str.contains(view(play(init(0), "x")), "Buttons: [Left] [Right] [Trade] [Hint] [Undo] [Level] [Help]")
expect Str.contains(view(play(init(0), "xx")), "Buttons: [Left] [Right] [Trade] [Hint] [Undo] [Reset] [Help]")

# Tutorial seed variants: seed 1 (and 41) deal a different street, still
# two trades from solved, and every seed's variant is unsolved, not one
# trade away, with distinct wares.
expect deal(1, 1).north == [2, 5, 6, 1] and deal(1, 1).south == [6, 1, 2, 5] and deal(1, 1).par == 2
expect List.all(RocList.indices(seed_count), |sd| {
    d = deal(sd, 1)
    goal = target_of(d.north)
    d.south != goal and !near(d.south, goal) and d.par == 2 and List.len(d.north) == 4
})
expect {
    out = play(init(1), "vvddxdxaaaxdx")
    out.phase == "won" and out.difficulty == 1 and trades(out) == 2 and points(out) == 550 and grade(out) == "S" and restore(snapshot(out)) == out
}
# Hint debt survives Reset: peek, reset, solve clean still pays the hint
# and the reset, and the debt rides the snapshot tape as `!`.
expect {
    peeked = play(init(0), "hr")
    out = play(peeked, route_zero)
    peeked.hints == 1 and peeked.resets == 1 and peeked.path == "r!" and Str.contains(peeked.note, "debt carried over") and restore(snapshot(peeked)) == peeked and out.phase == "won" and points(out) == 425 and grade(out) == "B" and restore(snapshot(out)) == out
}
# Hint debt is capped and never refreshes: three hints, reset, and the
# Hint button is gone and a fourth hint is refused.
expect {
    out = play(init(0), "huhuhurh")
    out.hints == 3 and out.resets == 1 and Str.contains(out.note, "No hints left") and Str.contains(view(out), "Buttons: [Left] [Right] [Trade] [Reset] [Help]") and restore(snapshot(out)) == out
}
# Hint debt survives a loss: hint, spend all eight trades, reset, debt stays.
expect {
    lost = play(init(0), "hxxxxxxxxxxxxxxx")
    retry = update(lost, 1, "Reset")
    lost.phase == "lost" and lost.hints == 1 and grade(lost) == "F" and retry.hints == 1 and retry.resets == 1 and retry.phase == "in_progress" and restore(snapshot(retry)) == retry
}
# Grades D, E, and F are reachable on wins after many resets; the points
# floor does not rescue the grade.
expect {
    d_grade = play(init(0), "rrr${route_zero}")
    e_grade = play(init(0), "rrrrr${route_zero}")
    f_grade = play(init(0), "rrrrrrrrrr${route_zero}")
    d_grade.phase == "won" and grade(d_grade) == "D" and points(d_grade) == 275 and grade(e_grade) == "E" and points(e_grade) == 100 and grade(f_grade) == "F" and points(f_grade) == 100 and restore(snapshot(f_grade)) == f_grade
}
# Junk and blocked commands are loud and change no game state: row, pick,
# trades, and hints all stand.
expect {
    junk = commands(init(0), ["Trade", "bogus", "Next"])
    junk.south == init(0).south and junk.pick == 0 and trades(junk) == 0 and junk.hints == 0 and Str.contains(commands(init(0), ["bogus"]).note, "ERROR: Unknown command") and Str.contains(junk.note, "NOTICE: Next opens after a win")
}
# The debt code is not a free command: `!` on a fresh street is junk,
# and after a reset it can only add debt.
expect play(init(0), "!").hints == 0 and play(init(0), "!").path == "q" and play(init(0), "r!").hints == 1 and play(init(0), "r!").resets == 1
# Lose to completion through the declared Buttons labels exactly as typed.
expect {
    lost = commands(init(0), ["Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade", "Trade"])
    lost.phase == "lost" and trades(lost) == 8 and grade(lost) == "F" and Str.contains(view(lost), "Buttons: [Reset] [Help]") and restore(snapshot(lost)) == lost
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

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"mirror-market\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
