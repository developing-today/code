import lib.RocJson
import kit.RunEnvelope
import rng.Rng
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Trio Drop: a one-player falling-block puzzle with pieces of three squares.
#
# Pieces fall into a well six columns wide and fourteen rows deep. There are
# two shapes, a straight bar of three and a corner of three, and the next
# one is drawn from a xorshift generator seeded by the host, so every peer
# drops the same pieces. A piece falls one row every few host ticks (ten at
# first, one fewer for each level, never fewer than two); a level is five
# cleared rows. When it cannot fall any further it locks in place, every
# full row clears, and the next piece appears at the top. The round is
# lost when a new piece has no room. Clearing one, two or three rows at
# once scores 100, 300 or 500 times the level plus the round; each soft-dropped row
# scores 1 and each hard-dropped row 2.
#
# Movement is the witness for held-key timing: a tap moves the piece one
# column, while a held key moves it once at once, waits three ticks (the
# delayed auto shift) and then moves it one column every tick (the auto
# repeat rate) until it is released. Only the key pressed last is held.
#
# The goal is to clear 12 lines before the well fills; winning deals a
# harder next round (three more lines, faster fall, richer clears), while
# losing retries the round on a new well with the fall eased. Reset and
# Next after a loss re-deal the round attempt-salted, so the piece order
# is never the one just played, and a retry win caps at grade B. A hint
# suggests a landing column for 25 points, once per piece; unpaid hint
# debt (capped at 75) survives Reset, Quit, Next and restore, so a hint
# can never be farmed for free. Quit forfeits the round at grade F.
#
# Inputs (case-insensitive, bracketed button labels included): "a"/"left"
# and "d"/"right" taps, "left+"/"right+" and "left-"/"right-" for a key
# going down and up, "w"/"rotate"/"turn" to turn clockwise (nudging off a
# wall or a block when it has to), "s"/"down" for a soft drop, "x"/"drop"
# for a hard drop, "hint", "pause", "help", "time.tick" events (or
# "tick"), "next" after the round, "reset", and "quit". Anything else, or
# a known command unavailable in the current state, is answered with a
# loud ERROR notice and moves nothing.
#
# ABI drift audit (2026-12-26T03:19:32Z): pure Roc game module exporting `Game.program`
# (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) with no
# direct C FFI shims; verified aligned with `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

Model : {
    seed : U64,
    rng : U64,
    board : List(U64),
    kind : Str,
    upcoming : Str,
    rot : U64,
    px : U64,
    py : U64,
    held : Str,
    hold : U64,
    fall : U64,
    lines : U64,
    score : U64,
    ticks : U64,
    phase : Str,
    round : U64,
    hinted : U64,
    debt : U64,
    attempt : U64,
    ease : U64,
    forfeit : U64,
    notice : Str,
    difficulty : Str,
    refused_caps : List(Str),
}

Cell : { cx : U64, cy : U64 }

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

well_width : U64
well_width = 6

well_depth : U64
well_depth = 14

## Ticks a key is held before it repeats, and ticks between repeats.
delayed_shift : U64
delayed_shift = 3

repeat_rate : U64
repeat_rate = 1

spawn_x : U64
spawn_x = 2

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]

columns : List(U64)
columns = [0, 1, 2, 3, 4, 5]

empty_board : List(U64)
empty_board = List.repeat(0, 84)

## The squares of a piece in a three-by-three box, by turn. The bar lies
## flat or stands up; the corner turns through all four.
shape : Str, U64 -> List(Cell)
shape = |kind, rot|
    if kind == "I" {
        if rot % 2 == 0 {
            [{ cx: 0, cy: 0 }, { cx: 1, cy: 0 }, { cx: 2, cy: 0 }]
        } else {
            [{ cx: 0, cy: 0 }, { cx: 0, cy: 1 }, { cx: 0, cy: 2 }]
        }
    } else if rot == 0 {
        [{ cx: 0, cy: 0 }, { cx: 0, cy: 1 }, { cx: 1, cy: 1 }]
    } else if rot == 1 {
        [{ cx: 0, cy: 0 }, { cx: 1, cy: 0 }, { cx: 0, cy: 1 }]
    } else if rot == 2 {
        [{ cx: 0, cy: 0 }, { cx: 1, cy: 0 }, { cx: 1, cy: 1 }]
    } else {
        [{ cx: 1, cy: 0 }, { cx: 0, cy: 1 }, { cx: 1, cy: 1 }]
    }

init : U64 -> Model
init = |seed| init_round(seed, 1)

init_round : U64, U64 -> Model
init_round = |seed, round| deal(seed, round, 0, 0, 0)

## Deal a round: `attempt` retries of it so far (salting the piece order
## so a re-deal is never the deal just played), `ease` extra ticks of
## fall granted by earlier losses, and hint `debt` carried over.
deal : U64, U64, U64, U64, U64 -> Model
deal = |seed, round, attempt, ease, debt| {
    start = deal_start(seed, attempt)
    first = Rng.step(start)
    second = Rng.step(first)
    { seed: seed, rng: second, board: empty_board, kind: kind_of(first), upcoming: kind_of(second), rot: 0, px: spawn_x, py: 0, held: "", hold: 0, fall: 0, lines: 0, score: 0, ticks: 0, phase: "play", round: round, hinted: 0, debt: debt, attempt: attempt, ease: ease, forfeit: 0, notice: "", difficulty: "normal", refused_caps: [] }
}

## The generator start for a deal. Attempt 0 is the seed itself, exactly
## as legacy snapshots dealt it; a retry salts it, bounded so no seed a
## snapshot can hold overflows.
deal_start : U64, U64 -> U64
deal_start = |seed, attempt|
    if attempt == 0 {
        if seed == 0 { 2685821657736338717 } else { seed }
    } else {
        seed % 999999937 + attempt * 1000003 + 97
    }

## The next seed, wrapping instead of overflowing at the top of U64.
next_seed : U64 -> U64
next_seed = |seed| if seed > 18446744073709551614 { 0 } else { seed + 1 }

## One more retry, capped at the three digits a snapshot holds.
next_attempt : Model -> U64
next_attempt = |model| if model.attempt >= 999 { 999 } else { model.attempt + 1 }

## The notice on a re-dealt retry: what carried over, said out loud.
retry_notice : Model, Model -> Str
retry_notice = |before, redealt| {
    ease_text = if redealt.ease > 0 { ", fall eased by ${redealt.ease.to_str()}" } else { "" }
    "Retry ${(redealt.attempt + 1).to_str()} — piece order re-salted, hint debt ${before.debt.to_str()} carried over${ease_text}; a retry win caps at grade B."
}

kind_of : U64 -> Str
kind_of = |n| if n % 2 == 0 { "I" } else { "L" }

## Lines to clear to win the round: twelve in round 1, three more a round.
target : Model -> U64
target = |model| 9 + 3 * model.round

## Rounds won so far, counting this one once it is won.
wins : Model -> U64
wins = |model|
    if model.phase == "won" {
        model.round
    } else if model.round == 0 {
        0
    } else {
        model.round - 1
    }

## Letter grade for a finished round: S/A/B/C by score against the line
## target on a win (a retry or eased win caps at B, so re-dealing for a
## kinder order cannot farm an S), D for a loss that got halfway there,
## else F; a forfeit is always F.
grade : Model -> Str
grade = |model|
    if model.forfeit == 1 {
        "F"
    } else if model.phase == "play" {
        "-"
    } else if model.phase == "won" {
        if model.attempt == 0 and model.ease == 0 and model.score >= 200 * target(model) {
            "S"
        } else if model.attempt == 0 and model.ease == 0 and model.score >= 150 * target(model) {
            "A"
        } else if model.score >= 100 * target(model) {
            "B"
        } else {
            "C"
        }
    } else if model.lines * 2 >= target(model) {
        "D"
    } else {
        "F"
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d, notice: "Difficulty: ${d}" }
                Err(_) => m_cap
            }
        } else {
            { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    # Only a braced host event is JSON; "[Left]" is a button label, not an
    # array, and must reach the word commands below.
    decoded = if byte_at(Str.to_utf8(trimmed), 0) == 123 {
        match RocJson.decode(trimmed) {
            Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { "tick" } else { "json" }
            Err(_) => "json"
        }
    } else {
        normalize(trimmed)
    }
    if decoded == "reset" {
        redealt = deal(model.seed, model.round, next_attempt(model), model.ease, model.debt)
        { ..redealt, notice: retry_notice(model, redealt) }
    } else if decoded == "next" {
        if model.phase == "won" {
            won_round = if model.round >= 99 { 99 } else { model.round + 1 }
            dealt = deal(next_seed(model.seed), won_round, 0, 0, model.debt)
            debt_notice = if model.debt > 0 { "Hint debt ${model.debt.to_str()} carried into the next round." } else { "" }
            { ..dealt, notice: debt_notice }
        } else if model.phase == "over" {
            eased = if model.ease >= 3 { 3 } else { model.ease + 1 }
            redealt = deal(model.seed, model.round, next_attempt(model), eased, model.debt)
            { ..redealt, notice: retry_notice(model, redealt) }
        } else {
            { ..model, notice: "ERROR: Next deals a new well only after the round ends — finish this one, or Reset to retry it." }
        }
    } else if decoded == "quit" {
        if model.phase == "play" {
            { ..model, phase: "over", forfeit: 1, held: "", hold: 0, notice: "Forfeit — round lost at grade F. Next retries it eased; hint debt carries over." }
        } else {
            { ..model, notice: "ERROR: The round is already over — Next deals a new well, Reset retries this one." }
        }
    } else if decoded == "help" {
        { ..model, notice: "Goal: clear ${target(model).to_str()} lines before the well fills. Left/Right move, Turn rotates, Down soft-drops, Drop hard-drops, Hint (-25, once a piece, debt survives retries) suggests a landing, Pause freezes, Reset retries re-salted, Quit forfeits (grade F), Next deals after the round." }
    } else if model.phase != "play" {
        if decoded == "tick" {
            model
        } else {
            { ..model, notice: "ERROR: The round is over — Next deals a new well, Reset retries this one." }
        }
    } else if decoded == "json" {
        { ..model, notice: "ERROR: That host event is not a tick, so nothing moved." }
    } else {
        act(model, decoded)
    }
}

## Commands are case-insensitive words; a bracketed button label such as
## "[Left]" is the same command as "left".
normalize : Str -> Str
normalize = |text| {
    bytes = Str.to_utf8(RocText.trim(text))
    inner = if List.len(bytes) >= 2 and byte_at(bytes, 0) == 91 and byte_at(bytes, List.len(bytes) - 1) == 93 {
        RocText.text_of(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 }))
    } else {
        text
    }
    lowered = List.map(Str.to_utf8(RocText.trim(inner)), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    RocText.text_of(lowered)
}

byte_at : List(U8), U64 -> U64
byte_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b.to_u64()
        Err(_) => 0
    }

act : Model, Str -> Model
act = |model, action|
    if action == "p" or action == "pause" {
        if model.held == "pause" { { ..model, held: "", hold: 0, notice: "" } } else { { ..model, held: "pause", hold: 0, notice: "Paused — Pause resumes, Reset retries this round, Quit forfeits it." } }
    } else if model.held == "pause" {
        if action == "tick" { model } else { { ..model, notice: "ERROR: Paused — Pause resumes, Reset retries this round, Quit forfeits it." } }
    } else if action == "tick" {
        tick(model)
    } else if action == "a" or action == "left" or action == "<" {
        moved = shift(model, Bool.True)
        if moved.px == model.px { { ..model, notice: "ERROR: Blocked — no room to move left." } } else { { ..moved, notice: "" } }
    } else if action == "d" or action == "right" or action == ">" {
        moved = shift(model, Bool.False)
        if moved.px == model.px { { ..model, notice: "ERROR: Blocked — no room to move right." } } else { { ..moved, notice: "" } }
    } else if action == "w" or action == "rotate" or action == "turn" or action == "up" {
        turned = rotate(model)
        if turned.rot == model.rot and turned.px == model.px { { ..model, notice: "ERROR: Blocked — no room to turn here." } } else { { ..turned, notice: "" } }
    } else if action == "s" or action == "down" or action == "soft-drop" or action == "soft drop" {
        dropped = soft_drop(model)
        if dropped.py == model.py { { ..model, notice: "ERROR: Blocked — the piece is resting; Drop locks it." } } else { { ..dropped, notice: "" } }
    } else if action == "x" or action == "drop" or action == "hard-drop" or action == "hard drop" {
        hard_drop({ ..model, notice: "" })
    } else if action == "hint" {
        hint(model)
    } else if action == "left+" {
        { ..shift({ ..model, held: "left", hold: 0 }, Bool.True), notice: "" }
    } else if action == "right+" {
        { ..shift({ ..model, held: "right", hold: 0 }, Bool.False), notice: "" }
    } else if (action == "left-" and model.held == "left") or (action == "right-" and model.held == "right") {
        { ..model, held: "", hold: 0 }
    } else if action == "left-" or action == "right-" {
        model
    } else if action == "" {
        { ..model, notice: "ERROR: No command given — the Buttons row lists what works." }
    } else {
        { ..model, notice: "ERROR: Unknown command — one at a time: Left, Right, Turn, Down, Drop, Hint, Pause, Reset, Quit, Help." }
    }

## What a hint would leave unpaid: the part of its 25 the score cannot
## cover yet, taken from the next points scored.
hint_due : Model -> U64
hint_due = |model| if model.score >= 25 { 0 } else { 25 - model.score }

## A hint names a landing column for this piece: the turn and column whose
## drop clears the most rows, then leaves the stack lowest. It costs 25
## points and only once per piece; unpaid debt is capped at 75 and
## survives Reset, Quit, Next and restore, so it cannot be farmed free.
hint : Model -> Model
hint = |model|
    if model.hinted == 1 {
        { ..model, notice: "ERROR: Hint already used for this piece — Drop it and the next piece can be hinted." }
    } else if model.debt + hint_due(model) > 75 {
        { ..model, notice: "ERROR: Hint debt is at its 75 cap — score points to pay it down before hinting again." }
    } else {
        best = List.fold(
            [0, 1, 2, 3],
            { rot: model.rot, px: model.px, value: 0, cleared: 0, found: Bool.False },
            |acc, rot| List.fold(columns, acc, |so_far, px| hint_at(model, so_far, rot, px)),
        )
        if !best.found {
            { ..model, notice: "ERROR: No landing to suggest for this piece." }
        } else {
            turns = (best.rot + 4 - model.rot) % 4
            clears = if best.cleared == 0 { "" } else { " (clears ${best.cleared.to_str()})" }
            paid = if model.score >= 25 {
                { ..model, score: model.score - 25 }
            } else {
                { ..model, score: 0, debt: model.debt + (25 - model.score) }
            }
            { ..paid, hinted: 1, notice: "Hint (-25): turn ${turns.to_str()}, column ${(best.px + 1).to_str()}, then Drop${clears}." }
        }
    }

hint_at : Model, { rot : U64, px : U64, value : U64, cleared : U64, found : Bool }, U64, U64 -> { rot : U64, px : U64, value : U64, cleared : U64, found : Bool }
hint_at = |model, so_far, rot, px|
    if fits(model, model.kind, rot, px, model.py) {
        landed = drop_row_at(model, rot, px, model.py)
        placed = List.fold(shape(model.kind, rot), model.board, |b, c| set_at(b, (landed + c.cy) * well_width + px + c.cx, 1))
        cleared = List.count_if(rows, |y| row_full(placed, y))
        weight = List.fold(rows, 0, |acc, y| acc + (14 - y) * List.count_if(columns, |x| at(placed, y * well_width + x) == 1))
        value = cleared * 1000 + 1000 - (if weight > 1000 { 1000 } else { weight })
        if !so_far.found or value > so_far.value {
            { rot: rot, px: px, value: value, cleared: cleared, found: Bool.True }
        } else {
            so_far
        }
    } else {
        so_far
    }

## Points scored, less any hint debt still owed, capped at the six digits
## a snapshot holds.
gain : Model, U64 -> Model
gain = |model, points|
    if points >= model.debt {
        total = model.score + points - model.debt
        { ..model, score: if total > 999999 { 999999 } else { total }, debt: 0 }
    } else {
        { ..model, debt: model.debt - points }
    }

## Whether `kind` turned `rot` fits with its box at column `x`, row `y`.
fits : Model, Str, U64, U64, U64 -> Bool
fits = |model, kind, rot, x, y|
    List.all(
        shape(kind, rot),
        |c| {
            cx = x + c.cx
            cy = y + c.cy
            cx < well_width and cy < well_depth and at(model.board, cy * well_width + cx) == 0
        },
    )

## Move the piece one column left or right if there is room.
shift : Model, Bool -> Model
shift = |model, leftward|
    if leftward {
        if model.px > 0 and fits(model, model.kind, model.rot, model.px - 1, model.py) {
            { ..model, px: model.px - 1 }
        } else {
            model
        }
    } else if fits(model, model.kind, model.rot, model.px + 1, model.py) {
        { ..model, px: model.px + 1 }
    } else {
        model
    }

## Turn clockwise in place, else one column left, else one column right.
rotate : Model -> Model
rotate = |model| {
    turned = (model.rot + 1) % 4
    if fits(model, model.kind, turned, model.px, model.py) {
        { ..model, rot: turned }
    } else if model.px > 0 and fits(model, model.kind, turned, model.px - 1, model.py) {
        { ..model, rot: turned, px: model.px - 1 }
    } else if fits(model, model.kind, turned, model.px + 1, model.py) {
        { ..model, rot: turned, px: model.px + 1 }
    } else {
        model
    }
}

soft_drop : Model -> Model
soft_drop = |model|
    if fits(model, model.kind, model.rot, model.px, model.py + 1) {
        { ..gain(model, 1), py: model.py + 1, fall: 0 }
    } else {
        model
    }

hard_drop : Model -> Model
hard_drop = |model| {
    landed = drop_row(model, model.py)
    dropped = landed - model.py
    lock({ ..gain(model, 2 * dropped), py: landed })
}

## The lowest row the piece can fall to from row `y`.
drop_row : Model, U64 -> U64
drop_row = |model, y| drop_row_at(model, model.rot, model.px, y)

drop_row_at : Model, U64, U64, U64 -> U64
drop_row_at = |model, rot, px, y|
    if fits(model, model.kind, rot, px, y + 1) {
        drop_row_at(model, rot, px, y + 1)
    } else {
        y
    }

## One host tick: a held key repeats once the delay has passed, then the
## piece falls a row when its gravity count comes up, locking if it cannot.
tick : Model -> Model
tick = |model| {
    counted = { ..model, ticks: if model.ticks >= 99999999 { 99999999 } else { model.ticks + 1 } }
    repeated = if model.held == "" {
        counted
    } else {
        hold = if model.hold >= 99 { 99 } else { model.hold + 1 }
        waited = { ..counted, hold: hold }
        due = hold >= delayed_shift and (hold - delayed_shift) % repeat_rate == 0
        if due { shift(waited, model.held == "left") } else { waited }
    }
    fall = repeated.fall + 1
    if fall < gravity(repeated) {
        { ..repeated, fall: fall }
    } else if fits(repeated, repeated.kind, repeated.rot, repeated.px, repeated.py + 1) {
        { ..repeated, fall: 0, py: repeated.py + 1 }
    } else {
        lock({ ..repeated, fall: 0 })
    }
}

level : Model -> U64
level = |model| model.lines / 5

## Ticks per row of fall: ten in round 1, one fewer a level and a round,
## never fewer than two, plus one per loss eased into this retry.
gravity : Model -> U64
gravity = |model| {
    speed = level(model) + model.round
    base = if speed >= 9 { 2 } else { 11 - speed }
    base + model.ease
}

## Write the piece into the well, clear full rows, score them, and bring in
## the next piece; the game ends when it has no room.
lock : Model -> Model
lock = |model| {
    placed = List.fold(
        shape(model.kind, model.rot),
        model.board,
        |b, c| set_at(b, (model.py + c.cy) * well_width + model.px + c.cx, 1),
    )
    kept = List.keep_if(rows, |y| !row_full(placed, y))
    cleared = well_depth - List.len(kept)
    rebuilt = List.fold(kept, List.repeat(0, cleared * well_width), |acc, y| List.concat(acc, List.sublist(placed, { start: y * well_width, len: well_width })))
    points = clear_points(cleared) * (level(model) + model.round)
    next_rng = Rng.step(model.rng)
    new_lines = model.lines + cleared
    spawned = { ..gain(model, points), board: rebuilt, lines: if new_lines > 9999 { 9999 } else { new_lines }, kind: model.upcoming, upcoming: kind_of(next_rng), rng: next_rng, rot: 0, px: spawn_x, py: 0, fall: 0, hinted: 0, notice: "" }
    if new_lines >= target(model) {
        { ..spawned, phase: "won", held: "", hold: 0 }
    } else if fits(spawned, spawned.kind, 0, spawn_x, 0) {
        spawned
    } else {
        { ..spawned, phase: "over", held: "", hold: 0 }
    }
}

clear_points : U64 -> U64
clear_points = |n|
    if n == 1 {
        100
    } else if n == 2 {
        300
    } else if n == 3 {
        500
    } else {
        0
    }

row_full : List(U64), U64 -> Bool
row_full = |b, y| List.all(columns, |x| at(b, y * well_width + x) == 1)

## Whether the ghost (where the piece would land) covers column `x`, row `y`.
ghost_covers : Model, U64, U64 -> Bool
ghost_covers = |model, x, y| {
    landed = drop_row(model, model.py)
    List.any(shape(model.kind, model.rot), |c| model.px + c.cx == x and landed + c.cy == y)
}

## Whether the falling piece covers column `x`, row `y`.
covers : Model, U64, U64 -> Bool
covers = |model, x, y| List.any(shape(model.kind, model.rot), |c| model.px + c.cx == x and model.py + c.cy == y)

## One declared button, present only while its command works.
button : Bool, Str -> Str
button = |show, label| if show { " [${label}]" } else { "" }

## The well, "@" for the falling piece and "#" for locked squares, then
## GOAL, DANGER, SCORE and GRADE lines, and a Buttons row naming exactly
## the commands that work in the current state — a blocked move, a spent
## hint and a resting Down are left off rather than declared dead.
view : Model -> Str
view = |model| {
    lines_text = List.fold(
        rows,
        "",
        |acc, y| {
            squares = List.fold(
                columns,
                "",
                |row_text, x| {
                    mark = if model.phase == "play" and covers(model, x, y) {
                        "@"
                    } else if at(model.board, y * well_width + x) == 1 {
                        "#"
                    } else if model.phase == "play" and ghost_covers(model, x, y) {
                        ":"
                    } else {
                        "."
                    }
                    "${row_text}${mark}"
                },
            )
            "${acc}|${squares}|\n"
        },
    )
    status = "next ${model.upcoming} lines ${model.lines.to_str()}/${target(model).to_str()} level ${level(model).to_str()} round ${model.round.to_str()} wins ${wins(model).to_str()}"
    score_line = if model.debt > 0 {
        "SCORE: ${model.score.to_str()} (hint debt ${model.debt.to_str()}) GRADE: ${grade(model)}"
    } else {
        "SCORE: ${model.score.to_str()} GRADE: ${grade(model)}"
    }
    turned = rotate(model)
    can_left = model.px > 0 and fits(model, model.kind, model.rot, model.px - 1, model.py)
    can_turn = turned.rot != model.rot or turned.px != model.px
    can_hint = model.hinted == 0 and model.debt + hint_due(model) <= 75
    left_btn = button(can_left, "Left")
    right_btn = button(fits(model, model.kind, model.rot, model.px + 1, model.py), "Right")
    turn_btn = button(can_turn, "Turn")
    down_btn = button(fits(model, model.kind, model.rot, model.px, model.py + 1), "Down")
    hint_btn = button(can_hint, "Hint")
    play_buttons = "Buttons:${left_btn}${right_btn}${turn_btn}${down_btn} [Drop]${hint_btn} [Pause] [Reset] [Quit] [Help]"
    next_round = if model.round >= 99 { 99 } else { model.round + 1 }
    next_target = 9 + 3 * next_round
    goal = "GOAL: clear ${target(model).to_str()} lines before the well fills (round ${model.round.to_str()})"
    danger = if model.phase == "play" and List.any([0, 1, 2, 3], |y| List.any(columns, |x| at(model.board, y * well_width + x) == 1)) {
        "\nDANGER: the stack is near the top — clear a row or the next piece may not fit!"
    } else {
        ""
    }
    notice = if model.notice == "" { "" } else { "\n${model.notice}" }
    tail = if model.phase == "won" { "YOU WIN — grade ${grade(model)}! Next deals round ${next_round.to_str()} (clear ${next_target.to_str()} lines, faster fall).\nButtons: [Next] [Reset] [Help]" }
        else if model.phase == "over" and model.forfeit == 1 { "FORFEIT — grade F (${model.lines.to_str()}/${target(model).to_str()} lines). Next retries round ${model.round.to_str()} eased on a new well.\nButtons: [Next] [Reset] [Help]" }
        else if model.phase == "over" { "GAME OVER — grade ${grade(model)} (${model.lines.to_str()}/${target(model).to_str()} lines). Next retries round ${model.round.to_str()} eased on a new well.\nButtons: [Next] [Reset] [Help]" }
        else if model.held == "pause" { "PAUSED\nButtons: [Pause] [Reset] [Quit] [Help]" }
        else { play_buttons }
    "${goal}\n${lines_text}+------+\n${status}${danger}${notice}\n${score_line}\n${tail}"
}

## Subscribes to the host tick clock while the game is on.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| if model.phase != "play" or model.held == "pause" { "{}" } else {
    ms : U64
    ms = if model.difficulty == "easy" { 120 } else if model.difficulty == "hard" { 80 } else if model.difficulty == "insane" { 65 } else { 100 }
    "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
}

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    effective_score = Cohort.difficulty_score_bonus(model.score, model.difficulty)
    summary = if model.forfeit == 1 {
        "Forfeit: ${effective_score.to_str()} points, ${model.lines.to_str()} lines, grade F"
    } else if model.phase == "won" {
        "You win: ${effective_score.to_str()} points, ${model.lines.to_str()} lines, grade ${grade(model)}"
    } else if model.phase == "over" {
        "Game over: ${effective_score.to_str()} points, ${model.lines.to_str()} lines"
    } else {
        "In progress (${effective_score.to_str()} points, ${model.lines.to_str()} lines)"
    }
    run_meta = RunEnvelope.solo_run("trio-drop", model.seed, model.ticks)
    result = RunEnvelope.solo_points(run_meta, effective_score, model.phase != "play", summary)
    RunEnvelope.encode_run_records(run_meta, result, [
        { key: "score", value: RocJson.Number(effective_score.to_str()) },
        { key: "lines", value: RocJson.Number(model.lines.to_str()) },
        { key: "level", value: RocJson.Number(level(model).to_str()) },
        { key: "next", value: RocJson.String(model.upcoming) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
    ])
}

## A snapshot is fixed width: the phase (p, o or w), the piece, its turn, its
## column, its row as two digits, the next piece, the held key (-, l or r),
## the held ticks and the gravity count as two digits each, the lines as
## four digits, the score as six, the ticks as eight, the well as 84 digits
## of 0 and 1 row by row, then the generator state and the seed as twenty
## digits each, then an additive v2 suffix (round, hinted, hint debt),
## then an additive v3 suffix (attempt, ease, forfeit) only when one of
## those is nonzero, then the notice — so a fresh game snapshots exactly
## as it did before v3. Legacy snapshots without a suffix still restore.
snapshot : Model -> Str
snapshot = |model| {
    phase = if model.phase == "over" { "o" } else if model.phase == "won" { "w" } else { "p" }
    held = if model.held == "left" {
        "l"
    } else if model.held == "right" {
        "r"
    } else if model.held == "pause" {
        "p"
    } else {
        "-"
    }
    well = List.fold(model.board, "", |acc, n| "${acc}${n.to_str()}")
    v3 = if model.attempt > 0 or model.ease > 0 or model.forfeit > 0 {
        "v3${RocText.zero_pad(model.attempt, 3)}${model.ease.to_str()}${model.forfeit.to_str()}"
    } else {
        ""
    }
    core = "${phase}${model.kind}${model.rot.to_str()}${model.px.to_str()}${RocText.zero_pad(model.py, 2)}${model.upcoming}${held}${RocText.zero_pad(model.hold, 2)}${RocText.zero_pad(model.fall, 2)}${RocText.zero_pad(model.lines, 4)}${RocText.zero_pad(model.score, 6)}${RocText.zero_pad(model.ticks, 8)}${well}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}v2${RocText.zero_pad(model.round, 2)}${model.hinted.to_str()}${RocText.zero_pad(model.debt, 2)}${v3}|${model.notice}"
    if model.difficulty == "normal" { core } else { "${core}|diff:${model.difficulty}" }
}

## A snapshot is only taken back if play could leave it: known pieces and
## keys, a turn the piece has, a falling piece that fits the well while the
## game is on (or at a forfeit), no full row, the gravity count under the
## level's gravity, the generator state and both pieces exactly where the
## seed, the attempt salt and the locked-piece count leave them, a score
## and tick count those locks could have earned, hint debt within its cap
## and never beside a positive score, and twenty-digit fields that fit a
## U64. Anything else restores a new game.
restore : Str -> Model
restore = |text| {
    (core_text, diff, diff_ok) = match Str.split_last(text, "|diff:") {
        Ok(parts) => match Cohort.parse_difficulty(parts.after) {
            Ok(d) => if d != "normal" { (parts.before, d, Bool.True) } else { (parts.before, "normal", Bool.False) }
            Err(_) => (parts.before, "normal", Bool.False)
        }
        Err(_) => (text, "normal", Bool.True)
    }
    bytes = Str.to_utf8(core_text)
    len = List.len(bytes)
    legacy = len == 154 and diff == "normal"
    phase_code = byte_str(bytes, 0)
    kind = byte_str(bytes, 1)
    rot = digit_at(bytes, 2)
    px = digit_at(bytes, 3)
    py = number_at(bytes, 4, 2)
    upcoming = byte_str(bytes, 6)
    held_code = byte_str(bytes, 7)
    hold = number_at(bytes, 8, 2)
    fall = number_at(bytes, 10, 2)
    lines = number_at(bytes, 12, 4)
    score = number_at(bytes, 16, 6)
    ticks = number_at(bytes, 22, 8)
    board = List.map(List.sublist(bytes, { start: 30, len: 84 }), |b| if b == 49 { 1 } else { 0 })
    rng = number_at(bytes, 114, 20)
    seed = number_at(bytes, 134, 20)
    # Additive v2 suffix: round, hinted, hint debt; then an additive v3
    # suffix (attempt, ease, forfeit) when one is present; then the
    # notice. A legacy 154-char snapshot restores as round 1, no hint,
    # no retries, no ease, no forfeit.
    round = if legacy { 1 } else { number_at(bytes, 156, 2) }
    hinted = if legacy { 0 } else { digit_at(bytes, 158) }
    debt = if legacy { 0 } else { number_at(bytes, 159, 2) }
    v3 = !legacy and len >= 169 and byte_str(bytes, 161) == "v" and byte_str(bytes, 162) == "3"
    attempt = if v3 { number_at(bytes, 163, 3) } else { 0 }
    ease = if v3 { digit_at(bytes, 166) } else { 0 }
    forfeit = if v3 { digit_at(bytes, 167) } else { 0 }
    notice_start = if v3 { 169 } else { 162 }
    notice = if !legacy and len > notice_start { RocText.text_of(List.drop_first(bytes, notice_start)) } else { "" }
    notice_ok = List.len(Str.to_utf8(notice)) <= 320 and !List.any(List.drop_first(bytes, notice_start), |b| b == 10 or b == 13) and !Str.contains(notice, "Buttons:")
    suffix_ok = legacy or (len >= 162 and byte_str(bytes, 154) == "v" and byte_str(bytes, 155) == "2" and List.all(List.sublist(bytes, { start: 156, len: 5 }), |b| b >= 48 and b <= 57) and round >= 1 and round <= 99 and hinted <= 1 and debt <= 75 and notice_ok and ((byte_str(bytes, 161) == "|" and !v3) or (v3 and byte_str(bytes, 168) == "|" and List.all(List.sublist(bytes, { start: 163, len: 5 }), |b| b >= 48 and b <= 57) and ease <= 3 and forfeit <= 1 and (attempt > 0 or ease > 0 or forfeit > 0))))
    phase = if phase_code == "o" {
        "over"
    } else if phase_code == "p" {
        "play"
    } else if phase_code == "w" and !legacy {
        "won"
    } else {
        ""
    }
    held = if held_code == "l" {
        "left"
    } else if held_code == "r" {
        "right"
    } else if held_code == "p" {
        "pause"
    } else {
        ""
    }
    candidate = { seed: seed, rng: rng, board: board, kind: kind, upcoming: upcoming, rot: rot, px: px, py: py, held: held, hold: hold, fall: fall, lines: lines, score: score, ticks: ticks, phase: phase, round: round, hinted: hinted, debt: debt, attempt: attempt, ease: ease, forfeit: forfeit, notice: notice, difficulty: diff, refused_caps: [] }
    digits_ok = List.all(List.sublist(bytes, { start: 8, len: 22 }), |b| b >= 48 and b <= 57) and List.all(List.sublist(bytes, { start: 114, len: 40 }), |b| b >= 48 and b <= 57) and word_at_ok(bytes, 114) and word_at_ok(bytes, 134)
    cells = List.count_if(board, |n| n == 1)
    pieces = (cells + 6 * lines) / 3
    # The piece sequence is drawn from the seed, one step per lock, so the
    # generator state and both pieces must be exactly where `pieces` locks
    # leave them; the score must be one those locks and drops could earn.
    seed_start = deal_start(seed, attempt)
    first = Rng.step(seed_start)
    dealt_rng = List.fold(List.repeat(0, pieces), Rng.step(first), |acc, _n| Rng.step(acc))
    dealt_kind = if pieces == 0 {
        kind_of(first)
    } else {
        kind_of(List.fold(List.repeat(0, pieces - 1), Rng.step(first), |acc, _n| Rng.step(acc)))
    }
    # Clears pay at most 500 per three lines at the level-plus-round
    # multiplier; drops at most 26 a locked piece, plus 26 for the piece
    # still falling. Ticks are bounded by gravity: a piece locks within
    # fourteen rows of at most thirteen ticks each, however it is played.
    # Debt and a positive score never coexist: gains pay debt first.
    score_ok = score <= 167 * lines * (lines / 5 + round) + 26 * pieces + 26
    ticks_ok = ticks <= 200 * (pieces + 1)
    debt_ok = debt == 0 or score == 0
    well_ok = List.all(List.sublist(bytes, { start: 30, len: 84 }), |b| b == 48 or b == 49) and !List.any(rows, |y| row_full(board, y)) and cells % 3 == 0
    kinds_ok = (kind == "I" or kind == "L") and upcoming == kind_of(rng) and kind == dealt_kind and rng == dealt_rng and rot <= 3 and px <= 9
    held_ok = (held_code == "-" or held_code == "l" or held_code == "r" or held_code == "p") and (held != "" or hold == 0) and (held != "pause" or hold == 0)
    shape_ok = (legacy or len >= 162) and suffix_ok and phase != "" and digits_ok and well_ok and kinds_ok and held_ok and score_ok and ticks_ok and debt_ok and rng != 0 and (forfeit == 0 or phase == "over")
    play_ok = if phase == "play" {
        fits(candidate, kind, rot, px, py) and fall < gravity(candidate) and (legacy or lines < target(candidate))
    } else if phase == "won" {
        held == "" and fall == 0 and rot == 0 and px == spawn_x and py == 0 and lines >= target(candidate) and lines <= target(candidate) + 2
    } else if forfeit == 1 {
        held == "" and fits(candidate, kind, rot, px, py) and fall < gravity(candidate) and lines < target(candidate)
    } else {
        held == "" and fall == 0 and rot == 0 and px == spawn_x and py == 0 and !fits(candidate, kind, 0, spawn_x, 0) and (legacy or lines < target(candidate))
    }
    if diff_ok and shape_ok and play_ok { candidate } else { init(0) }
}

# --- helpers ---------------------------------------------------------------

at : List(U64), U64 -> U64
at = |items, index|
    match List.get(items, index) {
        Ok(n) => n
        Err(_) => 0
    }

set_at : List(U64), U64, U64 -> List(U64)
set_at = |items, index, value|
    match List.set(items, index, value) {
        Ok(updated) => updated
        Err(_) => items
    }

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 { d.to_u64() - 48 } else { 99 }
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
## The fold saturates instead of overflowing on a forged twenty-digit
## field past the top of U64; word_at_ok then refuses such a field.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| if acc > 1844674407370955161 or (acc == 1844674407370955161 and d > 5) { acc } else { acc * 10 + d })
    } else {
        0
    }
}

## Whether the twenty-digit field at `start` fits in a U64.
word_at_ok : List(U8), U64 -> Bool
word_at_ok = |bytes, start|
    number_at(bytes, start, 19) < 1844674407370955161 or (number_at(bytes, start, 19) == 1844674407370955161 and digit_at(bytes, start + 19) <= 5)

## `n` in decimal, padded with zeros to `count` digits.

# --- expects ---------------------------------------------------------------
run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

tick_list : U64 -> List(Str)
tick_list = |n| List.repeat("tick", n)

expect init(1).kind == "L" and init(2).kind == "I" and init(1).px == 2 and init(1).phase == "play"
expect view(init(1)) == "GOAL: clear 12 lines before the well fills (round 1)\n|..@...|\n|..@@..|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|..:...|\n|..::..|\n+------+\nnext L lines 0/12 level 0 round 1 wins 0\nSCORE: 0 GRADE: -\nButtons: [Left] [Right] [Turn] [Down] [Drop] [Hint] [Pause] [Reset] [Quit] [Help]"
expect update(init(1), 1, tick_ev) == run(1, ["tick"]) and wants(init(1)) == "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"

# Taps move one column and stop at the walls.
expect List.map([1, 2, 3, 4], |k| run(1, List.repeat("a", k)).px) == [1, 0, 0, 0]
expect List.map([1, 2, 3, 4], |k| run(1, List.repeat("d", k)).px) == [3, 4, 4, 4]

# A held key moves once at once, waits three ticks, then repeats every tick.
expect List.map([0, 1, 2, 3, 4], |k| run(1, List.concat(["right+"], tick_list(k))).px) == [3, 3, 3, 4, 4]
expect List.map([0, 1, 2, 3, 4, 5, 6], |k| run(1, List.concat(["d", "d", "left+"], tick_list(k))).px) == [3, 3, 3, 2, 1, 0, 0]
expect run(1, List.concat(["right+", "tick", "right-"], tick_list(5))).px == 3
expect run(1, List.concat(["right+", "left+"], tick_list(4))).px == 0 and run(1, List.concat(["right+", "left+", "right-"], tick_list(4))).px == 0

# Gravity: a row every ten ticks at level 0; soft and hard drops score.
expect run(1, tick_list(9)).py == 0 and run(1, tick_list(10)).py == 1 and run(1, tick_list(10)).fall == 0
expect run(1, ["s", "s"]).py == 2 and run(1, ["s", "s"]).score == 2
expect view(run(1, ["x"])) == "GOAL: clear 12 lines before the well fills (round 1)\n|..@...|\n|..@@..|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|..:...|\n|..::..|\n|..#...|\n|..##..|\n+------+\nnext L lines 0/12 level 0 round 1 wins 0\nSCORE: 24 GRADE: -\nButtons: [Left] [Right] [Turn] [Down] [Drop] [Hint] [Pause] [Reset] [Quit] [Help]"
expect run(1, ["x"]).score == 24 and run(1, ["x"]).kind == "L"

# Turning nudges off the wall when it has to; a bar at the wall stands up.
expect run(2, ["w"]).rot == 1 and run(2, ["w"]).px == 2
expect run(2, ["w", "d", "d", "d", "d", "d", "w"]).rot == 1 and run(2, ["w", "d", "d", "d", "d", "d", "w"]).px == 5
expect List.map([1, 2, 3, 4], |k| run(1, List.repeat("w", k)).rot) == [1, 2, 3, 0]

# Twenty-five pieces placed by a simple player, checked against a Python
# model of the same rules: rows clear, the level rises and scores grow.
game : List(Str)
game = ["a", "a", "x", "tick", "tick", "tick", "w", "w", "a", "x", "tick", "tick", "tick", "d", "x", "tick", "tick", "tick", "w", "w", "d", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "x", "tick", "tick", "tick", "w", "d", "d", "d", "x", "tick", "tick", "tick", "a", "x", "tick", "tick", "tick", "w", "d", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "w", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "w", "x", "tick", "tick", "tick", "w", "w", "d", "d", "x", "tick", "tick", "tick", "w", "w", "a", "a", "x", "tick", "tick", "tick", "w", "w", "x", "tick", "tick", "tick", "d", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "w", "d", "d", "d", "x", "tick", "tick", "tick", "a", "x", "tick", "tick", "tick", "w", "w", "d", "x", "tick", "tick", "tick"]

played : Model
played = run(5, game)

expect played.lines == 12 and played.score == 2806 and played.phase == "won" and level(played) == 2 and grade(played) == "S" and wins(played) == 1
expect view(played) == "GOAL: clear 12 lines before the well fills (round 1)\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|...###|\n+------+\nnext I lines 12/12 level 2 round 1 wins 1\nSCORE: 2806 GRADE: S\nYOU WIN — grade S! Next deals round 2 (clear 15 lines, faster fall).\nButtons: [Next] [Reset] [Help]"
expect snapshot(played) == "wI0200I-00000012002806000000720000000000000000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005v201000|"
expect Str.contains(records(played), "\"summary\":\"You win: 2806 points, 12 lines, grade S\"") and Str.contains(records(played), "\"outcome\":\"finished\"")

# Hard drops at the spawn column stack up until a new piece has no room.
over_game : Model
over_game = run(1, List.repeat("x", 7))

expect over_game.phase == "over" and run(1, List.repeat("x", 6)).phase == "play"
expect view(over_game) == "GOAL: clear 12 lines before the well fills (round 1)\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n+------+\nnext L lines 0/12 level 0 round 1 wins 0\nSCORE: 84 GRADE: F\nGAME OVER — grade F (0/12 lines). Next retries round 1 eased on a new well.\nButtons: [Next] [Reset] [Help]"
expect update(over_game, 1, "tick") == over_game and update(over_game, 1, tick_ev) == over_game and Str.contains(update(over_game, 1, "x").notice, "round is over")
expect Str.contains(records(over_game), "\"summary\":\"Game over: 84 points, 0 lines\"") and Str.contains(records(over_game), "\"outcome\":\"finished\"")
expect update(over_game, 1, "reset").attempt == 1 and update(over_game, 1, "reset").seed == 1 and update(over_game, 1, "reset").score == 0 and update(over_game, 1, "reset").rng != init(1).rng

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(1))) == init(1) and restore(snapshot(played)) == played and restore(snapshot(over_game)) == over_game
expect restore(snapshot(run(1, ["right+", "tick"]))) == run(1, ["right+", "tick"])
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect List.all(["zL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pJ0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL5200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200I-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200Lq00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-01000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-00100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-00000000000000000000000010000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001111110115299299883385350500000000000000000001", "oL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pI0200I-00030012002806000000750000000000200000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005"], |text| restore(text) == init(0))

# Resume from a mid-game checkpoint: the rest of the game drops the same
# pieces as the game played straight through.
expect {
    checkpoint = run(5, List.take_first(game, 80))
    restored = restore(snapshot(checkpoint))
    finished = List.fold(List.drop_first(game, 80), restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == played and records(finished) == records(played)
}

## Oracle: seven hard drops from seed 1 produce 84 points before the first clock tick.
## Rendering, restoring or inspecting the result must not perform any host effects.
expect {
    completed = records(over_game)
    Str.contains(completed, "\"run_schema\":\"id.run/v1\"") and
        Str.contains(completed, "\"ranked\":true") and
        Str.contains(completed, "\"score\":84") and
        Str.contains(completed, "\"leaderboard_eligible\":true") and
        Str.contains(completed, "\"cohort\":\"default\"") and
        Str.contains(completed, "\"provenance\":\"self_reported\"") and
        Str.contains(completed, "\"ticks\":0") and
        Str.contains(records(played), "\"ranked\":true") and
        records(restore(snapshot(over_game))) == completed
}

# Quarter fixes: pause freezes ticks/actions and round-trips; clock stops
# when over/paused; next deals a fresh well only after game over.
expect run(1, ["p", "tick", "tick", "x", "a"]) == run(1, ["p", "x"]) and run(1, ["p", "tick", "tick", "x", "a"]).ticks == 0 and run(1, ["p", "p", "tick"]).ticks == 1
expect restore(snapshot(run(1, ["p"]))) == run(1, ["p"]) and (wants(run(1, ["p"])) == "{}") and (wants(over_game) == "{}")
expect update(over_game, 1, "next").attempt == 1 and update(over_game, 1, "next").ease == 1 and update(over_game, 1, "next").seed == 1 and update(over_game, 1, "next").round == 1 and Str.contains(run(1, ["next"]).notice, "ERROR: Next deals") and Str.contains(view(run(1, ["p"])), "PAUSED")

# Arcade-quarter regressions: the declared Buttons row is verbatim in the
# view and every label is a command the game accepts, case-insensitively
# and bracketed, from the text box exactly as from a button.
expect Str.contains(view(init(1)), "Buttons: [Left] [Right] [Turn] [Down] [Drop] [Hint] [Pause] [Reset] [Quit] [Help]") and Str.contains(view(over_game), "Buttons: [Next] [Reset] [Help]") and Str.contains(view(run(1, ["[Pause]"])), "Buttons: [Pause] [Reset] [Quit] [Help]")
expect run(1, ["[Left]", "[TURN]", "Drop"]) == run(1, ["a", "w", "x"]) and run(1, ["LEFT", "Right", "DOWN"]).px == 2 and run(1, ["LEFT", "Right", "DOWN"]).py == 1
expect run(1, ["[Pause]", "Left"]).px == 2 and Str.contains(run(1, ["[Pause]", "Left"]).notice, "Paused") and run(1, ["[Pause]", "[Pause]", "Left"]).px == 1

# Invalid input is answered, moves nothing and consumes no tick or score;
# blocked moves and a resting soft drop explain themselves too.
expect run(1, ["bogus"]).px == 2 and run(1, ["bogus"]).score == 0 and run(1, ["bogus"]).ticks == 0 and Str.contains(run(1, ["bogus"]).notice, "Unknown command")
expect Str.contains(run(1, ["left now"]).notice, "Unknown command") and Str.contains(run(1, [""]).notice, "No command") and Str.contains(run(1, ["help"]).notice, "Goal: clear 12 lines") and run(1, ["help"]).px == 2
expect run(1, ["a", "a", "a"]).px == 0 and Str.contains(run(1, ["a", "a", "a"]).notice, "no room to move left")
expect Str.contains(view(run(1, List.repeat("x", 6))), "DANGER: the stack is near the top") and run(1, List.repeat("x", 6)).phase == "play"

# Hints cost 25 once per piece: at score 0 the cost is debt taken from the
# next points scored, a second hint on the same piece is refused free of
# extra charge, and a covered hint is paid from the score at once.
expect run(1, ["hint"]).notice == "Hint (-25): turn 0, column 1, then Drop." and run(1, ["hint"]).debt == 25 and run(1, ["hint"]).score == 0
expect run(1, ["hint", "hint"]).debt == 25 and Str.contains(run(1, ["hint", "hint"]).notice, "already used")
expect run(1, ["hint", "x"]).score == 0 and run(1, ["hint", "x"]).debt == 1 and run(1, ["hint", "x"]).hinted == 0
expect run(1, ["x", "x", "hint"]).score == 19 and run(1, ["x", "x", "hint"]).debt == 0

# Win and lose both finish the round; Next after a win escalates (round 2
# asks 15 lines and falls a row every nine ticks), Next after a loss
# retries the round on a new well, and Reset preserves seed and round.
expect update(played, 1, "[Next]").round == 2 and target(update(played, 1, "next")) == 15 and update(played, 1, "next").seed == 6
expect List.fold(tick_list(9), update(played, 1, "next"), |m, ev| update(m, 1, ev)).py == 1 and List.fold(tick_list(8), update(played, 1, "next"), |m, ev| update(m, 1, ev)).py == 0
expect update(update(played, 1, "next"), 1, "reset").attempt == 1 and update(update(played, 1, "next"), 1, "reset").round == 2 and update(update(played, 1, "next"), 1, "reset").seed == 6 and update(over_game, 1, "next").round == 1
expect Str.contains(records(over_game), "\"ranked\":true") and grade(over_game) == "F"

# Snapshots: the v2 suffix round-trips round, hint and notice; a legacy
# 154-char snapshot still restores (grandfathered at 12 lines in play);
# forged score or lines that the seed and locks cannot account for are
# refused, as is a held key held past the two-digit snapshot width.
expect restore(snapshot(run(1, ["hint"]))) == run(1, ["hint"]) and restore(snapshot(update(played, 1, "next"))) == update(played, 1, "next")
expect restore("pI0200I-00030012002806000000750000000000000000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005").phase == "play" and restore("pI0200I-00030012002806000000750000000000000000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005").lines == 12
expect restore("pL0200L-00000000999999000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000|") == init(0)
expect restore("pL0200L-00000012000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000|") == init(0)
expect run(1, List.concat(["right+"], tick_list(150))).hold == 99 and restore(snapshot(run(1, List.concat(["right+"], tick_list(150))))) == run(1, List.concat(["right+"], tick_list(150)))

# Second pass: junk and unavailable commands are loud ERRORs that change
# nothing but the notice — no move, tick, score, debt or piece consumed.
expect Str.contains(run(1, ["bogus"]).notice, "ERROR: Unknown command") and Str.contains(run(1, ["[Bogus]"]).notice, "ERROR:") and run(1, ["bogus"]).board == init(1).board and run(1, ["bogus"]).rng == init(1).rng and run(1, ["bogus"]).debt == 0
expect Str.contains(run(1, [""]).notice, "ERROR: No command") and Str.contains(update(init(1), 1, "{\"cap\":\"other\"}").notice, "ERROR: That host event") and update(init(1), 1, "{\"cap\":\"other\"}").ticks == 0
expect Str.contains(run(1, ["a", "a", "a"]).notice, "ERROR: Blocked") and Str.contains(run(1, ["p", "x"]).notice, "ERROR: Paused") and run(1, ["p", "x"]).score == 0 and Str.contains(update(over_game, 1, "x").notice, "ERROR: The round is over")
expect Str.contains(run(1, ["hint", "hint"]).notice, "ERROR: Hint already used") and Str.contains(view(run(1, ["hint"])), "SCORE: 0 (hint debt 25) GRADE: -")

# Buttons are state-aware: a spent hint, a wall-blocked Left and a
# resting Down are not declared; every label left is accepted verbatim.
expect Str.contains(view(run(1, ["hint"])), "Buttons: [Left] [Right] [Turn] [Down] [Drop] [Pause] [Reset] [Quit] [Help]")
expect Str.contains(view(run(1, ["a", "a"])), "Buttons: [Right] [Turn] [Down] [Drop] [Hint] [Pause] [Reset] [Quit] [Help]")
expect Str.contains(view(run(1, List.repeat("s", 12))), "Buttons: [Left] [Right] [Turn] [Drop] [Hint] [Pause] [Reset] [Quit] [Help]") and run(1, List.repeat("s", 12)).py == 12
expect run(1, ["[Quit]"]).phase == "over" and run(1, ["[Reset]"]).attempt == 1 and run(1, ["p", "[Quit]"]).forfeit == 1

# Hint debt survives Reset, Quit and Next, is capped at 75, and a re-deal
# is attempt-salted rather than the identical seed order.
expect run(1, ["hint", "reset"]).debt == 25 and run(1, ["hint", "reset"]).attempt == 1 and run(1, ["hint", "reset"]).hinted == 0 and run(1, ["hint", "reset"]).rng != init(1).rng
expect run(1, ["hint", "quit"]).debt == 25 and run(1, ["hint", "quit", "next"]).debt == 25 and run(1, ["hint", "quit", "next"]).ease == 1 and run(1, ["hint", "quit", "reset"]).debt == 25
expect run(1, ["hint", "reset", "hint", "reset", "hint"]).debt == 75 and Str.contains(run(1, ["hint", "reset", "hint", "reset", "hint", "reset", "hint"]).notice, "ERROR: Hint debt") and run(1, ["hint", "reset", "hint", "reset", "hint", "reset", "hint"]).debt == 75
expect update({ ..played, debt: 10, score: 0 }, 1, "next").debt == 10 and update({ ..played, debt: 10, score: 0 }, 1, "next").round == 2

# Quit forfeits at grade F even from a winning score; a retry or eased
# win caps at B; losing eases the fall by a tick a retry, capped at three.
expect run(1, ["x", "x", "quit"]).phase == "over" and grade(run(1, ["x", "x", "quit"])) == "F" and Str.contains(view(run(1, ["quit"])), "FORFEIT — grade F") and Str.contains(records(run(1, ["quit"])), "\"summary\":\"Forfeit:")
expect grade({ ..played, attempt: 1 }) == "B" and grade({ ..played, ease: 1 }) == "B" and grade({ ..played, forfeit: 1 }) == "F"
expect gravity(update(over_game, 1, "next")) == 11 and gravity(update(update(over_game, 1, "next"), 1, "quit")) == 11 and update(update(update(over_game, 1, "next"), 1, "quit"), 1, "next").ease == 2

# Snapshots: a fresh game is byte-identical to the v2 form; the v3 suffix
# round-trips attempt, ease and forfeit; forged ticks, debt beside a
# score, a notice declaring its own Buttons, an ease past the cap, a
# forfeit mid-play and a twenty-digit field past U64 are all refused.
expect snapshot(init(1)) == "pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000|"
expect restore(snapshot(run(1, ["hint", "quit"]))) == run(1, ["hint", "quit"]) and restore(snapshot(run(1, ["hint", "reset"]))) == run(1, ["hint", "reset"]) and restore(snapshot(update(over_game, 1, "next"))) == update(over_game, 1, "next")
expect restore("pL0200L-00000000000000999999990000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000|") == init(0)
expect restore("pL0200L-00000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201025|") == init(0)
expect restore("pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000|Buttons: [Drop]") == init(0)
expect restore("pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000v300190|") == init(0)
expect restore("pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001v201000v300001|") == init(0)
expect restore("pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000009999999999999999999900000000000000000001v201000|") == init(0)

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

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

# Regression (P4-I3): difficulty persists additively across snapshot/restore while normal stays byte-identical.
expect {
    m_norm = init(2)
    m_hard = update(m_norm, 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_bad = restore("${snapshot(m_norm)}|diff:bogus")
    !Str.contains(snapshot(m_norm), "|diff:")
        and r_hard.difficulty == "hard"
        and r_hard.seed == 2
        and r_bad.difficulty == "normal"
}

# Regression (P4-I4): 3+ drops on easy/normal/hard/insane round-trip cleanly through snapshot/restore
# without tripping score_ok, and records() reflects hard > normal > easy (and insane > hard).
expect {
    drops = ["x", "x", "x"]
    m_easy = List.fold(drops, update(init(1), 1, "difficulty easy"), |m, ev| update(m, 1, ev))
    m_norm = List.fold(drops, init(1), |m, ev| update(m, 1, ev))
    m_hard = List.fold(drops, update(init(1), 1, "difficulty hard"), |m, ev| update(m, 1, ev))
    m_insane = List.fold(drops, update(init(1), 1, "difficulty insane"), |m, ev| update(m, 1, ev))
    r_easy = restore(snapshot(m_easy))
    r_hard = restore(snapshot(m_hard))
    r_insane = restore(snapshot(m_insane))
    s_easy = Cohort.difficulty_score_bonus(m_easy.score, "easy")
    s_norm = Cohort.difficulty_score_bonus(m_norm.score, "normal")
    s_hard = Cohort.difficulty_score_bonus(m_hard.score, "hard")
    s_insane = Cohort.difficulty_score_bonus(m_insane.score, "insane")
    m_hard.score > 0
        and r_easy == m_easy
        and r_hard == m_hard
        and r_insane == m_insane
        and s_insane > s_hard
        and s_hard > s_norm
        and s_norm > s_easy
        and Str.contains(records(m_easy), "\"score\":${s_easy.to_str()}")
        and Str.contains(records(m_norm), "\"score\":${s_norm.to_str()}")
        and Str.contains(records(m_hard), "\"score\":${s_hard.to_str()}")
        and Str.contains(records(m_insane), "\"score\":${s_insane.to_str()}")
}


