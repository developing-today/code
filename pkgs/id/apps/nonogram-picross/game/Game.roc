import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import primitives.Cohort

## Nonogram Picross: fill a square grid so every row and column matches its
## run-length clue, and the filled cells draw the hidden picture.
##
## Cells are row-major indices; text commands use 1-based rows and columns.
## A cell is unknown (0), filled (1) or marked empty (2). The seed picks a
## picture from the bank and one of its eight rotations or reflections;
## at deal time a line solver must determine every cell from the clues
## alone, which proves the clues have exactly one solution. A picture that
## fails the check is skipped. The game is won when the filled cells equal
## the picture, and lost at the strike limit (three, or two at tier 3+):
## a strike is a move that adds a wrong fill (clearing it afterwards does
## not refund the strike).
##
## Arcade lineage: `attempt` salts every re-deal (reset/next/new advance
## it, so a revealed or memorised board is never replayed for free;
## attempt 0 is the legacy deal), `tier` rises on a win and eases on a
## loss, and `debt` charges hints, undos and forfeits. Debt survives
## reset, skip, new, undo and restore; a win-next halves it. Hints and
## undos are capped per puzzle and their counters survive undo, so an
## assist can never be laundered by taking it back. Undo can still
## rescue a lost game, for a fee and a capped grade.
##
## Every move is a pure transition. Junk or illegal input (out of range,
## malformed, wrong arity, a cell already in that state, or any move
## after the win or loss) is a loud `ERROR:` message with zero
## game-state change: grid, history, strikes, debt and attempt all stay.

Picture : { name : Str, rows : List(Str) }

Model : {
    seed : U64,
    size_pref : U64,
    name : Str,
    transform : U64,
    size : U64,
    solution : List(Bool),
    row_clues : List(List(U64)),
    col_clues : List(List(U64)),
    cells : List(U8),
    history : List(Str),
    unique : Bool,
    won : Bool,
    strikes : U64,
    message : Str,
    show_help : Bool,
    attempt : U64,
    tier : U64,
    debt : U64,
    hints_used : U64,
    undos_used : U64,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- puzzle bank -----------------------------------------------------------

bank : List(Picture)
bank = [
    { name: "heart", rows: [".#.#.", "#####", "#####", ".###.", "..#.."] },
    { name: "arrow", rows: ["..#..", ".###.", "#####", "..#..", "..#.."] },
    { name: "house", rows: ["..#..", ".###.", "#####", "#.#.#", "###.#"] },
    { name: "cup", rows: ["#####", "#####", ".###.", "..#..", ".###."] },
    {
        name: "cat",
        rows: [
            "#........#",
            "##......##",
            "###....###",
            "##########",
            "#.##..##.#",
            "##########",
            "####..####",
            ".###..###.",
            "..######..",
            "...####...",
        ],
    },
    {
        name: "tree",
        rows: [
            "....##....",
            "...####...",
            "..######..",
            "...####...",
            "..######..",
            ".########.",
            "##########",
            "....##....",
            "....##....",
            "..######..",
        ],
    },
    {
        name: "boat",
        rows: [
            "....#.....",
            "....##....",
            "....###...",
            "....####..",
            "....#####.",
            "....#.....",
            "##########",
            ".########.",
            "..######..",
            "..........",
        ],
    },
    {
        name: "mushroom",
        rows: [
            ".....#####.....",
            "...#########...",
            "..###..##..##..",
            ".####..##..###.",
            "###############",
            "##..#######..##",
            "##..#######..##",
            "###############",
            ".#############.",
            "....#######....",
            "....##.#.##....",
            "....#######....",
            "....##...##....",
            "....#######....",
            ".....#####.....",
        ],
    },
    {
        name: "fish",
        rows: [
            "...............",
            "......####.....",
            "....########...",
            "...##########..",
            "#.###########..",
            "#####.#########",
            "###############",
            "#####.###.#####",
            "#.############.",
            "...##########..",
            "....########...",
            "......####.....",
            ".......##......",
            "......###......",
            "...............",
        ],
    },
]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(seed, 0)

## Deal from the pictures of the requested size (0 = any size). The seed
## picks the starting picture and the transform; pictures that fail the
## unique-solution check are skipped. `attempt` salts the pick (both the
## picture and the transform shift), so re-dealing the same seed after a
## reveal, a loss or a memorised solve deals a different board; attempt
## 0 is exactly the legacy deal.
deal : U64, U64 -> Model
deal = |seed, pref| deal_attempt(seed, pref, 0)

deal_attempt : U64, U64, U64 -> Model
deal_attempt = |seed, pref, attempt| {
    pool = List.keep_if(bank, |p| pref == 0 or List.len(p.rows) == pref)
    count = List.len(pool)
    if count == 0 {
        deal_attempt(seed, 0, attempt)
    } else {
        start = (seed % count + attempt % count) % count
        transform = ((seed / count) % 8 + attempt % 8) % 8
        first_try = build(seed, pref, transform, List.get(pool, start) ?? { name: "", rows: [] })
        dealt = try_from(pool, seed, pref, transform, start, 0, first_try)
        { ..dealt, attempt }
    }
}

try_from : List(Picture), U64, U64, U64, U64, U64, Model -> Model
try_from = |pool, seed, pref, transform, start, offset, fallback| {
    count = List.len(pool)
    if offset >= count {
        fallback
    } else {
        picture = List.get(pool, (start + offset) % count) ?? { name: "", rows: [] }
        model = build(seed, pref, transform, picture)
        if model.unique { model } else { try_from(pool, seed, pref, transform, start, offset + 1, fallback) }
    }
}

build : U64, U64, U64, Picture -> Model
build = |seed, pref, transform, picture| {
    n = List.len(picture.rows)
    solution = transformed(picture.rows, n, transform)
    row_clues = List.map(RocList.range(0, n), |r| runs(row_of_bools(solution, n, r)))
    col_clues = List.map(RocList.range(0, n), |c| runs(col_of_bools(solution, n, c)))
    {
        seed,
        size_pref: pref,
        name: picture.name,
        transform,
        size: n,
        solution,
        row_clues,
        col_clues,
        cells: List.repeat(0, n * n),
        history: [],
        unique: n > 0 and clues_unique(n, row_clues, col_clues, solution),
        won: Bool.False,
        strikes: 0,
        message: "Fresh puzzle - fill the hidden picture, or type help.",
        show_help: Bool.False,
        attempt: 0,
        tier: 0,
        debt: 0,
        hints_used: 0,
        undos_used: 0,
    }
}

## One of the eight rotations and reflections of a square picture.
transformed : List(Str), U64, U64 -> List(Bool)
transformed = |rows, n, t| {
    bytes = List.map(rows, Str.to_utf8)
    List.map(RocList.range(0, n * n), |i| {
        r = i / n
        c = i % n
        last = n - 1
        src =
            if t == 1 {
                { r: c, c: last - r }
            } else if t == 2 {
                { r: last - r, c: last - c }
            } else if t == 3 {
                { r: last - c, c: r }
            } else if t == 4 {
                { r, c: last - c }
            } else if t == 5 {
                { r: last - r, c }
            } else if t == 6 {
                { r: c, c: r }
            } else if t == 7 {
                { r: last - c, c: last - r }
            } else {
                { r, c }
            }
        byte = List.get(List.get(bytes, src.r) ?? [], src.c) ?? 0
        byte == 35
    })
}

row_of_bools : List(Bool), U64, U64 -> List(Bool)
row_of_bools = |grid, n, r| List.sublist(grid, { start: r * n, len: n })

col_of_bools : List(Bool), U64, U64 -> List(Bool)
col_of_bools = |grid, n, c| List.map(RocList.range(0, n), |r| List.get(grid, r * n + c) ?? Bool.False)

## Run lengths of the filled cells in a line.
runs : List(Bool) -> List(U64)
runs = |line| {
    done = List.fold(line, { out: [], run: 0 }, |acc, filled| {
        if filled {
            { out: acc.out, run: acc.run + 1 }
        } else if acc.run > 0 {
            { out: List.append(acc.out, acc.run), run: 0 }
        } else {
            acc
        }
    })
    if done.run > 0 { List.append(done.out, done.run) } else { done.out }
}

## ---- unique-solution check ---------------------------------------------------

## The clues have exactly one solution when repeated line solving settles
## every cell, and the settled grid is the picture.
clues_unique : U64, List(List(U64)), List(List(U64)), List(Bool) -> Bool
clues_unique = |n, row_clues, col_clues, solution| {
    result = solve_grid(n, row_clues, col_clues, List.repeat(0, n * n), n * n + 1)
    result.ok
    and List.all(result.grid, |v| v != 0)
    and List.map(result.grid, |v| v == 1) == solution
}

solve_grid : U64, List(List(U64)), List(List(U64)), List(U8), U64 -> { ok : Bool, grid : List(U8) }
solve_grid = |n, row_clues, col_clues, grid, budget| {
    after_rows = List.fold(RocList.range(0, n), { ok: Bool.True, grid, changed: Bool.False }, |acc, r| {
        if !acc.ok {
            acc
        } else {
            line = List.sublist(acc.grid, { start: r * n, len: n })
            match line_solve(List.get(row_clues, r) ?? [], line) {
                Ok(next) => {
                    if next == line {
                        acc
                    } else {
                        { ok: Bool.True, grid: set_row(acc.grid, n, r, next), changed: Bool.True }
                    }
                }
                Err(_) => { ok: Bool.False, grid: acc.grid, changed: acc.changed }
            }
        }
    })
    after_cols = List.fold(RocList.range(0, n), after_rows, |acc, c| {
        if !acc.ok {
            acc
        } else {
            line = col_of(acc.grid, n, c)
            match line_solve(List.get(col_clues, c) ?? [], line) {
                Ok(next) => {
                    if next == line {
                        acc
                    } else {
                        { ok: Bool.True, grid: set_col(acc.grid, n, c, next), changed: Bool.True }
                    }
                }
                Err(_) => { ok: Bool.False, grid: acc.grid, changed: acc.changed }
            }
        }
    })
    if !after_cols.ok or !after_cols.changed or budget == 0 {
        { ok: after_cols.ok, grid: after_cols.grid }
    } else {
        solve_grid(n, row_clues, col_clues, after_cols.grid, budget - 1)
    }
}

## Everything one line's clue forces, given what is already known (0
## unknown, 1 filled, 2 empty), or Err when the line cannot match its clue.
##
## fwd[i][j]: the first i cells can hold exactly the first j runs.
## bwd[i][j]: the cells from i on can hold exactly runs j and later.
line_solve : List(U64), List(U8) -> Try(List(U8), [Contradiction])
line_solve = |clue, line| {
    n = List.len(line)
    k = List.len(clue)
    can_empty_at = |i| (List.get(line, i) ?? 0) != 1
    can_fill_at = |i| (List.get(line, i) ?? 0) != 2
    fillable = |s, len| len > 0 and s + len <= n and List.all(RocList.range(s, s + len), can_fill_at)
    clue_at = |j| List.get(clue, j) ?? 0
    first_row = List.map(RocList.range(0, k + 1), |j| j == 0)
    fwd = List.fold(RocList.range(1, n + 1), [first_row], |acc, i| {
        row = List.map(RocList.range(0, k + 1), |j| {
            if at2(acc, i - 1, j) and can_empty_at(i - 1) {
                Bool.True
            } else if j == 0 {
                Bool.False
            } else {
                len = clue_at(j - 1)
                if len > i or !(fillable(i - len, len)) {
                    Bool.False
                } else {
                    s = i - len
                    if s == 0 { j == 1 } else { at2(acc, s - 1, j - 1) and can_empty_at(s - 1) }
                }
            }
        })
        List.append(acc, row)
    })
    ## bwd_rev[t] is bwd[n - t].
    last_row = List.map(RocList.range(0, k + 1), |j| j == k)
    bwd_rev = List.fold(RocList.range(1, n + 1), [last_row], |acc, t| {
        i = n - t
        at_b = |x, j| at2(acc, n - x, j)
        row = List.map(RocList.range(0, k + 1), |j| {
            if at_b(i + 1, j) and can_empty_at(i) {
                Bool.True
            } else if j >= k {
                Bool.False
            } else {
                len = clue_at(j)
                if !(fillable(i, len)) {
                    Bool.False
                } else if i + len == n {
                    j + 1 == k
                } else {
                    can_empty_at(i + len) and at_b(i + len + 1, j + 1)
                }
            }
        })
        List.append(acc, row)
    })
    bwd = |x, j| at2(bwd_rev, n - x, j)
    placed = |j, s| {
        len = clue_at(j)
        left = if s == 0 { j == 0 } else { at2(fwd, s - 1, j) and can_empty_at(s - 1) }
        right = if s + len == n { j + 1 == k } else { can_empty_at(s + len) and bwd(s + len + 1, j + 1) }
        fillable(s, len) and left and right
    }
    settled = List.map(RocList.range(0, n), |c| {
        empty_ok = can_empty_at(c) and List.any(RocList.range(0, k + 1), |j| at2(fwd, c, j) and bwd(c + 1, j))
        fill_ok = List.any(RocList.range(0, k), |j| {
            len = clue_at(j)
            low = if c + 1 > len { c + 1 - len } else { 0 }
            high = if n >= len { min_u64(c, n - len) + 1 } else { 0 }
            List.any(RocList.range(low, high), |s| placed(j, s))
        })
        if !empty_ok and !fill_ok {
            3
        } else if !empty_ok {
            1
        } else if !fill_ok {
            2
        } else {
            0
        }
    })
    if List.any(settled, |v| v == 3) { Err(Contradiction) } else { Ok(settled) }
}

at2 : List(List(Bool)), U64, U64 -> Bool
at2 = |grid, i, j| List.get(List.get(grid, i) ?? [], j) ?? Bool.False

col_of : List(U8), U64, U64 -> List(U8)
col_of = |grid, n, c| List.map(RocList.range(0, n), |r| List.get(grid, r * n + c) ?? 0)

set_row : List(U8), U64, U64, List(U8) -> List(U8)
set_row = |grid, n, r, line| List.concat(List.concat(List.take_first(grid, r * n), line), List.drop_first(grid, (r + 1) * n))

set_col : List(U8), U64, U64, List(U8) -> List(U8)
set_col = |grid, n, c, line| List.fold(RocList.range(0, n), grid, |acc, r| set_at(acc, r * n + c, List.get(line, r) ?? 0))

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "" {
        { ..model, message: "ERROR: No command given - type help for the controls, or fill <row> <col> to play." }
    } else if command == "help" or command == "?" or command == "commands" {
        if List.len(args) == 1 {
            if model.show_help {
                { ..model, show_help: Bool.False, message: "Help hidden - type help to show it again." }
            } else {
                { ..model, show_help: Bool.True, message: "Help shown below the grid - type help again to hide it." }
            }
        } else {
            { ..model, message: "ERROR: Invalid: help takes no arguments." }
        }
    } else if command == "undo" or command == "u" or command == "back" {
        if List.len(args) == 1 { undo_move(model) } else { { ..model, message: "ERROR: Invalid: undo takes no arguments." } }
    } else if command == "hint" or command == "h" {
        if List.len(args) == 1 { apply_move(model, "hint") } else { { ..model, message: "ERROR: Invalid: hint takes no arguments." } }
    } else if command == "next" or command == "n" or command == "skip" {
        if List.len(args) == 1 { next_game(model) } else { { ..model, message: "ERROR: Invalid: next takes no arguments." } }
    } else if command == "reset" or command == "restart" or command == "retry" {
        if List.len(args) == 1 { reset_game(model) } else { { ..model, message: "ERROR: Invalid: reset takes no arguments." } }
    } else if command == "new" or command == "deal" {
        if List.len(args) == 2 or List.len(args) == 3 {
            new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "0")
        } else {
            { ..model, message: "ERROR: Invalid: use new <seed> [5|10|15]." }
        }
    } else if command == "fill" or command == "f" or command == "mark" or command == "m" or command == "x" or command == "clear" or command == "c" or command == "erase" {
        canonical = if command == "fill" or command == "f" { "fill" } else if command == "mark" or command == "m" or command == "x" { "mark" } else { "clear" }
        if List.len(args) == 3 {
            apply_move(model, "${canonical} ${List.get(args, 1) ?? ""} ${List.get(args, 2) ?? ""}")
        } else {
            { ..model, message: "ERROR: Invalid: use ${canonical} <row> <col>, rows and columns 1-${model.size.to_str()}." }
        }
    } else if command == "row" or command == "setrow" {
        if List.len(args) == 3 {
            apply_move(model, "row ${List.get(args, 1) ?? ""} ${List.get(args, 2) ?? ""}")
        } else {
            { ..model, message: "ERROR: Invalid: use row <row> <pattern> with ${model.size.to_str()} characters of # x ." }
        }
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        { ..model, message: "ERROR: Invalid command '${command}' - type help for fill/mark/clear/row/hint/undo/next/reset/new." }
    }
}

## Carry the lineage (attempt salt, tier, debt) into a fresh deal. The
## per-puzzle assist counters reset; the debt does not.
carry : Model, Model, U64, U64 -> Model
carry = |model, fresh, tier, debt| { ..fresh, show_help: model.show_help, tier, debt }

## Next is always live. A win escalates size and tier and halves the
## debt; a loss eases size and tier and adds a small debt; a mid-game
## skip is a forfeit charged by strikes. Every path advances the
## attempt salt, so the next board is never a revealed replay.
next_game : Model -> Model
next_game = |model| {
    attempt = min_u64(model.attempt + 1, 1000000)
    if model.won {
        size = if model.size == 5 { 10 } else { 15 }
        tier = min_u64(model.tier + 1, 4)
        fresh = deal_attempt(inc_wrap(model.seed), size, attempt)
        { ..carry(model, fresh, tier, model.debt / 2), message: "Next: solved it - now a bigger ${size.to_str()}x${size.to_str()} picture at tier ${tier.to_str()} (seed ${fresh.seed.to_str()}, attempt ${attempt.to_str()})." }
    } else if is_lost(model) {
        size = if model.size == 15 { 10 } else { 5 }
        tier = if model.tier > 0 { model.tier - 1 } else { 0 }
        fresh = deal_attempt(inc_wrap(model.seed), size, attempt)
        { ..carry(model, fresh, tier, add_debt(model.debt, 10)), message: "Next: fresh ${size.to_str()}x${size.to_str()} puzzle after the loss (seed ${fresh.seed.to_str()}, attempt ${attempt.to_str()}) - strikes cleared, tier eased to ${tier.to_str()}, +10 debt." }
    } else {
        fee = 15 + model.strikes * 25
        fresh = deal_attempt(inc_wrap(model.seed), model.size, attempt)
        { ..carry(model, fresh, model.tier, add_debt(model.debt, fee)), message: "Skipped: forfeit charged +${fee.to_str()} debt - fresh ${model.size.to_str()}x${model.size.to_str()} puzzle (seed ${fresh.seed.to_str()}, attempt ${attempt.to_str()})." }
    }
}

## Reset is always live, even before the first move or after the end,
## but it re-deals under a new attempt salt (never the revealed board)
## and charges debt: more once progress or a reveal is being abandoned.
reset_game : Model -> Model
reset_game = |model| {
    attempt = min_u64(model.attempt + 1, 1000000)
    fee = if model.won or is_lost(model) or !(List.is_empty(model.history)) { 20 } else { 5 }
    fresh = deal_attempt(model.seed, model.size_pref, attempt)
    { ..carry(model, fresh, model.tier, add_debt(model.debt, fee)), message: "Reset: seed ${model.seed.to_str()} re-dealt at attempt ${attempt.to_str()} (a different board), +${fee.to_str()} debt - strikes cleared, debt kept." }
}

## An explicit seed cannot dodge the lineage: the attempt salt still
## advances, tier and debt carry, and abandoning a live or lost puzzle
## for a chosen seed is a forfeit.
new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) => match U64.from_str(size_text) {
        Ok(pref) => if pref == 0 or pref == 5 or pref == 10 or pref == 15 {
            attempt = min_u64(model.attempt + 1, 1000000)
            fee =
                if model.won {
                    0
                } else if is_lost(model) {
                    20
                } else if List.is_empty(model.history) {
                    5
                } else {
                    15 + model.strikes * 25
                }
            fresh = deal_attempt(seed, pref, attempt)
            { ..carry(model, fresh, model.tier, add_debt(model.debt, fee)), message: "New ${fresh.size.to_str()}x${fresh.size.to_str()} puzzle (seed ${seed.to_str()}, attempt ${attempt.to_str()}) - fill the hidden picture." }
        } else {
            { ..model, message: "ERROR: Invalid size '${size_text}': use new <seed> [5|10|15]." }
        }
        Err(_) => { ..model, message: "ERROR: Invalid size '${size_text}': use new <seed> [5|10|15]." }
    }
    Err(_) => { ..model, message: "ERROR: Invalid seed '${seed_text}': use new <seed> [5|10|15]." }
}

undo_cap : U64
undo_cap = 6

## Take back the last recorded move by replaying the rest. Undo is
## capped and charged escalating debt (extra when it removes a strike
## or rescues a loss); the fee, the hint counter and the undo counter
## all survive the take-back, so probing by fill-then-undo costs.
undo_move : Model -> Model
undo_move = |model|
    if model.won {
        { ..model, message: "ERROR: Already solved - undo is closed; use next for a bigger picture or reset for a new attempt." }
    } else if List.is_empty(model.history) {
        { ..model, message: "ERROR: Nothing to undo yet - make a move first (fill <row> <col>)." }
    } else if model.undos_used >= undo_cap {
        { ..model, message: "ERROR: Undo exhausted (${undo_cap.to_str()} per puzzle) - play on, or next/reset for a new attempt." }
    } else {
        base = { ..deal_attempt(model.seed, model.size_pref, model.attempt), tier: model.tier, debt: model.debt, hints_used: model.hints_used, undos_used: model.undos_used }
        replayed = List.fold(List.drop_last(model.history, 1), base, |m, move| apply_move_mode(m, move, Bool.True))
        rescued = if is_lost(model) { " That takes back the fatal strike - you are back in the game." } else { "" }
        fee = 15 * (model.undos_used + 1) + (if replayed.strikes < model.strikes { 35 } else { 0 })
        { ..replayed, show_help: model.show_help, debt: add_debt(model.debt, fee), undos_used: model.undos_used + 1, message: "Undid the last move (+${fee.to_str()} debt, undo ${(model.undos_used + 1).to_str()}/${undo_cap.to_str()}).${rescued}" }
    }

## Hints per puzzle: 2/3/4 by size, one fewer at tier 2+, at least 1.
## The charge escalates (30, 60, 90, ...) into debt.
hint_cap : Model -> U64
hint_cap = |model| {
    base = model.size / 5 + 1
    if model.tier >= 2 and base > 1 { base - 1 } else { base }
}

hint_target : Model -> U64
hint_target = |model| List.fold(RocList.range(0, model.size * model.size), model.size * model.size, |found, i| {
    if found == model.size * model.size and (List.get(model.solution, i) ?? Bool.False) and (List.get(model.cells, i) ?? 0) != 1 { i } else { found }
})

## Apply one canonical move and record it. A rejected move is a loud
## ERROR with zero game-state change. A hint fills the first picture
## cell still unfilled, is capped, charges escalating debt, and is
## recorded as "hint" so snapshots replay it (replay itself charges
## nothing: the stored debt already carries the fee).
## `replaying` is only for snapshot/undo reconstruction: legacy histories
## may contain moves made after the strike limit, or more hints than
## the cap, and replay must reproduce them exactly.
apply_move : Model, Str -> Model
apply_move = |model, move| apply_move_mode(model, move, Bool.False)

apply_move_mode : Model, Str, Bool -> Model
apply_move_mode = |model, move, replaying| {
    if model.won {
        { ..model, message: "ERROR: Already solved - use next for a bigger picture or reset for a new attempt." }
    } else if is_lost(model) and !replaying {
        { ..model, message: "ERROR: LOST: strike limit reached - use next for a fresh puzzle, reset for a new attempt, or undo to take back the fatal move." }
    } else if move == "hint" {
        target = hint_target(model)
        if !replaying and model.hints_used >= hint_cap(model) {
            { ..model, message: "ERROR: Hint exhausted (${hint_cap(model).to_str()} per puzzle) - solve from the clues, or next/reset for a new attempt." }
        } else if target >= model.size * model.size {
            { ..model, message: "ERROR: Hint: every picture cell is already filled - clear the ${mistakes(model).to_str()} wrong fill(s) to win. No hint charged." }
        } else {
            cells = set_at(model.cells, target, 1)
            won = List.map(cells, |v| v == 1) == model.solution
            spot = "row ${(target / model.size + 1).to_str()}, column ${(target % model.size + 1).to_str()}"
            note = if won { " That completes the picture!" } else { "" }
            fee = 30 * (model.hints_used + 1)
            charged = if replaying { model } else { { ..model, debt: add_debt(model.debt, fee), hints_used: model.hints_used + 1 } }
            { ..charged, cells, history: List.append(model.history, "hint"), won, message: "Hint: filled ${spot} (+${fee.to_str()} debt, hint ${(model.hints_used + 1).to_str()}/${hint_cap(model).to_str()}).${note}" }
        }
    } else {
        match next_cells(model, move) {
            Ok(cells) => {
                if cells == model.cells {
                    { ..model, message: "ERROR: No change: that cell or row is already in that state - no move used." }
                } else {
                    won = List.map(cells, |v| v == 1) == model.solution
                    struck = mistakes({ ..model, cells }) > mistakes(model)
                    strikes = model.strikes + (if struck { 1 } else { 0 })
                    args = Str.split_on(move, " ")
                    base =
                        if List.get(args, 0) == Ok("row") {
                            "Set row ${List.get(args, 1) ?? ""}."
                        } else if List.get(args, 0) == Ok("fill") {
                            "Filled row ${List.get(args, 1) ?? ""}, column ${List.get(args, 2) ?? ""}."
                        } else if List.get(args, 0) == Ok("mark") {
                            "Marked row ${List.get(args, 1) ?? ""}, column ${List.get(args, 2) ?? ""} as empty."
                        } else {
                            "Cleared row ${List.get(args, 1) ?? ""}, column ${List.get(args, 2) ?? ""}."
                        }
                    note =
                        if won {
                            " That completes the picture!"
                        } else if strikes >= strike_limit_for(model) {
                            " Strike ${strikes.to_str()}/${strike_limit_for(model).to_str()} - LOST. Next for a fresh puzzle, reset for a new attempt, or undo the fatal move."
                        } else if struck and strikes + 1 == strike_limit_for(model) {
                            " Strike ${strikes.to_str()}/${strike_limit_for(model).to_str()}: a wrong fill - DANGER, one strike left!"
                        } else if struck {
                            " Strike ${strikes.to_str()}/${strike_limit_for(model).to_str()}: that added a wrong fill."
                        } else {
                            ""
                        }
                    { ..model, cells, history: List.append(model.history, move), won, strikes, message: "${base}${note}" }
                }
            }
            Err(_) => { ..model, message: "ERROR: Invalid move '${move}': use fill/mark/clear <row> <col> (1-${model.size.to_str()}), row <row> <${model.size.to_str()} of #x.>, or help." }
        }
    }
}

## The strike limit loses: three strikes, or two at tier 3+. Derived
## from the recorded strike count, so a cleared wrong fill cannot buy
## a life back.
strike_limit_for : Model -> U64
strike_limit_for = |model| if model.tier >= 3 { 2 } else { 3 }

is_lost : Model -> Bool
is_lost = |model| !model.won and model.strikes >= strike_limit_for(model)

next_cells : Model, Str -> Try(List(U8), [Illegal])
next_cells = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    n = model.size
    if List.len(args) == 3 and (command == "fill" or command == "mark" or command == "clear") {
        r = coord(List.get(args, 1) ?? "", n)
        c = coord(List.get(args, 2) ?? "", n)
        if r >= n or c >= n {
            Err(Illegal)
        } else {
            value = if command == "fill" { 1 } else if command == "mark" { 2 } else { 0 }
            Ok(set_at(model.cells, r * n + c, value))
        }
    } else if List.len(args) == 3 and command == "row" {
        r = coord(List.get(args, 1) ?? "", n)
        pattern = Str.to_utf8(List.get(args, 2) ?? "")
        if r >= n or List.len(pattern) != n or !(List.all(pattern, |b| b == 35 or b == 120 or b == 46)) {
            Err(Illegal)
        } else {
            line = List.map(pattern, |b| if b == 35 { 1 } else if b == 120 { 2 } else { 0 })
            Ok(set_row(model.cells, n, r, line))
        }
    } else {
        Err(Illegal)
    }
}

## A 1-based row or column number as a 0-based index, or `n` when invalid.
coord : Str, U64 -> U64
coord = |text, n| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= n { v - 1 } else { n }
    Err(_) => n
}

## A primary click toggles fill and a secondary click toggles the empty mark;
## x is the column and y the row, both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        released_click = tap.release and tap.is_click
        valid = released_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        height = List.fold(model.col_clues, 1, |acc, clue| max_u64(acc, List.len(clue)))
        ## The declared button row is the last view line; it is also
        ## reachable on the row directly under the grid (y == size) for
        ## cell-coordinate decks. Conditional view lines shift it.
        extra_lines = (if model.strikes + 1 == strike_limit_for(model) and !model.won and !is_lost(model) { 1 } else { 0 }) + (if model.message != "" { 1 } else { 0 }) + (if model.show_help { 4 } else { 0 })
        button_line = model.size + height + 9 + extra_lines
        if valid and (y == model.size or y == button_line) {
            ## The Buttons row is verbatim commands joined by " | "
            ## after a 9-character "Buttons: " prefix; a click runs the
            ## exact label under it, so pointer, deck and text agree.
            picked = List.fold(button_labels(model), { pos: 9, label: "" }, |acc, label| {
                width = List.len(Str.to_utf8(label))
                if acc.label == "" and x >= acc.pos and x < acc.pos + width {
                    { pos: acc.pos + width + 3, label }
                } else {
                    { pos: acc.pos + width + 3, label: acc.label }
                }
            })
            if picked.label == "" {
                { ..model, message: "ERROR: That click missed the buttons - tap a label on the Buttons row, or a cell." }
            } else {
                update(model, 0, picked.label)
            }
        } else if !released_click {
            model
        } else if !valid {
            { ..model, message: "ERROR: That click was not a primary or secondary tap - primary fills, secondary marks empty." }
        } else if x >= model.size or y >= model.size {
            { ..model, message: "ERROR: That click missed the grid and the button row - tap a cell, or a label on the Buttons row below it." }
        } else {
            current = List.get(model.cells, y * model.size + x) ?? 0
            spot = "${(y + 1).to_str()} ${(x + 1).to_str()}"
            move =
                if button == "primary" {
                    if current == 1 { "clear ${spot}" } else { "fill ${spot}" }
                } else if current == 2 {
                    "clear ${spot}"
                } else {
                    "mark ${spot}"
                }
            apply_move(model, move)
        }
    }
    Err(_) => { ..model, message: "ERROR: Invalid input - type help for the text commands." }
}

## ---- arcade score ------------------------------------------------------------

## Live feedback: correct fills and finished lines pay, wrong fills
## and hints cost. Derived from the cells, so replay needs no field.
mistakes : Model -> U64
mistakes = |model| List.count_if(RocList.range(0, model.size * model.size), |i| (List.get(model.cells, i) ?? 0) == 1 and !(List.get(model.solution, i) ?? Bool.False))

lines_done : Model -> U64
lines_done = |model| {
    n = model.size
    rows = List.count_if(RocList.range(0, n), |r| line_done(List.sublist(model.cells, { start: r * n, len: n }), List.get(model.row_clues, r) ?? []))
    cols = List.count_if(RocList.range(0, n), |c| line_done(col_of(model.cells, n, c), List.get(model.col_clues, c) ?? []))
    rows + cols
}

## Correct fills and finished lines pay; wrong fills, strikes and the
## lineage debt (hints, undos, forfeits) cost. Hint fees live in debt,
## so undoing a hint cannot refund them.
score : Model -> U64
score = |model| {
    correct = List.count_if(RocList.range(0, model.size * model.size), |i| (List.get(model.cells, i) ?? 0) == 1 and (List.get(model.solution, i) ?? Bool.False))
    earned = correct * 10 + lines_done(model) * 25 + (if model.won { model.size * model.size } else { 0 })
    owed = mistakes(model) * 15 + model.strikes * 25 + model.debt
    if earned > owed { earned - owed } else { 0 }
}

## S-F grade: a clean solve is S; strikes, hints, undos and debt cap
## it; a loss is F and a win never grades below D. In progress the
## grade is provisional (the letter the current record would earn).
grade : Model -> Str
grade = |model| {
    penalty = model.strikes * 20 + model.hints_used * 12 + model.undos_used * 8 + min_u64(model.debt / 20, 25)
    points = if penalty >= 100 { 0 } else { 100 - penalty }
    letter =
        if points >= 90 {
            "S"
        } else if points >= 80 {
            "A"
        } else if points >= 65 {
            "B"
        } else if points >= 50 {
            "C"
        } else if points >= 35 {
            "D"
        } else {
            "F"
        }
    if is_lost(model) {
        "F"
    } else if model.won and letter == "F" {
        "D"
    } else {
        letter
    }
}

## The verbatim, state-aware Buttons row: every label is an exact
## command accepted in this state (no dead undo/hint, no capitalised
## or argument-less labels). The deck, text box, Quake terminal and
## pointer row all run these same strings.
button_labels : Model -> List(Str)
button_labels = |model| {
    fresh_seed = inc_wrap(model.seed).to_str()
    tail = ["next", "reset", "help", "new ${fresh_seed} 5", "new ${fresh_seed} 10", "new ${fresh_seed} 15"]
    undo_part = if !(List.is_empty(model.history)) and model.undos_used < undo_cap { ["undo"] } else { [] }
    if model.won {
        tail
    } else if is_lost(model) {
        List.concat(undo_part, tail)
    } else {
        hint_part = if model.hints_used < hint_cap(model) and hint_target(model) < model.size * model.size { ["hint"] } else { [] }
        List.concat(List.concat(undo_part, hint_part), tail)
    }
}

## ---- views -------------------------------------------------------------------

## True when the player's filled cells in a line already match its clue.
line_done : List(U8), List(U64) -> Bool
line_done = |line, clue| runs(List.map(line, |v| v == 1)) == clue

clue_text : List(U64) -> Str
clue_text = |clue| if List.is_empty(clue) { "0" } else { Str.join_with(List.map(clue, |v| v.to_str()), " ") }

cell_char : U8 -> Str
cell_char = |v| if v == 1 { "#" } else if v == 2 { "x" } else { "." }

view : Model -> Str
view = |model| {
    n = model.size
    row_texts = List.map(model.row_clues, clue_text)
    width = List.fold(row_texts, 1, |acc, t| max_u64(acc, List.len(Str.to_utf8(t))))
    height = List.fold(model.col_clues, 1, |acc, clue| max_u64(acc, List.len(clue)))
    gutter = Str.join_with(List.repeat(" ", width + 4), "")
    clue_lines = List.map(RocList.range(0, height), |line| {
        cells = List.map(model.col_clues, |clue| {
            shown = if List.is_empty(clue) { [0] } else { clue }
            pad = height - List.len(shown)
            if line < pad { "   " } else { RocText.pad_left((List.get(shown, line - pad) ?? 0).to_str(), 3) }
        })
        "${gutter}${Str.join_with(cells, "")}"
    })
    numbers = "${gutter}${Str.join_with(List.map(RocList.range(0, n), |c| RocText.pad_left((c + 1).to_str(), 3)), "")}"
    grid_lines = List.map(RocList.range(0, n), |r| {
        line = List.sublist(model.cells, { start: r * n, len: n })
        clue = List.get(model.row_clues, r) ?? []
        mark = if line_done(line, clue) { " ok" } else { "" }
        cells = Str.join_with(List.map(line, |v| "  ${cell_char(v)}"), "")
        "${RocText.pad_left((r + 1).to_str(), 2)} ${RocText.pad_left(List.get(row_texts, r) ?? "", width)} ${cells}${mark}"
    })
    col_marks = List.map(RocList.range(0, n), |c| if line_done(col_of(model.cells, n, c), List.get(model.col_clues, c) ?? []) { " ok" } else { "   " })
    filled = List.len(List.keep_if(model.cells, |v| v == 1))
    target : U64
    target = List.fold(model.row_clues, 0, |acc, clue| acc + List.fold(clue, 0, |a, v| a + v))
    title = if model.won { "NONOGRAM ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()} attempt=${model.attempt.to_str()} tier=${model.tier.to_str()} - ${model.name}" } else { "NONOGRAM ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()} attempt=${model.attempt.to_str()} tier=${model.tier.to_str()}" }
    goal = "GOAL: fill exactly the hidden picture so every row and column matches its clue (${target.to_str()} filled cells) - ${strike_limit_for(model).to_str()} wrong-fill strikes loses; win to escalate size and tier."
    status =
        if model.won {
            "SOLVED: you drew a ${model.name} - next for a bigger picture, reset for a new attempt"
        } else if is_lost(model) {
            "LOST: ${if strike_limit_for(model) == 2 { "two" } else { "three" }} strikes - next for an easier puzzle, reset for a new attempt, undo to take back the fatal move"
        } else {
            "Filled ${filled.to_str()}/${target.to_str()} - moves ${List.len(model.history).to_str()} - mistakes ${mistakes(model).to_str()} - strikes ${model.strikes.to_str()}/${strike_limit_for(model).to_str()} - lines ${lines_done(model).to_str()}/${(2 * n).to_str()}"
        }
    score_line = "SCORE: ${score(model).to_str()} (debt ${model.debt.to_str()}, hints ${model.hints_used.to_str()}/${hint_cap(model).to_str()}, undos ${model.undos_used.to_str()}/${undo_cap.to_str()})"
    grade_line = "GRADE: ${grade(model)}${if model.won or is_lost(model) { "" } else { " (provisional)" }}"
    danger = if model.strikes + 1 == strike_limit_for(model) and !model.won and !is_lost(model) { ["DANGER: one strike left - the next wrong fill loses the puzzle. Play safe, hint, undo, or reset."] } else { [] }
    message_line = if model.message != "" { [model.message] } else { [] }
    help_lines =
        if model.show_help {
            [
                "HOW TO PLAY: each clue lists the run lengths of filled cells in that row or column, in order; 'ok' marks a line whose fills already match.",
                "Fill cells (#), mark known-empty cells (x), clear mistakes. A move adding a wrong fill is a strike; the strike limit loses, and clearing does not refund one.",
                "Hint is capped and charges escalating debt; undo is capped and charged too (even rescuing a loss). Debt survives reset/skip/new; reset and new re-deal a salted attempt, never the revealed board.",
                "Commands: fill/mark/clear <row> <col> (f/m/c), row <row> <#x.>, hint (h), undo (u), next (n), reset/restart, new <seed> [5|10|15], help (?). Junk input is an ERROR and changes nothing.",
            ]
        } else {
            []
        }
    help = "fill|mark|clear <row> <col>, row <row> <#x.>, hint, undo, next, reset, new <seed> [5|10|15], help"
    buttons = "Buttons: ${Str.join_with(button_labels(model), " | ")}"
    Str.join_with(List.concat(List.concat(List.concat(List.concat([title, goal], clue_lines), List.concat([numbers], grid_lines)), List.concat(["${gutter}${Str.join_with(col_marks, "")}", status, score_line, grade_line], danger)), List.concat(List.concat(message_line, help_lines), [help, buttons])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: clues and the player's own marks. The hidden
## picture, and its name, appear only once the game is won.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.tier >= 3 { "expert" } else if m.tier == 2 or m.size >= 10 { "hard" } else if m.size <= 5 and m.tier == 0 { "easy" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("nonogram-picross") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "row_clues", value: json_clues(model.row_clues) },
        { key: "col_clues", value: json_clues(model.col_clues) },
        { key: "cells", value: RocJson.from_strings(grid_rows(model.cells, model.size)) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(is_lost(model)) },
        { key: "strikes", value: RocJson.Number(model.strikes.to_str()) },
        { key: "strikes_left", value: RocJson.Number((if model.strikes >= strike_limit_for(model) { 0 } else { strike_limit_for(model) - model.strikes }).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "mistakes", value: RocJson.Number(mistakes(model).to_str()) },
        { key: "attempt", value: RocJson.Number(model.attempt.to_str()) },
        { key: "tier", value: RocJson.Number(model.tier.to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) },
        { key: "undos_used", value: RocJson.Number(model.undos_used.to_str()) },
        { key: "picture", value: RocJson.String(if model.won { model.name } else { "" }) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("nonogram-picross") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else if is_lost(model) { "lost" } else { "in_progress" }) },
                { key: "score", value: RocJson.Number(score(model).to_str()) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} in ${List.len(model.history).to_str()} moves") },
            ]),
        },
    ]),
    "{}",
)

grid_rows : List(U8), U64 -> List(Str)
grid_rows = |cells, n| List.map(RocList.range(0, n), |r| Str.join_with(List.map(List.sublist(cells, { start: r * n, len: n }), cell_char), ""))

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed, size choice and attempt fix the
## deal, and the history replays the moves. The cells are kept as a
## check on the replay. Lineage fields (attempt/tier/debt/hints_used/
## undos_used) are additive and encoded only when nonzero, so a fresh
## legacy-shaped game encodes byte-identically to the old format.
snapshot : Model -> Str
snapshot = |model| {
    lineage = List.concat(
        List.concat(
            List.concat(
                if model.attempt > 0 { [{ key: "attempt", value: RocJson.Number(model.attempt.to_str()) }] } else { [] },
                if model.tier > 0 { [{ key: "tier", value: RocJson.Number(model.tier.to_str()) }] } else { [] },
            ),
            List.concat(
                if model.debt > 0 { [{ key: "debt", value: RocJson.Number(model.debt.to_str()) }] } else { [] },
                if model.hints_used > 0 { [{ key: "hints_used", value: RocJson.Number(model.hints_used.to_str()) }] } else { [] },
            ),
        ),
        if model.undos_used > 0 { [{ key: "undos_used", value: RocJson.Number(model.undos_used.to_str()) }] } else { [] },
    )
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "version", value: RocJson.Number("1") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "size_pref", value: RocJson.Number(model.size_pref.to_str()) },
            { key: "history", value: RocJson.from_strings(model.history) },
            { key: "cells", value: RocJson.from_strings(grid_rows(model.cells, model.size)) },
            { key: "won", value: RocJson.Bool(model.won) },
            { key: "strikes", value: RocJson.Number(model.strikes.to_str()) },
            { key: "lost", value: RocJson.Bool(is_lost(model)) },
            { key: "message", value: RocJson.String(model.message) },
            { key: "show_help", value: RocJson.Bool(model.show_help) },
        ], lineage)),
        "{}",
    )
}

## Re-deal and replay; any move that does not apply, or a cells, won,
## strikes or lost field that disagrees with the replay, restores a
## fresh seed-zero game. Legacy version-1 snapshots without the
## optional fields restore exactly: attempt/tier/undos default to 0,
## hints_used is derived from the history and debt from the escalating
## hint fees, and replay is permissive about moves after the strike
## limit and hints past the cap so legacy histories reproduce.
## Forged lineage is tightened to reachable states: tier <= 4, undos
## <= cap, an explicit hints_used within the cap and at least the
## hints in history, and debt at least the assist fees those counters
## imply (so debt cannot be edited away while keeping the assists).
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        pref = RocJson.get_number_u64_or(doc, "size_pref", 0)
        attempt = RocJson.get_number_u64_or(doc, "attempt", 0)
        tier = RocJson.get_number_u64_or(doc, "tier", 0)
        history = RocJson.get_strings_or(doc, "history", [])
        history_hints = List.count_if(history, |move| move == "hint")
        hints_present = RocJson.has_number_u64(doc, "hints_used")
        hints_used = if hints_present { RocJson.get_number_u64_or(doc, "hints_used", 0) } else { history_hints }
        undos_used = RocJson.get_number_u64_or(doc, "undos_used", 0)
        min_debt = 15 * min_u64(hints_used, 100000) * (min_u64(hints_used, 100000) + 1) + 15 * (min_u64(undos_used, 100000) * (min_u64(undos_used, 100000) + 1) / 2)
        debt = if RocJson.has_number_u64(doc, "debt") { RocJson.get_number_u64_or(doc, "debt", 0) } else { min_debt }
        dealt = deal_attempt(RocJson.get_number_u64_or(doc, "seed", 0), pref, attempt)
        bounds_ok = attempt <= 1000000 and tier <= 4 and undos_used <= undo_cap and debt >= min_debt and debt <= 1000000 and List.len(history) <= 100000 and (!hints_present or (hints_used >= history_hints and hints_used <= hint_cap({ ..dealt, tier })))
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "size_pref") and (pref == 0 or pref == 5 or pref == 10 or pref == 15) and bounds_ok
        if !well_formed {
            init(0)
        } else {
            base = { ..dealt, tier, debt, hints_used, undos_used }
            replayed = List.fold(history, { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move_mode(acc.model, move, Bool.True)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            consistent = replayed.ok and RocJson.get_strings_or(doc, "cells", []) == grid_rows(replayed.model.cells, replayed.model.size) and RocJson.get_bool_or(doc, "won", Bool.False) == replayed.model.won and RocJson.get_number_u64_or(doc, "strikes", replayed.model.strikes) == replayed.model.strikes and RocJson.get_bool_or(doc, "lost", is_lost(replayed.model)) == is_lost(replayed.model)
            if consistent {
                { ..replayed.model, message: RocJson.get_string_or(doc, "message", ""), show_help: RocJson.get_bool_or(doc, "show_help", Bool.False) }
            } else {
                init(0)
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_at : List(U8), U64, U8 -> List(U8)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

min_u64 = |a, b| if a < b { a } else { b }
max_u64 = |a, b| if a > b { a } else { b }

## Wrapping increment for seeds/attempts, and saturating debt addition,
## so a maximal forged or chosen value cannot overflow.
inc_wrap : U64 -> U64
inc_wrap = |v| if v >= 18446744073709551615 { 0 } else { v + 1 }

add_debt : U64, U64 -> U64
add_debt = |debt, fee| min_u64(debt + fee, 1000000)
json_clues : List(List(U64)) -> RocJson
json_clues = |clues| RocJson.Array(List.map(clues, |clue| RocJson.Array(List.map(clue, |v| RocJson.Number(v.to_str())))))

## ---- deterministic test oracle -------------------------------------------------

## The moves that solve a model: one `row` command per row of the picture.
solving_moves : Model -> List(Str)
solving_moves = |model| List.map(RocList.range(0, model.size), |r| {
    pattern = Str.join_with(List.map(row_of_bools(model.solution, model.size, r), |b| if b { "#" } else { "x" }), "")
    "row ${(r + 1).to_str()} ${pattern}"
})

## One `fill` per cell of the picture, in reading order.
fill_moves : Model -> List(Str)
fill_moves = |model| {
    n = model.size
    spots = List.keep_if(RocList.range(0, n * n), |i| List.get(model.solution, i) ?? Bool.False)
    List.map(spots, |i| "fill ${(i / n + 1).to_str()} ${(i % n + 1).to_str()}")
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## One `fill` per cell outside the picture, in reading order: each is a
## strike, so the first three lose the game.
wrong_moves : Model -> List(Str)
wrong_moves = |model| {
    n = model.size
    spots = List.keep_if(RocList.range(0, n * n), |i| !(List.get(model.solution, i) ?? Bool.False))
    List.map(spots, |i| "fill ${(i / n + 1).to_str()} ${(i % n + 1).to_str()}")
}

## Every picture in the bank, under every transform, passes the check.
expect List.all(bank, |p| List.all(RocList.range(0, 8), |t| build(0, 0, t, p).unique))

## Clues that two pictures share fail the check.
expect !(build(0, 0, 0, { name: "twins", rows: ["#....", ".#...", ".....", ".....", "....."] }).unique)

## The line solver.
expect line_solve([3], [0, 0, 0, 0]) == Ok([0, 1, 1, 0])
expect line_solve([1, 1], [0, 0, 0]) == Ok([1, 2, 1])
expect line_solve([], [0, 0, 0]) == Ok([2, 2, 2])
expect line_solve([2], [1, 0, 0, 0, 0]) == Ok([1, 1, 2, 2, 2])
expect line_solve([2], [2, 1, 2, 0]) == Err(Contradiction)
expect line_solve([4], [0, 0, 0]) == Err(Contradiction)
expect runs([Bool.True, Bool.True, Bool.False, Bool.True]) == [2, 1]

## Deal determinism: same seed, same deal; size choice honored.
expect deal(11, 0) == deal(11, 0)
expect init(3) == deal(3, 0)
expect deal(4, 5).size == 5 and deal(4, 10).size == 10 and deal(4, 15).size == 15
expect List.len(List.keep_if(RocList.range(0, 8), |t| deal(t * 4, 5).transform == t)) == 8
expect List.all(RocList.range(0, 20), |s| deal(s, 0).unique)
expect deal(9, 0).cells == List.repeat(0, deal(9, 0).size * deal(9, 0).size)

## Illegal moves leave the grid and history unchanged but explain
## themselves in the message and the view: no silent input.
expect {
    g = deal(1, 5)
    List.all(["fill 0 1", "fill 6 1", "fill 1", "mark a b", "clear 1 1", "row 1 ##", "row 1 #####x", "row 1 #?###", "row 9 #####", "dance", "new x", "new 1 7", "hint now", ""], |bad| {
        after = update(g, 0, bad)
        after.cells == g.cells and after.history == g.history and after.strikes == 0 and (Str.contains(after.message, "Invalid") or Str.contains(after.message, "No change") or Str.contains(after.message, "No command"))
    })
}
expect {
    g = update(deal(1, 5), 0, "fill 2 3")
    again = update(g, 0, "FILL 2 3")
    again.cells == g.cells and again.history == g.history and Str.contains(again.message, "already")
}

## Moves, pointer toggles and the row command.
expect update(deal(1, 5), 0, "fill 2 3").cells == set_at(List.repeat(0, 25), 7, 1)
expect update(deal(1, 5), 0, "Mark 1 1").history == ["mark 1 1"]
expect {
    g = deal(1, 5)
    a = update(g, 0, Pointer.click("primary", 2, 1))
    b = update(a, 0, Pointer.click("primary", 2, 1))
    c = update(b, 0, Pointer.click("secondary", 2, 1))
    d = update(c, 0, Pointer.click("primary", 2, 1))
    a.history == ["fill 2 3"] and b.cells == g.cells and c.history == ["fill 2 3", "clear 2 3", "mark 2 3"] and (List.get(d.cells, 7) ?? 0) == 1
}
expect {
    g = deal(1, 5)
    middle = update(g, 0, Pointer.click("middle", 0, 0))
    off_grid = update(g, 0, Pointer.click("primary", 5, 0))
    middle.cells == g.cells and Str.contains(middle.message, "primary") and off_grid.cells == g.cells and Str.contains(off_grid.message, "missed")
}
expect update(deal(1, 5), 0, "row 2 #x.#x").cells == List.concat(List.concat(List.repeat(0, 5), [1, 2, 0, 1, 2]), List.repeat(0, 15))

## Win detection, for every size, and no moves after the win.
expect List.all([5, 10, 15], |size| {
    g = deal(8, size)
    done = play(g, solving_moves(g))
    after = update(done, 0, "clear 1 1")
    done.won and !(play(g, List.drop_last(fill_moves(g), 1)).won) and after.cells == done.cells and Str.contains(after.message, "Already solved")
})

## Marks are not needed to win: filling exactly the picture wins.
expect play(deal(5, 10), fill_moves(deal(5, 10))).won

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 10)
    moves = List.concat(["fill 1 1", "mark 2 2", "clear 1 1"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s)
}
expect {
    g = deal(21, 15)
    half = play(g, List.take_first(solving_moves(g), 7))
    rest = List.drop_first(solving_moves(g), 7)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, "fill 1 1")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"won\":false"), "\"won\":true")
    restore(tampered) == init(0)
}
expect restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[\"fill 1 1\",\"fill 1 1\"],\"cells\":[],\"won\":false}") == init(0)
expect {
    reset = update(update(deal(2, 5), 0, "fill 1 1"), 0, "reset")
    fresh_new = update(deal(2, 5), 0, "new 7 15")
    reset.cells == deal(2, 5).cells and reset.history == [] and reset.strikes == 0 and Str.contains(reset.message, "Reset")
    and fresh_new.seed == 7 and fresh_new.size == 15 and fresh_new.cells == deal(7, 15).cells and Str.contains(fresh_new.message, "New 15x15")
}

## Hidden information: before the win, records hold no picture and no name.
expect {
    g = deal(8, 10)
    moves = fill_moves(g)
    steps = List.fold(List.drop_last(moves, 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| !(Str.contains(records(s), s.name)) and !(Str.contains(view(s), s.name)) and Str.contains(records(s), "\"picture\":\"\""))
}
expect Str.contains(records(play(deal(8, 10), solving_moves(deal(8, 10)))), "\"outcome\":\"won\"")
expect Str.contains(view(play(deal(8, 10), solving_moves(deal(8, 10)))), "SOLVED: you drew a")
expect Str.contains(view(deal(0, 5)), "NONOGRAM 5x5 seed=0") and Str.contains(view(deal(0, 5)), "Buttons: hint | next | reset | help | new 1 5 | new 1 10 | new 1 15") and score(deal(0, 5)) == 0
expect {
    g = update(deal(1, 5), 0, "hint")
    undone = update(g, 0, "undo")
    g.history == ["hint"] and mistakes(g) == 0 and List.len(List.keep_if(g.cells, |v| v == 1)) == 1 and restore(snapshot(g)) == g
    and undone.cells == deal(1, 5).cells and undone.history == [] and Str.contains(undone.message, "Undid") and Str.contains(g.message, "Hint: filled row")
}
expect {
    g = play(deal(8, 5), solving_moves(deal(8, 5)))
    update(g, 0, "next").size == 10 and update(g, 0, "next").seed == 9 and score(g) > 0
}
expect update(deal(1, 5), 0, Pointer.click("primary", 9, 5)).history == ["hint"]

## Goal, verbatim Buttons row, score/grade lines, help toggle, aliases.
expect Str.contains(view(deal(0, 5)), "GOAL: fill exactly the hidden picture")
    and Str.contains(view(deal(0, 5)), "SCORE: 0") and Str.contains(view(deal(0, 5)), "GRADE: S (provisional)")
    and Str.contains(view(deal(0, 5)), "strikes 0/3")
expect {
    g = deal(1, 5)
    helped = update(g, 0, "help")
    hidden = update(helped, 0, "?")
    clicked = update(g, 0, Pointer.click("primary", 31, 5))
    helped.show_help and Str.contains(view(helped), "HOW TO PLAY") and !(hidden.show_help)
    and clicked.show_help and restore(snapshot(helped)) == helped
}
expect {
    g = deal(1, 5)
    update(g, 0, "f 2 3").history == ["fill 2 3"] and update(g, 0, "m 2 3").history == ["mark 2 3"]
    and update(update(g, 0, "f 2 3"), 0, "c 2 3").history == ["fill 2 3", "clear 2 3"]
    and update(g, 0, "restart").cells == g.cells and update(g, 0, "n").seed == 2 and update(g, 0, "n").size == 5
}

## Reset and next are live before any move; next after a 15x15 win stays
## at 15 with a fresh seed, and a hint can land the winning cell.
expect {
    g = deal(3, 10)
    reset = update(g, 0, "reset")
    big = play(deal(8, 15), solving_moves(deal(8, 15)))
    after_big = update(big, 0, "next")
    reset.history == [] and Str.contains(reset.message, "Reset")
    and after_big.size == 15 and after_big.seed == 9 and Str.contains(after_big.message, "Next: solved it")
}
expect {
    g = deal(4, 5)
    nearly = play(g, List.drop_last(fill_moves(g), 1))
    done = update(nearly, 0, "h")
    done.won and Str.contains(done.message, "completes the picture")
}

## Lose to completion: DANGER at two strikes, LOST at three, moves then
## blocked with an explanation, and undo/next/reset all continue.
expect {
    g = deal(6, 5)
    wrong = wrong_moves(g)
    two = play(g, List.take_first(wrong, 2))
    lost = play(two, [List.get(wrong, 2) ?? "fill 1 1"])
    blocked = update(lost, 0, "mark 1 1")
    rescued = update(lost, 0, "undo")
    next = update(lost, 0, "next")
    reset = update(lost, 0, "reset")
    two.strikes == 2 and !(is_lost(two)) and Str.contains(view(two), "DANGER: one strike left")
    and is_lost(lost) and lost.strikes == 3 and Str.contains(view(lost), "LOST: three strikes")
    and Str.contains(records(lost), "\"outcome\":\"lost\"") and restore(snapshot(lost)) == lost
    and blocked.cells == lost.cells and Str.contains(blocked.message, "LOST")
    and !(is_lost(rescued)) and rescued.strikes == 2 and Str.contains(rescued.message, "back in the game")
    and next.seed == 7 and next.size == 5 and next.strikes == 0 and Str.contains(next.message, "after the loss")
    and reset.seed == 6 and reset.cells == g.cells and reset.strikes == 0
}

## Strikes are per move, not per wrong cell, and clearing a wrong fill
## does not refund one.
expect {
    g = deal(6, 5)
    wrong = List.get(wrong_moves(g), 0) ?? "fill 1 1"
    refilled = play(g, [wrong, Str.join_with(Str.split_on(wrong, "fill"), "clear"), wrong])
    rowed = update(g, 0, "row 1 #####")
    refilled.strikes == 2 and mistakes(refilled) == 1 and rowed.strikes <= 1
}

## Legacy version-1 snapshots (no strikes/lost/message/show_help) still
## restore, including a history with moves after the third strike.
expect {
    legacy = restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[\"fill 1 1\"],\"cells\":[\"#....\",\".....\",\".....\",\".....\",\".....\"],\"won\":false}")
    legacy.history == ["fill 1 1"] and legacy.message == "" and !(legacy.show_help)
}
expect {
    g = deal(6, 5)
    wrong = wrong_moves(g)
    moves = List.concat(List.take_first(wrong, 3), [Str.join_with(Str.split_on(List.get(wrong, 0) ?? "fill 1 1", "fill"), "clear")])
    cells = List.fold(moves, g.cells, |acc, move| match next_cells({ ..g, cells: acc }, move) {
        Ok(next) => next
        Err(_) => acc
    })
    rows = Str.join_with(grid_rows(cells, 5), "\",\"")
    history = Str.join_with(moves, "\",\"")
    legacy = restore("{\"version\":1,\"seed\":6,\"size_pref\":5,\"history\":[\"${history}\"],\"cells\":[\"${rows}\"],\"won\":false}")
    legacy.history == moves and legacy.cells == cells and legacy.strikes == 3 and is_lost(legacy)
}

## Pointer buttons: Next, Reset and the new-size labels by column.
expect {
    g = deal(1, 5)
    update(g, 0, Pointer.click("primary", 17, 5)).seed == 2
    and Str.contains(update(g, 0, Pointer.click("primary", 24, 5)).message, "Reset")
    and update(g, 0, Pointer.click("primary", 38, 5)).size == 5
    and update(g, 0, Pointer.click("primary", 48, 5)).size == 10
    and update(g, 0, Pointer.click("primary", 59, 5)).size == 15
}

## The Buttons row is verbatim and state-aware: every label is an
## exact command accepted (no ERROR) in that state.
expect {
    fresh_game = deal(1, 5)
    moved_game = update(fresh_game, 0, "mark 1 1")
    won_game = play(deal(8, 5), solving_moves(deal(8, 5)))
    lost_game = play(deal(6, 5), List.take_first(wrong_moves(deal(6, 5)), 3))
    List.all([fresh_game, moved_game, won_game, lost_game], |state| List.all(button_labels(state), |label| !(Str.contains(update(state, 0, label).message, "ERROR:"))))
    and button_labels(fresh_game) == ["hint", "next", "reset", "help", "new 2 5", "new 2 10", "new 2 15"]
    and button_labels(won_game) == ["next", "reset", "help", "new 9 5", "new 9 10", "new 9 15"]
    and Str.contains(view(lost_game), "Buttons: undo | next | reset | help | new 7 5 | new 7 10 | new 7 15")
}

## Hints are capped and charged escalating debt; undoing a hint keeps
## the counter and the debt, and reset keeps the debt on a salted board.
expect {
    hint_base = deal(1, 5)
    hint_one = update(hint_base, 0, "hint")
    hint_two = update(hint_one, 0, "hint")
    hint_three = update(hint_two, 0, "hint")
    hint_undone = update(hint_two, 0, "undo")
    hint_reset = update(hint_undone, 0, "reset")
    hint_one.debt == 30 and hint_two.debt == 90 and hint_two.hints_used == 2
    and Str.contains(hint_three.message, "ERROR: Hint exhausted") and hint_three.cells == hint_two.cells and hint_three.debt == 90
    and !(List.contains(button_labels(hint_two), "hint"))
    and hint_undone.hints_used == 2 and hint_undone.undos_used == 1 and hint_undone.debt == 105 and hint_undone.history == ["hint"]
    and hint_reset.attempt == 1 and hint_reset.debt == 125 and hint_reset.hints_used == 0 and hint_reset.solution != hint_base.solution
    and restore(snapshot(hint_reset)) == hint_reset
}

## Win to completion: a clean solve grades S and escalates size and
## tier; a hinted solve is capped at B and its debt halves on next.
expect {
    clean_win = play(deal(8, 5), solving_moves(deal(8, 5)))
    clean_next = update(clean_win, 0, "next")
    hinted_base = deal(8, 5)
    hinted_win = play(play(hinted_base, ["hint", "hint"]), solving_moves(hinted_base))
    hinted_next = update(hinted_win, 0, "next")
    clean_win.won and grade(clean_win) == "S" and Str.contains(view(clean_win), "GRADE: S")
    and clean_next.size == 10 and clean_next.tier == 1 and clean_next.attempt == 1 and clean_next.debt == 0
    and hinted_win.won and hinted_win.debt == 90 and grade(hinted_win) == "B"
    and hinted_next.size == 10 and hinted_next.tier == 1 and hinted_next.debt == 45
}

## Lose to completion: grade F, next eases size and tier for a small
## debt, and at tier 3 the strike limit itself drops to two.
expect {
    tiered_base = { ..deal(6, 10), tier: 2 }
    tiered_lost = play(tiered_base, List.take_first(wrong_moves(tiered_base), 3))
    eased_next = update(tiered_lost, 0, "next")
    harsh_base = { ..deal(6, 5), tier: 3 }
    harsh_lost = play(harsh_base, List.take_first(wrong_moves(harsh_base), 2))
    is_lost(tiered_lost) and grade(tiered_lost) == "F" and Str.contains(view(tiered_lost), "GRADE: F")
    and eased_next.size == 5 and eased_next.tier == 1 and eased_next.attempt == 1 and eased_next.debt == 10 and eased_next.seed == 7
    and is_lost(harsh_lost) and harsh_lost.strikes == 2 and Str.contains(view(harsh_lost), "LOST: two strikes")
}

## Junk input is a loud ERROR with zero game-state change, lineage
## included.
expect {
    junk_base = update(deal(1, 5), 0, "hint")
    List.all(["dance", "fill 1", "fill 1 1 1", "hint now", "undo x", "new", "new 1 7 9", "row 1 ####?", ""], |bad| {
        junk_after = update(junk_base, 0, bad)
        Str.contains(junk_after.message, "ERROR:") and junk_after.cells == junk_base.cells and junk_after.history == junk_base.history
        and junk_after.debt == junk_base.debt and junk_after.attempt == junk_base.attempt and junk_after.strikes == junk_base.strikes
        and junk_after.hints_used == junk_base.hints_used and junk_after.undos_used == junk_base.undos_used
    })
}

## Skip, chosen-seed new and pristine reset are forfeits on a salted
## attempt: none of them replays the board in hand for free.
expect {
    forfeit_base = deal(2, 5)
    forfeit_moved = update(forfeit_base, 0, List.get(wrong_moves(forfeit_base), 0) ?? "fill 1 1")
    forfeit_skip = update(forfeit_moved, 0, "next")
    forfeit_new = update(forfeit_moved, 0, "new 2 5")
    pristine_reset = update(forfeit_base, 0, "reset")
    forfeit_moved.strikes == 1
    and forfeit_skip.debt == 40 and forfeit_skip.attempt == 1 and forfeit_skip.seed == 3 and forfeit_skip.size == 5
    and forfeit_new.debt == 40 and forfeit_new.attempt == 1 and forfeit_new.seed == 2 and forfeit_new.solution != forfeit_base.solution
    and pristine_reset.debt == 5 and pristine_reset.attempt == 1 and pristine_reset.solution != forfeit_base.solution
    and restore(snapshot(forfeit_skip)) == forfeit_skip
}

## Undoing the fatal strike rescues the game for a fee, and the
## rescued solve grades C, not S.
expect {
    rescue_base = deal(6, 5)
    rescue_lost = play(rescue_base, List.take_first(wrong_moves(rescue_base), 3))
    rescue_back = update(rescue_lost, 0, "undo")
    rescue_win = play(rescue_back, solving_moves(rescue_base))
    !(is_lost(rescue_back)) and rescue_back.strikes == 2 and rescue_back.debt == 50 and rescue_back.undos_used == 1
    and rescue_win.won and grade(rescue_win) == "C"
}

## Legacy snapshots derive hint debt; forged lineage beyond reachable
## states (debt edited away, tier 5, hints past the cap) is rejected,
## and an exhausted undo counter stays exhausted after restore.
expect {
    legacy_hint = restore("{\"version\":1,\"seed\":1,\"size_pref\":5,\"history\":[\"hint\"],\"cells\":[\"..#..\",\".....\",\".....\",\".....\",\".....\"],\"won\":false}")
    forged_debt = restore("{\"version\":1,\"seed\":1,\"size_pref\":5,\"history\":[\"hint\"],\"cells\":[\"..#..\",\".....\",\".....\",\".....\",\".....\"],\"won\":false,\"hints_used\":1,\"debt\":0}")
    forged_tier = restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[],\"cells\":[\".....\",\".....\",\".....\",\".....\",\".....\"],\"won\":false,\"tier\":5}")
    forged_hints = restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[],\"cells\":[\".....\",\".....\",\".....\",\".....\",\".....\"],\"won\":false,\"hints_used\":3,\"debt\":180}")
    undo_spent = restore("{\"version\":1,\"seed\":2,\"size_pref\":5,\"history\":[\"fill 1 1\"],\"cells\":[\"#....\",\".....\",\".....\",\".....\",\".....\"],\"won\":false,\"undos_used\":6,\"debt\":315}")
    undo_blocked = update(undo_spent, 0, "undo")
    legacy_hint.hints_used == 1 and legacy_hint.debt == 30 and legacy_hint.history == ["hint"]
    and forged_debt == init(0) and forged_tier == init(0) and forged_hints == init(0)
    and undo_spent.undos_used == 6 and Str.contains(undo_blocked.message, "ERROR: Undo exhausted")
    and undo_blocked.history == undo_spent.history and !(List.contains(button_labels(undo_spent), "undo"))
}

## A fresh game still encodes byte-identically to the legacy format.
expect snapshot(deal(0, 5)) == "{\"version\":1,\"seed\":0,\"size_pref\":5,\"history\":[],\"cells\":[\".....\",\".....\",\".....\",\".....\",\".....\"],\"won\":false,\"strikes\":0,\"lost\":false,\"message\":\"Fresh puzzle - fill the hidden picture, or type help.\",\"show_help\":false}"

# Oracle (R4.16): records() emits dynamic Cohort fields matching puzzle size and tier.
expect {
    m_easy = { ..init(1), size: 5, tier: 0 }
    m_norm = { ..init(1), size: 5, tier: 1 }
    m_hard = { ..init(1), size: 10, tier: 0 }
    m_exp = { ..init(1), size: 10, tier: 3 }
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_exp), "\"board_variant\":\"diff:expert\"")
}
