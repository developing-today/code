import lib.RocJson
import primitives.Cohort

# Cairn. Six turns each on a four by four ridge. Height scores directly,
# supports captures and decides which player holds each row and column.
# Solo by default (CPU plays O); winning and pressing next raises the
# level and the CPU starts looking ahead. Every input, accepted or
# rejected, leaves a notice so nothing fails silently.
Pile : { owner : Str, height : U64 }
Totals : { x : U64, o : U64 }
Model : {
    board : List(Pile),
    cursor : U64,
    moves : List(U64),
    double_x : Bool,
    double_o : Bool,
    score : Totals,
    cpu : Bool,
    notice : U64,
    hints_x : U64,
    hints_o : U64,
    undos : U64,
    level : U64,
    seed : U64,
    resets_x : U64,
    resets_o : U64,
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

bare : Pile
bare = { owner: ".", height: 0 }

zero : Totals
zero = { x: 0, o: 0 }

axis : List(U64)
axis = [0, 1, 2, 3]

all_codes : List(U64)
all_codes = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31]

all_cells : List(U64)
all_cells = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]

## Notice codes. 0 is silent (only the fresh board); every command
## the player sends sets one of the others, success or rejection.
n_none : U64
n_none = 0
n_moved : U64
n_moved = 1
n_built : U64
n_built = 2
n_captured : U64
n_captured = 3
n_doubled : U64
n_doubled = 4
n_summit : U64
n_summit = 5
n_built_cpu : U64
n_built_cpu = 6
n_captured_cpu : U64
n_captured_cpu = 7
n_doubled_cpu : U64
n_doubled_cpu = 8
n_summit_cpu : U64
n_summit_cpu = 9
n_final_x : U64
n_final_x = 10
n_final_o : U64
n_final_o = 11
n_final_draw : U64
n_final_draw = 12
n_hint_build : U64
n_hint_build = 13
n_hint_double : U64
n_hint_double = 14
n_undo : U64
n_undo = 15
n_reset : U64
n_reset = 16
n_next : U64
n_next = 17
n_cpu_on : U64
n_cpu_on = 18
n_cpu_off : U64
n_cpu_off = 19
n_help : U64
n_help = 20
n_unknown : U64
n_unknown = 21
n_extra : U64
n_extra = 22
n_empty : U64
n_empty = 23
n_edge : U64
n_edge = 24
n_support : U64
n_support = 25
n_locked : U64
n_locked = 26
n_double : U64
n_double = 27
n_over : U64
n_over = 28
n_next_early : U64
n_next_early = 29
n_undo_empty : U64
n_undo_empty = 30
n_undo_cap : U64
n_undo_cap = 31
n_hint_cap : U64
n_hint_cap = 32
n_cpu_locked : U64
n_cpu_locked = 33
n_at_start : U64
n_at_start = 34
n_snapshot : U64
n_snapshot = 35
n_hint_none : U64
n_hint_none = 36
n_reset_keep : U64
n_reset_keep = 37
n_next_max : U64
n_next_max = 38
n_next_ease : U64
n_next_ease = 39
n_next_same : U64
n_next_same = 40
n_reset_cap : U64
n_reset_cap = 41
n_quit : U64
n_quit = 42

## The seed is real: it is normalised mod 1000, parks the starting
## cursor, and rotates CPU/hint tie-breaking, so different seeds
## genuinely play different matches. Seed 0 is the classic start.
init : U64 -> Model
init = |seed| {
    board: List.repeat(bare, 16),
    cursor: (seed % 1000) % 16,
    moves: [],
    double_x: Bool.True,
    double_o: Bool.True,
    score: zero,
    cpu: Bool.True,
    notice: n_none,
    hints_x: 0,
    hints_o: 0,
    undos: 0,
    level: 1,
    seed: seed % 1000,
    resets_x: 0,
    resets_o: 0,
    difficulty: "normal",
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "X" } else { "O" }

other_side : Str -> Str
other_side = |side| if side == "X" { "O" } else { "X" }

pile : List(Pile), U64 -> Pile
pile = |board, i| match List.get(board, i) {
    Ok(p) => p
    Err(_) => bare
}

## Count every stone on a pile for the owner of its top.
count : Totals, Pile -> Totals
count = |t, p|
    if p.owner == "X" { { ..t, x: t.x + p.height } } else { { ..t, o: t.o + p.height } }

leader : Totals -> Str
leader = |t| if t.x == t.o { "-" } else if t.x > t.o { "X" } else { "O" }

## Each of the eight lines awards two points for a strict height majority.
line : List(Pile), U64, U64 -> Str
line = |board, start, step|
    leader(List.fold(axis, zero, |t, n| count(t, pile(board, start + step * n))))

bonus : Totals, Str -> Totals
bonus = |t, side|
    if side == "X" {
        { ..t, x: t.x + 2 }
    } else if side == "O" {
        { ..t, o: t.o + 2 }
    } else {
        t
    }

stones : List(Pile) -> Totals
stones = |board| List.fold(board, zero, count)

tally : List(Pile) -> Totals
tally = |board|
    List.fold(axis, stones(board), |t, i|
        bonus(bonus(t, line(board, i * 4, 1)), line(board, i, 4)))

## Paid hints are a point of debt each, taken off the tally (floored
## at zero on display, but the debt itself is remembered in hints_*,
## so a hint bought at 0-0 still costs once stones land).
score_with : List(Pile), U64, U64, U64, U64 -> Totals
score_with = |board, hx, ho, rx, ro| {
    t = tally(board)
    debt_x = hx + rx
    debt_o = ho + ro
    {
        x: if t.x >= debt_x { t.x - debt_x } else { 0 },
        o: if t.o >= debt_o { t.o - debt_o } else { 0 },
    }
}

outcome : Model -> Str
outcome = |m|
    if List.len(m.moves) < 12 {
        "in_progress"
    } else if m.score.x == m.score.o {
        "draw"
    } else {
        leader(m.score)
    }

## Only an orthogonal neighbour of equal or greater height can support
## taking an opposing pile. A height-three summit is permanent.
supports : Model, U64, U64 -> Bool
supports = |m, i, h| {
    p = pile(m.board, i)
    p.owner == turn(m) and p.height >= h
}

supported : Model, U64, U64 -> Bool
supported = |m, i, h|
    (i >= 4 and supports(m, i - 4, h))
    or (i < 12 and supports(m, i + 4, h))
    or (i % 4 > 0 and supports(m, i - 1, h))
    or (i % 4 < 3 and supports(m, i + 1, h))

can_double : Model -> Bool
can_double = |m| if turn(m) == "X" { m.double_x } else { m.double_o }

legal : Model, U64, Bool -> Bool
legal = |m, i, twice| {
    p = pile(m.board, i)
    friendly = p.height == 0 or p.owner == turn(m)
    if i >= 16 or List.len(m.moves) >= 12 or p.height == 3 {
        Bool.False
    } else if twice {
        can_double(m) and friendly and p.height <= 1
    } else {
        friendly or supported(m, i, p.height)
    }
}

## 0..15 for a single or capture, 16..31 for the once-per-side double.
## Extra state (hints, undos, level, seed, notice) rides through a
## build untouched: building never refunds anything.
raw_build : Model, U64 -> Model
raw_build = |m, code| {
    i = code % 16
    twice = code >= 16
    if code >= 32 or !legal(m, i, twice) {
        m
    } else {
        side = turn(m)
        add = if twice { 2 } else { 1 }
        raised = { owner: side, height: pile(m.board, i).height + add }
        match List.set(m.board, i, raised) {
            Err(_) => m
            Ok(board) => {
                board: board,
                cursor: i,
                moves: List.append(m.moves, code),
                double_x: m.double_x and !(twice and side == "X"),
                double_o: m.double_o and !(twice and side == "O"),
                score: score_with(board, m.hints_x, m.hints_o, m.resets_x, m.resets_o),
                cpu: m.cpu,
                notice: m.notice,
                hints_x: m.hints_x,
                hints_o: m.hints_o,
                undos: m.undos,
                level: m.level,
                seed: m.seed,
                resets_x: m.resets_x,
                resets_o: m.resets_o,
                difficulty: "normal",
            }
        }
    }
}

## Score swing of a build for the side to move in the first model.
swing_for : Model, Model -> I64
swing_for = |m, after|
    if turn(m) == "X" {
        (after.score.x.to_i64_wrap() - after.score.o.to_i64_wrap())
        - (m.score.x.to_i64_wrap() - m.score.o.to_i64_wrap())
    } else {
        (after.score.o.to_i64_wrap() - after.score.x.to_i64_wrap())
        - (m.score.o.to_i64_wrap() - m.score.x.to_i64_wrap())
    }

best_swing : Model -> I64
best_swing = |m|
    List.fold(all_codes, 0 - 999, |acc, code|
        if legal(m, code % 16, code >= 16) {
            got = swing_for(m, raw_build(m, code))
            if got > acc { got } else { acc }
        } else { acc })

## Seed-rotated tie-break rank: equal swings prefer the code whose
## rotated rank is lowest, so the seed changes CPU replies.
rank_of : U64, U64 -> U64
rank_of = |seed, code| (code + 32 - (seed % 32)) % 32

## Escalating CPU. Level 1 is the old greedy best-swing build.
## Level 2+ subtracts your best reply, so it stops doubling next to
## a pile that simply captures it. Level 3+ also prizes permanent
## summits and captures beyond their immediate swing.
cpu_eval : Model, U64 -> I64
cpu_eval = |m, code| {
    after = raw_build(m, code)
    base = swing_for(m, after)
    reply = if m.level >= 2 and List.len(after.moves) < 12 { best_swing(after) } else { 0 }
    summit_bonus = if m.level >= 3 and pile(after.board, code % 16).height == 3 { 2 } else { 0 }
    capture_bonus = if m.level >= 3 and pile(m.board, code % 16).owner == "X" { 1 } else { 0 }
    base - reply + summit_bonus + capture_bonus
}

cpu_move : Model -> Model
cpu_move = |m| {
    best = List.fold(all_codes, { code: 32, value: 0 - 999, rank: 99 }, |acc, code|
        if legal(m, code % 16, code >= 16) {
            value = cpu_eval(m, code)
            r = rank_of(m.seed, code)
            if value > acc.value or (value == acc.value and r < acc.rank) {
                { code: code, value: value, rank: r }
            } else { acc }
        } else { acc })
    if best.code >= 32 { m } else { raw_build(m, best.code) }
}

build : Model, U64 -> Model
build = |m, code| {
    after = raw_build(m, code)
    if after.cpu and List.len(after.moves) > List.len(m.moves) and List.len(after.moves) < 12 and turn(after) == "O" {
        cpu_move(after)
    } else { after }
}

## Undo the last turn (a full round against the CPU) by replay.
## Hints and the undo counter itself are NOT refunded, and undo is
## capped at three per match, so it cannot be looped to probe the
## CPU or to farm hints/doubles for free.
undo : Model -> Model
undo = |m| {
    want = if m.cpu { 2 } else { 1 }
    drop = if List.len(m.moves) < want { List.len(m.moves) } else { want }
    kept = List.take_first(m.moves, List.len(m.moves) - drop)
    start = { ..init(m.seed), cpu: Bool.False, hints_x: m.hints_x, hints_o: m.hints_o, level: m.level, resets_x: m.resets_x, resets_o: m.resets_o }
    replayed = List.fold(kept, start, |acc, code| raw_build(acc, code))
    { ..replayed, cpu: m.cpu, cursor: m.cursor, undos: m.undos + 1, notice: n_undo }
}

## Best legal code for the side to move by immediate swing; the paid
## hint parks the cursor there and says build or double.
best_code : Model -> U64
best_code = |m| {
    best = List.fold(all_codes, { code: 32, swing: 0 - 999, rank: 99 }, |acc, code|
        if legal(m, code % 16, code >= 16) {
            got = swing_for(m, raw_build(m, code))
            r = rank_of(m.seed, code)
            if got > acc.swing or (got == acc.swing and r < acc.rank) {
                { code: code, swing: got, rank: r }
            } else { acc }
        } else { acc })
    best.code
}

hints_of : Model, Str -> U64
hints_of = |m, side| if side == "X" { m.hints_x } else { m.hints_o }

resets_of : Model, Str -> U64
resets_of = |m, side| if side == "X" { m.resets_x } else { m.resets_o }

byte_at : List(U8), U64 -> U64
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b.to_u64()
    Err(_) => 0
}

## Snapshot digit field, 99 when the byte is not a digit at all, so
## forged bytes are rejected by range checks instead of underflowing.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, i| {
    b = byte_at(bytes, i)
    if b >= 48 and b <= 57 { b - 48 } else { 99 }
}

trim_bytes : List(U8) -> List(U8)
trim_bytes = |bytes|
    if List.is_empty(bytes) {
        bytes
    } else if byte_at(bytes, 0) == 32 {
        trim_bytes(List.drop_first(bytes, 1))
    } else if byte_at(bytes, List.len(bytes) - 1) == 32 {
        trim_bytes(List.take_first(bytes, List.len(bytes) - 1))
    } else {
        bytes
    }

## Buttons, the text box and a Quake-style terminal all drive the
## same commands: input is lower-cased, trimmed, one pair of square
## brackets is stripped ("[BUILD]" == "build" == "x" after aliasing),
## and aliases canonicalise before anything touches the move tape
## or a snapshot, so spelling never changes the saved state.
normalize : Str -> Str
normalize = |raw| {
    lowered = List.map(Str.to_utf8(raw), |b|
        if b >= 65 and b <= 90 { b + 32 }
        else if b == 9 or b == 13 or b == 10 { 32 }
        else { b })
    trimmed = trim_bytes(lowered)
    unbracketed =
        if List.len(trimmed) >= 3 and byte_at(trimmed, 0) == 91 and byte_at(trimmed, List.len(trimmed) - 1) == 93 {
            trim_bytes(List.drop_first(List.take_first(trimmed, List.len(trimmed) - 1), 1))
        } else {
            trimmed
        }
    match Str.from_utf8(unbracketed) {
        Ok(s) => s
        Err(_) => "!bad"
    }
}

canon : Str -> Str
canon = |raw| {
    ev = normalize(raw)
    if ev == "" {
        ""
    } else if Str.contains(ev, " ") {
        # One command per event: "reset junk" must not wipe the match.
        "!extra"
    } else if ev == "up" or ev == "north" or ev == "k" {
        "w"
    } else if ev == "down" or ev == "south" or ev == "j" {
        "s"
    } else if ev == "left" or ev == "west" {
        "a"
    } else if ev == "right" or ev == "east" {
        "d"
    } else if ev == "build" or ev == "place" or ev == "enter" or ev == "space" or ev == "confirm" {
        "x"
    } else if ev == "double" or ev == "two" {
        "z"
    } else if ev == "cpu" or ev == "solo" or ev == "2p" or ev == "hotseat" or ev == "toggle" {
        "c"
    } else if ev == "hint" {
        "h"
    } else if ev == "undo" or ev == "back" or ev == "u" {
        "undo"
    } else if ev == "q" {
        "quit"
    } else if ev == "restart" {
        "reset"
    } else if ev == "rematch" or ev == "again" {
        "next"
    } else {
        ev
    }
}

## "b3" style coordinates park the cursor (columns a-d, rows 1-4).
coord_target : Str -> U64
coord_target = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 2 {
        col = byte_at(bytes, 0)
        row = byte_at(bytes, 1)
        if col >= 97 and col <= 100 and row >= 49 and row <= 52 {
            (row - 49) * 4 + (col - 97)
        } else {
            16
        }
    } else {
        16
    }
}

reject : Model, U64 -> Model
reject = |m, code| { ..m, notice: code }

build_action : Model, U64 -> Model
build_action = |m, code| {
    side = turn(m)
    before = pile(m.board, code % 16)
    after = build(m, code)
    summit = pile(after.board, code % 16).height == 3 and pile(after.board, code % 16).owner == side
    captured = before.owner == other_side(side)
    cpu_replied = List.len(after.moves) == List.len(m.moves) + 2
    done = outcome(after)
    notice =
        if done == "X" {
            n_final_x
        } else if done == "O" {
            n_final_o
        } else if done == "draw" {
            n_final_draw
        } else if summit and cpu_replied {
            n_summit_cpu
        } else if captured and cpu_replied {
            n_captured_cpu
        } else if code >= 16 and cpu_replied {
            n_doubled_cpu
        } else if cpu_replied {
            n_built_cpu
        } else if summit {
            n_summit
        } else if captured {
            n_captured
        } else if code >= 16 {
            n_doubled
        } else {
            n_built
        }
    { ..after, notice: notice }
}

## Reset/quit restarts the board but preserves the setup (CPU or
## hotseat, level) on a FRESH seed, so a revealed CPU line cannot
## be replayed verbatim. Mid-match it also preserves hint debt and
## the undo count and charges the side to move one point of
## scouting debt (capped at three per side), so probing the CPU
## then resetting is never free. A finished match resets the debt
## but still advances the seed: no farming a memorised layout.
reset_action : Model, Bool -> Model
reset_action = |m, quitting|
    if List.is_empty(m.moves) {
        reject(m, n_at_start)
    } else if List.len(m.moves) >= 12 {
        { ..init((m.seed + 1) % 1000), cpu: m.cpu, level: m.level, notice: if quitting { n_quit } else { n_reset } }
    } else if resets_of(m, turn(m)) >= 3 {
        reject(m, n_reset_cap)
    } else {
        {
            ..init((m.seed + 1) % 1000),
            cpu: m.cpu,
            level: m.level,
            hints_x: m.hints_x,
            hints_o: m.hints_o,
            undos: m.undos,
            resets_x: if turn(m) == "X" { m.resets_x + 1 } else { m.resets_x },
            resets_o: if turn(m) == "O" { m.resets_o + 1 } else { m.resets_o },
            notice: if quitting { n_quit } else { n_reset_keep },
        }
    }

## Next always moves to a fresh seed. A solo win (or any hotseat
## result) escalates the CPU level to a cap of 5; a solo draw
## rematches at the same level; a solo loss EASES the level
## (floor 1) instead of punishing the loser with a harder CPU.
next_action : Model -> Model
next_action = |m|
    if List.len(m.moves) < 12 {
        reject(m, n_next_early)
    } else {
        won = outcome(m)
        escalates = !m.cpu or won == "X"
        raised =
            if escalates {
                if m.level >= 5 { 5 } else { m.level + 1 }
            } else if won == "draw" {
                m.level
            } else if m.level > 1 {
                m.level - 1
            } else {
                1
            }
        notice =
            if escalates and m.level >= 5 {
                n_next_max
            } else if escalates {
                n_next
            } else if won == "draw" {
                n_next_same
            } else {
                n_next_ease
            }
        { ..init((m.seed + 1) % 1000), cpu: m.cpu, level: raised, notice: notice }
    }

## Hints are paid and capped: one point of debt, at most two per
## side per match, charged before the answer is shown, and never
## refunded by undo or a mid-match reset.
hint_action : Model -> Model
hint_action = |m| {
    side = turn(m)
    code = best_code(m)
    if hints_of(m, side) >= 2 {
        reject(m, n_hint_cap)
    } else if code >= 32 {
        reject(m, n_hint_none)
    } else {
        hx = if side == "X" { m.hints_x + 1 } else { m.hints_x }
        ho = if side == "O" { m.hints_o + 1 } else { m.hints_o }
        {
            ..m,
            cursor: code % 16,
            hints_x: hx,
            hints_o: ho,
            score: score_with(m.board, hx, ho, m.resets_x, m.resets_o),
            notice: if code >= 16 { n_hint_double } else { n_hint_build },
        }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw|
    if pid == 0 {
        m
    } else {
        ev = canon(raw)
        finished = List.len(m.moves) >= 12
        target = coord_target(ev)
        if ev == "" {
            reject(m, n_empty)
        } else if ev == "!extra" {
            reject(m, n_extra)
        } else if ev == "help" or ev == "?" {
            reject(m, n_help)
        } else if ev == "reset" {
            reset_action(m, Bool.False)
        } else if ev == "quit" {
            reset_action(m, Bool.True)
        } else if ev == "next" {
            next_action(m)
        } else if ev == "undo" {
            if List.is_empty(m.moves) {
                reject(m, n_undo_empty)
            } else if m.undos >= 3 {
                reject(m, n_undo_cap)
            } else {
                undo(m)
            }
        } else if ev == "c" {
            # Mode is setup, not a mid-match escape hatch: toggling
            # the CPU off to dodge its move (or on to steal O's) is
            # locked once stones are down. Reset/next first.
            if !List.is_empty(m.moves) {
                reject(m, n_cpu_locked)
            } else {
                { ..m, cpu: !m.cpu, notice: if m.cpu { n_cpu_off } else { n_cpu_on } }
            }
        } else if finished and (ev == "x" or ev == "z" or ev == "w" or ev == "a" or ev == "s" or ev == "d" or ev == "h" or target < 16) {
            reject(m, n_over)
        } else if ev == "h" {
            hint_action(m)
        } else if target < 16 {
            { ..m, cursor: target, notice: n_moved }
        } else if ev == "x" {
            if pile(m.board, m.cursor).height == 3 {
                reject(m, n_locked)
            } else if !legal(m, m.cursor, Bool.False) {
                reject(m, n_support)
            } else {
                build_action(m, m.cursor)
            }
        } else if ev == "z" {
            if pile(m.board, m.cursor).height == 3 {
                reject(m, n_locked)
            } else if !legal(m, m.cursor, Bool.True) {
                reject(m, n_double)
            } else {
                build_action(m, m.cursor + 16)
            }
        } else if ev == "w" {
            if m.cursor >= 4 { { ..m, cursor: m.cursor - 4, notice: n_moved } } else { reject(m, n_edge) }
        } else if ev == "s" {
            if m.cursor < 12 { { ..m, cursor: m.cursor + 4, notice: n_moved } } else { reject(m, n_edge) }
        } else if ev == "a" {
            if m.cursor % 4 > 0 { { ..m, cursor: m.cursor - 1, notice: n_moved } } else { reject(m, n_edge) }
        } else if ev == "d" {
            if m.cursor % 4 < 3 { { ..m, cursor: m.cursor + 1, notice: n_moved } } else { reject(m, n_edge) }
        } else {
            reject(m, n_unknown)
        }
    }

label : Pile -> Str
label = |p| if p.height == 0 { ".." } else { "${p.owner}${p.height.to_str()}" }

coord : U64 -> Str
coord = |i| {
    col = match List.get(Str.to_utf8("abcd"), i % 4) {
        Ok(b) => b
        Err(_) => 63
    }
    match Str.from_utf8([col]) {
        Ok(s) => "${s}${(i / 4 + 1).to_str()}"
        Err(_) => "?"
    }
}

status : Model -> Str
status = |m| {
    won = outcome(m)
    if won == "in_progress" {
        "${turn(m)} to move"
    } else if won == "draw" {
        "Draw"
    } else {
        "${won} wins"
    }
}

neighbour_owned : Model, U64, Str, U64 -> Bool
neighbour_owned = |m, i, side, min_h| {
    up = i >= 4 and pile(m.board, i - 4).owner == side and pile(m.board, i - 4).height >= min_h
    down = i < 12 and pile(m.board, i + 4).owner == side and pile(m.board, i + 4).height >= min_h
    left = i % 4 > 0 and pile(m.board, i - 1).owner == side and pile(m.board, i - 1).height >= min_h
    right = i % 4 < 3 and pile(m.board, i + 1).owner == side and pile(m.board, i + 1).height >= min_h
    up or down or left or right
}

## DANGER is derived, never stored: the opponent can capture one of
## the side-to-move's piles next turn, can raise a permanent summit,
## or the side to move trails in the last builds.
capture_threat : Model -> Bool
capture_threat = |m| {
    foe = other_side(turn(m))
    List.fold(all_cells, Bool.False, |acc, i| {
        p = pile(m.board, i)
        acc or (p.owner == turn(m) and p.height > 0 and p.height < 3 and neighbour_owned(m, i, foe, p.height))
    })
}

summit_threat : Model -> Bool
summit_threat = |m| {
    foe = other_side(turn(m))
    foe_double = if foe == "X" { m.double_x } else { m.double_o }
    List.fold(all_cells, Bool.False, |acc, i| {
        p = pile(m.board, i)
        acc or (p.owner == foe and (p.height == 2 or (p.height == 1 and foe_double)))
    })
}

danger_line : Model -> Str
danger_line = |m| {
    side = turn(m)
    foe = other_side(side)
    mine = if side == "X" { m.score.x } else { m.score.o }
    theirs = if side == "X" { m.score.o } else { m.score.x }
    if List.len(m.moves) >= 12 {
        ""
    } else if capture_threat(m) {
        "\nDANGER: ${foe} can capture a ${side} pile next turn - capture first, summit it, or take a line instead."
    } else if summit_threat(m) {
        "\nDANGER: ${foe} can raise a permanent height-3 summit next turn."
    } else if List.len(m.moves) >= 10 and mine < theirs {
        "\nDANGER: ${side} trails with ${(12 - List.len(m.moves)).to_str()} builds left - only a capture or a line swing saves this."
    } else {
        ""
    }
}

## Arcade grade for the result: margin sets the band, hint debt and
## undos spent by the graded side drop it. Solo grades you (X);
## hotseat grades the winner.
grade_of : Model -> Str
grade_of = |m|
    if List.len(m.moves) < 12 {
        "-"
    } else {
        won = outcome(m)
        margin = if m.score.x >= m.score.o { m.score.x - m.score.o } else { m.score.o - m.score.x }
        base =
            if won == "draw" {
                2
            } else if m.cpu and won == "O" {
                if margin <= 4 { 1 } else { 0 }
            } else if margin >= 8 {
                5
            } else if margin >= 5 {
                4
            } else if margin >= 3 {
                3
            } else {
                2
            }
        graded_hints = if m.cpu or won == "X" { m.hints_x } else { m.hints_o }
        graded_resets = if m.cpu or won == "X" { m.resets_x } else { m.resets_o }
        spent = graded_hints + graded_resets + m.undos
        drop = if spent >= 4 { 2 } else if spent >= 2 { 1 } else { 0 }
        lowered = if base > drop { base - drop } else { 0 }
        final_rank = if base >= 2 and lowered < 1 { 1 } else { lowered }
        if final_rank >= 5 {
            "S"
        } else if final_rank == 4 {
            "A"
        } else if final_rank == 3 {
            "B"
        } else if final_rank == 2 {
            "C"
        } else if final_rank == 1 {
            "D"
        } else {
            "F"
        }
    }

notice_text : Model -> Str
notice_text = |m|
    if m.notice == n_moved {
        "Cursor ${coord(m.cursor)} (${label(pile(m.board, m.cursor))})."
    } else if m.notice == n_built {
        "Built. ${turn(m)} to move."
    } else if m.notice == n_captured {
        "Captured the whole pile. ${turn(m)} to move."
    } else if m.notice == n_doubled {
        "Doubled - that side's double is spent. ${turn(m)} to move."
    } else if m.notice == n_summit {
        "Summit! Height 3 is permanent. ${turn(m)} to move."
    } else if m.notice == n_built_cpu {
        "Built, and the CPU replied. Your move."
    } else if m.notice == n_captured_cpu {
        "Captured the whole pile, and the CPU replied. Your move."
    } else if m.notice == n_doubled_cpu {
        "Doubled, and the CPU replied. Your move."
    } else if m.notice == n_summit_cpu {
        "Summit! Height 3 is permanent. The CPU replied; your move."
    } else if m.notice == n_final_x {
        "Match over: X wins. Grade ${grade_of(m)}. [next] for the next match, [reset] retries this level on a fresh seed."
    } else if m.notice == n_final_o {
        "Match over: O wins. Grade ${grade_of(m)}. [next] eases the CPU, [reset] retries this level on a fresh seed."
    } else if m.notice == n_final_draw {
        "Match over: draw. Grade ${grade_of(m)}. [next] rematches at this level, [reset] retries on a fresh seed."
    } else if m.notice == n_hint_build {
        "Hint paid (-1 pt, ${hints_of(m, turn(m)).to_str()}/2 used): build [x] at ${coord(m.cursor)}."
    } else if m.notice == n_hint_double {
        "Hint paid (-1 pt, ${hints_of(m, turn(m)).to_str()}/2 used): double [z] at ${coord(m.cursor)}."
    } else if m.notice == n_undo {
        "Undone (${m.undos.to_str()}/3). Hint debt is not refunded."
    } else if m.notice == n_reset {
        "New match, same setup at level ${m.level.to_str()} on a fresh seed. X to move."
    } else if m.notice == n_next {
        "Level ${m.level.to_str()}: the CPU looks further ahead now. Same setup, fresh seed."
    } else if m.notice == n_next_max {
        "Level 5 is the top; rematch on a fresh seed, same setup."
    } else if m.notice == n_cpu_on {
        "CPU plays O (solo). Toggle [cpu] again before building for 2P hotseat."
    } else if m.notice == n_cpu_off {
        "2P hotseat: X and O share the cursor. Toggle [cpu] before building for solo."
    } else if m.notice == n_help {
        "Commands: w/a/s/d or a coordinate like b3 moves, x builds/captures, z doubles once per side, h hint (-1 pt, max 2), undo (max 3), c toggles CPU before the first build, reset/quit restarts on a fresh seed (-1 pt scouting debt mid-match, max 3), next after a result escalates a win and eases a solo loss. Case, [brackets] and words like build/double/place all work."
    } else if m.notice == n_unknown {
        "ERROR: unknown command - nothing changed. Try w/a/s/d, x, z, hint, undo, cpu, reset, quit, next or help."
    } else if m.notice == n_extra {
        "ERROR: one command at a time - extra words rejected, nothing changed."
    } else if m.notice == n_empty {
        "ERROR: empty command - nothing changed. Try x to build or help."
    } else if m.notice == n_edge {
        "Edge of the ridge - the cursor cannot move that way."
    } else if m.notice == n_support {
        "Cannot capture there: a friendly neighbour at least as high as the target must support it (diagonals do not count)."
    } else if m.notice == n_locked {
        "Summit locked: height 3 is permanent and cannot be built on or captured."
    } else if m.notice == n_double {
        "Double refused: once per side, only on empty land or your own single stone, and it cannot capture."
    } else if m.notice == n_over {
        if m.undos < 3 {
            "Match over - [next] for the next match, [reset] to retry, [undo] to take back the finish."
        } else {
            "Match over - [next] for the next match, [reset] to retry on a fresh seed."
        }
    } else if m.notice == n_next_early {
        "Next unlocks after all 12 builds - finish the match first (or reset)."
    } else if m.notice == n_undo_empty {
        "Nothing to undo yet."
    } else if m.notice == n_undo_cap {
        "Undo cap reached (3 per match) - play it out or reset."
    } else if m.notice == n_hint_cap {
        "Hint cap reached (2 per side per match) - no charge, no hint."
    } else if m.notice == n_cpu_locked {
        "CPU/hotseat is locked once stones are down - reset or finish, then toggle cpu."
    } else if m.notice == n_at_start {
        "Already at the start of the match - build something first."
    } else if m.notice == n_snapshot {
        "Snapshot rejected as invalid or forged - fresh match instead."
    } else if m.notice == n_hint_none {
        "No legal build to hint at - no charge."
    } else if m.notice == n_reset_keep {
        "Board reset on a fresh seed - scouting debt -1 pt charged, and hint debt and undos spent are kept, not refunded."
    } else if m.notice == n_next_ease {
        "Eased to level ${m.level.to_str()}: the CPU looks less far ahead. Same setup, fresh seed - win to climb back."
    } else if m.notice == n_next_same {
        "Drawn match rematched at level ${m.level.to_str()} on a fresh seed, same setup."
    } else if m.notice == n_reset_cap {
        "Reset/quit cap reached (3 scouting debts per side) - nothing changed; play it out or undo."
    } else if m.notice == n_quit {
        "Quit to a fresh board at level ${m.level.to_str()} on a fresh seed - any scouting, hint and undo debt is kept, not refunded."
    } else {
        ""
    }

context_line : Model -> Str
context_line = |m|
    if List.len(m.moves) >= 12 {
        if m.cpu and outcome(m) == "O" {
            "Result: ${status(m)}  Grade: ${grade_of(m)}  [next] eases the CPU, [reset] retries level ${m.level.to_str()} on a fresh seed"
        } else if m.cpu and outcome(m) == "draw" {
            "Result: ${status(m)}  Grade: ${grade_of(m)}  [next] rematches level ${m.level.to_str()}, [reset] retries on a fresh seed"
        } else {
            "Result: ${status(m)}  Grade: ${grade_of(m)}  [next] escalates the CPU, [reset] retries level ${m.level.to_str()} on a fresh seed"
        }
    } else if pile(m.board, m.cursor).height == 3 {
        "Cursor ${coord(m.cursor)}: summit locked - move the cursor"
    } else if !legal(m, m.cursor, Bool.False) and !legal(m, m.cursor, Bool.True) {
        "Cursor ${coord(m.cursor)} (${label(pile(m.board, m.cursor))}): needs a friendly neighbour at least as high to capture"
    } else if legal(m, m.cursor, Bool.True) {
        "Cursor ${coord(m.cursor)} (${label(pile(m.board, m.cursor))}): [x] build/capture or [z] double"
    } else {
        "Cursor ${coord(m.cursor)} (${label(pile(m.board, m.cursor))}): [x] build/capture"
    }

## State-aware button row: every label is a command the game
## accepts verbatim, and only buttons that do something right now
## are shown (no dead [next] mid-match, no [w] off the ridge, no
## [x] on a summit, no [hint] once the cap is spent).
buttons_line : Model -> Str
buttons_line = |m| {
    finished = List.len(m.moves) >= 12
    p0 = []
    p1 = if !finished and m.cursor >= 4 { List.append(p0, "[w]") } else { p0 }
    p2 = if !finished and m.cursor % 4 > 0 { List.append(p1, "[a]") } else { p1 }
    p3 = if !finished and m.cursor < 12 { List.append(p2, "[s]") } else { p2 }
    p4 = if !finished and m.cursor % 4 < 3 { List.append(p3, "[d]") } else { p3 }
    p5 = if !finished and legal(m, m.cursor, Bool.False) { List.append(p4, "[x]") } else { p4 }
    p6 = if !finished and legal(m, m.cursor, Bool.True) { List.append(p5, "[z]") } else { p5 }
    p7 = if !finished and hints_of(m, turn(m)) < 2 and best_code(m) < 32 { List.append(p6, "[hint]") } else { p6 }
    p8 = if !List.is_empty(m.moves) and m.undos < 3 { List.append(p7, "[undo]") } else { p7 }
    p9 = if List.is_empty(m.moves) { List.append(p8, "[cpu]") } else { p8 }
    can_restart = !List.is_empty(m.moves) and (finished or resets_of(m, turn(m)) < 3)
    p10 = if can_restart { List.append(p9, "[reset]") } else { p9 }
    p11 = if can_restart { List.append(p10, "[quit]") } else { p10 }
    p12 = if finished { List.append(p11, "[next]") } else { p11 }
    parts = List.append(p12, "[help]")
    "Buttons:${List.fold(parts, "", |acc, part| "${acc} ${part}")}"
}

view : Model -> Str
view = |m| {
    rows = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 4 + col
            cell = label(pile(m.board, i))
            if m.cursor == i { "${s}[${cell}]" } else { "${s} ${cell} " }
        })
        "${acc}\n  ${cells} | ${line(m.board, row * 4, 1)}"
    })
    columns = List.fold(axis, "", |s, col| "${s} ${line(m.board, col, 4)}  ")
    dx = if m.double_x { "1" } else { "0" }
    do_left = if m.double_o { "1" } else { "0" }
    mode = if m.cpu { "CPU plays O" } else { "2P hotseat" }
    phase = if List.len(m.moves) < 4 { "opening" } else if List.len(m.moves) < 8 { "contest" } else { "endgame" }
    st = stones(m.board)
    tt = tally(m.board)
    notice_part = if m.notice == n_none { "" } else { "\nNotice: ${notice_text(m)}" }
    foe_label = if m.cpu { "the CPU (O)" } else { "the other side" }
    "CAIRN  Level ${m.level.to_str()}  ${List.len(m.moves).to_str()}/12 builds (${phase})  ${status(m)}  ${mode}\nGOAL: outscore ${foe_label} after 12 builds (6 each) - pile height plus 2 per row/column you lead; height-3 summits are permanent. GRADE pace: win by 8+ S, 5+ A, 3+ B; hints, undos and resets lower it.\nSCORE  X ${m.score.x.to_str()} (stones ${st.x.to_str()} + lines ${(tt.x - st.x).to_str()} - debt ${(m.hints_x + m.resets_x).to_str()})   O ${m.score.o.to_str()} (stones ${st.o.to_str()} + lines ${(tt.o - st.o).to_str()} - debt ${(m.hints_o + m.resets_o).to_str()})${rows}\n  ${columns}\nDoubles X:${dx} O:${do_left}   Hints X:${m.hints_x.to_str()}/2 O:${m.hints_o.to_str()}/2 (-1 pt each)   Resets X:${m.resets_x.to_str()}/3 O:${m.resets_o.to_str()}/3 (-1 pt each)   Undos ${m.undos.to_str()}/3${danger_line(m)}${notice_part}\n${buttons_line(m)}\n${context_line(m)}"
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
        id_scale_json_u64_all(raw, "\"x_score\":", d, "")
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
    doc = RocJson.Object([
        { key: "board", value: RocJson.Array(List.map(m.board, |p| RocJson.String(label(p)))) },
        { key: "plays", value: RocJson.Number(List.len(m.moves).to_str()) },
        { key: "x_score", value: RocJson.Number(m.score.x.to_str()) },
        { key: "o_score", value: RocJson.Number(m.score.o.to_str()) },
        { key: "level", value: RocJson.Number(m.level.to_str()) },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "grade", value: RocJson.String(grade_of(m)) },
        { key: "resets_x", value: RocJson.Number(m.resets_x.to_str()) },
        { key: "resets_o", value: RocJson.Number(m.resets_o.to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("cairn") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
            { key: "outcome", value: RocJson.String(outcome(m)) },
            { key: "summary", value: RocJson.String("${status(m)}  X ${m.score.x.to_str()}  O ${m.score.o.to_str()}  level ${m.level.to_str()}  grade ${grade_of(m)}") },
        ]) },
    ])
    match RocJson.encode(doc) {
        Ok(text) => text
        Err(_) => ""
    }
}

## Snapshots. C1 (legacy hotseat) and C2 (CPU flag) keep their exact
## old bytes whenever the newer state is at its defaults, so old
## snapshots restore identically and re-save byte-identically. C3 is
## additive only: C3 + flag + cursor + move letters + "-" + level,
## hints_x, hints_o, undos digits + notice letter + 3 seed digits.
## C4 appends resets_x and resets_o digits and is used only when a
## scouting debt exists, so every C1/C2/C3 byte string keeps its old
## meaning. Capitals are single placements in row-major order; lower
## case is a double. Restore replays the moves and demands the
## canonical re-save match, a plausible notice for the position, and
## no debt a side could never have incurred (the CPU never hints or
## resets), so illegal histories and forged fields are rejected
## instead of trusted.
letter : U64 -> U8
letter = |code|
    match List.get(Str.to_utf8("ABCDEFGHIJKLMNOPabcdefghijklmnop"), code) {
        Ok(byte) => byte
        Err(_) => 63
    }

decode : U8 -> U64
decode = |byte|
    if byte >= 65 and byte <= 80 {
        byte.to_u64() - 65
    } else if byte >= 97 and byte <= 112 {
        byte.to_u64() - 97 + 16
    } else {
        32
    }

table_byte : Str, U64 -> U8
table_byte = |table, i|
    match List.get(Str.to_utf8(table), i) {
        Ok(byte) => byte
        Err(_) => 63
    }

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
    flag = if m.cpu { 83 } else { 72 }
    plain = m.level == 1 and m.hints_x == 0 and m.hints_o == 0 and m.undos == 0 and m.notice == n_none and m.seed == 0 and m.resets_x == 0 and m.resets_o == 0
    scouted = m.resets_x > 0 or m.resets_o > 0
    version = if plain { 50 } else if scouted { 52 } else { 51 }
    head = [67, version, flag, letter(m.cursor)]
    body = List.fold(m.moves, head, |acc, n| List.append(acc, letter(n)))
    suffix_base = [
        45,
        table_byte("0123456789", m.level),
        table_byte("0123456789", m.hints_x),
        table_byte("0123456789", m.hints_o),
        table_byte("0123456789", m.undos),
        table_byte("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopq", m.notice),
        table_byte("0123456789", m.seed / 100),
        table_byte("0123456789", (m.seed / 10) % 10),
        table_byte("0123456789", m.seed % 10),
    ]
    suffix = if scouted {
        List.append(List.append(suffix_base, table_byte("0123456789", m.resets_x)), table_byte("0123456789", m.resets_o))
    } else {
        suffix_base
    }
    bytes = if plain { body } else { List.fold(suffix, body, |acc, b| List.append(acc, b)) }
    match Str.from_utf8(bytes) {
        Ok(text) => text
        Err(_) => ""
    }
}

rejected_snapshot : Model
rejected_snapshot = { ..init(0), notice: n_snapshot }

restore_candidate : List(U8), U64, U64, Bool, U64, U64, U64, U64, U64, U64, U64, U64 -> Model
restore_candidate = |bytes, head, move_count, cpu_flag, lvl, hx, ho, undo_count, notice_code, seed_val, rx, ro| {
    start = {
        ..init(seed_val),
        cpu: Bool.False,
        hints_x: hx,
        hints_o: ho,
        undos: undo_count,
        level: lvl,
        notice: notice_code,
        resets_x: rx,
        resets_o: ro,
    }
    tape = List.take_first(List.drop_first(bytes, head), move_count)
    replay = List.fold(tape, start, |acc, b| raw_build(acc, decode(b)))
    { ..replay, cursor: decode(match List.get(bytes, head - 1) {
        Ok(b) => b
        Err(_) => 63
    }), cpu: cpu_flag }
}

## A notice must be one real play could have left on this exact
## position: no final notice mid-match, no hint notice without the
## paid hint parked on the hinted square, no reset/next/cpu notice
## with stones down, no CPU-reply notice in hotseat, and so on.
notice_plausible : Model -> Bool
notice_plausible = |m| {
    finished = List.len(m.moves) >= 12
    won = outcome(m)
    if m.notice == n_none {
        Bool.True
    } else if m.notice == n_final_x {
        finished and won == "X"
    } else if m.notice == n_final_o {
        finished and won == "O"
    } else if m.notice == n_final_draw {
        finished and won == "draw"
    } else if m.notice == n_hint_build or m.notice == n_hint_double {
        hint_code = best_code(m)
        !finished and hints_of(m, turn(m)) > 0 and hint_code < 32
            and m.cursor == hint_code % 16
            and (m.notice == n_hint_double) == (hint_code >= 16)
    } else if m.notice == n_built_cpu or m.notice == n_captured_cpu or m.notice == n_doubled_cpu or m.notice == n_summit_cpu {
        m.cpu and !finished and List.len(m.moves) >= 2 and List.len(m.moves) % 2 == 0
    } else if m.notice == n_built or m.notice == n_captured or m.notice == n_doubled or m.notice == n_summit {
        !m.cpu and !finished and !List.is_empty(m.moves)
    } else if m.notice == n_moved {
        !finished
    } else if m.notice == n_undo {
        m.undos > 0
    } else if m.notice == n_reset_keep {
        List.is_empty(m.moves) and m.resets_x + m.resets_o > 0
    } else if m.notice == n_quit {
        # Quit also lands on a fresh board from a finished match,
        # where the debt has already been cleared.
        List.is_empty(m.moves)
    } else if m.notice == n_reset or m.notice == n_next or m.notice == n_next_max or m.notice == n_next_ease or m.notice == n_next_same or m.notice == n_cpu_on or m.notice == n_cpu_off or m.notice == n_at_start or m.notice == n_undo_empty {
        List.is_empty(m.moves)
    } else if m.notice == n_over {
        finished
    } else if m.notice == n_next_early {
        !finished
    } else if m.notice == n_undo_cap {
        m.undos >= 3
    } else if m.notice == n_hint_cap {
        hints_of(m, turn(m)) >= 2
    } else if m.notice == n_cpu_locked {
        !List.is_empty(m.moves)
    } else if m.notice == n_hint_none {
        best_code(m) >= 32
    } else if m.notice == n_reset_cap {
        !finished and !List.is_empty(m.moves) and resets_of(m, turn(m)) >= 3
    } else if m.notice == n_snapshot {
        m == rejected_snapshot
    } else {
        # Help and plain rejection notices can land on any position.
        m.notice == n_help or m.notice == n_unknown or m.notice == n_extra
            or m.notice == n_empty or m.notice == n_edge or m.notice == n_support
            or m.notice == n_locked or m.notice == n_double
    }
}

## A candidate is only accepted if it is a state real play can
## reach: every taped move was legal, the cursor is on the ridge,
## a CPU match is never left waiting on O (the CPU replies at
## once), the CPU side carries no hint/reset debt it could never
## have incurred, the notice fits the position, and modern
## snapshots re-save to the exact same bytes.
accept : Model, Str, U64, Bool -> Model
accept = |candidate, s, move_count, legacy|
    if candidate.cursor >= 16 or List.len(candidate.moves) != move_count {
        rejected_snapshot
    } else if candidate.cpu and List.len(candidate.moves) < 12 and turn(candidate) == "O" {
        rejected_snapshot
    } else if candidate.cpu and (candidate.hints_o > 0 or candidate.resets_o > 0) {
        rejected_snapshot
    } else if !notice_plausible(candidate) {
        rejected_snapshot
    } else if legacy {
        candidate
    } else if snapshot(candidate) == s {
        candidate
    } else {
        rejected_snapshot
    }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |s| {
    bytes = Str.to_utf8(s)
    total = List.len(bytes)
    legacy = byte_at(bytes, 1) == 49
    modern = byte_at(bytes, 1) == 50 or byte_at(bytes, 1) == 51 or byte_at(bytes, 1) == 52
    flag_ok = byte_at(bytes, 2) == 83 or byte_at(bytes, 2) == 72
    if byte_at(bytes, 0) != 67 or !(legacy or modern) {
        rejected_snapshot
    } else if legacy {
        if total < 3 or total > 15 {
            rejected_snapshot
        } else {
            accept(restore_candidate(bytes, 3, total - 3, Bool.False, 1, 0, 0, 0, n_none, 0, 0, 0), s, total - 3, Bool.True)
        }
    } else if !flag_ok {
        rejected_snapshot
    } else if byte_at(bytes, 1) == 50 {
        if total < 4 or total > 16 {
            rejected_snapshot
        } else {
            accept(restore_candidate(bytes, 4, total - 4, byte_at(bytes, 2) == 83, 1, 0, 0, 0, n_none, 0, 0, 0), s, total - 4, Bool.False)
        }
    } else if byte_at(bytes, 1) == 51 {
        if total < 13 or total > 25 or byte_at(bytes, total - 9) != 45 {
            rejected_snapshot
        } else {
            lvl = digit_at(bytes, total - 8)
            hx = digit_at(bytes, total - 7)
            ho = digit_at(bytes, total - 6)
            undo_count = digit_at(bytes, total - 5)
            notice_byte = byte_at(bytes, total - 4)
            notice_code = if notice_byte >= 65 and notice_byte <= 90 {
                notice_byte - 65
            } else if notice_byte >= 97 and notice_byte <= 113 {
                notice_byte - 97 + 26
            } else {
                99
            }
            seed_hi = digit_at(bytes, total - 3)
            seed_mid = digit_at(bytes, total - 2)
            seed_lo = digit_at(bytes, total - 1)
            fields_ok = lvl >= 1 and lvl <= 5 and hx <= 2 and ho <= 2 and undo_count <= 3
                and notice_code <= 42 and seed_hi <= 9 and seed_mid <= 9 and seed_lo <= 9
            if !fields_ok {
                rejected_snapshot
            } else {
                seed_val = seed_hi * 100 + seed_mid * 10 + seed_lo
                candidate = restore_candidate(bytes, 4, total - 13, byte_at(bytes, 2) == 83, lvl, hx, ho, undo_count, notice_code, seed_val, 0, 0)
                accept(candidate, s, total - 13, Bool.False)
            }
        }
    } else if total < 15 or total > 27 or byte_at(bytes, total - 11) != 45 {
        rejected_snapshot
    } else {
        lvl4 = digit_at(bytes, total - 10)
        hx4 = digit_at(bytes, total - 9)
        ho4 = digit_at(bytes, total - 8)
        undo4 = digit_at(bytes, total - 7)
        notice_byte4 = byte_at(bytes, total - 6)
        notice_code4 = if notice_byte4 >= 65 and notice_byte4 <= 90 {
            notice_byte4 - 65
        } else if notice_byte4 >= 97 and notice_byte4 <= 113 {
            notice_byte4 - 97 + 26
        } else {
            99
        }
        seed_hi4 = digit_at(bytes, total - 5)
        seed_mid4 = digit_at(bytes, total - 4)
        seed_lo4 = digit_at(bytes, total - 3)
        rx4 = digit_at(bytes, total - 2)
        ro4 = digit_at(bytes, total - 1)
        fields_ok4 = lvl4 >= 1 and lvl4 <= 5 and hx4 <= 2 and ho4 <= 2 and undo4 <= 3
            and notice_code4 <= 42 and seed_hi4 <= 9 and seed_mid4 <= 9 and seed_lo4 <= 9
            and rx4 <= 3 and ro4 <= 3 and rx4 + ro4 > 0
        if !fields_ok4 {
            rejected_snapshot
        } else {
            seed_val4 = seed_hi4 * 100 + seed_mid4 * 10 + seed_lo4
            candidate4 = restore_candidate(bytes, 4, total - 15, byte_at(bytes, 2) == 83, lvl4, hx4, ho4, undo4, notice_code4, seed_val4, rx4, ro4)
            accept(candidate4, s, total - 15, Bool.False)
        }
    }
}

play : List(Str) -> Model
play = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

# Oracle: X owns 3+3+1 and takes row 0 and column 2. O owns 3+3 and
# takes row 1. Columns 0 and 1 tie and neither earns a bonus for them.
finish = play(["c",
    "z", "s", "x", "w", "x", "s", "x",
    "w", "d", "x", "s", "a", "x",
    "w", "d", "x", "s", "x", "w", "x", "s", "x",
    "w", "d", "x", "s", "a", "x",
])

expect finish.score == { x: 11, o: 8 } and outcome(finish) == "X"
expect Str.contains(records(finish), "\"outcome\":\"X\"")
# Intentionally changed: a post-match move now leaves a rejection
# notice instead of failing silently, and reset leaves its notice
# on a FRESH seed, so a finished layout cannot be farmed verbatim.
expect update(finish, 1, "w").notice == n_over and update(finish, 1, "w").moves == finish.moves
expect { ..update(finish, 1, "reset"), notice: n_none } == { ..init(1), cpu: Bool.False }
# Intentionally changed: the finished state carries a notice, so it
# saves as additive C3; the legacy C1 bytes still restore the same
# board/score and re-save as the exact old C2 bytes.
expect snapshot(finish) == "C3HFaEAEBEBFBFCF-1000K000" and restore(snapshot(finish)) == finish
expect { ..restore("C1FaEAEBEBFBFCF"), notice: finish.notice } == finish
expect snapshot(restore("C1FaEAEBEBFBFCF")) == "C2HFaEAEBEBFBFCF"
expect snapshot(restore("C2HFaEAEBEBFBFCF")) == "C2HFaEAEBEBFBFCF"

# Oracle: a single centre pile controls both intersecting lines. Only a
# neighbouring stack tall enough can displace it, never a diagonal.
expect play(["c", "d", "s", "x"]).score == { x: 5, o: 0 }
expect {
    m = play(["c", "x", "d", "x"])
    captured = update(m, 1, "x")
    pile(captured.board, 1) == { owner: "X", height: 2 } and captured.score == { x: 9, o: 0 }
}
# Intentionally changed: illegal captures leave a support notice;
# board, moves and score are untouched.
expect {
    small = play(["c", "x", "d", "z"])
    diagonal = play(["c", "x", "d", "s", "x"])
    wrapped = play(["c", "d", "d", "d", "x", "s", "a", "a", "a", "x"])
    update(small, 1, "x").notice == n_support and update(small, 1, "x").moves == small.moves
        and update(diagonal, 1, "x").notice == n_support and update(diagonal, 1, "x").moves == diagonal.moves
        and update(wrapped, 1, "x").notice == n_support and update(wrapped, 1, "x").moves == wrapped.moves
}
expect {
    summit = play(["c", "z", "d", "x", "a", "x"])
    update(summit, 1, "x").notice == n_locked and update(summit, 1, "z").notice == n_locked
        and update(summit, 1, "x").moves == summit.moves
}
expect List.all(all_cells, |i| {
    first = build({ ..init(0), cpu: Bool.False }, i + 16)
    first.score.x == 6 and !first.double_x and restore(snapshot(first)) == first
})

# Oracle: unknown encodings, a second double and unsupported captures
# cannot be restored even if the byte count looks reasonable. The
# rejection is now announced instead of silently resetting.
expect restore("C2BA").notice == n_snapshot and restore("C2BA").moves == []
expect restore("C1aB").notice == n_snapshot and restore("C1aB").moves == []
expect restore("C1CaBc").notice == n_snapshot and restore("C1CaBc").moves == []
expect restore("C1AAA").notice == n_snapshot and restore("C1AAA").moves == []
expect restore("C1FaEAEBEBFBFCFA").notice == n_snapshot and restore("C1FaEAEBEBFBFCFA").moves == []

expect {
    solo = play(["x"])
    List.len(solo.moves) == 2 and turn(solo) == "X" and restore(snapshot(solo)) == solo and update(solo, 1, "undo").moves == []
}
# Intentionally changed: button labels are the canonical commands
# themselves, so the opening row is [x]/[z], not [build]/[double]
# (those words still work as typed aliases, checked below).
expect play(["build"]) == play(["x"]) and Str.contains(view(init(0)), "Buttons: [s] [d] [x] [z] [hint] [cpu] [help]")
expect update(finish, 1, "next").moves == [] and update(init(0), 1, "next").notice == n_next_early
    and update(init(0), 1, "next").moves == []

expect update(init(0), 1, "enter") == update(init(0), 1, "x")
expect {
    hinted = update(init(0), 1, "hint")
    legal(hinted, hinted.cursor, Bool.False) or legal(hinted, hinted.cursor, Bool.True)
}
# Intentionally changed: buttons are state-aware, so [next] is not
# offered (dead) during play; it appears once the match is decided.
expect !Str.contains(view(init(0)), "[next]") and Str.contains(view(init(0)), "[hint]")
expect Str.contains(view(finish), "Buttons: [undo] [reset] [quit] [next] [help]")
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(finish), "Grade: B")

# Solo win to completion vs the level-1 CPU: double the corner,
# capture its double into a summit, then keep capturing. 28-2, S.
expect {
    won = play(["z", "x", "s", "s", "x", "x", "x", "s", "x"])
    List.len(won.moves) == 12 and won.score == { x: 28, o: 2 } and outcome(won) == "X"
        and grade_of(won) == "S" and restore(snapshot(won)) == won
}
# Solo loss to completion: feeding singles/doubles next to the CPU
# lets it capture everything. 0-28, F. Intentionally changed:
# next after a solo loss EASES (floor level 1, fresh seed) instead
# of escalating, while next after the solo win above escalates.
expect {
    lost = play(["x", "a", "x", "d", "d", "z", "d", "x", "s", "a", "a", "a", "x", "s", "x"])
    List.len(lost.moves) == 12 and lost.score == { x: 0, o: 28 } and outcome(lost) == "O"
        and grade_of(lost) == "F" and update(lost, 1, "next").level == 1 and update(lost, 1, "next").cpu
        and update(lost, 1, "next").notice == n_next_ease and update(lost, 1, "next").seed == 1
        and restore(snapshot(update(lost, 1, "next"))) == update(lost, 1, "next")
}

# Buttons/aliases/case/brackets/coordinates all drive the same
# canonical commands, byte-identical on the tape and in snapshots.
expect play(["[BUILD]"]) == play(["x"]) and play([" Place "]) == play(["x"])
expect update(init(0), 1, "[hint]") == update(init(0), 1, "h")
expect update(init(0), 1, "c3").cursor == 10 and update(init(0), 1, "UP").notice == n_edge
expect snapshot(play(["[double]"])) == snapshot(play(["z"]))

# Rejected and silent inputs all leave a notice and change nothing
# else; extra words never trigger the command they trail.
expect {
    mid = play(["x"])
    update(mid, 1, "reset junk").moves == mid.moves and update(mid, 1, "reset junk").notice == n_extra
        and update(mid, 1, "frobnicate").notice == n_unknown and update(mid, 1, "frobnicate").moves == mid.moves
        and update(mid, 1, "").notice == n_empty and update(mid, 1, "x junk").moves == mid.moves
        and update(init(0), 1, "a").notice == n_edge and update(init(0), 1, "help").notice == n_help
}

# Hints are paid, capped at two, and never refunded by undo/reset.
# Every opening double swings +6, so seed 0's tie-break (lowest
# rotated rank) picks code 16, the double at cell 0; the CPU's
# equally-best replies tie-break to the double at cell 1, tying
# row 0 for a 4-4 tally less the 1-point hint debt.
expect {
    hinted = play(["hint"])
    hinted.hints_x == 1 and hinted.cursor == 0 and hinted.notice == n_hint_double
        and play(["hint", "z"]).score == { x: 3, o: 4 }
        and play(["hint", "hint", "hint"]).hints_x == 2
        and play(["hint", "hint", "hint"]).notice == n_hint_cap
        and update(play(["hint", "z"]), 1, "undo").hints_x == 1
        and update(play(["hint", "z"]), 1, "undo").moves == []
        and update(play(["hint", "z"]), 1, "reset").hints_x == 1
        and update(play(["hint", "z"]), 1, "reset").notice == n_reset_keep
        and restore(snapshot(hinted)) == hinted
}

# Undo is capped at three and the CPU toggle locks once stones are
# down; reset/next preserve the setup, next escalates the level.
expect {
    looped = play(["x", "undo", "x", "undo", "x", "undo", "x"])
    looped.undos == 3 and update(looped, 1, "undo").notice == n_undo_cap
        and update(looped, 1, "undo").moves == looped.moves
        and update(play(["x"]), 1, "c").notice == n_cpu_locked and update(play(["x"]), 1, "c").cpu
        and update(play(["x"]), 1, "reset").cpu and update(play(["x"]), 1, "reset").level == 1
        and update(finish, 1, "next").level == 2 and !update(finish, 1, "next").cpu
        and update(finish, 1, "next").seed == 1 and update(finish, 1, "next").cursor == 1
}

# The seed is honoured (cursor + snapshot), not ignored.
expect init(7).cursor == 7 and init(7).seed == 7 and init(1007) == init(7)
    and restore(snapshot(init(7))) == init(7) and snapshot(init(7)) != snapshot(init(0))

# Escalation is real: from the same O-to-move position the greedy
# level-1 CPU builds at 4 while the lookahead level-2 CPU builds
# at 6, refusing the reply it can now see.
expect {
    base = List.fold([8, 19, 29], { ..init(0), cpu: Bool.False }, |acc, code| raw_build(acc, code))
    cpu_move({ ..base, level: 1 }).cursor == 4 and cpu_move({ ..base, level: 2 }).cursor == 6
}

# DANGER is announced when the opponent can capture next turn.
expect Str.contains(view(play(["c", "d", "s", "x", "d", "x", "w", "a", "a", "x"])), "DANGER:")

# Forged snapshots are rejected: inflated hint counts and a CPU
# match left waiting on O are states real play cannot reach.
expect restore("C3SF-1900N000").notice == n_snapshot and restore("C3SF-1900N000").moves == []
expect restore("C2SAA").notice == n_snapshot and restore("C2SAA").moves == []
expect snapshot(play(["hint"])) == "C3SA-1100O000" and restore("C3SA-1100O000") == play(["hint"])

# Button-only play to completion: the bracketed labels from the
# Buttons row, fed back verbatim, win and lose exactly as the
# bare-letter tapes do.
expect play(["[z]", "[x]", "[s]", "[s]", "[x]", "[x]", "[x]", "[s]", "[x]"]).score == { x: 28, o: 2 }
    and grade_of(play(["[z]", "[x]", "[s]", "[s]", "[x]", "[x]", "[x]", "[s]", "[x]"])) == "S"
    and update(play(["[z]", "[x]", "[s]", "[s]", "[x]", "[x]", "[x]", "[s]", "[x]"]), 1, "[next]").level == 2
expect play(["[x]", "[a]", "[x]", "[d]", "[d]", "[z]", "[d]", "[x]", "[s]", "[a]", "[a]", "[a]", "[x]", "[s]", "[x]"]).score == { x: 0, o: 28 }
    and grade_of(play(["[x]", "[a]", "[x]", "[d]", "[d]", "[z]", "[d]", "[x]", "[s]", "[a]", "[a]", "[a]", "[x]", "[s]", "[x]"])) == "F"

# Scouting is not free: a mid-match reset or quit advances the seed
# (revealed CPU lines do not replay), charges one point of debt to
# the side to move, keeps hint/undo debt, and is capped at three.
# Undo does not refund the debt either.
expect {
    scouted = play(["x", "reset"])
    scouted.moves == [] and scouted.resets_x == 1 and scouted.seed == 1 and scouted.cursor == 1
        and scouted.notice == n_reset_keep and restore(snapshot(scouted)) == scouted
        and snapshot(scouted) == "C4SB-1000l00110"
        and play(["x", "quit"]).resets_x == 1 and play(["x", "quit"]).notice == n_quit
        and restore(snapshot(play(["x", "quit"]))) == play(["x", "quit"])
        and play(["x", "reset", "x", "undo"]).resets_x == 1
        and play(["hint", "z", "reset"]).hints_x == 1 and play(["hint", "z", "reset"]).resets_x == 1
}
expect {
    capped = play(["x", "reset", "x", "reset", "x", "reset", "x"])
    capped.resets_x == 3 and update(capped, 1, "reset").notice == n_reset_cap
        and update(capped, 1, "reset").moves == capped.moves
        and update(capped, 1, "quit").notice == n_reset_cap
        and !Str.contains(view(capped), "[reset]") and !Str.contains(view(capped), "[quit]")
        and restore(snapshot(capped)) == capped
}

# Junk never executes and never mutates: trailing words on the
# destructive commands, doubled brackets, bad coordinates and
# punctuation all land as loud ERROR notices with the tape intact.
expect {
    mid2 = play(["x"])
    update(mid2, 1, "quit junk").moves == mid2.moves and update(mid2, 1, "quit junk").notice == n_extra
        and update(mid2, 1, "next junk").moves == mid2.moves and update(mid2, 1, "hint junk").hints_x == 0
        and update(mid2, 1, "[[x]]").notice == n_unknown and update(mid2, 1, "[[x]]").moves == mid2.moves
        and update(mid2, 1, "e5").notice == n_unknown and update(mid2, 1, "x!").moves == mid2.moves
        and Str.contains(view(update(mid2, 1, "frobnicate")), "ERROR:")
}

# Forged snapshots beyond the old bounds are rejected: hint debt
# for the CPU side, a final notice on an empty board, a hint
# notice with no hint paid, and an over-cap scouting debt.
expect restore("C3SA-1010A000").notice == n_snapshot and restore("C3SA-1010A000").moves == []
expect restore("C3SA-1000K000").notice == n_snapshot and restore("C3SA-1000K000").moves == []
expect restore("C3SA-1000N000").notice == n_snapshot and restore("C3SA-1000N000").moves == []
expect restore("C4SB-1000l00190").notice == n_snapshot and restore("C4SB-1000l00190").moves == []

# The view carries GOAL, SCORE and GRADE pace, hides the seed so a
# layout cannot be memorised off the header, and never brackets a
# dead command in a notice.
expect Str.contains(view(init(0)), "SCORE") and Str.contains(view(init(0)), "GRADE pace")
    and !Str.contains(view(init(0)), "seed")
    and !Str.contains(view(play(["x", "c"])), "[cpu]")
    and Str.contains(view(play(["x"])), "[quit]")

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"x_score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"x_score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"x_score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"x_score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
