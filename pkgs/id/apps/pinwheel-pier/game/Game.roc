import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Sideways momentum is 0 left, 1 still, 2 right. The two paths share a
# tilt and flipper pulse. Resolve both contacts before charging a round.
Marble : { x : U64, y : U64, roll : U64, up : Bool }
Step : { ball : Marble, points : U64, drained : Bool }
Model : {
    difficulty : Str,
    refused_caps : List(Str),
    shift : U64,
    a : Marble,
    b : Marble,
    rounds : U64,
    score : U64,
    cool : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    notice : Str,
    paused : Bool,
    endless_mode : Bool,
    wave : U64,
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

serve : U64 -> Marble
serve = |x| { x: x, y: 1, roll: 1, up: Bool.False }

init : U64 -> Model
init = |seed| {
    difficulty: "normal",
    refused_caps: [],
    shift: seed % 2,
    a: serve(4),
    b: serve(10),
    rounds: 3,
    score: 0,
    cool: 0,
    ticks: 0,
    pending: "",
    tape: "",
    phase: "in_progress",
    notice: "Goal 16 in 64 beats. Brake serves; flip at row 7",
    paused: Bool.False,
    endless_mode: Bool.False,
    wave: 1,
}

pin : U64, U64, U64 -> Str
pin = |shift, x, y|
    if y == 0 and (x == 5 or x == 9) { "*" }
    else if (y == 3 and x == 4) or (y == 5 and x == 8) { ">" }
    else if (y == 3 and x == 10) or (y == 5 and x == 6) { "<" }
    else if y == 4 and (x == 1 or x == 13) { "^" }
    else if shift == 1 and y == 4 and (x == 6 or x == 8) { "^" }
    else { "." }

roll : U64, Str -> U64
roll = |v, key|
    if key == "a" and v > 0 { v - 1 }
    else if key == "d" and v < 2 { v + 1 }
    else if key == "s" { 1 }
    else { v }

advance : U64, Marble, Str, Bool -> Step
advance = |shift, ball, key, flip| {
    v = roll(ball.roll, key)
    bounce = (ball.x == 0 and v == 0) or (ball.x == 14 and v == 2)
    side = if bounce { 2 - v } else { v }
    x = if side == 0 { ball.x - 1 } else if side == 2 { ball.x + 1 } else { ball.x }
    y = if ball.up and ball.y > 0 { ball.y - 1 } else { ball.y + 1 }
    hit = pin(shift, x, y)
    vx = if hit == ">" { 2 } else if hit == "<" { 0 } else { side }
    up = y == 8 or hit == "^" or (ball.up and y > 0)
    points = if y == 8 and flip { 2 } else if hit == "." { 0 } else { 1 }
    { ball: { x: x, y: y, roll: vx, up: up }, points: points, drained: y == 8 and !flip }
}

# Beats until this marble drains if never tilted/flipped (99 = 16+).
# Powers the paid hint; springs/arrows are simulated exactly.
drain_in : U64, Marble, U64 -> U64
drain_in = |shift, ball, fuel|
    if ball.y == 8 { 0 }
    else if fuel == 0 { 99 }
    else { 1 + drain_in(shift, advance(shift, ball, ".", Bool.False).ball, fuel - 1) }

beats_label : U64 -> Str
beats_label = |n| if n >= 99 { "16+" } else { n.to_str() }

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or m.paused or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        key = first_key(m.pending)
        flip = key == "x" and m.cool == 0
        a = advance(m.shift, m.a, key, flip)
        b = advance(m.shift, m.b, key, flip)
        drain = a.drained or b.drained
        rounds = if drain { m.rounds - 1 } else { m.rounds }
        gained = a.points + b.points
        raw = m.score + gained
        # Hint is tape-recorded as "h": it spends this beat and one
        # point (floored at zero), so snapshots replay it exactly.
        points = if key == "h" and raw > 0 { raw - 1 } else { raw }
        ticks = m.ticks + 1
        # Escalation: after beat 32 the flipper recharges in 8, not 6.
        cool = if drain { 0 } else if flip { if m.ticks >= 32 or m.wave > 1 { 8 } else { 6 } } else if m.cool > 0 { m.cool - 1 } else { 0 }
        goal_pts = 16 * m.wave
        endless_clear = m.endless_mode and points >= goal_pts
        # Reaching 16 wins in standard mode; in endless mode it advances the wave preserving score & rounds.
        phase =
            if points >= goal_pts and !m.endless_mode { "jackpot" }
            else if !endless_clear and rounds == 0 { "drained" }
            else if !endless_clear and ticks == 64 { "closed" }
            else { "in_progress" }
        hint_cost = if raw > 0 { "-1pt+beat" } else { "beat only" }
        da = drain_in(m.shift, a.ball, 16)
        db = drain_in(m.shift, b.ball, 16)
        danger = (a.ball.y == 7 and !a.ball.up) or (b.ball.y == 7 and !b.ball.up)
        # A hint paid on a drain/result beat yields no forecast; say so
        # instead of silently swallowing the point.
        hint_note = if key == "h" { " (hint paid, no forecast)" } else { "" }
        next_wave = if endless_clear { m.wave + 1 } else { m.wave }
        next_shift = if endless_clear { 1 - m.shift } else { m.shift }
        next_ticks = if endless_clear { 0 } else { ticks }
        notice =
            if endless_clear { "Wave ${next_wave.to_str()}! Tempo faster, score ${points.to_str()} & ${rounds.to_str()} rounds kept" }
            else if phase == "drained" { "Drained out! [Next] other table [Reset]${hint_note}" }
            else if phase == "closed" { "Pier closed. [Next] other table [Reset]${hint_note}" }
            else if phase == "jackpot" { "Jackpot! [Next] other table [Reset]${hint_note}" }
            else if a.drained and b.drained { "Twin drain! One round lost, ${rounds.to_str()} left${hint_note}" }
            else if drain { "Drain! One round lost, ${rounds.to_str()} left${hint_note}" }
            else if key == "h" { "${if da == 1 or db == 1 { "DANGER " } else { "" }}Hint (${hint_cost}): A in ${beats_label(da)}, B in ${beats_label(db)}; flip ${if cool == 0 { "ready" } else { "recharging ${cool.to_str()}" }}" }
            else if danger and cool > 0 { "DANGER row 7, flip recharging ${cool.to_str()}: drains next beat" }
            else if danger { "DANGER row 7: Flip now to save the round" }
            else if flip and (a.ball.y == 8 or b.ball.y == 8) { "Saved! Two points per catch" }
            else if key == "x" and m.cool > 0 { "Flip recharging: ${cool.to_str()} beats left, press spent" }
            else if flip { "Early flip! Wait for row 7" }
            else if ticks == 32 { "Halfway: tempo up, flip recharge 8 from now" }
            else if gained > 0 { "+${gained.to_str()} points, ${(if goal_pts > points { goal_pts - points } else { 0 }).to_str()} to jackpot" }
            else { "Pins +1, catches +2; ${(if goal_pts > points { goal_pts - points } else { 0 }).to_str()} to jackpot, ${rounds.to_str()} rounds left" }
        next_pair = (drain and phase == "in_progress") or endless_clear
        {
            ..m,
            shift: next_shift,
            a: if next_pair { serve(4) } else { a.ball },
            b: if next_pair { serve(10) } else { b.ball },
            rounds: rounds,
            score: points,
            cool: if endless_clear { 0 } else { cool },
            ticks: next_ticks,
            phase: phase,
            notice: notice,
            pending: if phase != "in_progress" { "" } else { rest_keys(m.pending) },
            tape: "${m.tape}${if key == "" { "." } else { key }}",
            wave: next_wave,
        }
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "s" or key == "x" or key == "h"

# Inputs queue three deep so a tilt+flip between beats is not dropped;
# the tape still records one canonical key per beat.
first_key : Str -> Str
first_key = |pending| RocText.text_of(List.take_first(Str.to_utf8(pending), 1))

rest_keys : Str -> Str
rest_keys = |pending| RocText.text_of(List.drop_first(Str.to_utf8(pending), 1))

# Case-insensitive dispatch: button labels, the text box and a Quake
# terminal all reach the same command ("Flip" == "FLIP" == "x").
lower : Str -> Str
lower = |key| RocText.text_of(List.map(Str.to_utf8(key), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

# Text boxes and terminals add stray whitespace (" Flip\n"); trim it.
# A lone space is the flip key itself, so update keeps it untrimmed.
blank : U8 -> Bool
blank = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_left : List(U8) -> List(U8)
trim_left = |bytes|
    match List.first(bytes) {
        Ok(b) => if blank(b) { trim_left(List.drop_first(bytes, 1)) } else { bytes }
        Err(_) => bytes
    }

trim_right : List(U8) -> List(U8)
trim_right = |bytes|
    match List.last(bytes) {
        Ok(b) => if blank(b) { trim_right(List.drop_last(bytes, 1)) } else { bytes }
        Err(_) => bytes
    }

trim : Str -> Str
trim = |key| RocText.text_of(trim_right(trim_left(Str.to_utf8(key))))

canonical : Str -> Str
canonical = |key| {
    k = lower(key)
    if k == "left" or k == "arrowleft" or k == "<" or k == "←" { "a" }
    else if k == "right" or k == "arrowright" or k == ">" or k == "→" { "d" }
    else if k == "down" or k == "arrowdown" or k == "brake" or k == "serve" or k == "launch" or k == "↓" { "s" }
    else if k == "flip" or k == "enter" or k == "space" or k == " " or k == "up" or k == "arrowup" or k == "↑" { "x" }
    else if k == "hint" { "h" }
    else { k }
}

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    a = m.a.x == x and m.a.y == y
    b = m.b.x == x and m.b.y == y
    if a and b { "8" }
    else if a { "A" }
    else if b { "B" }
    else if y == 8 { if m.cool > 0 { "=" } else { "~" } }
    else { pin(m.shift, x, y) }
}

heading : Marble -> Str
heading = |ball| {
    dx = if ball.roll == 0 { "<" } else if ball.roll == 2 { ">" } else { "|" }
    dy = if ball.up { "^" } else { "v" }
    "${dx}${dy}"
}

queue_label : Str -> Str
queue_label = |pending|
    if pending == "" { "-" }
    else {
        names = List.map(Str.to_utf8(pending), |b|
            if b == 97 { "Left" } else if b == 100 { "Right" } else if b == 115 { "Brake" } else if b == 120 { "Flip" } else if b == 104 { "Hint" } else { "?" })
        Str.join_with(names, "+")
    }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, y| {
        cells = List.map_with_index(List.repeat("", 15), |_v, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "${y.to_str()}|${line}|"
    })
    grid = Str.join_with(rows, "\n")
    left = 64 - m.ticks
    flip = if m.cool == 0 { "ready" } else { "recharging ${m.cool.to_str()}" }
    queued = queue_label(m.pending)
    # State-aware deck: no dead buttons. Next only exists after a
    # result; game keys only exist while the table is live.
    buttons = if m.paused { "Buttons: [Resume] [Help] [Reset]" } else if m.phase == "in_progress" { "Buttons: [Left] [Right] [Brake] [Flip] [Hint] [Help] [Reset]" } else { "Buttons: [Next] [Reset] [Help]" }
    footer = if m.paused { "PAUSED - P/resume continue, Reset replays table" } else if m.phase == "in_progress" { "Keys A/D/S/X/H/P, arrows, space=flip; Next after a result" } else { "Next = other table, Reset = replay this table" }
    goal_pts = 16 * m.wave
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    wave_tag = if m.endless_mode { "  Wave ${m.wave.to_str()}" } else { "" }
    "PINWHEEL PIER   ${m.score.to_str()}/${goal_pts.to_str()}${wave_tag}   Rounds ${m.rounds.to_str()}   Beats left ${left.to_str()}${pause_tag}\nGoal ${goal_pts.to_str()} before 3rd drain or beat 64. Tempo ${tempo(m).to_str()}ms\n${grid}\nA ${heading(m.a)}  B ${heading(m.b)}   Flip ${flip}   Queued ${queued}\n${m.notice}\n${buttons}\n${footer}\nPins +1 catch +2; * ^ <> pins, 8=both; flip recharge 6/8"
}

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.wave)

id_raw_records : Model -> Str
id_raw_records = |m| {
    points = m.score.to_str()
    "{\"rounds\":${m.rounds.to_str()},\"ticks\":${m.ticks.to_str()},\"score\":${points},\"app_result\":{\"app_id\":\"pinwheel-pier\",\"result_kind\":\"completion\",\"players\":[\"roller\"],\"outcome\":\"${m.phase}\",\"score\":${points},\"summary\":\"${points} points, ${m.phase}\"}}"
}

queue : Model, Str -> Model
queue = |m, key| {
    k = canonical(key)
    if m.phase == "in_progress" and command(k) and List.len(Str.to_utf8(m.pending)) < 3 {
        { ..m, pending: "${m.pending}${k}" }
    } else if m.phase == "in_progress" and command(k) {
        { ..m, notice: "Queue full (3), wait for the beat" }
    } else { m }
}

clock : Str -> Bool
clock = |key|
    match RocJson.decode(key) {
        Ok(doc) => match RocJson.get(doc, "cap") {
            Ok(cap) => match RocJson.as_string(cap) {
                Ok(name) => name == "time.tick"
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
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
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key|
    if List.len(Str.to_utf8(key)) > 512 {
        { ..m, notice: "Command too long; use the Buttons row" }
    } else {
        lowered = lower(key)
        k = if lowered == " " { lowered } else { trim(lowered) }
        if k == "" { { ..m, notice: "Empty command; use the Buttons row below" } }
        else if k == "help" or k == "?" {
            if m.phase != "in_progress" { { ..m, notice: "Next: other table. Reset: replay this table" } }
            else { { ..m, notice: "Left/Right tilt, Brake serve, Flip at row 7, Pause p, Hint -1pt" } }
        } else if k == "reset" { init(m.shift) }
        else if Cohort.is_endless_cmd(key) {
            { ..m, endless_mode: Bool.True, notice: "Endless mode active: waves escalate forever!" }
        } else if k == "p" or k == "pause" or k == "[pause]" or k == "resume" or k == "[resume]" {
            if m.phase != "in_progress" { { ..m, notice: "Round over: Next other table, Reset replay" } }
            else if k == "resume" or k == "[resume]" or m.paused { { ..m, paused: Bool.False, notice: "Resumed" } }
            else { { ..m, paused: Bool.True, notice: "PAUSED - press [p] or resume to continue" } }
        } else if k == "tick" or k == "time.tick" or clock(key) {
            if m.paused { m }
            else if k == "tick" and m.phase == "in_progress" and m.ticks == 0 and m.pending == "" {
                { ..m, notice: "Serve first: Brake straight, Left/Right tilt, or Flip" }
            } else { tick(m) }
        } else if m.paused {
            { ..m, notice: "PAUSED - press [p] or resume to continue" }
        } else if k == "next" {
            if m.phase != "in_progress" { init(1 - m.shift) }
            else { { ..m, notice: "Next opens after a result; Reset reopens table" } }
        } else if command(canonical(k)) {
            if m.phase != "in_progress" { { ..m, notice: "Round over: Next other table, Reset replay" } }
            else { queue(m, k) }
        } else { { ..m, notice: "Unknown command; use the Buttons row below" } }
    }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

# Escalation: the beat quickens at halfway, near closing, and on higher endless waves.
tempo : Model -> U64
tempo = |m| {
    base = if m.ticks >= 48 { 300 } else if m.ticks >= 32 { 360 } else { 430 }
    wave_drop = if m.wave > 1 { (m.wave - 1) * 30 } else { 0 }
    if wave_drop + 200 >= base { 200 } else { base - wave_drop }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase != "in_progress" or m.paused or (m.ticks == 0 and m.pending == "") { "{}" }
    else {
        base_ms = tempo(m)
        ms = if m.difficulty == "easy" { base_ms + 60 }
            else if m.difficulty == "hard" { if base_ms > 160 { base_ms - 40 } else { 120 } }
            else if m.difficulty == "insane" { if base_ms > 200 { base_ms - 80 } else { 120 } }
            else { base_ms }
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
    }

# Canonical replay has a version tag, course digit, queued keys and
# one byte per completed beat ("h" = paid hint). No supplied score/timer.
# P2 format is unchanged; legacy P1 saves still restore below.
base_snapshot : Model -> Str
base_snapshot = |m| "P2${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"

snapshot : Model -> Str
snapshot = |m| {
    s0 = base_snapshot(m)
    s1 = if m.difficulty != "normal" { "${s0}|diff:${m.difficulty}" } else { s0 }
    if m.paused { "${s1}|paused" } else { s1 }
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| tick(queue(m, key)))

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    no_pause = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    diff_split = Str.split_on(no_pause, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    core = List.get(diff_split, 0) ?? no_pause
    bytes = Str.to_utf8(core)
    if !diff_ok or List.len(bytes) < 4 or List.len(bytes) > 71 {
        init(0)
    } else if Str.starts_with(core, "P1") {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4)))
        pending = RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))
        m0 = if pending == "." { played } else { queue(played, pending) }
        m = { ..m0, paused: was_paused and m0.phase == "in_progress", difficulty: difficulty }
        if "P1${m.shift.to_str()}${if m.pending == "" { "." } else { m.pending }}${m.tape}" == core { m } else { init(0) }
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        qlen = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))) {
            Ok(n) => n
            Err(_) => 9
        }
        played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4 + qlen)))
        queued = RocText.text_of(List.sublist(bytes, { start: 4, len: qlen }))
        m0 = List.fold(Str.to_utf8(queued), played, |acc, b| queue(acc, RocText.text_of([b])))
        m = { ..m0, paused: was_paused and m0.phase == "in_progress", difficulty: difficulty }
        if base_snapshot(m) == core { m } else { init(0) }
    }
}

expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect Str.contains(update(init(1), 1, "?").notice, "Left/Right tilt") and update(init(1), 1, "?").score == 0
expect update(queue(init(0), "s"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "s")
expect update(play(init(1), "s."), 1, "reset") == init(1)
expect {
    pending = queue(play(init(1), "s."), "a")
    restore(snapshot(pending)) == pending
}
expect Str.contains(update(finish, 1, "Flip").notice, "Round over") and update(finish, 1, "a").phase == "jackpot" and tick(finish) == finish and wants(finish) == "{}"
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}.") == init(0)
expect restore("P10.s?") == init(0) and restore("P12.s") == init(0) and restore("P20.s") == init(0)
expect restore("P10.s") == play(init(0), "s") and restore("P10..") == play(init(0), ".")
expect {
    queued = queue(queue(play(init(0), "s"), "left"), "flip")
    queued.pending == "ax" and restore(snapshot(queued)) == queued
}
expect update(finish, 1, "next") == init(1) and update(init(0), 1, "next").phase == "in_progress"
expect Str.contains(view(init(0)), "Buttons: [Left] [Right] [Brake] [Flip] [Hint] [Help] [Reset]")

finish : Model
finish = play(init(0), "s.....x...............x")

expect finish.phase == "jackpot" and finish.rounds == 3 and finish.ticks == 23 and finish.score == 16
expect play(init(0), "s......").rounds == 2 and play(init(0), "s......").score == 4
expect play(init(0), "s.....x").score == 8 and play(init(0), "s.....x").cool == 6
expect play(init(0), "s....xx").rounds == 2
expect play(init(0), "s....................").phase == "drained"
expect play(init(0), "a").a.x == 3 and play(init(0), "a").b.x == 9
expect play(init(0), "as").a.x == 3
expect advance(0, { x: 1, y: 3, roll: 1, up: Bool.False }, ".", Bool.False).ball.up

# Button labels are exact commands, case-insensitively, on every surface.
expect update(init(0), 1, "Left").pending == "a" and update(init(0), 1, "RIGHT").pending == "d"
expect update(init(0), 1, "Brake").pending == "s" and update(init(0), 1, "Flip").pending == "x"
expect update(init(0), 1, "Hint").pending == "h" and update(init(0), 1, "<").pending == "a" and update(init(0), 1, ">").pending == "d"
expect update(init(0), 1, "A").pending == "a" and update(init(0), 1, "X").pending == "x" and update(init(0), 1, "Space").pending == "x"
expect Str.contains(update(init(0), 1, "Next").notice, "Next opens") and update(init(0), 1, "Next").phase == "in_progress"
expect update(play(init(1), "s."), 1, "RESET") == init(1) and update(finish, 1, "NEXT") == init(1)
expect {
    full = queue(queue(queue(init(0), "a"), "d"), "s")
    update(full, 1, "x").pending == "ads" and Str.contains(update(full, 1, "x").notice, "Queue full")
}
# Hint costs a point and the beat, is tape-recorded, and floors at zero.
expect play(init(0), "s....h").score == 3 and Str.contains(play(init(0), "s....h").notice, "A in 1")
expect play(init(0), "h").score == 0 and restore(snapshot(play(init(0), "s....h"))) == play(init(0), "s....h")
expect restore(snapshot(queue(play(init(0), "s"), "Hint"))) == queue(play(init(0), "s"), "Hint")
expect Str.contains(play(init(0), "s.....xx").notice, "recharging") and play(init(0), "s.....xx").cool == 5
# Lose by closing time, played to completion; win tape is `finish` above.
expect play(init(0), "sdxassasdssxax.ddds.xdda.sxdx...asxax.a.dasxas.a.s.axx.ad.adxxds").phase == "closed"
expect play(init(0), "sdxassasdssxax.ddds.xdda.sxdx...asxax.a.dasxas.a.s.axx.ad.adxxds").ticks == 64
expect play(init(0), "s....................").rounds == 0 and play(init(0), "s....................").score == 12
# Queued keys do not survive the result, so a finished snapshot restores.
expect {
    queued = queue(queue(play(init(0), "s.....x..............."), "x"), "a")
    done = tick(queued)
    done.phase == "jackpot" and done.pending == "" and restore(snapshot(done)) == done
}
# Reaching 16 on a draining beat is a win, not a drain-out.
expect tick({ ..init(0), score: 15, rounds: 1, pending: "s", a: { x: 4, y: 7, roll: 1, up: Bool.False }, b: { x: 10, y: 2, roll: 1, up: Bool.False } }).phase == "jackpot"
# Escalation: faster beat and longer flip recharge after halfway.
expect Str.contains(wants({ ..init(0), ticks: 40, pending: "s" }), "time.tick:360")
expect Str.contains(wants({ ..init(0), ticks: 50, pending: "s" }), "time.tick:300")
expect tick({ ..init(0), ticks: 40, pending: "x", a: { x: 4, y: 7, roll: 1, up: Bool.False }, b: { x: 10, y: 7, roll: 1, up: Bool.False } }).cool == 8

# State-aware deck: Next is absent while live, game keys absent after
# a result, so no declared button is dead in the state shown.
expect !Str.contains(view(init(0)), "[Next]") and Str.contains(view(finish), "Buttons: [Next] [Reset] [Help]")
expect !Str.contains(view(finish), "[Flip]") and !Str.contains(view(finish), "[Left]")
# Stray whitespace from text boxes/terminals is trimmed, but a lone
# space still flips; word/unicode aliases reach the same commands.
expect update(init(0), 1, " Flip\n").pending == "x" and update(init(0), 1, " ").pending == "x"
expect update(play(init(1), "s."), 1, " RESET ").phase == "in_progress" and update(play(init(1), "s."), 1, " RESET ").ticks == 0
expect update(finish, 1, "\tNext\n") == init(1) and update(init(0), 1, "Serve").pending == "s"
expect update(init(0), 1, "←").pending == "a" and update(init(0), 1, "↑").pending == "x"
# Help and empty input answer without spending a beat or queueing.
expect update(init(0), 1, "Help").ticks == 0 and update(init(0), 1, "Help").pending == "" and Str.contains(update(init(0), 1, "Help").notice, "Flip at row 7")
expect Str.contains(update(finish, 1, "help").notice, "Next: other table") and Str.contains(update(init(0), 1, "  ").notice, "Empty command")
# Row 7 warns DANGER, and never advises a flip that is recharging.
expect Str.contains(tick({ ..init(0), ticks: 5, pending: ".", a: { x: 4, y: 6, roll: 1, up: Bool.False }, b: { x: 10, y: 2, roll: 1, up: Bool.False } }).notice, "DANGER row 7: Flip now")
expect Str.contains(tick({ ..init(0), ticks: 5, cool: 3, pending: ".", a: { x: 4, y: 6, roll: 1, up: Bool.False }, b: { x: 10, y: 2, roll: 1, up: Bool.False } }).notice, "DANGER row 7, flip recharging 2")
# A hint paid on the draining beat is acknowledged, not swallowed.
expect play(init(0), "s.....h").rounds == 2 and play(init(0), "s.....h").score == 3 and Str.contains(play(init(0), "s.....h").notice, "hint paid, no forecast")
# Queued keys read as button names; lose states offer Next/Reset.
expect Str.contains(view(queue(queue(init(0), "left"), "flip")), "Queued Left+Flip")
expect update(play(init(0), "s...................."), 1, "next") == init(1)
expect update(play(init(0), "s...................."), 1, "reset") == init(0)

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started_m = play(init(0), "s")
    paused = update(started_m, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":430,\"now\":430}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":430,\"now\":860}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.ticks == paused.ticks
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).ticks == paused.ticks
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.ticks == resumed.ticks + 1
}

# Endless mode escalates wave 1 -> wave 2 preserving score and rounds while tightening tempo.
expect {
    em = update(init(0), 1, "endless")
    almost = { ..em, score: 15, rounds: 3, ticks: 10, a: { x: 4, y: 2, roll: 1, up: Bool.False }, b: { x: 10, y: 2, roll: 1, up: Bool.False } }
    wave2 = tick(almost)
    wave2.phase == "in_progress"
    and wave2.wave == 2
    and wave2.score >= 16
    and wave2.rounds == 3
    and tempo(wave2) < tempo(em)
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:300 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:300\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
