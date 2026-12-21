# Mine Sweep: open every safe square of a seeded minefield.
#
# Easy is 9 by 9 with 10 mines, Normal 16 by 16 with 40 and Hard 30 by 16
# with 99. Mines are laid on the first opening, away from the cursor square
# and its eight neighbours, so the first square always opens a clear patch.
# Opening a square with no neighbouring mines floods outward. X on an open
# number whose flags already match it opens the rest of its neighbours
# (chording), and a wrong flag there can set off a mine. F cycles a hidden
# square through flag, question mark and back. Unopened mines never appear
# in the result record.
Model : {
    seed : U64, difficulty : U64, field : List(U64), shown : List(U64),
    cursor : U64, turns : U64, phase : Str, boom : U64, path : Str,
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

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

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

## ---- setup -------------------------------------------------------------------

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    w = width(difficulty)
    h = height(difficulty)
    {
        seed: s, difficulty, field: [], shown: List.repeat(hidden, w * h),
        cursor: (h / 2) * w + w / 2, turns: 0, phase: "in_progress", boom: missing, path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## Lays the mines away from the cursor and its neighbours.
lay : Model -> Model
lay = |m| {
    clear = List.append(neighbors(m, m.cursor), m.cursor)
    free = List.keep_if(indices(square_count(m)), |c| !List.any(clear, |k| k == c))
    dealt = List.fold(indices(mine_count(m.difficulty)), { rng: m.seed + 1, left: free, mines: [] }, |acc, _i| {
        pick = sample(acc.rng, List.len(acc.left))
        chosen = List.get(acc.left, pick.index) ?? 0
        { rng: pick.rng, left: List.keep_if(acc.left, |c| c != chosen), mines: List.append(acc.mines, chosen) }
    })
    is_mine = |c| List.any(dealt.mines, |b| b == c)
    field = List.map(indices(square_count(m)), |c| if is_mine(c) { mine } else { List.count_if(neighbors(m, c), is_mine) })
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
safe_left = |m| List.count_if(indices(square_count(m)), |c| state_at(m, c) != opened and value_at(m, c) != mine)

opened_safe : Model -> U64
opened_safe = |m| List.count_if(indices(square_count(m)), |c| state_at(m, c) == opened and value_at(m, c) != mine)

flags : Model -> U64
flags = |m| List.count_if(m.shown, |s| s == flagged)

settle : Model, Flood -> Model
settle = |m, result| {
    after = { ..m, shown: result.shown, boom: result.boom, turns: m.turns + 1, path: "${m.path}x" }
    if result.hit { { ..after, phase: "lost" } } else if safe_left(after) == 0 { { ..after, phase: "won" } } else { after }
}

## Opens the cursor square, or chords on an open number whose flags match.
dig : Model -> Model
dig = |m| {
    c = m.cursor
    status = state_at(m, c)
    if status == flagged {
        m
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
            if count == 0 or marked != count or List.is_empty(closed) {
                m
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
        m
    } else {
        next_status = if status == hidden { flagged } else if status == flagged { questioned } else { hidden }
        shown = List.set(m.shown, m.cursor, next_status) ?? m.shown
        { ..m, shown, turns: m.turns + 1, path: "${m.path}f" }
    }
}

steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.difficulty)
    h = height(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    room = if key == "w" { y > 0 } else if key == "s" { y < h - 1 } else if key == "a" { x > 0 } else { x < w - 1 }
    if !room {
        m
    } else {
        cursor = if key == "w" { m.cursor - w } else if key == "s" { m.cursor + w } else if key == "a" { m.cursor - 1 } else { m.cursor + 1 }
        { ..m, cursor, path: "${m.path}${key}" }
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(steer(m, key)) }
    else if key == "x" { capped(dig(m)) }
    else if key == "f" { capped(mark(m)) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

points : Model -> U64
points = |m| {
    bonus = if m.phase == "won" { 10 * mine_count(m.difficulty) } else { 0 }
    opened_safe(m) + bonus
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
    Str.join_with(List.map(indices(height(m.difficulty)), |y|
        Str.join_with(List.map(indices(w), |x| {
            c = y * w + x
            lead = if c == m.cursor { ">" } else { " " }
            "${lead}${symbol(m, c)}"
        }), "")), "\n")
}

notice : Model -> Str
notice = |m|
    if m.phase == "won" { "WIN! Every safe square is open." }
    else if m.phase == "lost" { "Boom! That was a mine. Reset to retry." }
    else if List.is_empty(m.field) { "X opens the first square, which is always clear." }
    else { "X opens a square, or the rest around a number whose flags match it." }

view : Model -> Str
view = |m| {
    safe_total = square_count(m) - mine_count(m.difficulty)
    status = "Mines left ${mines_left(m).to_str()}  Opened ${opened_safe(m).to_str()} of ${safe_total.to_str()}  Turn ${m.turns.to_str()}"
    hint = if m.path == "" { "WASD move  X open  F flag  V level before play" } else { "WASD move  X open  F flag" }
    "MINE SWEEP  ${level_name(m)}  ${points(m).to_str()} pts\n${status}\n${board(m)}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

## Counts only: no record shows where an unopened mine is.
records : Model -> Str
records = |m| {
    total = points(m).to_str()
    result = "{\"app_id\":\"minesweeper\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${total},\"outcome\":\"${m.phase}\",\"summary\":\"Mine Sweep ${m.phase} on ${level_name(m)}, ${total} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${total},\"p1\":${total},\"opened\":${opened_safe(m).to_str()},\"flags\":${flags(m).to_str()},\"mines_left\":${mines_left(m).to_str()},\"turns\":${m.turns.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore lays the same mines and replays every move.
snapshot : Model -> Str
snapshot = |m| "MS1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("MS1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replayed = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replayed) == text { replayed } else { init(0) }
        }
    }
}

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
    early_mines = List.take_first(List.keep_if(indices(256), |c| value_at(opening, c) == mine), 6)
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
expect play(init(0), "dddddddddddd").cursor == 143 and play(init(0), "wwwwwwwwwww").cursor == 8 and play(init(0), "dddddddddddd").path == "ddddddd"
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and List.len(harder.shown) == 480 and harder.cursor == 255 and play(harder, "fv").difficulty == 3 and play(init(0), "vvv") == init(0) and List.len(play(init(0), "vv").shown) == 81
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect restore(snapshot(play(init(5), "vx"))) == play(init(5), "vx") and restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("MS1104") == init(0) and restore("MS1002") == init(0) and restore("MS1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), "xf")), "\"mines_left\":40")
