# Mine Sweep: open every safe square of a seeded minefield.
#
# GOAL: open all safe squares. DANGER: opening a mine ends the run, and
# chording trusts your flags, so a wrong flag can set one off. Easy is 9 by
# 9 with 10 mines, Normal 16 by 16 with 40 and Hard 30 by 16 with 99.
# Mines are laid on the first opening, away from the cursor square and its
# eight neighbours, so the first square always opens a clear patch.
# Opening a square with no neighbouring mines floods outward. X on an open
# number whose flags already match it opens the rest of its neighbours
# (chording). F cycles a hidden square through flag, question mark and
# back. Hint moves the cursor onto one safe square, at most 3 times a
# field for 25 points each, and reveals nothing about any other square.
# Winning grades the run S/A/B/C by turns and hints; Next after a win
# escalates Easy to Normal to Hard, Reset replays the same seed and level.
# Every button label works typed exactly as shown, in any case; a rejected
# input costs no turn and says why. Unopened mines never appear in the
# result record.
import kit.Tape
import rng.Rng
import lib.RocList
import lib.RocText
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, field : List(U64), shown : List(U64),
    cursor : U64, turns : U64, phase : Str, boom : U64, path : Str,
    hints : U64, note : Str,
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

## Square states in `shown`.
hidden : U64
hidden = 0

opened : U64
opened = 1

flagged : U64
flagged = 2

questioned : U64
questioned = 3

## A mine in `field`; other values count neighbouring mines.
mine : U64
mine = 9

missing : U64
missing = 9999

## Accepted inputs before the run times out.
max_path : U64
max_path = 1800

seed_count : U64
seed_count = 90

## Hints per field, and the points each one costs.
hint_cap : U64
hint_cap = 3

hint_cost : U64
hint_cost = 25

width : U64 -> U64
width = |difficulty| if difficulty == 1 { 9 } else if difficulty == 2 { 16 } else { 30 }

height : U64 -> U64
height = |difficulty| if difficulty == 1 { 9 } else { 16 }

mine_count : U64 -> U64
mine_count = |difficulty| if difficulty == 1 { 10 } else if difficulty == 2 { 40 } else { 99 }

square_count : Model -> U64
square_count = |m| width(m.difficulty) * height(m.difficulty)

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

## The level Next escalates to after a win; Hard is the top.
next_level_name : Model -> Str
next_level_name = |m| if m.difficulty == 1 { "Normal" } else { "Hard" }

## The up to eight squares around `p`, row by row.
neighbors : Model, U64 -> List(U64)
neighbors = |m, p| {
    w = width(m.difficulty)
    h = height(m.difficulty)
    x = p % w
    y = p / w
    List.fold([0, 1, 2], [], |acc, dy|
        List.fold([0, 1, 2], acc, |inner, dx|
            if (dx == 1 and dy == 1) or x + dx < 1 or x + dx > w or y + dy < 1 or y + dy > h {
                inner
            } else {
                List.append(inner, (y + dy - 1) * w + (x + dx - 1))
            }))
}

state_at : Model, U64 -> U64
state_at = |m, p| List.get(m.shown, p) ?? opened

value_at : Model, U64 -> U64
value_at = |m, p| List.get(m.field, p) ?? 0

## A rejected input: free, off the tape, and explained in the view.
reject : Model, Str -> Model
reject = |m, why| { ..m, note: why }

## ---- setup -------------------------------------------------------------------

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    w = width(difficulty)
    h = height(difficulty)
    {
        seed: s, difficulty, field: [], shown: List.repeat(hidden, w * h),
        cursor: (h / 2) * w + w / 2, turns: 0, phase: "in_progress", boom: missing, path: "",
        hints: 0, note: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## Lays the mines away from the cursor and its neighbours.
lay : Model -> Model
lay = |m| {
    clear = List.append(neighbors(m, m.cursor), m.cursor)
    free = List.keep_if(RocList.indices(square_count(m)), |c| !List.any(clear, |k| k == c))
    dealt = List.fold(RocList.indices(mine_count(m.difficulty)), { rng: m.seed + 1, left: free, mines: [] }, |acc, _i| {
        pick = Rng.park_miller_sample(acc.rng, List.len(acc.left))
        chosen = List.get(acc.left, pick.index) ?? 0
        { rng: pick.rng, left: List.keep_if(acc.left, |c| c != chosen), mines: List.append(acc.mines, chosen) }
    })
    is_mine = |c| List.any(dealt.mines, |b| b == c)
    field = List.map(RocList.indices(square_count(m)), |c| if is_mine(c) { mine } else { List.count_if(neighbors(m, c), is_mine) })
    { ..m, field }
}

## ---- opening -----------------------------------------------------------------

Flood : { shown : List(U64), hit : Bool, boom : U64 }

## Opens squares from `stack`, spreading from every square with no
## neighbouring mines. Flags stop the spread.
flood : Model, Flood, List(U64) -> Flood
flood = |m, acc, stack|
    match List.last(stack) {
        Err(_) => acc
        Ok(p) => {
            rest = List.take_first(stack, List.len(stack) - 1)
            status = List.get(acc.shown, p) ?? opened
            if status == opened or status == flagged {
                flood(m, acc, rest)
            } else {
                shown = List.set(acc.shown, p, opened) ?? acc.shown
                value = value_at(m, p)
                if value == mine {
                    boom = if acc.boom == missing { p } else { acc.boom }
                    flood(m, { shown, hit: Bool.True, boom }, rest)
                } else if value == 0 {
                    spread = List.keep_if(neighbors(m, p), |q| {
                        s = List.get(shown, q) ?? opened
                        s == hidden or s == questioned
                    })
                    flood(m, { ..acc, shown }, List.concat(rest, spread))
                } else {
                    flood(m, { ..acc, shown }, rest)
                }
            }
        }
    }

safe_left : Model -> U64
safe_left = |m| List.count_if(RocList.indices(square_count(m)), |c| state_at(m, c) != opened and value_at(m, c) != mine)

opened_safe : Model -> U64
opened_safe = |m| List.count_if(RocList.indices(square_count(m)), |c| state_at(m, c) == opened and value_at(m, c) != mine)

flags : Model -> U64
flags = |m| List.count_if(m.shown, |s| s == flagged)

settle : Model, Flood -> Model
settle = |m, result| {
    after = { ..m, shown: result.shown, boom: result.boom, turns: m.turns + 1, path: "${m.path}x", note: "" }
    if result.hit { { ..after, phase: "lost" } } else if safe_left(after) == 0 { { ..after, phase: "won" } } else { after }
}

## Opens the cursor square, or chords on an open number whose flags match.
## A square X cannot open is explained, not silently ignored.
dig : Model -> Model
dig = |m| {
    c = m.cursor
    status = state_at(m, c)
    if status == flagged {
        reject(m, "That square is flagged, so X will not open it. F cycles it to ? and then clear.")
    } else {
        laid = if List.is_empty(m.field) { lay(m) } else { m }
        fresh = { shown: laid.shown, hit: Bool.False, boom: laid.boom }
        if status == opened {
            count = value_at(laid, c)
            around = neighbors(laid, c)
            marked = List.count_if(around, |q| state_at(laid, q) == flagged)
            closed = List.keep_if(around, |q| {
                s = state_at(laid, q)
                s == hidden or s == questioned
            })
            if count == 0 {
                reject(m, "Already open and clear. Move to a hidden square, or to a number to chord it.")
            } else if marked != count {
                reject(m, "Chord needs exactly ${count.to_str()} flags around this ${count.to_str()}; it has ${marked.to_str()}.")
            } else if List.is_empty(closed) {
                reject(m, "Every neighbour of this number is already open or flagged; nothing to chord.")
            } else {
                settle(laid, List.fold(closed, fresh, |acc, q| flood(laid, acc, [q])))
            }
        } else {
            settle(laid, flood(laid, fresh, [c]))
        }
    }
}

## Hidden, flag, question mark, hidden.
mark : Model -> Model
mark = |m| {
    status = state_at(m, m.cursor)
    if status == opened {
        reject(m, "That square is already open; F only marks hidden squares.")
    } else {
        next_status = if status == hidden { flagged } else if status == flagged { questioned } else { hidden }
        shown = List.set(m.shown, m.cursor, next_status) ?? m.shown
        { ..m, shown, turns: m.turns + 1, path: "${m.path}f", note: "" }
    }
}

## One safe square for a hint: a hidden frontier square first, then any
## hidden safe square, then a flagged safe square. Only that one square
## is revealed safe; the mine map stays hidden.
hint_target : Model -> Try(U64, [NotFound])
hint_target = |m| {
    cells = RocList.indices(square_count(m))
    frontier = List.find_first(cells, |c|
        state_at(m, c) != opened and state_at(m, c) != flagged and value_at(m, c) != mine
        and List.any(neighbors(m, c), |q| state_at(m, q) == opened))
    match frontier {
        Ok(c) => Ok(c)
        Err(_) => {
            unflagged = List.find_first(cells, |c| state_at(m, c) != opened and state_at(m, c) != flagged and value_at(m, c) != mine)
            match unflagged {
                Ok(c) => Ok(c)
                Err(_) => List.find_first(cells, |c| state_at(m, c) == flagged and value_at(m, c) != mine)
            }
        }
    }
}

## Capped and costed: at most `hint_cap` a field, `hint_cost` points
## each, recorded on the tape as `i` so snapshots replay it exactly.
hint : Model -> Model
hint = |m|
    if List.is_empty(m.field) {
        reject(m, "Open a square first: the first square is always clear, so a hint now would be wasted.")
    } else if m.hints >= hint_cap {
        reject(m, "No hints left: ${hint_cap.to_str()} per field at ${hint_cost.to_str()} pts each. Reset or Next for a fresh field.")
    } else {
        match hint_target(m) {
            Err(_) => reject(m, "No hidden safe square left to hint at.")
            Ok(c) => {
                used = m.hints + 1
                unflag = if state_at(m, c) == flagged { " It is flagged: F cycles it clear, then X opens it." } else { " X opens it." }
                { ..m, cursor: c, hints: used, path: "${m.path}i", note: "Hint ${used.to_str()} of ${hint_cap.to_str()} (-${hint_cost.to_str()} pts): the cursor is on a safe square.${unflag}" }
            }
        }
    }

# Cursor wraps around every edge, so button navigation never sticks
# on a 30-wide board. Tape still records canonical wasd.
steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.difficulty)
    h = height(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    nx = if key == "a" { (x + w - 1) % w } else if key == "d" { (x + 1) % w } else { x }
    ny = if key == "w" { (y + h - 1) % h } else if key == "s" { (y + 1) % h } else { y }
    { ..m, cursor: ny * w + nx, path: "${m.path}${key}", note: "" }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Next deals the next seed. After a win it also escalates the level,
## Easy to Normal to Hard; Hard stays Hard. Reset keeps seed and level.
advance : Model -> Model
advance = |m|
    if m.phase == "won" and m.difficulty < 3 {
        start(m.seed + 1, m.difficulty + 1)
    } else {
        start(m.seed + 1, m.difficulty)
    }

## Any case, stray spaces and one pair of brackets around a button
## label all canonicalise before the tape, so "[Next]", "NEXT" and
## "next" are the same input and snapshots never store the raw form.
canonical : Str -> Str
canonical = |raw| {
    words = List.keep_if(Str.split_on(RocText.lowercase(Str.trim(raw)), " "), |part| part != "")
    joined = Str.join_with(words, " ")
    bytes = Str.to_utf8(joined)
    if List.len(bytes) >= 2 and (List.get(bytes, 0) ?? 0) == 91 and (List.last(bytes) ?? 0) == 93 {
        Str.from_utf8(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 })) ?? joined
    } else {
        joined
    }
}

## A typed run of single-key moves, like `ddx`, applied left to right.
## Words are not runs: `down`, `flag` and `dig` stay single commands.
is_run : Str -> Bool
is_run = |key| {
    bytes = Str.to_utf8(key)
    List.len(bytes) >= 2 and List.all(bytes, |b| b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 102 or b == 105)
}

run_key : U8 -> Str
run_key = |b|
    if b == 119 { "w" } else if b == 97 { "a" } else if b == 115 { "s" } else if b == 100 { "d" }
    else if b == 120 { "x" } else if b == 102 { "f" } else { "i" }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical(raw)
    if key == "reset" or key == "retry" {
        start(m.seed, m.difficulty)
    } else if key == "next" or key == "n" or key == "new" {
        advance(m)
    } else if m.phase != "in_progress" {
        reject(m, "Run over (${m.phase}). Reset retries this seed and level; Next deals a new field.")
    } else if key == "" {
        reject(m, "Nothing typed. Type a label from the Buttons row, or WASD, X, F, Hint, V, Next, Reset.")
    } else if key == "v" or key == "level" or key == "v level" or key == "difficulty" {
        if m.turns == 0 {
            start(m.seed, 1 + m.difficulty % 3)
        } else {
            reject(m, "Level is locked once you open or flag a square. Reset first, then V level changes it.")
        }
    } else if key == "w" or key == "^" or key == "up" or key == "k" or key == "north" {
        capped(steer(m, "w"))
    } else if key == "s" or key == "down" or key == "j" or key == "south" {
        capped(steer(m, "s"))
    } else if key == "a" or key == "<" or key == "left" or key == "h" or key == "west" {
        capped(steer(m, "a"))
    } else if key == "d" or key == ">" or key == "right" or key == "l" or key == "east" {
        capped(steer(m, "d"))
    } else if key == "x" or key == "open" or key == "dig" or key == "x open" or key == "confirm" or key == "enter" {
        capped(dig(m))
    } else if key == "f" or key == "flag" or key == "mark" or key == "f flag" {
        capped(mark(m))
    } else if key == "i" or key == "hint" or key == "?" {
        capped(hint(m))
    } else if is_run(key) {
        List.fold(Str.to_utf8(key), m, |acc, b| update(acc, 1, run_key(b)))
    } else if Str.contains(key, " ") {
        reject(m, "Extra words: type one button label at a time, exactly as shown, like X open, F flag or Next.")
    } else {
        reject(m, "Not a move. Type a label from the Buttons row, or WASD, X, F, Hint, V, Next, Reset.")
    }
}

wants : Model -> Str
wants = |_m| "{}"

## One point per open safe square, 10 per mine on a win, minus the
## hint bill. Saturating: the bill can never underflow the score.
points : Model -> U64
points = |m| {
    bonus = if m.phase == "won" { 10 * mine_count(m.difficulty) } else { 0 }
    gross = opened_safe(m) + bonus
    bill = hint_cost * m.hints
    if gross > bill { gross - bill } else { 0 }
}

## Win grade by effort: turns plus 15 per hint, against half the safe
## squares as par. S also needs a hint-free run. A loss grades F.
grade : Model -> Str
grade = |m|
    if m.phase == "lost" {
        "F"
    } else if m.phase != "won" {
        "-"
    } else {
        safe_total = square_count(m) - mine_count(m.difficulty)
        par = safe_total / 2
        effort = m.turns + 15 * m.hints
        if m.hints == 0 and effort <= par { "S" }
        else if effort <= par + par / 2 { "A" }
        else if effort <= safe_total { "B" }
        else { "C" }
    }

mines_left : Model -> I64
mines_left = |m| mine_count(m.difficulty).to_i64_wrap() - flags(m).to_i64_wrap()

## ---- view ----------------------------------------------------------------------

## # hidden, F flag, ? question mark, . open with no mines around, 1 to 8 open
## with that many around. After a loss, * is a mine, @ the one that went off
## and x a wrong flag.
symbol : Model, U64 -> Str
symbol = |m, c| {
    status = state_at(m, c)
    value = value_at(m, c)
    lost = m.phase == "lost"
    if lost and c == m.boom { "@" }
    else if lost and value == mine and status != flagged { "*" }
    else if lost and status == flagged and value != mine { "x" }
    else if status == opened { if value == 0 { "." } else { value.to_str() } }
    else if status == flagged { "F" }
    else if status == questioned { "?" }
    else { "#" }
}

board : Model -> Str
board = |m| {
    w = width(m.difficulty)
    Str.join_with(List.map(RocList.indices(height(m.difficulty)), |y|
        Str.join_with(List.map(RocList.indices(w), |x| {
            c = y * w + x
            lead = if c == m.cursor { ">" } else { " " }
            "${lead}${symbol(m, c)}"
        }), "")), "\n")
}

banner : Model -> Str
banner = |m| {
    safe_total = square_count(m) - mine_count(m.difficulty)
    if m.phase == "won" {
        if m.difficulty < 3 {
            "WIN! Every safe square is open. Grade ${grade(m)}. Next escalates to ${next_level_name(m)}; Reset replays this field."
        } else {
            "WIN! Every safe square is open. Grade ${grade(m)}. Hard is the top level: Next deals a new Hard field; Reset replays this one."
        }
    } else if m.phase == "lost" {
        "Boom! That was a mine. Grade F, opened ${opened_safe(m).to_str()} of ${safe_total.to_str()}. Reset retries this seed and level; Next deals a new field."
    } else if m.phase != "in_progress" {
        "Run over (${m.phase}). Reset retries this seed and level; Next deals a new field."
    } else if mines_left(m) < 0 {
        "Too many flags: ${flags(m).to_str()} flags for ${mine_count(m.difficulty).to_str()} mines. Some flag is wrong, and chording on it is deadly."
    } else if List.is_empty(m.field) {
        "The first square is always clear. X opens it; V level changes level before you open or flag."
    } else {
        "X opens a square, or chords a number whose flags match it. Hint puts the cursor on one safe square (-${hint_cost.to_str()} pts, ${m.hints.to_str()} of ${hint_cap.to_str()} used)."
    }
}

## State-aware, and every label works typed verbatim in any case.
## Hint appears once mines are laid and hints remain; V level only
## before the first open or flag locks the level.
buttons : Model -> Str
buttons = |m|
    if m.phase == "won" {
        "Buttons: [Next] [Reset]"
    } else if m.phase != "in_progress" {
        "Buttons: [Reset] [Next]"
    } else if m.turns == 0 {
        "Buttons: [^] [<] [down] [>] [X open] [F flag] [V level] [Next] [Reset]"
    } else if m.hints < hint_cap {
        "Buttons: [^] [<] [down] [>] [X open] [F flag] [Hint] [Next] [Reset]"
    } else {
        "Buttons: [^] [<] [down] [>] [X open] [F flag] [Next] [Reset]"
    }

view : Model -> Str
view = |m| {
    safe_total = square_count(m) - mine_count(m.difficulty)
    status = "Mines left ${mines_left(m).to_str()}  Opened ${opened_safe(m).to_str()} of ${safe_total.to_str()}  Turn ${m.turns.to_str()}"
    goal = "GOAL: open all ${safe_total.to_str()} safe squares. DANGER: ${mine_count(m.difficulty).to_str()} mines; opening one ends the run, and chording trusts your flags."
    note_line = if m.note == "" { "" } else { "${m.note}\n" }
    keys = "WASD/arrows/hjkl move (wraps), X open/chord, F flag/?/clear, I or Hint, V level before play. Runs like ddx work; labels work in any case."
    "MINE SWEEP  ${level_name(m)}  ${points(m).to_str()} pts  Hints ${m.hints.to_str()}/${hint_cap.to_str()}\n${goal}\n${status}\n${board(m)}\n${banner(m)}\n${note_line}${buttons(m)}\n${keys}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

## Counts only: no record shows where an unopened mine is.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    total = points(m).to_str()
    result = "{\"app_id\":\"minesweeper\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${total},\"outcome\":\"${m.phase}\",\"summary\":\"Mine Sweep ${m.phase} on ${level_name(m)}, grade ${grade(m)}, ${total} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${total},\"p1\":${total},\"opened\":${opened_safe(m).to_str()},\"flags\":${flags(m).to_str()},\"mines_left\":${mines_left(m).to_str()},\"turns\":${m.turns.to_str()},\"hints\":${m.hints.to_str()},\"grade\":\"${grade(m)}\",\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input in canonical form, so restore lays the same mines and replays
# every move. Legacy MS1 snapshots replay unchanged; `i` (hint) is the
# only new tape letter, and a forged one before the first opening is
# rejected on replay, so it cannot validate.
snapshot : Model -> Str
snapshot = |m| Tape.write("MS1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "MS1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: open every safe square, nearest first.
route_zero : Str
route_zero = "xwwxwxwxaxwxwxwwxaxaxssxaxsxaxaxwxwxwxaxaxdsxsxaxsxssssxdxdxdwxwxdwxdwxdxsxsxaxsxaxddxassxaxaxsxaxaxwxaxdddssxdxdxdxwxassxddxdxdxdxsxaxddxdsxdxsxaxaxsxaxdddxdxdxwxwxwwwwwwwwwwwxwxwxaaxdsxsxaaaaaaaaaaawxssssssssssssssxaxaax"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and points(out) == 616 and out.turns == 81 and safe_left(out) == 0 and restore(snapshot(out)) == out
}
expect {
    opening = play(init(0), "x")
    early_mines = List.take_first(List.keep_if(RocList.indices(256), |c| value_at(opening, c) == mine), 6)
    opening.cursor == 136 and value_at(opening, 136) == 0 and opened_safe(opening) == 80 and List.count_if(opening.field, |v| v == mine) == 40 and early_mines == [3, 14, 16, 23, 29, 35]
}
expect List.is_empty(init(0).field) and List.len(init(0).shown) == 256 and Str.contains(view(init(0)), "Mines left 40  Opened 0 of 216  Turn 0\n # # # # # # # # # # # # # # # #")
expect {
    chorded = play(init(0), "xdwwfasx")
    chorded.phase == "in_progress" and opened_safe(chorded) == 93 and chorded.turns == 3 and flags(chorded) == 1 and mines_left(chorded) == 39
}
expect {
    wrong = play(init(0), "xawwfdsx")
    wrong.phase == "lost" and wrong.boom == 105 and points(wrong) == 81 and Str.contains(view(wrong), " x 1 @ * *")
}
expect play(init(0), "xaax").phase == "lost" and play(init(0), "xaax").boom == 134 and points(play(init(0), "xaax")) == 80
expect play(init(0), "xx").path == "x" and play(init(0), "fx").path == "f" and List.is_empty(play(init(0), "fx").field)
expect state_at(play(init(0), "f"), 136) == flagged and state_at(play(init(0), "ff"), 136) == questioned and state_at(play(init(0), "fff"), 136) == hidden and mines_left(play(init(0), "f")) == 39
expect play(init(0), "dddddddd").cursor == 128 and play(init(0), "wwwwwwwwwwwwwwww").cursor == 136 and play(init(0), "dddddddd").path == "dddddddd"
expect update(init(0), 1, "right").cursor == 137 and play(init(0), ">").path == "d" and update(init(0), 1, "open").path == "x"
expect {
    hard = play(init(0), "v")
    update(hard, 1, "reset").difficulty == 3 and update(hard, 1, "next").seed == 1
    and update(hard, 1, "next").difficulty == 3 and Str.contains(view(play(init(0), "fffff")), "Mines left")
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and List.len(harder.shown) == 480 and harder.cursor == 255 and play(harder, "fv").difficulty == 3 and play(init(0), "vvv") == init(0) and List.len(play(init(0), "vv").shown) == 81
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x").phase == "won" and update(play(init(0), route_zero), 1, "x").path == route_zero
expect restore(snapshot(play(init(5), "vx"))) == play(init(5), "vx") and restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("MS1104") == init(0) and restore("MS1002") == init(0) and restore("MS1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), "xf")), "\"mines_left\":40")

## Buttons are verbatim and state-aware; every label works as typed,
## bracketed or not, in any case, and canonicalises onto the tape.
expect Str.contains(view(init(0)), "Buttons: [^] [<] [down] [>] [X open] [F flag] [V level] [Next] [Reset]")
expect Str.contains(view(play(init(0), "x")), "Buttons: [^] [<] [down] [>] [X open] [F flag] [Hint] [Next] [Reset]")
expect Str.contains(view(play(init(0), route_zero)), "Buttons: [Next] [Reset]") and Str.contains(view(play(init(0), "xaax")), "Buttons: [Reset] [Next]")
expect update(init(0), 1, "X open").path == "x" and update(init(0), 1, "F flag").path == "f" and update(init(0), 1, "V level").difficulty == 3
expect update(init(0), 1, "[Next]").seed == 1 and update(init(0), 1, "RESET") == init(0) and update(init(0), 1, "Down").cursor == 152 and update(init(0), 1, "^").cursor == 120
expect update(init(0), 1, "W").path == "w" and update(init(0), 1, "  Open  ").path == "x" and update(init(0), 1, "DDX").path == "ddx" and update(init(0), 1, "DDX").turns == 1
expect Str.contains(view(init(0)), "GOAL: open all 216 safe squares. DANGER: 40 mines")

## Rejections are explained and free: no turn, no tape, no score change.
expect update(init(0), 1, "bogus").path == "" and update(init(0), 1, "bogus").turns == 0 and Str.contains(update(init(0), 1, "bogus").note, "Not a move")
expect Str.contains(update(init(0), 1, "open please").note, "Extra words") and update(play(init(0), "x"), 1, "bogus").path == "x" and update(play(init(0), "x"), 1, "bogus").turns == 1
expect Str.contains(play(init(0), "fx").note, "flagged") and Str.contains(play(init(0), "xf").note, "already open") and Str.contains(play(init(0), "xwx").note, "Chord needs exactly 1")
expect Str.contains(update(play(init(0), "xaax"), 1, "x").note, "Run over") and update(play(init(0), "xaax"), 1, "x").turns == 2

## Hint: capped, costed, one safe square, taped as `i` for snapshots.
expect update(init(0), 1, "Hint").hints == 0 and Str.contains(update(init(0), 1, "Hint").note, "Open a square first")
expect {
    hinted = play(init(0), "xi")
    hinted.cursor == 7 and hinted.hints == 1 and hinted.turns == 1 and points(hinted) == 55 and restore(snapshot(hinted)) == hinted
}
expect opened_safe(play(init(0), "xix")) == 81 and points(play(init(0), "xix")) == 56
expect {
    spent = play(init(0), "xixixixi")
    spent.hints == 3 and spent.path == "xixixix" and points(spent) == 12 and Str.contains(spent.note, "No hints left")
    and !Str.contains(view(spent), "[Hint]")
}
expect restore("MS1102x") == play(init(0), "x") and restore("MS1102i") == init(0)

## Grade, escalating Next, Reset preserving the setup, level lock.
expect grade(play(init(0), route_zero)) == "S" and Str.contains(view(play(init(0), route_zero)), "Grade S")
expect grade(play(init(0), "xaax")) == "F" and Str.contains(view(play(init(0), "xaax")), "Grade F")
expect {
    escalated = update(play(init(0), route_zero), 1, "Next")
    escalated.difficulty == 3 and escalated.seed == 1 and escalated.phase == "in_progress" and List.len(escalated.shown) == 480
}
expect update(play(init(0), "xaax"), 1, "next").difficulty == 2 and update(play(init(0), "xaax"), 1, "next").seed == 1
expect {
    retried = update(play(init(0), "vx"), 1, "Reset")
    retried.difficulty == 3 and retried.seed == 0 and retried.path == "" and List.len(retried.shown) == 480
}
expect play(init(0), "ddv").difficulty == 3 and play(init(0), "fv").difficulty == 2 and Str.contains(play(init(0), "fv").note, "locked")

## First-click safety holds in a corner on Easy too.
expect {
    corner = play(init(0), "vvaaaawwwwx")
    corner.cursor == 0 and corner.phase == "in_progress" and value_at(corner, 0) == 0
}

# Oracle (R4.16): minesweeper records() emits real selected difficulty cohort rather than overwriting with normal.
expect {
    m0 = init(1)
    m1 = update(m0, 1, "v")
    m2 = update(m1, 1, "v")
    m_easy = { ..m0, difficulty: 1 }
    m_norm = { ..m0, difficulty: 2 }
    m_hard = { ..m0, difficulty: 3 }
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and records(m1) != records(m0)
        and records(m2) != records(m1)
}
