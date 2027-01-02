# Ice Crown
import lib.RocText
import primitives.Cohort


Model : {
    board : List(U64), choices : List(U64), turns : List(U64),
    cursor : U64, seat : U64, humans : U64, difficulty : U64,
    seed : U64, outcome : Str,
    # Anti-farm counters: Hint/Auto assists, undos and mid-match
    # restarts lower the grade. They survive undo/reset (rehearsing
    # the same seed cannot launder them) and ride in I2 snapshots.
    assists : U64, undos : U64, restarts : U64,
    # Transient feedback line (hint, rejection, last slide). Not in
    # the snapshot: restoring a match drops it, by design.
    notice : Str,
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

axis : List(U64)
axis = [0, 1, 2, 3, 4, 5, 6]

seats : List(U64)
seats = [1, 2, 3, 4]

at : List(U64), U64 -> U64
at = |items, i| match List.get(items, i) {
    Ok(v) => v
    Err(_) => 0
}

mark : U64 -> Str
mark = |side|
    if side == 1 { "A" } else if side == 2 { "B" }
    else if side == 3 { "C" } else if side == 4 { "D" } else if side > 4 { "#" } else { "." }

init : U64 -> Model
init = |seed| {
    board: opening, choices: legal(opening, 1), turns: [],
    cursor: 0, seat: 1, humans: 1, difficulty: 2,
    seed: seed % 100, outcome: "in_progress", notice: "",
    assists: 0, undos: 0, restarts: 0,
}

# Counters cap at 99 so the two-digit snapshot fields stay canonical.
inc99 : U64 -> U64
inc99 = |n| if n < 99 { n + 1 } else { 99 }

say : Model, Str -> Model
say = |m, text| { ..m, notice: text }

# Directions run NW, N, NE, W, E, SW, S, SE. Adding 1 before the
# offset keeps the boundary arithmetic unsigned. 49 is off-board.
step : U64, U64 -> U64
step = |i, dir| {
    x = i % 7 + dir % 3
    y = i / 7 + dir / 3
    if x == 0 or x > 7 or y == 0 or y > 7 { 49 }
    else { (y - 1) * 7 + x - 1 }
}

opening : List(U64)
opening = [
    1,0,0,0,0,0,2,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,
    4,0,0,0,0,0,3,
]

directions : List(U64)
directions = [0, 1, 2, 3, 5, 6, 7, 8]

source : U64 -> U64
source = |move| move / 9

clear : List(U64), U64 -> Bool
clear = |board, i| i < 49 and at(board, i) == 0

legal : List(U64), U64 -> List(U64)
legal = |board, side| {
    positions = List.map_with_index(board, |_stone, i| i)
    origin = List.fold(positions, 49, |acc, i| if at(board, i) == side { i } else { acc })
    if origin == 49 { [] }
    else {
        available = List.keep_if(directions, |dir| clear(board, step(origin, dir)))
        List.map(available, |dir| origin * 9 + dir)
    }
}

# A straight slide continues until the first obstacle. Every
# vacated square keeps its owner for the distance scoreboard.
stop : List(U64), U64, U64 -> U64
stop = |board, i, dir| {
    next = step(i, dir)
    if clear(board, next) { stop(board, next, dir) } else { i }
}

destination : List(U64), U64 -> U64
destination = |board, move| stop(board, source(move), move % 9)

skate : List(U64), U64, U64, U64 -> List(U64)
skate = |board, side, i, dir| {
    next = step(i, dir)
    more = clear(board, next)
    value = if more { side + 4 } else { side }
    changed = match List.set(board, i, value) {
        Ok(cells) => cells
        Err(_) => board
    }
    if more { skate(changed, side, next, dir) } else { changed }
}

apply_move : List(U64), U64, U64 -> List(U64)
apply_move = |board, side, move| skate(board, side, source(move), move % 9)

distance : List(U64), U64 -> U64
distance = |board, side| List.len(List.keep_if(board, |v| v == side + 4))

score : Model, U64 -> U64
score = |m, side| {
    prize = if m.outcome == "p${side.to_str()}" { 50 } else { 0 }
    distance(m.board, side) + prize
}

# Grade for skater A: 100 + (A score - best rival score), minus
# 8 per assist, 5 per undo, 10 per restart. A clean crown win is
# S/A; leaning on Auto/Hint, undoing or rehearsing the seed drops
# it, and a heavy loss is F. Offset keeps the arithmetic unsigned:
# rival score tops out at 95 (45 trail tiles + 50 crown).
grade_points : Model -> U64
grade_points = |m| {
    rival = List.fold(seats, 0, |best, side|
        if side == 1 or score(m, side) <= best { best } else { score(m, side) })
    value = 100 + score(m, 1) - rival
    penalty = m.assists * 8 + m.undos * 5 + m.restarts * 10
    if penalty >= value { 0 } else { value - penalty }
}

grade : Model -> Str
grade = |m| {
    points = grade_points(m)
    if points >= 140 { "S" } else if points >= 125 { "A" }
    else if points >= 110 { "B" } else if points >= 95 { "C" }
    else if points >= 80 { "D" } else if points >= 60 { "E" } else { "F" }
}

# A trapped skater never recovers, because vacated ice is gone.
# If everyone else is trapped, the last skater to move wins.
seek : Model, U64, U64 -> Model
seek = |m, side, left|
    if left == 0 {
        { ..m, outcome: "p${m.seat.to_str()}" }
    } else {
        choices = legal(m.board, side)
        if List.len(choices) > 0 { { ..m, seat: side, choices: choices } }
        else { seek(m, side % 4 + 1, left - 1) }
    }

finish_turn : Model, U64 -> Model
finish_turn = |m, _move| seek(m, m.seat % 4 + 1, 3)

# Prefer future exits. Hard also values shutting rivals in
# and recognizes the winning slide even if it leaves no exits.
rate : List(U64), U64, U64, U64 -> U64
rate = |board, side, move, level| {
    next = apply_move(board, side, move)
    exits = List.len(legal(next, side))
    gain = distance(next, side) - distance(board, side)
    if level == 2 { exits * 8 + gain }
    else {
        replies = List.fold(seats, 0, |n, other|
            if other == side { n } else { n + List.len(legal(next, other)) })
        if replies == 0 { 500 + gain }
        else if exits == 0 { gain }
        else { 48 + exits * 10 + gain - replies * 2 }
    }
}

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

# Store the index in a stable legal-move list. Replaying cannot move
# through a fallen square, leap a skater or bypass a forced pass.
commit : Model, U64 -> Model
commit = |m, i|
    if !playing(m) or i >= List.len(m.choices) {
        m
    } else {
        move = at(m.choices, i)
        board = apply_move(m.board, m.seat, move)
        turns = List.append(m.turns, i)
        landed = { ..m, board: board, cursor: 0, turns: turns, choices: [], notice: "" }
        finish_turn(landed, move)
    }

# Rotate the starting candidate to break ties reproducibly. Easy
# takes that candidate outright. Other levels score every legal move.
auto_play : Model -> Model
auto_play = |m| {
    count = List.len(m.choices)
    start = (m.seed + List.len(m.turns) * 13 + m.seat * 7) % count
    if m.difficulty == 1 {
        commit(m, start)
    } else {
        order = List.map_with_index(m.choices, |_move, i| (start + i) % count)
        best = List.fold(order, { index: start, rating: 0 }, |acc, i| {
            value = rate(m.board, m.seat, at(m.choices, i), m.difficulty)
            if value > acc.rating { { index: i, rating: value } } else { acc }
        })
        commit(m, best.index)
    }
}

## Fast-forward every CPU seat until a human is to play or the match ends,
## so solo play is one press per round instead of one per CPU skater.
cpu_round : Model, U64 -> Model
cpu_round = |m, left|
    if left == 0 or !cpu(m) { m } else { cpu_round(auto_play(m), left - 1) }

## Replay only the first `keep` committed turns (counters rebuilt at
## zero here; undo carries the real counters over the rewind).
replay : Model, U64 -> Model
replay = |m, keep| {
    start = { ..init(m.seed), humans: m.humans, difficulty: m.difficulty }
    List.fold(List.sublist(m.turns, { start: 0, len: keep }), start, commit)
}

## Undo rewinds to the last human decision, not one turn: dropping a
## single CPU turn in solo play just replays it identically (the CPU
## tie-break is seeded), so a one-turn undo could never change anything.
undo : Model -> Model
undo = |m|
    if List.len(m.turns) == 0 {
        say(m, "ERROR: nothing to undo yet — no slide has been played.")
    } else {
        # Replay rebuilds counters at zero; carry them over (plus
        # this undo) so undoing cannot erase assists or restarts.
        rewound = rewind(m, List.len(m.turns) - 1)
        { ..rewound, assists: m.assists, restarts: m.restarts, undos: inc99(m.undos) }
    }

rewind : Model, U64 -> Model
rewind = |m, keep| {
    candidate = replay(m, keep)
    if keep == 0 or (playing(candidate) and !cpu(candidate)) {
        say(candidate, "Undone — ${mark(candidate.seat)} to play again.")
    } else {
        rewind(m, keep - 1)
    }
}

dir_name : U64 -> Str
dir_name = |move|
    match move % 9 {
        0 => "NW"
        1 => "N"
        2 => "NE"
        3 => "W"
        5 => "E"
        6 => "SW"
        7 => "S"
        _ => "SE"
    }

# Commands arrive from buttons, a text box and a terminal alike, so
# fold case, brackets and spaces away: "[PLAY]", "Play" and "play"
# are the same command. Unknown input is answered, never silent.
normalize : Str -> Str
normalize = |key| {
    bytes = List.keep_if(Str.to_utf8(key), |b| b != 32 and b != 9 and b != 91 and b != 93)
    lowered = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(text) => text
        Err(_) => ""
    }
}

# Fresh match keeping the table setup.
fresh_match : Model, U64, U64 -> Model
fresh_match = |m, seed, level| { ..init(seed), humans: m.humans, difficulty: level }

# Reset replays the same seed, but a mid-match or post-finish reset
# is a restart: it counts against the grade and keeps the assist /
# undo counters, so rehearsing a seed cannot farm a clean grade.
# Resetting before the first slide (table setup) is free.
reset_match : Model -> Model
reset_match = |m| {
    base = fresh_match(m, m.seed, m.difficulty)
    if List.len(m.turns) == 0 {
        # Free, but counters are preserved: a second reset at the
        # opening must not launder a restart/assist already charged.
        { ..base, assists: m.assists, undos: m.undos, restarts: m.restarts }
    } else {
        restarted = { ..base, assists: m.assists, undos: m.undos, restarts: inc99(m.restarts) }
        say(restarted, "NOTICE: restart ${restarted.restarts.to_str()} — same seed replayed, grade penalty applied, assist/undo counters kept.")
    }
}

# Next (after a finish) advances the seed. A human win steps the
# CPU level up toward Hard; a CPU win eases it down toward Easy,
# so a beaten table gets a winnable rematch instead of a harder one.
# Counters reset: the new seed is a new match, not a rehearsal.
next_match : Model -> Model
next_match = |m| {
    human_won = List.any(seats, |side| side <= m.humans and m.outcome == "p${side.to_str()}")
    level = if human_won {
        if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
    } else if m.difficulty > 1 { m.difficulty - 1 } else { 1 }
    base = fresh_match(m, m.seed + 1, level)
    say(base, "NOTICE: rematch on seed ${base.seed.to_str()} — level ${level.to_str()} (${if human_won { "stepped up after a human win" } else { "eased after a CPU win" }}), counters reset.")
}

# Exits the mover keeps and replies rivals keep after a slide; the
# preview, the DANGER line and the hint all read the same numbers.
exits_after : Model, U64 -> U64
exits_after = |m, move| List.len(legal(apply_move(m.board, m.seat, move), m.seat))

replies_after : Model, U64 -> U64
replies_after = |m, move| {
    next_board = apply_move(m.board, m.seat, move)
    List.fold(seats, 0, |n, other|
        if other == m.seat { n } else { n + List.len(legal(next_board, other)) })
}

gain_of : Model, U64 -> U64
gain_of = |m, move| distance(apply_move(m.board, m.seat, move), m.seat) - distance(m.board, m.seat)

# Play choice `i` for the human and narrate it.
play_index : Model, U64 -> Model
play_index = |m, i| {
    move = at(m.choices, i)
    gain = gain_of(m, move)
    after = commit(m, i)
    slid = "${mark(m.seat)} slid ${dir_name(move)} (+${gain.to_str()} tiles)."
    if !playing(after) {
        say(after, "${slid} ${mark(m.seat)} takes the crown!")
    } else if cpu(after) {
        say(after, "${slid} CPU ${mark(after.seat)} to play — press cpu.")
    } else {
        say(after, "${slid} ${mark(after.seat)} to play.")
    }
}

# Strongest slide by the Hard rating, whatever the table level is.
best_index : Model -> U64
best_index = |m| {
    best = List.fold(
        List.map_with_index(m.choices, |_move, i| i),
        { index: 0, rating: 0 },
        |acc, i| {
            value = rate(m.board, m.seat, at(m.choices, i), 3)
            if value > acc.rating { { index: i, rating: value } } else { acc }
        },
    )
    best.index
}

# Hint is an oracle, so it is not free: each press is an assist
# (-8 grade points), however often it is pressed.
hint : Model -> Model
hint = |m| {
    i = best_index(m)
    move = at(m.choices, i)
    picked = { ..m, cursor: i, assists: inc99(m.assists) }
    if replies_after(m, move) == 0 {
        say(picked, "Hint: ${dir_name(move)} traps every rival — the crown slide. Play it! (assist ${picked.assists.to_str()}, -8 grade)")
    } else if exits_after(m, move) == 0 {
        say(picked, "Hint: ${dir_name(move)} (+${gain_of(m, move).to_str()} tiles) is the best of a bad lot — it leaves you trapped. (assist ${picked.assists.to_str()}, -8 grade)")
    } else {
        say(picked, "Hint: ${dir_name(move)} (+${gain_of(m, move).to_str()} tiles, ${exits_after(m, move).to_str()} exits after). Press play. (assist ${picked.assists.to_str()}, -8 grade)")
    }
}

# Auto plays the Hard-rated slide for you: same assist charge.
auto_move : Model -> Model
auto_move = |m| {
    assisted = { ..m, assists: inc99(m.assists) }
    after = play_index(assisted, best_index(m))
    say(after, "${after.notice} (auto assist ${assisted.assists.to_str()}, -8 grade)")
}

# Narrate a CPU round instead of silently changing the board.
cpu_notice : Model, Model -> Model
cpu_notice = |before, after| {
    slid = List.len(after.turns) - List.len(before.turns)
    if playing(after) {
        say(after, "NOTICE: CPU slid ${slid.to_str()} time(s); ${mark(after.seat)} to play.")
    } else {
        say(after, "NOTICE: CPU slid ${slid.to_str()} time(s); ${status(after)}.")
    }
}

# A compass word slides that way at once; a blocked direction is
# answered with the directions that are actually open.
slide_toward : Model, Str -> Model
slide_toward = |m, dir| {
    found = List.fold(
        List.map_with_index(m.choices, |_move, i| i),
        99,
        |acc, i| if dir_name(at(m.choices, i)) == dir { i } else { acc },
    )
    if found < List.len(m.choices) {
        play_index(m, found)
    } else {
        open = List.fold(m.choices, "", |s, move| "${s} ${dir_name(move)}")
        say(m, "ERROR: no ${dir} slide — the ice that way is gone or blocked. Open:${open}.")
    }
}

# Lowercase compass token exactly as declared in the Buttons row.
dir_cmd : U64 -> Str
dir_cmd = |move|
    match move % 9 {
        0 => "nw"
        1 => "n"
        2 => "ne"
        3 => "w"
        5 => "e"
        6 => "sw"
        7 => "s"
        _ => "se"
    }

compass : Str -> Str
compass = |k|
    if k == "nw" or k == "northwest" or k == "north-west" { "NW" }
    else if k == "n" or k == "north" { "N" }
    else if k == "ne" or k == "northeast" or k == "north-east" { "NE" }
    else if k == "w" or k == "west" { "W" }
    else if k == "e" or k == "east" { "E" }
    else if k == "sw" or k == "southwest" or k == "south-west" { "SW" }
    else if k == "s" or k == "south" { "S" }
    else if k == "se" or k == "southeast" or k == "south-east" { "SE" }
    else { "" }

update : Model, U64, Str -> Model
update = |m, pid, key| {
    k = normalize(key)
    if pid == 0 { m }
    else if k == "reset" or k == "restart" { reset_match(m) }
    else if k == "z" or k == "undo" or k == "back" { undo(m) }
    else if !playing(m) {
        if k == "next" or k == "rematch" { next_match(m) }
        else { say(m, "ERROR: match over — next for a rematch, reset to replay it, undo to take back the finish.") }
    }
    else if k == "next" { say(m, "ERROR: next opens after the finish. reset restarts this match now (counts as a restart).") }
    else if k == "u" or k == "humans" or k == "players" {
        if List.len(m.turns) == 0 { { ..m, humans: m.humans % 4 + 1, notice: "" } }
        else { say(m, "ERROR: humans are locked once the first slide is played — reset to change the table.") }
    }
    else if k == "v" or k == "level" or k == "difficulty" {
        if List.len(m.turns) == 0 { { ..m, difficulty: m.difficulty % 3 + 1, notice: "" } }
        else { say(m, "ERROR: level is locked once the first slide is played — reset, or finish and take next.") }
    }
    else if cpu(m) {
        if k == "c" or k == "f" or k == "cpu" or k == "continue" or k == "enter" or k == "space" or k == "play" {
            cpu_notice(m, cpu_round(m, 45))
        } else {
            say(m, "ERROR: CPU ${mark(m.seat)} is to play — press cpu to run the CPU seats.")
        }
    }
    else if k == "c" or k == "f" or k == "cpu" { say(m, "ERROR: no CPU turn pending — ${mark(m.seat)} (human) is to play.") }
    else if k == "h" or k == "hint" or k == "help" or k == "?" { hint(m) }
    else if k == "b" or k == "auto" { auto_move(m) }
    else if k == "x" or k == "play" or k == "slide" or k == "go" or k == "enter" or k == "space" {
        play_index(m, m.cursor)
    }
    else if k == "a" or k == "left" or k == "prev" {
        if List.len(m.choices) <= 1 {
            say(m, "ERROR: only one slide is open — it is forced; press play.")
        } else {
            { ..m, cursor: (m.cursor + List.len(m.choices) - 1) % List.len(m.choices), notice: "" }
        }
    }
    else if k == "d" or k == "right" {
        if List.len(m.choices) <= 1 {
            say(m, "ERROR: only one slide is open — it is forced; press play.")
        } else {
            { ..m, cursor: (m.cursor + 1) % List.len(m.choices), notice: "" }
        }
    }
    else if compass(k) != "" { slide_toward(m, compass(k)) }
    else { say(m, "ERROR: unknown command — nothing changed. Use a command from the Buttons row (aliases: a/d/x/h/b/z, compass words).") }
}

status : Model -> Str
status = |m|
    if cpu(m) { "CPU ${mark(m.seat)} to play" }
    else if playing(m) { "${mark(m.seat)} to play" }
    else if m.outcome == "draw" { "Draw" }
    else if m.outcome == "p1" { "A wins" }
    else if m.outcome == "p2" { "B wins" }
    else if m.outcome == "p3" { "C wins" }
    else { "D wins" }

view : Model -> Str
view = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = "${m.humans.to_str()} human + ${(4 - m.humans).to_str()} CPU  ${level}"
    move = at(m.choices, m.cursor)
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 7 + col
            symbol = mark(at(m.board, i))
            if playing(m) and !cpu(m) and destination(m.board, move) == i { "${s}[${symbol}]" }
            else if playing(m) and !cpu(m) and source(move) == i { "${s}(${symbol})" }
            else { "${s} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    scores = List.fold(seats, "", |s, side| "${s}${mark(side)} ${score(m, side).to_str()}  ")
    # Preview the selected slide honestly: what it scores, whether it
    # strands the mover, and whether it ends the match on the spot.
    preview = if !playing(m) or cpu(m) { "" }
        else if replies_after(m, move) == 0 {
            "\nCROWN SLIDE: ${dir_name(move)} traps every rival — play it and win (+50)."
        } else if exits_after(m, move) == 0 {
            "\nDANGER: ${dir_name(move)} (+${gain_of(m, move).to_str()} tiles) leaves ${mark(m.seat)} trapped — rivals skate on without you."
        } else {
            "\nSelected ${dir_name(move)}: +${gain_of(m, move).to_str()} tiles, ${exits_after(m, move).to_str()} exits after${if List.len(m.choices) == 1 { " — FORCED, the only slide left" } else { "" }}."
        }
    trapped = List.fold(seats, "", |s, side|
        if playing(m) and side != m.seat and List.len(legal(m.board, side)) == 0 {
            "${s} ${mark(side)}"
        } else { s })
    trapped_line = if trapped == "" { "" } else { "\nTrapped for good (skipped):${trapped}" }
    compass_row = List.fold(m.choices, "", |acc, choice| "${acc} ${dir_cmd(choice)}")
    choose = if List.len(m.choices) > 1 { "left right " } else { "" }
    buttons = if !playing(m) { "Buttons: next undo reset" }
        else if cpu(m) { "Buttons: cpu undo reset" }
        else if List.len(m.turns) == 0 { "Buttons: ${choose}play hint auto humans level reset${compass_row}" }
        else { "Buttons: ${choose}play hint auto undo reset${compass_row}" }
    help = if !playing(m) { "next: new seed, level up after a human win, eased after a CPU win. reset: same seed, restart penalty." }
        else if cpu(m) { "cpu runs every CPU seat. undo rewinds to your last decision (-5 grade)." }
        else { "left/right (a/d) choose, play (x) slides, hint (h) / auto (b) cost grade, compass token slides, undo (z)." }
    notice_line = if m.notice == "" { "" } else { "\n${m.notice}" }
    grade_line = "Grade: ${grade(m)} ${if playing(m) { "projected" } else { "final" }} (assists ${m.assists.to_str()}, undos ${m.undos.to_str()}, restarts ${m.restarts.to_str()} lower it)"
    "ICE CROWN   ${status(m)}\n${setup}  seed ${m.seed.to_str()}${grid}\nScore: ${scores}\n${grade_line}\nGOAL: be the last skater who can slide (+50 crown); every tile crossed scores.\nDANGER: crossed ice collapses for good — a trapped skater is skipped forever.${trapped_line}${preview}${notice_line}\n${buttons}\n${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, side| "${s}\"p${side.to_str()}\":${score(m, side).to_str()},")
    summary = "Ice Crown / ${status(m)} / ${List.len(m.turns).to_str()} moves"
    result = "{\"app_id\":\"ice-crown\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score(m, 1).to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    "{${points}\"score\":${score(m, 1).to_str()},\"grade\":\"${grade(m)}\",\"assists\":${m.assists.to_str()},\"undos\":${m.undos.to_str()},\"restarts\":${m.restarts.to_str()},\"turns\":${List.len(m.turns).to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

# I2 adds the anti-farm counters after the cursor; legacy I1
# snapshots (no counters) still restore with counters at zero.
snapshot : Model -> Str
snapshot = |m| {
    header = "I2${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.humans, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.restarts, 2)}${RocText.zero_pad(m.undos, 2)}${RocText.zero_pad(m.assists, 2)}"
    List.fold(m.turns, header, |s, n| "${s}${RocText.zero_pad(n, 2)}")
}

number : List(U8), U64 -> U64
number = |bytes, i| match Str.from_utf8(List.sublist(bytes, { start: i, len: 2 })) {
    Err(_) => 99
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 99
    }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    legacy = Str.starts_with(text, "I1")
    current = Str.starts_with(text, "I2")
    header = if legacy { 10 } else { 16 }
    # Bounds: at most 45 slides exist (45 empty tiles), so a longer
    # snapshot is forged by construction, whatever it contains.
    if (!legacy and !current) or size < header or size > header + 90 or size % 2 != 0 {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        cursor = number(bytes, 8)
        fresh = init(number(bytes, 2))
        start = {
            ..fresh, humans: humans, difficulty: difficulty,
            restarts: if current { number(bytes, 10) } else { 0 },
            undos: if current { number(bytes, 12) } else { 0 },
            assists: if current { number(bytes, 14) } else { 0 },
        }
        actions = List.map_with_index(List.repeat("", (size - header) / 2), |_slot, i| number(bytes, header + i * 2))
        played = List.fold(actions, start, commit)
        candidate = { ..played, cursor: cursor }
        invalid = if cpu(played) or !playing(played) { cursor != 0 } else { cursor >= List.len(played.choices) }
        # Canonical check: for I2 the re-snapshot must match byte for
        # byte (catches non-digits, illegal turn indices, forged
        # counters). Legacy I1 re-snapshots as I2, so rebuild its
        # I1 text from the replayed candidate and compare that.
        legacy_text = List.fold(candidate.turns,
            "I1${RocText.zero_pad(candidate.seed, 2)}${RocText.zero_pad(humans, 2)}${RocText.zero_pad(difficulty, 2)}${RocText.zero_pad(cursor, 2)}",
            |acc, n| "${acc}${RocText.zero_pad(n, 2)}")
        canonical = if current { snapshot(candidate) == text } else { legacy_text == text }
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or invalid or !canonical {
            init(0)
        } else {
            candidate
        }
    }
}

# A starts in the northwest. East stops before B, southeast
# before C. Every square traversed scores once.
expect {
    m = init(0)
    after = commit(m, 0)
    diagonal = commit(m, 2)
    m.choices == [5, 7, 8] and destination(opening, 5) == 5
    and destination(opening, 8) == 40 and !clear(opening, 49)
    and at(after.board, 5) == 1 and at(after.board, 6) == 2 and after.seat == 2
    and score(after, 1) == 5 and score(diagonal, 1) == 5
    and mark(at(diagonal.board, 32)) == "#" and at(diagonal.board, 40) == 1
    and List.len(legal(after.board, 2)) == 2 and source(at(after.choices, 0)) == 6
}

# Closing the only open square ends the match even though A
# is also trapped. Opening a second exit lets C play before A.
expect {
    m = init(0)
    trap = List.map_with_index(opening, |v, i| if v == 0 and i != 1 { 5 } else { v })
    trapped = { ..m, board: trap, choices: legal(trap, 1) }
    won = commit(trapped, 0)
    other = List.map_with_index(trap, |v, i| if i == 47 { 0 } else { v })
    passed = commit({ ..trapped, board: other }, 0)
    won.outcome == "p1" and score(won, 1) == 95 and rate(trap, 1, 5, 3) == 501
    and passed.seat == 3 and List.len(passed.choices) == 1
    and commit(passed, 0).outcome == "p3"
}

# For every opening direction, conservation of the 49 cells
# leaves four skaters and exactly one trail tile per scored step.
expect {
    List.all(seats, |side| {
        moves = legal(opening, side)
        List.len(moves) == 3 and List.all(moves, |move| {
            after = apply_move(opening, side, move)
            List.len(List.keep_if(after, |v| v == 0)) == 40
            and List.all(seats, |other| List.len(List.keep_if(after, |v| v == other)) == 1)
            and distance(after, side) == 5 and at(after, destination(opening, move)) == side
        })
    })
}

# Model oracle: the cursor stays in the legal list. A CPU and a human
# cannot act for one another. Finished boards freeze until reset.
expect {
    start = init(102)
    prev = update(start, 1, "a")
    a = update(start, 1, "x")
    b = update(a, 1, "c")
    prev.cursor + 1 == List.len(start.choices) and update(prev, 1, "d") == start
    and restore(snapshot(prev)) == prev
    and update(start, 1, "c").turns == start.turns and update(start, 1, "c").notice != ""
    and update(start, 0, "x") == start
    and update(start, 1, "?").turns == start.turns and Str.contains(update(start, 1, "?").notice, "Hint:")
    and update(a, 1, "x").turns == a.turns and update(a, 1, "x").notice != ""
    and update(a, 1, "u").humans == a.humans and update(a, 1, "u").notice != ""
    and update(a, 1, "v").difficulty == a.difficulty and update(a, 1, "v").notice != ""
    and cpu(a) and Str.contains(records(a), "\"cpu\":true") and List.len(b.turns) == 4 and !cpu(b)
    and restore(snapshot(b)) == { ..b, notice: "" } and commit(start, 99) == start
    and layout(start, 320, 240) == view(start) and wants(start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
}

expect {
    m = init(0)
    four = update(update(update(m, 1, "u"), 1, "u"), 1, "u")
    hard = update(four, 1, "v")
    easy = update(hard, 1, "v")
    four.humans == 4 and hard.difficulty == 3 and easy.difficulty == 1
    and update(four, 1, "u") == m and update(easy, 1, "v") == four
    and !cpu(update(four, 1, "x")) and restore(snapshot(hard)) == hard
    and List.len(update(easy, 1, "b").turns) == 1
}

expect {
    base = init(0)
    fresh = init(1)
    restore("junk") == base and restore("I101040299") == base
    and restore("I101010400") == base and restore("I101050200") == base
    and restore("I101000200") == base and restore("I101010000") == base
    and restore("XX01010200") == base and restore("${snapshot(fresh)}99") == base
    and restore("${snapshot(fresh)}0") == base and restore(snapshot(fresh)) == fresh
}

expect {
    start = init(6)
    last = List.fold(List.repeat("", 45), start, |m, _| update(m, 1, if cpu(m) { "c" } else { "b" }))
    !playing(last) and !cpu(last)
    and restore(snapshot(last)).turns == last.turns and restore(snapshot(last)).outcome == last.outcome
    and restore("${snapshot(last)}00") == init(0)
    and update(last, 1, "x").turns == last.turns and update(last, 1, "x").notice != ""
    and update(last, 1, "reset").seed == start.seed and update(last, 1, "reset").turns == []
    and update(last, 1, "reset").restarts == 1
    and Str.contains(view(last), "Buttons: next undo reset")
    and Str.contains(records(last), last.outcome)
}

# CPU fast-forward + undo + arrow/enter controls (lane RG oracle).
expect {
    start = init(0)
    mine = update(start, 1, "enter")
    round_done = update(mine, 1, "f")
    List.len(mine.turns) == 1 and cpu(mine)
        and (List.len(round_done.turns) == 4 or !playing(round_done))
        and !cpu(round_done)
        # Undo rewinds the whole CPU round to the human decision;
        # dropping one CPU turn would replay it identically.
        and update(round_done, 1, "z").turns == []
        and update(round_done, 1, "z").seat == 1
        and restore(snapshot(round_done)) == { ..round_done, notice: "" }
        and update(start, 1, "right").cursor == 1
        and Str.contains(view(start), "Buttons: left right play hint auto humans level reset e s se")
}

# Declared button labels, capitals, brackets and compass words all
# drive the same commands; unknown input is answered, not silent.
expect {
    start = init(0)
    played = update(start, 1, "[PLAY]")
    hinted = update(start, 1, "Hint")
    east = update(start, 1, "East")
    blocked = update(start, 1, "west")
    List.len(played.turns) == 1 and played.seat == 2
    and update(start, 1, "Right").cursor == 1
    and Str.contains(hinted.notice, "Hint:") and hinted.cursor < List.len(start.choices)
    and List.len(east.turns) == 1 and at(east.board, 5) == 1
    and blocked.turns == [] and Str.contains(blocked.notice, "ERROR: no W slide")
    and update(start, 1, "Humans").humans == 2
    and update(start, 1, "LEVEL").difficulty == 3
    and update(start, 1, "bogus").turns == []
    and Str.contains(update(start, 1, "bogus").notice, "ERROR: unknown command")
    and update(east, 1, "UNDO").turns == []
    and Str.contains(view(start), "GOAL: be the last skater") and Str.contains(view(start), "DANGER:")
    and Str.contains(view(start), "Selected E:")
}

# Win and lose to completion through the declared buttons, then
# Next escalates (seed +1, level up) and Reset keeps the table setup.
# The filler must be inert blocked ice (9), not 5: 5 is A's trail
# value (side + 4), so filling with it would credit A 44 trail
# tiles and the loss below would grade D (100 + 44 - 51 = 93)
# instead of F (100 + 1 - 51 = 50); the win grades S either way
# (100 + 51 - 0 = 151 with the inert filler).
expect {
    m = init(0)
    trap = List.map_with_index(opening, |v, i| if v == 0 and i != 1 { 9 } else { v })
    trapped = { ..m, board: trap, choices: legal(trap, 1) }
    won = update(trapped, 1, "Play")
    other = List.map_with_index(trap, |v, i| if i == 47 { 0 } else { v })
    passed = commit({ ..trapped, board: other }, 0)
    lost = update(passed, 1, "CPU")
    rematch = update(lost, 1, "Next")
    won.outcome == "p1" and Str.contains(view(won), "A wins")
    and update(won, 1, "next").difficulty == 3
    and Str.contains(update(won, 1, "next").notice, "stepped up after a human win")
    and Str.contains(view(trapped), "CROWN SLIDE")
    and Str.contains(view({ ..trapped, board: other }), "DANGER:")
    and lost.outcome == "p3" and Str.contains(view(lost), "C wins")
    # A CPU win eases the rematch (Normal -> Easy) instead of
    # stepping up; counters reset on the new seed.
    and rematch.turns == [] and rematch.seed == 1 and rematch.difficulty == 1
    and rematch.humans == 1 and playing(rematch) and rematch.restarts == 0
    and Str.contains(rematch.notice, "eased after a CPU win")
    and restore(snapshot(rematch)) == { ..rematch, notice: "" }
    and grade(won) == "S" and grade(lost) == "F"
    and update(lost, 1, "Reset").difficulty == 2 and update(lost, 1, "Reset").restarts == 1
    and update(lost, 1, "Undo").turns == [] and update(lost, 1, "Undo").undos == 1
}

# A whole match driven only by button labels reaches a finish, and
# Reset preserves a changed table instead of reverting to defaults.
expect {
    start = init(6)
    last = List.fold(List.repeat("", 45), start, |m, _|
        if !playing(m) { m } else if cpu(m) { update(m, 1, "CPU") } else { update(m, 1, "Play") })
    table = update(update(update(init(0), 1, "Humans"), 1, "Humans"), 1, "Humans")
    hard_table = update(table, 1, "Level")
    restarted = update(update(hard_table, 1, "Play"), 1, "Reset")
    !playing(last) and last.outcome != "in_progress"
    and Str.contains(view(last), "Buttons: next undo reset")
    and hard_table.humans == 4 and hard_table.difficulty == 3
    and restarted.turns == [] and restarted.humans == 4 and restarted.difficulty == 3
    and restarted.restarts == 1
}

# Every token in the declared Buttons row works verbatim, and junk
# (unknown, empty, out-of-phase) is a loud ERROR with zero state
# change beyond the notice line.
expect {
    start = init(0)
    junk = update(start, 1, "bogus!!")
    early = update(start, 1, "next")
    List.len(update(start, 1, "play").turns) == 1
    and update(start, 1, "left").cursor == 2 and update(start, 1, "right").cursor == 1
    and update(start, 1, "hint").assists == 1 and List.len(update(start, 1, "auto").turns) == 1
    and update(start, 1, "humans").humans == 2 and update(start, 1, "level").difficulty == 3
    and update(start, 1, "reset") == start
    and at(update(start, 1, "e").board, 5) == 1
    and at(update(start, 1, "s").board, 35) == 1
    and at(update(start, 1, "se").board, 40) == 1
    and junk.board == start.board and junk.turns == start.turns and junk.cursor == start.cursor
    and junk.assists == 0 and junk.undos == 0 and junk.restarts == 0
    and Str.starts_with(junk.notice, "ERROR:")
    and Str.starts_with(update(start, 1, "").notice, "ERROR:")
    and Str.starts_with(update(start, 1, "undo").notice, "ERROR:")
    and Str.starts_with(update(start, 1, "cpu").notice, "ERROR:")
    and early.turns == [] and Str.starts_with(early.notice, "ERROR:")
    and Str.contains(view(start), "Score: A 0") and Str.contains(view(start), "Grade: C projected")
}

# Assists/undos/restarts cannot be laundered by undo, reset or a
# snapshot round-trip; legacy I1 snapshots still restore, forged
# I2 counters and oversize snapshots do not.
expect {
    start = init(0)
    hinted = update(update(start, 1, "hint"), 1, "hint")
    autoed = update(start, 1, "auto")
    undone = update(autoed, 1, "undo")
    played = update(start, 1, "play")
    reset = update(played, 1, "reset")
    reset_again = update(update(reset, 1, "play"), 1, "reset")
    oversize = List.fold(List.repeat("", 46), snapshot(start), |acc, _| "${acc}00")
    hinted.assists == 2 and grade_points(start) == 100 and grade_points(hinted) == 84
    and grade(update(start, 1, "hint")) == "D"
    and undone.turns == [] and undone.assists == 1 and undone.undos == 1
    and update(undone, 1, "hint").assists == 2
    and reset.turns == [] and reset.seed == start.seed and reset.restarts == 1
    and update(reset, 1, "reset").restarts == 1 and reset_again.restarts == 2
    and restore(snapshot(reset_again)) == { ..reset_again, notice: "" }
    and restore("I100010200") == start
    and restore("I10001020000") == commit(start, 0)
    and restore("I1ab010200") == start
    and restore("I200010200ab0000") == start
    and restore(oversize) == start
    and Str.contains(records(hinted), "\"assists\":2")
}

# A full match to completion: grade is final S-F, junk after the
# finish changes nothing, next escalates a human win and eases a
# CPU win, a forced slide rejects left/right loudly, and the CPU
# turn view leaks no preview bracket for the CPU's first choice.
expect {
    start = init(6)
    last = List.fold(List.repeat("", 45), start, |m, _| update(m, 1, if cpu(m) { "cpu" } else { "auto" }))
    rematch = update(last, 1, "next")
    trap = List.map_with_index(opening, |v, i| if v == 0 and i != 1 { 5 } else { v })
    forced = { ..init(0), board: trap, choices: legal(trap, 1) }
    cpu_turn = update(init(0), 1, "play")
    !playing(last) and List.contains(["S", "A", "B", "C", "D", "E", "F"], grade(last))
    and Str.contains(view(last), "Grade: ${grade(last)} final")
    and rematch.difficulty == (if last.outcome == "p1" { 3 } else { 1 })
    and update(last, 1, "play").turns == last.turns
    and Str.starts_with(update(last, 1, "play").notice, "ERROR:")
    and Str.starts_with(update(forced, 1, "left").notice, "ERROR:")
    and update(forced, 1, "left").cursor == forced.cursor
    and Str.contains(view(forced), "Buttons: play hint auto humans level reset e")
    and cpu(cpu_turn) and !Str.contains(view(cpu_turn), "[")
    and Str.contains(view(cpu_turn), "Buttons: cpu undo reset")
}

# Oracle (R4.16): records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_norm = init(1)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
