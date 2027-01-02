import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# Two public racks each show one pane. Drawing from a rack flips ONLY
# that rack's next shape. The fruit is visible through every layer.
Totals : { amber : U64, blue : U64 }
Model : {
    local_only : Bool,
    board : List(Str),
    moves : List(U64),
    cursor : U64,
    x_slant : Bool,
    z_slant : Bool,
    score : Totals,
    first : U64,
    second : U64,
    notice : Str,
    round : U64,
    hints : U64,
    seed : U64,
    retries : U64,
    conceded : Str,
    refused_caps : List(Str),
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

fruit : List(U64)
fruit = [
    1, 2, 3, 2, 1,
    2, 4, 1, 4, 2,
    3, 1, 5, 1, 3,
    2, 4, 1, 4, 2,
    1, 2, 3, 2, 1,
]

zero : Totals
zero = { amber: 0, blue: 0 }

hint_notice : Str
hint_notice = "Hint used: cursor is on the best pane start"

# The seed picks one of 25 fruit layouts (0 is the canonical board
# in the README); it is not ignored, so a memorised opening line
# only works on the layout it was memorised for.
init : U64 -> Model
init = |seed| {
    local_only: seed == 18446744073709551615,
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    x_slant: Bool.False,
    z_slant: Bool.False,
    score: zero,
    first: 0,
    second: 0,
    notice: "",
    round: 1,
    hints: 0,
    seed: if seed == 18446744073709551615 { 0 } else { seed % 25 },
    retries: 0,
    conceded: "",
    refused_caps: [],
    difficulty: "normal",
}

# A fresh board for a round, keeping the seats and layout in `m`.
# Even rounds start both racks slanted, so a rematch is not the
# same puzzle. Callers that replay a round override hints/retries
# so a reset cannot launder a hint or retry penalty away.
fresh : Model, U64 -> Model
fresh = |m, round| {
    local_only: m.local_only,
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    x_slant: round % 2 == 0,
    z_slant: round % 2 == 0,
    score: zero,
    first: m.first,
    second: m.second,
    notice: "",
    round: round,
    hints: 0,
    seed: m.seed,
    retries: 0,
    conceded: "",
    refused_caps: [],
    difficulty: "normal",
}

over : Model -> Bool
over = |m| List.len(m.moves) >= 12 or m.conceded != ""

# Margin points the grade bar is raised by: two per hint, two per
# replay of this round, two per round past the first.
grade_bar : Model -> U64
grade_bar = |m| m.hints * 2 + m.retries * 2 + (if m.round > 1 { m.round - 1 } else { 0 }) * 2

# Match grade S-F from the winning margin less the grade bar.
# A concede is an F however the score stood; a draw is a D.
grade : Model -> Str
grade = |m|
    if !over(m) { "-" }
    else if m.conceded != "" { "F" }
    else {
        margin = if m.score.amber > m.score.blue { m.score.amber - m.score.blue } else { m.score.blue - m.score.amber }
        bar = grade_bar(m)
        kept = if margin > bar { margin - bar } else { 0 }
        if margin == 0 { "D" }
        else if kept >= 10 { "S" }
        else if kept >= 6 { "A" }
        else if kept >= 3 { "B" }
        else if kept >= 1 { "C" }
        else { "D" }
    }

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

result : Model -> Str
result = |m|
    if m.conceded == "A" { "B" }
    else if m.conceded == "B" { "A" }
    else if List.len(m.moves) < 12 { "in_progress" }
    else if m.score.amber > m.score.blue { "A" }
    else if m.score.blue > m.score.amber { "B" }
    else { "draw" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(side) => side
    Err(_) => "."
}

value : U64 -> U64
value = |i| match List.get(fruit, i) {
    Ok(n) => n
    Err(_) => 0
}

# Layout 0 is the canonical board. Other layouts permute the same
# fruit (6 is coprime to 25, so this is a bijection and the fruit
# counts are preserved) by a seed offset.
value_at : U64, U64 -> U64
value_at = |seed, i| if seed == 0 { value(i) } else { value((i * 6 + seed) % 25) }

# Recount from visible colors so a covered layer cannot keep scoring.
tally : U64, List(Str) -> Totals
tally = |seed, board| {
    cells = List.map_with_index(board, |side, i| { side: side, points: value_at(seed, i) })
    List.fold(cells, zero, |t, cell|
        if cell.side == "A" { { ..t, amber: t.amber + cell.points } }
        else if cell.side == "B" { { ..t, blue: t.blue + cell.points } }
        else { t })
}

# 25 means the second half would fall outside the orchard.
other : Model, U64, Bool -> U64
other = |m, i, z|
    if z {
        if i >= 20 or (m.z_slant and i % 5 == 0) { 25 }
        else if m.z_slant { i + 4 }
        else { i + 5 }
    } else {
        if i % 5 == 4 or (m.x_slant and i >= 20) { 25 }
        else if m.x_slant { i + 6 }
        else { i + 1 }
    }

# 0..24 draw from x and 25..49 from z. Re-covering your own
# fruit is legal and changes the choices left to your opponent.
place : Model, U64 -> Model
place = |m, code| {
    i = code % 25
    z = code >= 25
    j = other(m, i, z)
    if code >= 50 or j >= 25 or over(m) {
        m
    } else {
        side = turn(m)
        board = List.map_with_index(m.board, |top, k| if k == i or k == j { side } else { top })
        {
            ..m,
            board: board,
            cursor: i,
            moves: List.append(m.moves, code),
            x_slant: if z { m.x_slant } else { !m.x_slant },
            z_slant: if z { !m.z_slant } else { m.z_slant },
            score: tally(m.seed, board),
            notice: "",
        }
    }
}

# A queued move contains its own absolute target, independent of cursor
# traffic. Require the canonical decimal turn and cell, e.g. 3z12
# (the rack letter may be upper case). Rejections say why.
numbered : Model, Str -> Model
numbered = |m, ev| {
    n = List.len(m.moves) + 1
    offset = if n < 10 { 2 } else { 3 }
    bytes = Str.to_utf8(ev)
    stale = { ..m, notice: "ERROR: numbered move must name this turn, like 3x12" }
    if List.len(bytes) <= offset or List.len(bytes) > offset + 2 {
        stale
    } else {
        match Str.from_utf8(List.drop_first(bytes, offset)) {
            Err(_) => stale
            Ok(s) => match U64.from_str(s) {
                Err(_) => stale
                Ok(i) =>
                    if i >= 25 { { ..m, notice: "ERROR: cell must be 0 to 24" } }
                    else if ev == "${n.to_str()}x${i.to_str()}" or ev == "${n.to_str()}X${i.to_str()}" {
                        if other(m, i, Bool.False) >= 25 { { ..m, notice: "ERROR: pane would cross the edge, rack unchanged" } } else { place(m, i) }
                    }
                    else if ev == "${n.to_str()}z${i.to_str()}" or ev == "${n.to_str()}Z${i.to_str()}" {
                        if other(m, i, Bool.True) >= 25 { { ..m, notice: "ERROR: pane would cross the edge, rack unchanged" } } else { place(m, i + 25) }
                    }
                    else { stale }
            }
        }
    }
}

cpu_seat : U64
cpu_seat = 424242

# Greedy pane: the legal placement leaving the mover furthest ahead.
# Ties break from a layout-dependent starting code, so the cpu (and
# a paid hint) is not the identical memorised line on every layout.
best_code : Model -> U64
best_code = |m| {
    codes = List.map_with_index(List.repeat("", 50), |_v, i| (i + m.seed) % 50)
    scored = List.map(codes, |code| {
        next = place(m, code)
        gain = if List.len(next.moves) == List.len(m.moves) { 0 }
            else if turn(m) == "A" { next.score.amber + 100 - next.score.blue }
            else { next.score.blue + 100 - next.score.amber }
        { code: code, gain: gain }
    })
    List.fold(scored, { code: 0, gain: 0 }, |best, e| if e.gain > best.gain { e } else { best }).code
}

cpu_reply : Model -> Model
cpu_reply = |m|
    if m.second == cpu_seat and !over(m) and turn(m) == "B" {
        place(m, best_code(m))
    } else { m }

# The Buttons row in the view lists the exact lower-case commands
# below. Capitalised and upper-case spellings and the short aliases
# are also accepted. Junk and every rejection are a loud ERROR
# notice with zero change to board, racks, cursor, score or counts.
# A (the challenger) winning escalates the next round; A losing
# eases it; a draw holds it. Either paired seat may concede at any
# point mid-match, so nobody is trapped in a locked paired game.
# ABI v1 sends presence as participant zero. It never claims a seat.
presence = |raw| match RocJson.decode(raw) {
    Ok(doc) => match (RocJson.as_string(RocJson.get_or_null(doc, "cap")), RocJson.as_string(RocJson.get_or_null(doc, "event"))) {
        (Ok("players"), Ok("joined")) | (Ok("players"), Ok("left")) => Bool.True
        _ => Bool.False
    }
    Err(_) => Bool.False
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
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, pid, raw| {
    ev = match raw {
        "left" | "Left" | "LEFT" | "a" | "A" => "a"
        "right" | "Right" | "RIGHT" | "d" | "D" => "d"
        "up" | "Up" | "UP" | "w" | "W" => "w"
        "down" | "Down" | "DOWN" | "s" | "S" => "s"
        "pane-x" | "Pane-X" | "PANE-X" | "x" | "X" | "enter" | "Enter" | "ENTER" => "x"
        "pane-z" | "Pane-Z" | "PANE-Z" | "z" | "Z" | "space" | "Space" | "SPACE" => "z"
        "pair" | "Pair" | "PAIR" | "p" | "P" | "join" | "Join" | "JOIN" => "p"
        "cpu" | "Cpu" | "CPU" | "solo" | "Solo" | "SOLO" => "cpu"
        "hint" | "Hint" | "HINT" | "h" | "H" => "hint"
        "concede" | "Concede" | "CONCEDE" | "resign" | "Resign" | "RESIGN" => "concede"
        "next" | "Next" | "NEXT" | "n" | "N" | "rematch" | "Rematch" | "REMATCH" => "next"
        "reset" | "Reset" | "RESET" | "r" | "R" | "restart" | "Restart" | "RESTART" => "reset"
        _ => raw
    }
    empty = List.len(m.moves) == 0
    done = over(m)
    paired = m.first != 0
    waiting = paired and m.second == 0
    cpu_game = m.second == cpu_seat
    owner = if turn(m) == "A" { m.first } else { m.second }
    seat = if cpu_game { pid == m.first } else { pid == m.first or pid == m.second }
    digit = match List.get(Str.to_utf8(ev), 0) {
        Ok(b) => b >= 48 and b <= 57
        Err(_) => Bool.False
    }
    if pid == 0 and (m.local_only or presence(raw)) {
        m
    } else if pid == 0 {
        { ..m, notice: "ERROR: no player id" }
    } else if ev == "p" {
        if pid == cpu_seat { { ..m, notice: "ERROR: that player id is reserved for the cpu seat" } }
        else if !empty or done { { ..m, notice: "ERROR: pairing is before play; finish or reset first" } }
        else if m.second != 0 { { ..m, notice: "ERROR: both seats are taken" } }
        else if waiting and pid == m.first { { ..m, notice: "Waiting for B: another player presses pair, or cpu" } }
        else if waiting { { ..m, second: pid, notice: "B paired: A moves first" } }
        else { { ..m, first: pid, notice: "A seat claimed: waiting for B to press pair" } }
    } else if ev == "cpu" {
        if pid == cpu_seat { { ..m, notice: "ERROR: that player id is reserved for the cpu seat" } }
        else if !empty or done { { ..m, notice: "ERROR: cpu is chosen before play; reset first" } }
        else if m.second != 0 { { ..m, notice: "ERROR: both seats are taken" } }
        else if waiting and pid != m.first { { ..m, notice: "ERROR: only A can summon the cpu" } }
        else { { ..m, first: if waiting { m.first } else { pid }, second: cpu_seat, notice: "CPU is B: you move first" } }
    } else if ev == "concede" {
        if done { { ..m, notice: "ERROR: match already over; next rematch or reset replay" } }
        else if empty { { ..m, notice: "ERROR: concede needs a match in progress; pair, cpu or place first" } }
        else if cpu_game and pid != m.first { { ..m, notice: "ERROR: only A can concede this cpu match" } }
        else if paired and !seat { { ..m, notice: "ERROR: only a seat can concede" } }
        else {
            loser = if paired { if pid == m.first { "A" } else { "B" } } else { turn(m) }
            winner = if loser == "A" { "B" } else { "A" }
            { ..m, conceded: loser, notice: "${loser} concedes: ${winner} wins by forfeit, grade F" }
        }
    } else if ev == "next" {
        if !done { { ..m, notice: "ERROR: next unlocks after the harvest or a concede" } }
        else if paired and !seat { { ..m, notice: "ERROR: only a seat can start the rematch" } }
        else {
            outcome = result(m)
            round = if outcome == "A" {
                if m.round >= 99 { 99 } else { m.round + 1 }
            } else if outcome == "B" {
                if m.round <= 1 { 1 } else { m.round - 1 }
            } else { m.round }
            word = if outcome == "A" { "escalates" } else if outcome == "B" { "eases" } else { "holds" }
            { ..fresh(m, round), seed: (m.seed + 1) % 25, notice: "Rematch: seats kept, round ${word} to ${round.to_str()}, new fruit layout" }
        }
    } else if ev == "reset" {
        if paired and !seat { { ..m, notice: "ERROR: only a seat can reset" } }
        else if paired and !cpu_game and !empty and !done { { ..m, notice: "ERROR: paired reset is locked mid-match; concede to forfeit" } }
        else if empty {
            # Clearing the setup keeps any hint/retry penalty, so a
            # hinted opening cannot be laundered into a free one.
            { ..fresh({ ..m, first: 0, second: 0 }, m.round), hints: m.hints, retries: m.retries, notice: "Setup cleared: hotseat, or pair/cpu before play" }
        } else {
            # Replaying a round costs a retry on the grade bar and
            # keeps hints used, so farming a clean grade by
            # resetting losing attempts does not work.
            { ..fresh(m, m.round), hints: m.hints, retries: if m.retries >= 99 { 99 } else { m.retries + 1 }, notice: "Board reset: seats and round kept, retry raises the grade bar" }
        }
    } else if done {
        { ..m, notice: "ERROR: match over: next rematch or reset replay" }
    } else if cpu_game and turn(m) == "B" {
        # Only a restored snapshot can land here; let the cpu move
        # instead of dead-ending or letting a human play B's turn.
        { ..cpu_reply(m), notice: "CPU took its turn" }
    } else if waiting and pid != m.first {
        { ..m, notice: "ERROR: waiting for B: only A can steer until B pairs" }
    } else if waiting and (ev == "x" or ev == "z" or digit) {
        { ..m, notice: "ERROR: B has not paired yet" }
    } else if cpu_game and pid != m.first {
        { ..m, notice: "ERROR: this cpu match belongs to A" }
    } else if paired and m.second != 0 and !cpu_game and pid != owner {
        { ..m, notice: "ERROR: not your turn" }
    } else if ev == "hint" {
        if m.notice == hint_notice { m }
        else { { ..m, cursor: best_code(m) % 25, hints: if m.hints >= 99 { 99 } else { m.hints + 1 }, notice: hint_notice } }
    } else if ev == "x" {
        if other(m, m.cursor, Bool.False) >= 25 { { ..m, notice: "ERROR: pane would cross the edge, rack unchanged" } }
        else { cpu_reply(place(m, m.cursor)) }
    } else if ev == "z" {
        if other(m, m.cursor, Bool.True) >= 25 { { ..m, notice: "ERROR: pane would cross the edge, rack unchanged" } }
        else { cpu_reply(place(m, m.cursor + 25)) }
    } else if ev == "a" {
        if m.cursor % 5 > 0 { { ..m, cursor: m.cursor - 1, notice: "" } }
        else { { ..m, notice: "ERROR: cursor is at the orchard edge" } }
    } else if ev == "d" {
        if m.cursor % 5 < 4 { { ..m, cursor: m.cursor + 1, notice: "" } }
        else { { ..m, notice: "ERROR: cursor is at the orchard edge" } }
    } else if ev == "w" {
        if m.cursor >= 5 { { ..m, cursor: m.cursor - 5, notice: "" } }
        else { { ..m, notice: "ERROR: cursor is at the orchard edge" } }
    } else if ev == "s" {
        if m.cursor < 20 { { ..m, cursor: m.cursor + 5, notice: "" } }
        else { { ..m, notice: "ERROR: cursor is at the orchard edge" } }
    } else if digit {
        cpu_reply(numbered(m, ev))
    } else {
        { ..m, notice: "ERROR: unknown command; use the Buttons row commands" }
    }
}

summary : Model -> Str
summary = |m| {
    winner = result(m)
    n = List.len(m.moves) + 1
    if m.conceded != "" { "${winner} wins by concede" }
    else if winner == "draw" { "Draw" }
    else if winner != "in_progress" { "${winner} wins" }
    else { "${turn(m)} turn ${n.to_str()}/12" }
}

offer : Model, Bool -> Str
offer = |m, z| {
    shape = if z {
        if m.z_slant { "z down-left" } else { "z down" }
    } else {
        if m.x_slant { "x down-right" } else { "x right" }
    }
    j = other(m, m.cursor, z)
    if j == 25 { "${shape} -" } else { "${shape} ${j.to_str()}" }
}

axis : List(U64)
axis = [0, 1, 2, 3, 4]

view : Model -> Str
view = |m| {
    grid = List.fold(axis, "", |acc, row| {
        line = List.fold(axis, "", |s, col| {
            i = row * 5 + col
            label = "${at(m.board, i)}${value_at(m.seed, i).to_str()}"
            if m.cursor == i { "${s}[${label}]" } else { "${s} ${label} " }
        })
        "${acc}\n  ${line}"
    })
    mode = if m.second == cpu_seat {
        "You are A (challenger) vs CPU B; A win escalates, A loss eases"
    } else if m.first == 0 {
        if List.len(m.moves) == 0 { "Hotseat (anyone can move): pair or cpu before play to claim seats" } else { "Hotseat (anyone can move, reset or concede for the side to move)" }
    } else if m.second == 0 {
        "Waiting for B: another player pairs, A may summon cpu or reset to cancel"
    } else {
        "Paired: only the seat to move can steer or place; either seat may concede"
    }
    best = best_code(m)
    # The best pane is only revealed after hint is pressed, and each
    # hint raises the grade bar. The Buttons row entries are the
    # exact accepted commands, only the ones that can act now:
    # no pair/cpu after play, no next before the match ends, no
    # reset in a locked paired match (concede is the way out), no
    # concede before a pane is placed or after the match ends.
    buttons = if over(m) {
        "next | reset"
    } else if m.first == 0 and List.len(m.moves) == 0 {
        "left | right | up | down | pane-x | pane-z | hint | pair | cpu"
    } else if m.second == 0 and m.first != 0 {
        "left | right | up | down | hint | pair | cpu | reset"
    } else if List.len(m.moves) == 0 {
        "left | right | up | down | pane-x | pane-z | hint | reset"
    } else if m.first != 0 and m.second != cpu_seat {
        "left | right | up | down | pane-x | pane-z | hint | concede"
    } else {
        "left | right | up | down | pane-x | pane-z | hint | concede | reset"
    }
    reveal = if m.notice == hint_notice and !over(m) {
        "  best pane ${if best >= 25 { "z" } else { "x" }} at ${(best % 25).to_str()}"
    } else { "" }
    notice_line = if m.notice == "" { "" } else { "\n${m.notice}" }
    grade_line = if over(m) { "grade ${grade(m)}" } else { "grade bar +${grade_bar(m).to_str()}" }
    "GLASS ORCHARD  round ${m.round.to_str()}  layout ${m.seed.to_str()}  ${summary(m)}  ${grade_line}\nGOAL: most fruit after 12 panes (6 each); top color scores; A win escalates the round, A loss eases it\nDANGER: a cover steals both fruits; a rack flips only when used; edge panes are rejected; hint/retry raise the grade bar; concede loses at once, grade F\n${mode}\nA Amber ${m.score.amber.to_str()}   B Blue ${m.score.blue.to_str()}  hints ${m.hints.to_str()} retries ${m.retries.to_str()}${grid}\ncell ${m.cursor.to_str()}${reveal}  ${offer(m, Bool.False)}   ${offer(m, Bool.True)}\nButtons: ${buttons}\nkeys: WASD move, x/z place, p pair, h hint, concede/resign forfeit (case-insensitive)${notice_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    }

encode : RocJson -> Str
encode = |doc| match RocJson.encode(doc) {
    Ok(s) => s
    Err(_) => ""
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"amber_score\":", d, "")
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
id_raw_records = |m| encode(RocJson.Object([
    { key: "board", value: RocJson.String(List.fold(m.board, "", |s, mark| Str.concat(s, mark))) },
    { key: "plays", value: RocJson.Number(List.len(m.moves).to_str()) },
    { key: "amber_score", value: RocJson.Number(m.score.amber.to_str()) },
    { key: "blue_score", value: RocJson.Number(m.score.blue.to_str()) },
    { key: "round", value: RocJson.Number(m.round.to_str()) },
    { key: "layout", value: RocJson.Number(m.seed.to_str()) },
    { key: "grade", value: RocJson.String(grade(m)) },
    { key: "conceded", value: RocJson.String(m.conceded) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("glass-orchard") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("A"), RocJson.String("B")]) },
        { key: "outcome", value: RocJson.String(result(m)) },
        { key: "summary", value: RocJson.String("${summary(m)}  A ${m.score.amber.to_str()}  B ${m.score.blue.to_str()}  grade ${grade(m)}") },
    ]) },
]))

# Replay at most twelve legal placements. Encode participant IDs as
# strings so a browser round trip preserves all 64 bits. Version 3
# adds layout seed, retries and the conceded side; version 2 saves
# (round, hints, notice) and version 1 saves (seats, cursor, moves)
# still restore, as layout 0 with no retries and no concede.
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
    fields = [
        { key: "v", value: RocJson.Number("3") },
        { key: "first", value: RocJson.String(m.first.to_str()) },
        { key: "second", value: RocJson.String(m.second.to_str()) },
        { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
        { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
        { key: "round", value: RocJson.String(m.round.to_str()) },
        { key: "hints", value: RocJson.String(m.hints.to_str()) },
        { key: "notice", value: RocJson.String(m.notice) },
        { key: "seed", value: RocJson.String(m.seed.to_str()) },
        { key: "retries", value: RocJson.String(m.retries.to_str()) },
        { key: "conceded", value: RocJson.String(m.conceded) },
    ]
    saved = if m.local_only {
        List.append(fields, { key: "local_only", value: RocJson.Number("1") })
    } else { fields }
    encode(RocJson.Object(saved))
}

snapshot_v2 : Model -> Str
snapshot_v2 = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("2") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
    { key: "round", value: RocJson.String(m.round.to_str()) },
    { key: "hints", value: RocJson.String(m.hints.to_str()) },
    { key: "notice", value: RocJson.String(m.notice) },
]))

snapshot_v1 : Model -> Str
snapshot_v1 = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
]))

# Only notices the game itself can set may come back from a save:
# current ERROR wording plus every legacy wording, so old saves
# with an old notice still restore.
notice_ok : Str -> Bool
notice_ok = |s| match s {
    "" | "Hint used: cursor is on the best pane start"
    | "B paired: A moves first"
    | "CPU is B: you move first"
    | "CPU took its turn"
    | "A concedes: B wins by forfeit, grade F"
    | "B concedes: A wins by forfeit, grade F"
    | "ERROR: no player id"
    | "ERROR: that player id is reserved for the cpu seat"
    | "ERROR: pairing is before play; finish or reset first"
    | "ERROR: both seats are taken"
    | "Waiting for B: another player presses pair, or cpu"
    | "A seat claimed: waiting for B to press pair"
    | "ERROR: cpu is chosen before play; reset first"
    | "ERROR: only A can summon the cpu"
    | "ERROR: match already over; next rematch or reset replay"
    | "ERROR: concede needs a match in progress; pair, cpu or place first"
    | "ERROR: only A can concede this cpu match"
    | "ERROR: only a seat can concede"
    | "ERROR: next unlocks after the harvest or a concede"
    | "ERROR: only a seat can start the rematch"
    | "ERROR: only a seat can reset"
    | "ERROR: paired reset is locked mid-match; concede to forfeit"
    | "Setup cleared: hotseat, or pair/cpu before play"
    | "Board reset: seats and round kept, retry raises the grade bar"
    | "ERROR: match over: next rematch or reset replay"
    | "ERROR: waiting for B: only A can steer until B pairs"
    | "ERROR: B has not paired yet"
    | "ERROR: this cpu match belongs to A"
    | "ERROR: not your turn"
    | "ERROR: pane would cross the edge, rack unchanged"
    | "ERROR: cursor is at the orchard edge"
    | "ERROR: numbered move must name this turn, like 3x12"
    | "ERROR: cell must be 0 to 24"
    | "ERROR: unknown command; use the Buttons row commands"
    | "Rejected: no player id"
    | "Rejected: pairing is before play; finish or reset first"
    | "Rejected: both seats are taken"
    | "Waiting for B: another player presses [pair], or [cpu]"
    | "A seat claimed: waiting for B to press [pair]"
    | "Rejected: cpu is chosen before play; reset first"
    | "Rejected: only A can summon the cpu"
    | "Rejected: [next] unlocks after the harvest"
    | "Rejected: only a seat can start the rematch"
    | "Rematch: seats kept, racks and grade bar escalate"
    | "Rejected: only a seat can reset"
    | "Rejected: paired reset is locked mid-match"
    | "Setup cleared: hotseat, or [pair]/[cpu] before play"
    | "Board reset: seats and round kept"
    | "Harvest done: [next] rematch or [reset] replay"
    | "Waiting for B: only A can steer until B pairs"
    | "Rejected: B has not paired yet"
    | "Rejected: this cpu match belongs to A"
    | "Rejected: not your turn"
    | "Rejected: pane would cross the edge, rack unchanged"
    | "Rejected: cursor is at the orchard edge"
    | "Rejected: numbered move must name this turn, like 3x12"
    | "Rejected: cell must be 0 to 24"
    | "Unknown command: use the bracketed buttons or WASD/x/z" => Bool.True
    _ => Bool.False
}

# The rematch notice names the round it lands on, so it cannot be
# a fixed whitelist entry; accept exactly its three real shapes
# for the round in the save.
rematch_notice_ok : Str, U64 -> Bool
rematch_notice_ok = |s, r|
    s == "Rematch: seats kept, round escalates to ${r.to_str()}, new fruit layout"
    or s == "Rematch: seats kept, round eases to ${r.to_str()}, new fruit layout"
    or s == "Rematch: seats kept, round holds to ${r.to_str()}, new fruit layout"

number : RocJson -> U64
number = |v| match RocJson.as_string(v) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |s|
    if List.len(Str.to_utf8(s)) > 448 {
        init(0)
    } else {
        match RocJson.decode(s) {
            Err(_) => init(0)
            Ok(doc) => match RocJson.as_array(RocJson.get_or_null(doc, "moves")) {
                Err(_) => init(0)
                Ok(items) => {
                    a = number(RocJson.get_or_null(doc, "first"))
                    b = number(RocJson.get_or_null(doc, "second"))
                    c = number(RocJson.get_or_null(doc, "cursor"))
                    r = number(RocJson.get_or_null(doc, "round"))
                    h = number(RocJson.get_or_null(doc, "hints"))
                    local_only = match RocJson.as_number(RocJson.get_or_null(doc, "local_only")) {
                        Ok(text) => text == "1"
                        Err(_) => Bool.False
                    }
                    sd = number(RocJson.get_or_null(doc, "seed"))
                    rt = number(RocJson.get_or_null(doc, "retries"))
                    note = match RocJson.as_string(RocJson.get_or_null(doc, "notice")) {
                        Ok(text) => text
                        Err(_) => ""
                    }
                    cd = match RocJson.as_string(RocJson.get_or_null(doc, "conceded")) {
                        Ok(text) => text
                        Err(_) => ""
                    }
                    seats_ok = a != cpu_seat and (if a == 0 { b == 0 } else { a != b and (b != 0 or List.len(items) == 0) })
                    if c >= 25 or !seats_ok or List.len(items) > 12 or sd > 24 or rt > 99 {
                        init(0)
                    } else {
                        # A v1 save has no round field (r == 0) and
                        # replays as round 1 with straight racks.
                        # Legacy saves have no seed field (sd == 0,
                        # the canonical layout they were played on).
                        replay = List.fold(List.map(items, number), fresh({ ..init(sd), first: a, second: b }, if r == 0 { 1 } else { r }), place)
                        candidate = { ..replay, local_only: local_only, cursor: c, first: a, second: b, round: r, hints: h, notice: note, seed: sd, retries: rt, conceded: cd }
                        legacy2 = { ..candidate, seed: 0, retries: 0, conceded: "" }
                        legacy = { ..candidate, round: 1, hints: 0, notice: "", seed: 0, retries: 0, conceded: "" }
                        fixed = List.len(items) == 12
                        # A hint notice reveals the best pane, so it
                        # may only come back paid for (hints >= 1),
                        # mid-match, with the cursor where the hint
                        # left it; otherwise it is a free oracle.
                        hint_ok = note != hint_notice or (h >= 1 and List.len(items) < 12 and c == best_code(replay) % 25)
                        # A concede may only come back mid-match,
                        # from a side that could really concede:
                        # the cpu never concedes, a paired seat may
                        # concede as itself, and in hotseat the
                        # side to move concedes.
                        concede_ok = cd == "" or (
                            (cd == "A" or cd == "B")
                            and List.len(items) >= 1 and List.len(items) < 12
                            and (if b == cpu_seat { cd == "A" } else if a != 0 { Bool.True } else { cd == turn(replay) })
                        )
                        note_ok = notice_ok(note) or rematch_notice_ok(note, r)
                        if fixed and replay.cursor != c { init(0) }
                        else if !hint_ok or !concede_ok { init(0) }
                        else if r >= 1 and r <= 99 and h <= 99 and note_ok and snapshot(candidate) == s { candidate }
                        else if r >= 1 and r <= 99 and h <= 99 and note_ok and snapshot_v2(legacy2) == s { legacy2 }
                        else if snapshot_v1(legacy) == s { legacy }
                        else { init(0) }
                    }
                }
            }
        }
    }

play : List(Str) -> Model
play = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

# At harvest Blue holds cells 0,1,5,6,7,11,12,13,17. Only 19 is amber.
finish = play([
    "x", "z", "d", "x", "z", "s", "x", "z",
    "d", "x", "z", "s", "x", "z", "d", "x", "z",
])

# LOSE to completion for Amber: Blue wins 18-2, grade S on margin.
expect finish.score == { amber: 2, blue: 18 } and result(finish) == "B" and grade(finish) == "S"
expect Str.contains(records(finish), "\"outcome\":\"B\"")
expect restore(snapshot(finish)) == finish
expect {
    Str.contains(update(finish, 1, "x").notice, "ERROR: match over")
    and List.len(update(finish, 1, "reset").moves) == 0
    and Str.contains(update(finish, 1, "reset").notice, "Board reset")
}

# WIN to completion for Amber: z-rack takes the centre and right-hand
# fruit while Blue re-covers the left, stealing only cell 16 last.
expect {
    won = play(["1z7", "2x0", "3z8", "4x0", "5z3", "6x5", "7z18", "8x5", "9z16", "10x10", "11z13", "12x10"])
    won.score == { amber: 23, blue: 17 } and result(won) == "A" and grade(won) == "A"
    and restore(snapshot(won)) == won
}

# A hint before the same win raises the grade bar: A drops to B.
expect {
    hinted = play(["hint", "1z7", "2x0", "3z8", "4x0", "5z3", "6x5", "7z18", "8x5", "9z16", "10x10", "11z13", "12x10"])
    hinted.hints == 1 and grade(hinted) == "B"
}

# Repeated layers on the same fruit have no extra value.
expect {
    tied = play(["1x0", "2x5", "3x0", "4x5", "5x0", "6x5", "7x0", "8x5", "9x0", "10x5", "11x0", "12x5"])
    result(tied) == "draw" and tied.score == { amber: 3, blue: 3 } and grade(tied) == "D"
}

# Blue covers the corner but not the adjacent two-point fruit.
expect play(["x"]).score == { amber: 3, blue: 0 }
expect play(["x", "z"]).score == { amber: 2, blue: 3 }
expect {
    first = play(["x"])
    first.x_slant and !first.z_slant and play(["x", "x"]).score == { amber: 2, blue: 5 }
}
# Invalid input is rejected with a notice, never silently, and the
# board, racks and cursor do not move.
expect {
    rejected = play(["1x4", "1z20", "1x25", "1x00", "2x0", "w", "a"])
    List.len(rejected.moves) == 0 and rejected.score == zero and rejected.cursor == 0
    and Str.contains(rejected.notice, "cursor is at the orchard edge")
    and Str.contains(play(["1x4"]).notice, "cross the edge")
    and Str.contains(play(["2x0"]).notice, "must name this turn")
    and Str.contains(update(init(0), 1, "bogus").notice, "ERROR: unknown command")
    and Str.contains(update(init(0), 1, "next").notice, "unlocks after the harvest")
}
expect {
    List.len(play(["z", "z"]).moves) == 1 and play(["z", "z"]).z_slant
    and Str.contains(play(["z", "z"]).notice, "cross the edge")
    and List.len(play(["x", "2x20"]).moves) == 1
}
expect play(["d", "1x0", "2z0", "3x1"]) == play(["x", "z", "d", "x"])
expect play(["1x0", "2z0", "3x1", "4z1", "5x6", "6z6", "7x7", "8z7", "9x12", "10z12", "11x13", "12z13"]) == finish

# The same owner tries the very first turn again after both have moved.
expect {
    lobby = update(init(0), 17, "p")
    pair = update(lobby, 19, "p")
    first = update(pair, 17, "1x0")
    second = update(first, 19, "2z0")
    Str.contains(update(lobby, 17, "x").notice, "B has not paired yet")
    and Str.contains(update(lobby, 17, "p").notice, "Waiting for B")
    and Str.contains(update(pair, 19, "d").notice, "not your turn")
    and Str.contains(update(first, 17, "2z0").notice, "not your turn")
    and Str.contains(update(second, 17, "1x0").notice, "must name this turn")
    and Str.contains(update(second, 17, "reset").notice, "locked mid-match")
    and Str.contains(update(second, 23, "x").notice, "not your turn")
    and Str.contains(update(second, 0, "x").notice, "no player id")
    and List.len(update(second, 23, "x").moves) == 2
    and restore(snapshot(second)) == second
    and List.len(update(second, 17, "3x1").moves) == 3
}

expect restore("bad save") == init(0)
expect restore(snapshot({ ..finish, moves: [0, 20] })) == init(0)
expect restore(snapshot({ ..finish, first: 7, second: 7 })) == init(0)
expect restore(snapshot({ ..finish, cursor: 25 })) == init(0)
expect restore(snapshot({ ..finish, moves: List.append(finish.moves, 0) })) == init(0)
expect restore(snapshot({ ..finish, round: 0 })) == init(0)
expect restore(snapshot({ ..finish, hints: 100 })) == init(0)
expect restore(snapshot({ ..finish, notice: "injected text" })) == init(0)

# A version 1 save still restores, as round 1 with no hints/notice.
expect {
    legacy = restore("{\"v\":1,\"first\":\"17\",\"second\":\"19\",\"cursor\":\"0\",\"moves\":[\"0\",\"25\"]}")
    legacy.score == { amber: 2, blue: 3 } and legacy.round == 1 and legacy.hints == 0 and legacy.notice == ""
    and restore("{\"v\":1,\"first\":\"0\",\"second\":\"0\",\"cursor\":\"0\",\"moves\":[]}") == init(0)
}

expect {
    solo = update(init(0), 7, "cpu")
    after = update(solo, 7, "x")
    List.len(after.moves) == 2 and restore(snapshot(after)) == after
    # A stranger cannot play A's turn or reset a cpu match; A can
    # reset mid-match and the cpu seat is kept.
    and Str.contains(update(solo, 9, "x").notice, "belongs to A")
    and List.len(update(solo, 9, "x").moves) == 0
    and Str.contains(update(after, 9, "reset").notice, "only a seat can reset")
    and update(after, 7, "reset").second == cpu_seat
    and List.len(update(after, 7, "reset").moves) == 0
}

# A waiting lobby is not a dead end: A can summon the cpu or cancel,
# but a stranger cannot summon it for them.
expect {
    lobby = update(init(0), 17, "pair")
    update(lobby, 17, "cpu").second == cpu_seat
    and Str.contains(update(lobby, 19, "cpu").notice, "only A can summon")
    and update(lobby, 17, "reset").first == 0
    and Str.contains(update(lobby, 17, "reset").notice, "Setup cleared")
}

# Button labels are exact commands; capitalised/upper-case spellings
# and short aliases work too, including the numbered rack letter.
expect update(init(0), 1, "right") == update(init(0), 1, "d")
expect {
    update(init(0), 1, "LEFT").notice == update(init(0), 1, "left").notice
    and update(init(0), 1, "CPU").second == cpu_seat
    and update(init(0), 1, "Hint").hints == 1
    and play(["1X0"]) == play(["1x0"])
}
expect {
    update(init(0), 1, "hint").cursor == best_code(init(0)) % 25
    and update(init(0), 1, "hint").hints == 1
    and Str.contains(view(update(init(0), 1, "hint")), "best pane")
}
expect {
    Str.contains(view(init(0)), "Buttons: left | right | up | down | pane-x | pane-z | hint | pair | cpu")
    and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:")
    and !Str.contains(view(init(0)), "best pane")
}

# Rematch keeps the seats; B (not the challenger A) won, so the
# round eases (here it is already at the floor) on a new layout.
# A stranger cannot start it.
expect {
    pair = update(update(init(0), 17, "p"), 19, "p")
    codes = ["1x0", "2z0", "3x1", "4z1", "5x6", "6z6", "7x7", "8z7", "9x12", "10z12", "11x13", "12z13"]
    done_pair = List.fold(codes, pair, |m, k| update(m, if List.len(m.moves) % 2 == 0 { 17 } else { 19 }, k))
    rematch = update(done_pair, 19, "next")
    result(done_pair) == "B"
    and Str.contains(update(done_pair, 23, "next").notice, "only a seat")
    and rematch.round == 1 and rematch.first == 17 and rematch.second == 19
    and rematch.seed == 1 and !rematch.x_slant and List.len(rematch.moves) == 0
    and restore(snapshot(update(rematch, 17, "x"))) == update(rematch, 17, "x")
    and update(done_pair, 17, "reset").round == 1
    and update(done_pair, 17, "reset").second == 19
}
expect update(finish, 1, "next").round == 1 and update(finish, 1, "next").seed == 1

# Concede is the paired mid-match way out: either seat may forfeit
# at any point (even off-turn), a stranger may not, the match is
# over at once at grade F, and next/reset then work as at harvest.
expect {
    pair = update(update(init(0), 17, "p"), 19, "p")
    first = update(pair, 17, "x")
    conceded = update(first, 19, "concede")
    result(conceded) == "A" and grade(conceded) == "F" and conceded.conceded == "B"
    and Str.contains(view(conceded), "A wins by concede")
    and Str.contains(view(conceded), "Buttons: next | reset")
    and restore(snapshot(conceded)) == conceded
    and List.len(update(conceded, 17, "x").moves) == 1
    and Str.contains(update(conceded, 17, "x").notice, "ERROR: match over")
    and update(conceded, 19, "next").round == 2 and update(conceded, 19, "next").seed == 1
    and restore(snapshot(update(conceded, 19, "next"))) == update(conceded, 19, "next")
    and update(conceded, 17, "reset").retries == 1 and update(conceded, 17, "reset").conceded == ""
    and result(update(first, 17, "Resign")) == "B"
    and Str.contains(update(first, 23, "concede").notice, "ERROR: only a seat can concede")
    and List.len(update(first, 23, "concede").moves) == 1
}

# WIN escalates, then a cpu concede LOSE eases back: A wins the
# hotseat match, next starts round 2 slanted on layout 1, A then
# concedes to the cpu and next eases to round 1 on layout 2.
expect {
    won = play(["1z7", "2x0", "3z8", "4x0", "5z3", "6x5", "7z18", "8x5", "9z16", "10x10", "11z13", "12x10"])
    escalated = update(won, 1, "next")
    solo = update(update(escalated, 1, "reset"), 7, "cpu")
    after = update(solo, 7, "x")
    conceded = update(after, 7, "concede")
    eased = update(conceded, 7, "next")
    escalated.round == 2 and escalated.x_slant and escalated.z_slant and escalated.seed == 1
    and result(conceded) == "B" and grade(conceded) == "F"
    and eased.round == 1 and eased.seed == 2 and eased.second == cpu_seat
    and Str.contains(update(after, 9, "concede").notice, "only A can concede")
    and restore(snapshot(conceded)) == conceded
    and Str.contains(records(conceded), "\"conceded\":\"A\"")
}

# A draw holds the round and still moves to a new layout.
expect {
    tied = play(["1x0", "2x5", "3x0", "4x5", "5x0", "6x5", "7x0", "8x5", "9x0", "10x5", "11x0", "12x5"])
    update(tied, 1, "next").round == 1 and update(tied, 1, "next").seed == 1
}

# Junk is a loud ERROR with zero change, and help/? no longer
# silently buy a hint. Concede before play or after the harvest
# and pairing with the reserved cpu id are likewise rejected.
expect {
    started = play(["x"])
    junk = update(started, 1, "bogus")
    junk.moves == started.moves and junk.board == started.board
    and junk.cursor == started.cursor and junk.hints == 0 and junk.score == started.score
    and Str.contains(junk.notice, "ERROR: unknown command")
    and update(init(0), 1, "help").hints == 0 and update(init(0), 1, "?").hints == 0
    and Str.contains(update(init(0), 1, "help").notice, "ERROR: unknown command")
    and Str.contains(update(init(0), 1, "concede").notice, "concede needs a match in progress")
    and Str.contains(update(finish, 1, "concede").notice, "match already over")
    and update(init(0), cpu_seat, "pair").first == 0
    and Str.contains(update(init(0), cpu_seat, "pair").notice, "reserved for the cpu seat")
}

# A hint or retry penalty cannot be laundered by resetting: the
# setup-clear keeps hints, and replaying a round keeps hints and
# adds a retry to the grade bar.
expect {
    cleared = update(update(init(0), 1, "hint"), 1, "reset")
    solo = update(init(0), 7, "cpu")
    after = update(update(solo, 7, "hint"), 7, "1x0")
    replayed = update(after, 7, "reset")
    cleared.hints == 1 and List.len(cleared.moves) == 0
    and replayed.hints == 1 and replayed.retries == 1 and grade_bar(replayed) == 4
    and List.len(replayed.moves) == 0 and replayed.second == cpu_seat
    and restore(snapshot(replayed)) == replayed
}

# The seed is a real fruit layout, not ignored: layout 1 puts a
# 2 and a 4 under the opening x pane, and layouts round-trip.
expect {
    init(25) == init(0) and init(1).seed == 1
    and Str.contains(view(init(1)), "[.2]") and Str.contains(view(init(0)), "[.1]")
    and update(init(1), 1, "x").score == { amber: 3, blue: 0 }
    and restore(snapshot(update(init(7), 1, "x"))) == update(init(7), 1, "x")
}

# Version 2 saves still restore (layout 0, no retries/concede,
# legacy notice wording included); a forged unpaid hint notice,
# a cpu concede, or an out-of-range layout do not.
expect {
    legacy2 = restore("{\"v\":2,\"first\":\"17\",\"second\":\"19\",\"cursor\":\"0\",\"moves\":[\"0\",\"25\"],\"round\":\"1\",\"hints\":\"0\",\"notice\":\"\"}")
    old_notice = restore("{\"v\":2,\"first\":\"17\",\"second\":\"19\",\"cursor\":\"0\",\"moves\":[\"0\",\"25\"],\"round\":\"1\",\"hints\":\"0\",\"notice\":\"Rejected: not your turn\"}")
    solo_after = update(update(init(0), 7, "cpu"), 7, "x")
    legacy2.score == { amber: 2, blue: 3 } and legacy2.seed == 0
    and legacy2.retries == 0 and legacy2.conceded == ""
    and old_notice.notice == "Rejected: not your turn"
    and restore("{\"v\":2,\"first\":\"17\",\"second\":\"19\",\"cursor\":\"0\",\"moves\":[\"0\",\"25\"],\"round\":\"1\",\"hints\":\"0\",\"notice\":\"Hint used: cursor is on the best pane start\"}") == init(0)
    and restore(snapshot({ ..solo_after, conceded: "B" })) == init(0)
    and restore(snapshot({ ..finish, seed: 25 })) == init(0)
    and restore(snapshot({ ..finish, retries: 100 })) == init(0)
}

# The Buttons row is state-aware and verbatim: a locked paired
# match offers concede and not reset, a waiting lobby offers
# pair/cpu/reset and no panes, and the harvest offers next/reset.
expect {
    pair = update(update(init(0), 17, "p"), 19, "p")
    mid = update(pair, 17, "x")
    lobby = update(init(0), 17, "pair")
    Str.contains(view(mid), "Buttons: left | right | up | down | pane-x | pane-z | hint | concede")
    and !Str.contains(view(mid), "concede | reset")
    and Str.contains(view(lobby), "Buttons: left | right | up | down | hint | pair | cpu | reset")
    and Str.contains(view(finish), "Buttons: next | reset")
    and Str.contains(view(finish), "grade S")
}

# Oracle: the reserved launch starts at seed zero with no live inputs.
# Ordinary saves stay compatible and participant commands survive restore.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(update(local_start, 1, "x"), 1, "z")
    rematch = update({ ..finish, local_only: Bool.True }, 1, "next")
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(live_start, 0, join_event) == live_start
    and update(restore(snapshot(play(["x"]))), 0, join_event) == play(["x"])
    and update(live_start, 0, "{\"cap\":\"players\",\"event\":\"left\"}") == live_start
    and update(live_start, 0, "pair") == { ..live_start, notice: "ERROR: no player id" }
    and update(live_start, 0, "cpu") == { ..live_start, notice: "ERROR: no player id" }
    and update(live_start, cpu_seat, "p").first == 0
    and update(live_start, cpu_seat, "cpu").first == 0
    and update(local_start, 0, join_event) == local_start
    and restore(snapshot(played)) == played
    and wants(played) == wants(local_start)
    and wants(update(played, 1, "reset")) == wants(local_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and List.len(played.moves) == 2
    and rematch.local_only and rematch.seed == 1
    and restore(snapshot(rematch)) == rematch
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "players")
        and !Str.contains(wants(refused), "players")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "players")
}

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
    sample = "{\"amber_score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"amber_score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"amber_score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"amber_score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
