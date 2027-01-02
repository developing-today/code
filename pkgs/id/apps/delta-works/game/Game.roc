import lib.RocJson
import primitives.Cohort

# Delta Works. Only the newest wet tiles and wet neighbours of an
# excavation need to spread. A pulse never reuses water from that pulse.
# Winning unlocks the next valley at a harder level (fewer jobs and
# turns); reset retries the same valley at the same level; after a
# loss, ease retries easier (a level down, or bounded extra slack at
# level 1 for a score/grade penalty). Help and junk never score.
Model : {
    valley : U64,
    level : U64,
    assist : U64,
    cells : List(Str),
    front : List(U64),
    pos : U64,
    turn : U64,
    works : U64,
    ponds : U64,
    phase : Str,
    journal : Str,
    notice : Str,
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

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6, 7, 8]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]

survey : List(Str)
survey = [
    "#############",
    "#::...:...O:#",
    "##:.##:#:##:#",
    "#::.##.#..V##",
    "S........#::#",
    "##.##.##:#.:#",
    "#:..#:#..##:#",
    "#::.:....:O:#",
    "#############",
]

at : List(Str), U64 -> Str
at = |cells, i| match List.get(cells, i) {
    Ok(v) => v
    Err(_) => "#"
}

letter : List(U8), U64 -> Str
letter = |bytes, i| match List.get(bytes, i) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

# Level 1 is the original game: six jobs in eighteen turns. Each
# rematch level removes a job, then a turn, down to four jobs in
# fifteen turns at level 4 - exactly what the mirrored winning
# route needs. Levels 5 and 6 cannot spare another job or turn,
# so instead the dam breaks a turn earlier each time (turn 2,
# then turn 1) and the limit follows the water in: the planning
# window before the flood shrinks to nothing, yet the same route
# still wins exactly inside the limit in every valley.
# Assist is loss-ease slack at level 1 only (0..2): +1 job and
# +1 turn each, paid for in score and a capped grade, cleared by next.
job_limit : Model -> U64
job_limit = |m| (if m.level >= 3 { 4 } else { 7 - m.level }) + m.assist

turn_limit : Model -> U64
turn_limit = |m| (if m.level >= 6 { 13 } else { 19 - m.level }) + m.assist

break_turn : Model -> U64
break_turn = |m| if m.level >= 6 { 1 } else if m.level == 5 { 2 } else { 3 }

start : U64, U64, U64 -> Model
start = |seed, level, assist| {
    valley = seed % 4
    east = valley % 2 == 1
    south = valley >= 2
    cells = List.fold(rows, [], |acc, y| {
        line = Str.to_utf8(at(survey, if south { 8 - y } else { y }))
        List.concat(acc, List.map(cols, |x| letter(line, if east { 12 - x } else { x })))
    })
    source = if east { 64 } else { 52 }
    {
        valley: valley, level: level, assist: assist, cells: cells, front: [source],
        pos: if south { 97 } else { 19 },
        turn: 0, works: 0, ponds: 0, phase: "in_progress", journal: "",
        notice: "",
        difficulty: "normal",
    }
}

init : U64 -> Model
init = |seed| start(seed, 1, 0)

step : U64, Str -> U64
step = |i, key|
    if key == "w" and i >= 13 { i - 13 }
    else if key == "s" and i < 104 { i + 13 }
    else if key == "a" and i % 13 != 0 { i - 1 }
    else if key == "d" and i % 13 != 12 { i + 1 }
    else { i }

neighbours : U64 -> List(U64)
neighbours = |i| [step(i, "w"), step(i, "a"), step(i, "s"), step(i, "d")]

wet : Str -> Bool
wet = |tile| tile == "~" or tile == "*" or tile == "S" or tile == "!"

place : List(Str), U64, Str -> List(Str)
place = |cells, i, tile| match List.set(cells, i, tile) {
    Ok(changed) => changed
    Err(_) => cells
}

# Cursor motion is free. Reopening a bank costs another earthwork.
# A cut next to old, still water wakes those tiles for this pulse.
edit : Model -> Model
edit = |m| {
    tile = at(m.cells, m.pos)
    if m.works >= job_limit(m) or (tile != "." and tile != ":" and tile != "=") {
        m
    } else {
        cut = tile != "."
        wake = if cut {
            List.keep_if(neighbours(m.pos), |i| wet(at(m.cells, i)) and !List.any(m.front, |p| p == i))
        } else {
            []
        }
        {
            ..m, cells: place(m.cells, m.pos, if cut { "." } else { "=" }),
            front: List.concat(m.front, wake), works: m.works + 1,
        }
    }
}

# Why a work order was refused, so no order ever fails silently.
work_refusal : Model -> Str
work_refusal = |m| {
    tile = at(m.cells, m.pos)
    if m.works >= job_limit(m) { "ERROR: no jobs left: wait for the water, or reset to retry this level." }
    else if tile == "#" { "ERROR: Rock cannot be dug: move to soil, a bank or a dry channel." }
    else if wet(tile) { "ERROR: standing water cannot be worked: bank or dig dry ground instead." }
    else if tile == "O" { "ERROR: leave the pond open: guide water into it." }
    else if tile == "V" { "ERROR: the village cannot be dug up: bank the channel before it." }
    else { "ERROR: no work possible here: move to soil, a bank or a dry channel." }
}

# Paint on first arrival. Two inflows cannot count one pond twice.
soak : Model, U64 -> Model
soak = |m, i| {
    tile = at(m.cells, i)
    if tile == "." or tile == "O" or tile == "V" {
        mark = if tile == "." { "~" } else if tile == "O" { "*" } else { "!" }
        {
            ..m, cells: place(m.cells, i, mark), front: List.append(m.front, i),
            ponds: if tile == "O" { m.ponds + 1 } else { m.ponds },
            phase: if tile == "V" { "flooded" } else { m.phase },
        }
    } else {
        m
    }
}

pulse : Model -> Model
pulse = |m|
    if m.turn < break_turn(m) {
        m
    } else {
        List.fold(m.front, { ..m, front: [] }, |acc, i| List.fold(neighbours(i), acc, soak))
    }

coords : U64 -> Str
coords = |pos| {
    x = letter(Str.to_utf8("0123456789abc"), pos % 13)
    y = pos / 13
    "${x}${y.to_str()}"
}

advance : Model, Str -> Model
advance = |m, key| {
    next = pulse({ ..m, turn: m.turn + 1 })
    # With no jobs left and no water moving, nothing can ever fill
    # the ponds again: call the drought now instead of making the
    # engineer wait out the remaining turns in a dead position.
    stranded = next.turn >= break_turn(next) and next.front == [] and next.works >= job_limit(next)
    phase =
        if next.phase == "flooded" { "flooded" }
        else if next.ponds == 2 { "irrigated" }
        else if next.turn >= turn_limit(next) or stranded { "drought" }
        else { "in_progress" }
    { ..next, phase: phase, journal: "${m.journal}${key}${coords(m.pos)}", notice: "" }
}

help_text : Str
help_text = "Commands: w/a/s/d or north/west/south/east move free; work (x) digs or banks for one job and turn; wait (z) passes a turn; reset retries this level; next, after a win, starts a harder valley; ease, after a loss, retries easier for less score. Unknown commands are ERROR and change nothing."

# Arrow glyphs / words from on-screen buttons, the text box and the
# terminal all normalize to the same tape keys. Case and the common
# word aliases are accepted so no typed command is a dead control.
normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "[^]" or key == "[w]" or key == "up" or key == "Up" or key == "UP" or key == "north" or key == "North" or key == "NORTH" or key == "n" or key == "W" { "w" }
    else if key == "<" or key == "[<]" or key == "[a]" or key == "left" or key == "Left" or key == "LEFT" or key == "west" or key == "West" or key == "WEST" or key == "A" { "a" }
    else if key == "v" or key == "[v]" or key == "[s]" or key == "down" or key == "Down" or key == "DOWN" or key == "south" or key == "South" or key == "SOUTH" or key == "S" { "s" }
    else if key == ">" or key == "[>]" or key == "[d]" or key == "right" or key == "Right" or key == "RIGHT" or key == "east" or key == "East" or key == "EAST" or key == "e" or key == "D" { "d" }
    else if key == "work" or key == "Work" or key == "WORK" or key == "[work]" or key == "[Work]" or key == "[x]" or key == "dig" or key == "bank" or key == "build" or key == "enter" or key == " " or key == "X" { "x" }
    else if key == "wait" or key == "Wait" or key == "WAIT" or key == "[wait]" or key == "[Wait]" or key == "[z]" or key == "pass" or key == "hold" or key == "Z" { "z" }
    else if key == "restart" or key == "retry" or key == "again" or key == "Reset" or key == "RESET" or key == "[reset]" or key == "[Reset]" { "reset" }
    else if key == "continue" or key == "rematch" or key == "Next" or key == "NEXT" or key == "[next]" or key == "[Next]" { "next" }
    else if key == "easier" or key == "Ease" or key == "EASE" or key == "[ease]" or key == "[Ease]" { "ease" }
    else if key == "?" or key == "Help" or key == "HELP" or key == "[help]" or key == "[Help]" { "help" }
    else { key }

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
id_cohort_base_update = |m, _pid, raw_key| {
    key = normalize(if raw_key == " " { "x" } else { Str.trim(raw_key) })
    if key == "help" {
        { ..m, notice: help_text }
    } else if key == "reset" {
        # Retry keeps the valley and the level: reset never drops
        # the difficulty the engineer has reached.
        start(m.valley, m.level, m.assist)
    } else if key == "next" {
        if m.phase == "irrigated" {
            start(m.valley + 1, if m.level >= 6 { 6 } else { m.level + 1 }, 0)
        } else {
            { ..m, notice: "ERROR: next valley is locked: fill both ponds first, or reset to retry this level." }
        }
    } else if key == "ease" {
        # Loss-ease only: never a mid-run or post-win downgrade farm.
        if m.phase == "flooded" or m.phase == "drought" {
            if m.level > 1 {
                start(m.valley, m.level - 1, 0)
            } else if m.assist < 2 {
                start(m.valley, 1, m.assist + 1)
            } else {
                { ..m, notice: "ERROR: already at maximum ease: reset to retry with this slack." }
            }
        } else {
            { ..m, notice: "ERROR: ease is only available after a loss." }
        }
    } else if m.phase != "in_progress" {
        {
            ..m,
            notice: if m.phase == "irrigated" {
                "ERROR: run over: next starts a harder valley, reset replays this level."
            } else {
                "ERROR: run over: reset retries this level, or ease for an easier retry."
            },
        }
    } else if key == "x" {
        worked = edit(m)
        if worked.works == m.works { { ..m, notice: work_refusal(m) } } else { advance(worked, key) }
    } else if key == "z" {
        advance(m, key)
    } else if key == "w" or key == "a" or key == "s" or key == "d" {
        moved = step(m.pos, key)
        if moved == m.pos {
            { ..m, notice: "ERROR: edge of the survey: no tile that way." }
        } else {
            { ..m, pos: moved, notice: "" }
        }
    } else {
        { ..m, notice: "ERROR: unknown command: try w/a/s/d, work, wait, help or reset." }
    }
}

score : Model -> U64
score = |m| {
    bonus =
        if m.phase == "irrigated" {
            500 + 250 * (m.level - 1) + 25 * (job_limit(m) - m.works) + 10 * (turn_limit(m) - m.turn) - 150 * m.assist
        } else {
            0
        }
    100 * m.ponds + bonus
}

# Grade rewards slack kept and level reached, so an exact peak
# win still out-grades a sloppy level-1 win. Losses grade on
# ponds filled. Only shown once the run is over.
grade : Model -> Str
grade = |m|
    if m.phase == "irrigated" {
        raw = (job_limit(m) - m.works) + (turn_limit(m) - m.turn) + (m.level - 1)
        merit = if raw > m.assist { raw - m.assist } else { 0 }
        if merit >= 5 and m.assist == 0 { "S" } else if merit >= 3 { "A" } else if merit >= 1 { "B" } else { "C" }
    } else if m.ponds >= 1 {
        "D"
    } else {
        "F"
    }

view : Model -> Str
view = |m| {
    title = "DELTA WORKS  Level ${m.level.to_str()}  Turn ${m.turn.to_str()}/${turn_limit(m).to_str()}  Jobs ${m.works.to_str()}/${job_limit(m).to_str()}  Score ${score(m).to_str()}"
    turns_left = turn_limit(m) - m.turn
    danger = m.phase == "in_progress"
        and List.any(m.front, |i| List.any(neighbours(i), |n| at(m.cells, n) == "V"))
    at_pond = m.phase == "in_progress"
        and List.any(m.front, |i| List.any(neighbours(i), |n| at(m.cells, n) == "O"))
    ease_available = (m.phase == "flooded" or m.phase == "drought") and (m.level > 1 or m.assist < 2)
    status =
        if m.notice != "" and danger { "${m.notice}  DANGER: water at the village gate - bank it off!" }
        else if m.notice != "" { m.notice }
        else if m.phase == "irrigated" {
            if m.level >= 6 {
                "Valley saved at peak pressure!  Score ${score(m).to_str()}  Grade ${grade(m)}  Next surveys a new valley."
            } else {
                "Valley saved!  Score ${score(m).to_str()}  Grade ${grade(m)}  Next valley is harder."
            }
        }
        else if m.phase == "flooded" { "Village flooded!  Score ${score(m).to_str()}  Grade ${grade(m)}  Reset to retry this level." }
        else if m.phase == "drought" { "Drought!  Score ${score(m).to_str()}  Grade ${grade(m)}  Reset to retry this level." }
        else if danger { "DANGER: water at the village gate - bank it off!" }
        else if m.turn + 1 == break_turn(m) { "DANGER: the dam breaks next turn. Protect V!" }
        else if m.turn < break_turn(m) { "Goal: fill both ponds, keep V dry. Dam breaks on turn ${break_turn(m).to_str()}." }
        else if m.front == [] { "No water is moving: dig beside standing water to wake it." }
        else if turns_left <= 3 { "DANGER: only ${turns_left.to_str()} turns left to fill both ponds!" }
        else if m.works >= job_limit(m) { "No jobs left: the water must finish the job. Keep V dry." }
        else if at_pond { "Water is at a pond gate: it fills on the next pulse." }
        else { "Goal: fill both ponds (${m.ponds.to_str()}/2), keep V dry. Water moves one tile per turn." }
    labels = [
        "@ survey cursor",
        ": soil    # rock",
        ". channel = bank",
        "S dam     ~ water",
        "O pond    * full",
        "V village ! flood",
        "",
        "Fill both ponds",
        "Keep V dry",
    ]
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            i = 13 * y + x
            mark = if m.pos == i { "@" } else { at(m.cells, i) }
            "${s}${mark}"
        })
        "${acc}\n ${line}   ${at(labels, y)}"
    })
    tile = at(m.cells, m.pos)
    hint =
        if m.phase == "irrigated" {
            if m.level >= 6 { "next for a new valley, reset to replay level 6" }
            else { "next for a harder valley, reset to replay this level" }
        }
        else if ease_available { "reset to retry this level, ease for an easier retry" }
        else if m.phase != "in_progress" { "reset to retry this level" }
        else if m.works >= job_limit(m) { "No jobs left - wait or reset" }
        else if tile == "." { "work: raise bank (1 job + 1 turn)" }
        else if tile == ":" or tile == "=" { "work: dig channel (1 job + 1 turn)" }
        else { "No work here - move to soil, a bank or a dry channel" }
    info = "Ponds ${m.ponds.to_str()}/2   @ on ${tile}   ${hint}"
    goal_line = "GOAL: fill both ponds (${m.ponds.to_str()}/2), keep V dry by turn ${turn_limit(m).to_str()}."
    danger_line =
        if m.phase == "flooded" { "DANGER: village flooded." }
        else if m.phase == "drought" { "DANGER: drought - ponds unfilled." }
        else if m.phase == "irrigated" { "DANGER: none - valley saved." }
        else if danger { "DANGER: water at the village gate - bank it off!" }
        else if m.turn + 1 == break_turn(m) { "DANGER: the dam breaks next turn. Protect V!" }
        else if m.turn < break_turn(m) { "DANGER: dam breaks on turn ${break_turn(m).to_str()}." }
        else if m.front == [] { "DANGER: no water is moving." }
        else if turns_left <= 3 { "DANGER: only ${turns_left.to_str()} turns left!" }
        else if m.works >= job_limit(m) { "DANGER: no jobs left." }
        else { "DANGER: none right now." }
    score_line = "SCORE: ${score(m).to_str()}"
    grade_line =
        if m.phase == "in_progress" { "GRADE: - (S/A/B/C for a win, D/F for a loss)" }
        else { "GRADE: ${grade(m)}" }
    journal_bytes = Str.to_utf8(m.journal)
    journal_len = List.len(journal_bytes)
    feedback_line =
        if journal_len == 0 { "FEEDBACK: no orders yet; movement is free, work/wait cost a turn." }
        else {
            "FEEDBACK: last order ${letter(journal_bytes, journal_len - 3)} at ${letter(journal_bytes, journal_len - 2)}${letter(journal_bytes, journal_len - 1)}; ponds ${m.ponds.to_str()}/2, jobs ${m.works.to_str()}/${job_limit(m).to_str()}."
        }
    # The bracketed row is the declared button deck: every token is
    # a command update accepts verbatim, and only live commands are
    # offered - no edge move, no work without a job or workable tile,
    # no next before a win, no ease before a loss (or past its cap).
    can_work = m.works < job_limit(m) and (tile == "." or tile == ":" or tile == "=")
    b_w = if step(m.pos, "w") != m.pos { " [^]" } else { "" }
    b_a = if step(m.pos, "a") != m.pos { " [<]" } else { "" }
    b_s = if step(m.pos, "s") != m.pos { " [v]" } else { "" }
    b_d = if step(m.pos, "d") != m.pos { " [>]" } else { "" }
    b_work = if can_work { " [work]" } else { "" }
    buttons =
        if m.phase == "irrigated" { "Buttons: [next] [reset] [help]" }
        else if m.phase != "in_progress" {
            if ease_available { "Buttons: [reset] [ease] [help]" } else { "Buttons: [reset] [help]" }
        }
        else { "Buttons:${b_w}${b_a}${b_s}${b_d}${b_work} [wait] [help] [reset]" }
    keys_line = "Type w/a/s/d, x or z, or the words north/west/south/east, work, wait, help, reset, next after a win, ease after a loss. Moving is free; work or wait costs one turn."
    "${title}\n${status}${board}\n${info}\n${goal_line}\n${danger_line}\n${score_line}\n${grade_line}\n${feedback_line}\n${buttons}\n${keys_line}"
}


layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Hash the row-major simulation and cursor, independent of the route
# taken by the engineer or the order in which fronts were discovered.
# Level 1 keeps its legacy hash; harder levels tag theirs.
state_hash : Model -> U64
state_hash = |m| {
    board = List.fold(m.cells, "", |s, tile| "${s}${tile}")
    level_tag = if m.level > 1 { "/L${m.level.to_str()}" } else { "" }
    assist_tag = if m.assist > 0 { "/A${m.assist.to_str()}" } else { "" }
    text = "${board}${m.valley.to_str()}${coords(m.pos)}/${m.turn.to_str()}/${m.works.to_str()}/${m.ponds.to_str()}/${m.phase}${level_tag}${assist_tag}"
    List.fold(Str.to_utf8(text), 17, |n, b| (n * 257 + b.to_u64()) % 1000000007)
}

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
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    summary = "Delta Works level ${m.level.to_str()} ${m.phase}, ${m.ponds.to_str()}/2 ponds in ${m.turn.to_str()} turns"
    result = RocJson.Object([
        { key: "app_id", value: RocJson.String("delta-works") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("engineer")]) },
        { key: "score", value: RocJson.Number(score(m).to_str()) },
        { key: "outcome", value: RocJson.String(m.phase) },
        { key: "summary", value: RocJson.String(summary) },
    ])
    doc = RocJson.Object([
        { key: "turn", value: RocJson.Number(m.turn.to_str()) },
        { key: "works", value: RocJson.Number(m.works.to_str()) },
        { key: "ponds", value: RocJson.Number(m.ponds.to_str()) },
        { key: "level", value: RocJson.Number(m.level.to_str()) },
        { key: "assist", value: RocJson.Number(m.assist.to_str()) },
        { key: "job_limit", value: RocJson.Number(job_limit(m).to_str()) },
        { key: "turn_limit", value: RocJson.Number(turn_limit(m).to_str()) },
        { key: "state_hash", value: RocJson.Number(state_hash(m).to_str()) },
        { key: "app_result", value: result },
    ])
    match RocJson.encode(doc) {
        Ok(s) => s
        Err(_) => crash "delta-works uses only fixed labels and bounded numbers"
    }
}

# D1 + valley + cursor + (order, x, y) per paid turn. Invalid actions
# and unlimited free movement never grow the save beyond 69 bytes.
# Levels above 1 append an additive L<level> suffix and level-1
# assist appends L1A<assist> (no legacy byte is ever "L" or "A": the
# journal holds only x/z and coordinates), so every legacy snapshot,
# plain or L-suffixed, still restores exactly as before. The notice
# is transient feedback and is not saved; restoring clears it.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    suffix =
        if m.assist > 0 { "L${m.level.to_str()}A${m.assist.to_str()}" }
        else if m.level > 1 { "L${m.level.to_str()}" }
        else { "" }
    "D1${m.valley.to_str()}${coords(m.pos)}${m.journal}${suffix}"
}

digit : List(U8), U64 -> U64
digit = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 48 and b <= 57 { b.to_u64() - 48 }
        else if b >= 97 and b <= 99 { b.to_u64() - 87 }
        else { 13 }
    Err(_) => 13
}

position : Model, List(U8), U64 -> Model
position = |m, bytes, i| {
    x = digit(bytes, i)
    y = digit(bytes, i + 1)
    if x < 13 and y < 9 and m.phase == "in_progress" { { ..m, pos: y * 13 + x } } else { m }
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
    n = List.len(bytes)
    assist_suffixed = n >= 9 and letter(bytes, n - 2) == "A" and letter(bytes, n - 4) == "L"
    level_suffixed = !assist_suffixed and n >= 7 and letter(bytes, n - 2) == "L"
    level =
        if assist_suffixed { digit(bytes, n - 3) }
        else if level_suffixed { digit(bytes, n - 1) }
        else { 1 }
    assist = if assist_suffixed { digit(bytes, n - 1) } else { 0 }
    base_n = if assist_suffixed { n - 4 } else if level_suffixed { n - 2 } else { n }
    if base_n < 5 or base_n > 65 or base_n % 3 != 2 or level < 1 or level > 6 or assist > 2 or (assist > 0 and level > 1) {
        init(0)
    } else {
        indices = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(indices, start(digit(bytes, 2), level, assist), |m, i|
            if i >= 5 and i < base_n and i % 3 == 2 {
                update(position(m, bytes, i + 1), 1, letter(bytes, i))
            } else {
                m
            }
        )
        candidate = position(replay, bytes, 3)
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

# Independent synchronous full-grid pass for tests. Read only the old
# map, including on the pulse that releases the dam. Never consult front.
reference : List(Str) -> List(Str)
reference = |cells|
    List.map_with_index(cells, |tile, i| {
        reaches = (i >= 13 and wet(at(cells, i - 13)))
            or (i < 104 and wet(at(cells, i + 13)))
            or (i % 13 > 0 and wet(at(cells, i - 1)))
            or (i % 13 < 12 and wet(at(cells, i + 1)))
        if !reaches { tile }
        else if tile == "." { "~" }
        else if tile == "O" { "*" }
        else if tile == "V" { "!" }
        else { tile }
    })

keys : Str -> List(Str)
keys = |tape| {
    bytes = Str.to_utf8(tape)
    List.map_with_index(bytes, |_b, i| letter(bytes, i))
}

play : Model, Str -> Model
play = |start_model, tape| List.fold(keys(tape), start_model, |m, k| update(m, 1, k))

agrees : U64, Str -> Bool
agrees = |seed, tape| {
    report = List.fold(keys(tape), { game: init(seed), ok: Bool.True }, |prev, k| {
        m = prev.game
        next = update(m, 1, k)
        valid = if m.turn == next.turn {
            next.cells == m.cells
        } else {
            changed = if k == "x" { edit(m) } else { m }
            expected = if next.turn >= break_turn(next) { reference(changed.cells) } else { changed.cells }
            filled = List.len(List.keep_if(expected, |p| p == "*"))
            expected == next.cells and next.ponds == filled
        }
        { game: next, ok: prev.ok and valid }
    })
    report.ok
}

route = "xsssdxaassxddddsxzzzzzzzzzzz"
won = play(init(0), route)
flooded = play(init(0), "zzzzzzzzzzzzz")

expect {
    start_game = init(0)
    refused = update(start_game, 0, "tick")
    play(start_game, "da") == start_game
        and refused.notice != ""
        and refused.turn == 0
        and refused.cells == start_game.cells
        and play(start_game, "wx").turn == 0
        and Str.contains(play(start_game, "wx").notice, "Rock")
}
expect step(13, "a") == 13 and step(12, "d") == 12 and step(117 - 1, "s") == 116
expect {
    calm = play(init(0), "zz")
    burst = update(calm, 1, "z")
    at(calm.cells, 53) == "." and at(burst.cells, 53) == "~" and at(burst.cells, 54) == "."
}
expect {
    held = play(init(0), "aaaaasssxzzz")
    reopened = update(held, 1, "x")
    held.front == [] and reopened.front == [53] and at(reopened.cells, 53) == "~"
}
expect {
    spent = play(init(0), "xxxxxx")
    refused = update(spent, 1, "x")
    spent.works == 6 and refused.works == 6 and refused.turn == spent.turn and refused.notice != ""
}
expect {
    loss = flooded
    after = play(loss, "dxz")
    loss.turn == 13 and loss.phase == "flooded" and after.phase == "flooded"
        and after.turn == loss.turn and after.cells == loss.cells and after.notice != ""
}
expect {
    dry = play(init(0), "aaaaasssxzzzzzzzzzzzzzzzzz")
    dry.phase == "drought" and List.len(Str.to_utf8(snapshot(dry))) == 59 and restore(snapshot(dry)) == dry
}
expect {
    # No jobs and no moving water is a dead position: drought is
    # called on turn 6 instead of waiting out the clock.
    stranded = play(init(0), "aaaaasssxwwwxxxxx")
    stranded.phase == "drought" and stranded.turn == 6 and stranded.works == 6
        and restore(snapshot(stranded)) == stranded
}
expect won.phase == "irrigated" and won.turn == 15 and won.works == 4 and won.ponds == 2 and score(won) == 780
expect Str.contains(records(won), "\"score\":780") and update(won, 1, "reset") == init(0)
expect agrees(0, route) and agrees(0, "aaaaasssxzzzxzzzzzzzzzzzzz")
expect List.all([0, 1, 2, 3], |seed| agrees(seed, "zzzzzzzzzzzzzz"))
expect {
    early = play(init(0), "xz")
    late = play(init(0), "zx")
    snapshot(early) != snapshot(late) and state_hash(early) == state_hash(late) and state_hash(early) != state_hash(init(0))
}
expect {
    partial = play(init(0), "xsssdxaassxddddsxzzzda")
    play(restore(snapshot(partial)), "zzzzzzzz") == won and restore(snapshot(won)) == won
}
expect List.all([0, 1, 2, 3], |seed| {
    mid = play(init(seed), "xzzzzdaaw")
    restore(snapshot(mid)) == mid
})
expect play(init(0), ">v") == play(init(0), "ds") and update(init(0), 1, "work") == play(init(0), "x")
expect {
    # Word aliases, capitals and padded terminal input all drive
    # the same commands as the single keys and the button deck.
    update(init(0), 1, "north") == play(init(0), "w")
        and update(init(0), 1, "East") == play(init(0), "d")
        and update(init(0), 1, " wait ") == play(init(0), "z")
        and update(init(0), 1, "X") == play(init(0), "x")
        and update(init(0), 1, "Z") == play(init(0), "z")
        and update(init(0), 1, "help").notice != ""
        and update(init(0), 1, "help").turn == 0
}
expect {
    edge = play(init(0), "aaaaaaa")
    edge.pos == 13 and edge.notice != "" and edge.turn == 0
}
expect {
    # The declared button row is state-aware: only live commands
    # are offered, in play, after a win and after a loss.
    Str.contains(view(init(0)), "Buttons: [^] [<] [v] [>] [work] [wait] [help] [reset]")
        and !Str.contains(view(init(0)), "[next]")
        and Str.contains(view(won), "Buttons: [next] [reset] [help]")
        and !Str.contains(view(won), "[work]")
        and Str.contains(view(flooded), "Buttons: [reset] [ease] [help]")
        and !Str.contains(view(flooded), "[work]")
        and !Str.contains(view(flooded), "[next]")
}
expect {
    # Next is an escalating rematch, and reset keeps the level.
    harder = update(won, 1, "next")
    harder.valley == 1 and harder.level == 2 and job_limit(harder) == 5 and turn_limit(harder) == 17
        and update(play(harder, "z"), 1, "reset") == harder
        and update(init(0), 1, "next").notice != ""
        and update(init(0), 1, "next").phase == "in_progress"
        and update(flooded, 1, "next").notice != ""
}
expect {
    # Level 4 is still winnable by the same route, exactly inside
    # its four jobs and fifteen turns, and still losable.
    peak_won = play(start(0, 4, 0), route)
    peak_lost = play(start(0, 4, 0), "zzzzzzzzzzzzz")
    peak_won.phase == "irrigated" and peak_won.turn == 15 and peak_won.works == 4
        and score(peak_won) == 1450
        and peak_lost.phase == "flooded"
        and update(peak_won, 1, "next").level == 5
}
expect {
    # Harder levels snapshot with the additive suffix and restore
    # exactly; a legacy level-1 save restores as level 1.
    harder = play(update(won, 1, "next"), "z")
    Str.contains(snapshot(harder), "L2") and restore(snapshot(harder)) == harder
        and restore("D1161") == init(1)
        and restore("${snapshot(won)}L1") == init(0)
        and restore("${snapshot(won)}L9") == init(0)
}
expect Str.contains(view(play(init(0), "zzzzzzzzzzzz")), "DANGER")
expect restore("D1100x00") == init(0) and restore("D2100") == init(0) and restore("D11c9") == init(0)
expect restore("${snapshot(won)}z97") == init(0) and restore("D11") == init(0)

expect {
    # Levels 5 and 6 break the dam earlier instead of going flat:
    # the same route still wins exactly at the limit, waiting
    # still floods (sooner), and next caps at level 6.
    l5_won = play(start(0, 5, 0), route)
    break_turn(start(0, 5, 0)) == 2 and break_turn(start(0, 6, 0)) == 1
        and l5_won.phase == "irrigated" and l5_won.turn == 14 and score(l5_won) == 1700
}
expect {
    l6_won = play(start(0, 6, 0), route)
    l6_won.phase == "irrigated" and l6_won.turn == 13 and score(l6_won) == 1950
        and grade(l6_won) == "S" and grade(won) == "S" and grade(flooded) == "F"
}
expect {
    l6_won = play(start(0, 6, 0), route)
    l6_lost = play(start(0, 6, 0), "zzzzzzzzzzz")
    l6_lost.phase == "flooded" and l6_lost.turn == 11
        and update(l6_won, 1, "next").level == 6
        and Str.contains(view(start(0, 6, 0)), "DANGER: the dam breaks next turn")
}
expect {
    l6_won = play(start(0, 6, 0), route)
    # Trailing waits after the win set a run-over notice; the
    # transient notice is not saved, everything else restores.
    restore(snapshot(l6_won)) == { ..l6_won, notice: "" }
        and restore("${snapshot(won)}L7") == init(0)
}
expect {
    # Button-only path: the declared deck tokens verbatim, brackets
    # and all, play the whole game to a win; all-caps words and
    # bracketed words drive the same commands in the text box.
    deck = ["[work]", "[v]", "[v]", "[v]", "[>]", "[work]", "[<]", "[<]", "[v]", "[v]", "[work]", "[>]", "[>]", "[>]", "[>]", "[v]", "[work]"]
    dug = List.fold(deck, init(0), |m, k| update(m, 1, k))
    button_won = List.fold(["[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]"], dug, |m, k| update(m, 1, k))
    button_won == won
        and update(init(0), 1, "WORK") == play(init(0), "x")
        and update(init(0), 1, "[Wait]") == play(init(0), "z")
        and update(init(0), 1, "NORTH") == play(init(0), "w")
        and update(won, 1, "[next]").level == 2
        and update(won, 1, "RESET") == init(0)
        and Str.contains(view(won), "Grade S")
        and Str.contains(view(flooded), "Grade F")
}

expect {
    # Junk (including quit/hint, which are not commands) is an ERROR
    # with zero gameplay change; help and reset cannot farm score.
    base = init(0)
    List.all(["quit", "hint", "ww", "", "workk", "reset!", "nextt"], |k| {
        r = update(base, 1, k)
        r.turn == 0 and r.pos == base.pos and r.cells == base.cells
            and snapshot(r) == snapshot(base) and score(r) == 0
            and Str.contains(view(r), "ERROR:")
    })
        and snapshot(update(won, 1, "quit")) == snapshot(won)
        and score(update(won, 1, "help")) == score(won)
        and score(update(won, 1, "reset")) == 0
        and update(base, 1, "ease").notice != ""
        and snapshot(update(base, 1, "ease")) == snapshot(base)
}
expect {
    # Buttons are verbatim and state-aware down to the tile: no edge
    # move, no work on rock or with no jobs, ease only after a loss.
    Str.contains(view(play(init(0), "aaaaaaa")), "Buttons: [^] [v] [>] [wait] [help] [reset]")
        and Str.contains(view(play(init(0), "w")), "Buttons: [<] [v] [>] [wait] [help] [reset]")
        and !Str.contains(view(play(init(0), "xxxxxx")), "[work]")
        and Str.contains(view(play(init(0), "xxxxxx")), "[wait]")
        and !Str.contains(view(init(0)), "[ease]")
        and update(flooded, 1, "[ease]").assist == 1
}
expect {
    # Loss-ease at level 1: bounded slack, score penalty, grade cap,
    # additive snapshot, cleared by next; max ease refuses as ERROR.
    eased = update(flooded, 1, "ease")
    eased_won = play(eased, route)
    eased.level == 1 and eased.assist == 1 and job_limit(eased) == 7 and turn_limit(eased) == 19
        and Str.contains(snapshot(eased), "L1A1") and restore(snapshot(eased)) == eased
        and eased_won.phase == "irrigated" and score(eased_won) == 665 and grade(eased_won) == "A"
        and update(eased_won, 1, "next").assist == 0
        and update(eased_won, 1, "next").level == 2
}
expect {
    # Ease caps at +2 and then leaves the deck; above level 1 it
    # drops a level instead. Forged assist suffixes do not restore.
    e1 = update(flooded, 1, "ease")
    e2 = update(play(e1, "zzzzzzzzzzzzz"), 1, "ease")
    maxed = play(e2, "zzzzzzzzzzzzz")
    refused = update(maxed, 1, "ease")
    l2_lost = play(start(0, 2, 0), "zzzzzzzzzzzzz")
    e2.assist == 2 and maxed.phase == "flooded"
        and refused.assist == 2 and Str.contains(view(refused), "ERROR:")
        and Str.contains(view(maxed), "Buttons: [reset] [help]")
        and !Str.contains(view(maxed), "[ease]")
        and update(l2_lost, 1, "ease").level == 1
        and update(l2_lost, 1, "ease").assist == 0
        and restore("D1061L1A0") == init(0)
        and restore("D1061L2A1") == init(0)
        and restore("D1061L1A3") == init(0)
}
expect {
    # GOAL/DANGER/SCORE/GRADE/FEEDBACK lines are always present, and
    # every grade band is reachable (S/A/B/C wins, D/F losses).
    Str.contains(view(init(0)), "GOAL: fill both ponds (0/2)")
        and Str.contains(view(init(0)), "DANGER: dam breaks on turn 3.")
        and Str.contains(view(init(0)), "SCORE: 0")
        and Str.contains(view(init(0)), "GRADE: -")
        and Str.contains(view(won), "SCORE: 780")
        and Str.contains(view(won), "GRADE: S")
        and Str.contains(view(won), "DANGER: none - valley saved.")
        and Str.contains(view(flooded), "GRADE: F")
        and Str.contains(view(play(init(0), "z")), "FEEDBACK: last order z at 61")
        and grade({ ..won, works: 4, turn: 17 }) == "A"
        and grade({ ..won, works: 5, turn: 18 }) == "B"
        and grade({ ..won, works: 6, turn: 18 }) == "C"
        and grade({ ..flooded, ponds: 1 }) == "D"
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
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
