import lib.RocJson

# The barge crosses the dock one row behind its tug. The two channels
# share a clock and a course. Neither skipper sees the other's new state.
Tug : {
    bow : U64,
    stern : U64,
    distance : U64,
    hits : U64,
    snag : Str,
    bursts : U64,
    helm : U8,
}
Model : { a : Tug, b : Tug, tape : List(U8) }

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

moored : Tug
moored = { bow: 2, stern: 2, distance: 0, hits: 0, snag: "", bursts: 2, helm: 64 }

init : U64 -> Model
init = |_seed| { a: moored, b: moored, tape: [] }

over : Model -> Bool
over = |m| m.a.distance == 14 or m.b.distance == 14

winner : Model -> Str
winner = |m|
    if !over(m) { "in_progress" }
    else if m.a.distance == m.b.distance { "draw" }
    else if m.a.distance == 14 { "A" }
    else { "B" }

pile : U64, U64 -> Bool
pile = |row, col|
    if col == 0 { row == 3 or row == 8 or row == 11 }
    else if col == 1 { row == 6 or row == 9 or row == 12 }
    else if col == 2 { row == 4 or row == 7 or row == 10 or row == 13 }
    else if col == 3 { row == 2 or row == 7 }
    else { row == 5 or row == 8 or row == 10 }

# Helm '@' is moored. A/B/C are straight/left/right, D/E/F use
# the winch, G/H/I use a burst. A command only lasts one move.
# Pressing the queued turn, winch or burst again toggles it back
# off, so a repeated key is an undo instead of a dead press; the
# straight key still cancels the whole queued command.
valid : Tug, U8 -> Bool
valid = |boat, code| code >= 65 and code <= 73 and (code < 71 or boat.bursts > 0)

steer : Tug, Str -> Tug
steer = |boat, key| {
    mode = boat.helm - ((boat.helm - 65) % 3)
    turn = boat.helm - mode
    code =
        if key == "a" or key == "j" { if turn == 1 { mode } else { mode + 1 } }
        else if key == "d" or key == "l" { if turn == 2 { mode } else { mode + 2 } }
        else if key == "s" or key == "k" { if mode == 68 { 65 + turn } else { 68 + turn } }
        else if key == "x" or key == "m" {
            if mode == 71 { 65 + turn }
            else if boat.bursts > 0 { 71 + turn }
            else { boat.helm }
        }
        else { 65 }
    { ..boat, helm: code }
}

# A free tow swings toward the outside of a turn, moving at most one
# lane. A winch instead brings it directly into the tug's previous cell.
# Targets use a one-lane offset so both quay walls fit unsigned arithmetic.
inside : U64 -> U64
inside = |target| if target == 0 { 0 } else if target > 5 { 4 } else { target - 1 }

advance : Tug, U8, Bool -> Tug
advance = |boat, turn, winch| {
    left = turn == 1
    right = turn == 2
    front = if left { boat.bow } else if right { boat.bow + 2 } else { boat.bow + 1 }
    outside = if left { boat.bow + 2 } else if right { boat.bow } else { boat.bow + 1 }
    rear =
        if winch { boat.bow + 1 }
        else if outside > boat.stern + 1 { boat.stern + 2 }
        else if outside < boat.stern + 1 { boat.stern }
        else { outside }
    bow = inside(front)
    stern = inside(rear)
    distance = boat.distance + 1
    # A pile already knocked down by the tug can't foul its own tow.
    hull_hit = front == 0 or front == 6 or pile(distance + 1, bow)
    tow_hit = rear == 0 or rear == 6 or (stern != boat.bow and pile(distance, stern))
    snag = if hull_hit { "hull" } else if tow_hit { "tow" } else { "" }
    {
        ..boat,
        bow: bow,
        stern: stern,
        distance: distance,
        hits: if snag == "" { boat.hits } else { boat.hits + 1 },
        snag: snag,
    }
}

# A burst is only spent when its second step actually happens:
# bursting into a snag, or into the dock row itself, keeps the
# burst in hand instead of silently wasting it.
sail : Tug, U8 -> Tug
sail = |boat, code|
    if boat.snag != "" {
        { ..boat, snag: "", helm: code }
    } else {
        burst = code >= 71
        ready = { ..boat, helm: 65 }
        first = advance(ready, (code - 65) % 3, code >= 68 and code < 71)
        if burst and first.snag == "" and first.distance < 14 {
            second = advance(first, 0, Bool.False)
            { ..second, bursts: boat.bursts - 1 }
        } else {
            first
        }
    }

race : Model, U8, U8 -> Model
race = |m, a, b|
    if over(m) or !valid(m.a, a) or !valid(m.b, b) {
        m
    } else {
        {
            a: sail(m.a, a),
            b: sail(m.b, b),
            tape: List.append(List.append(m.tape, a), b),
        }
    }

clock : Str -> Bool
clock = |key|
    if key == "tick" or key == "time.tick" { Bool.True }
    else {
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
    }

# Solo arcade mode: C launches against the CPU tug. Helm 64 ('@', moored)
# on B is the CPU sentinel: each tick the CPU searches every helm code,
# sails it in simulation, and picks the one that gains the most distance
# with the fewest new snags (bursting only when trailing A). The chosen
# code enters the tape like any human command, so replays stay canonical.
cpu_score : Tug, U8 -> U64
cpu_score = |boat, code| {
    next = sail(boat, code)
    gained = next.distance - boat.distance
    snagged = if next.snag == "" { 0 } else { 1 }
    gained * 10 + (1 - snagged) * 5
}

cpu_code : Model -> U8
cpu_code = |m| {
    codes = if m.b.distance + 2 <= m.a.distance and m.b.bursts > 0 {
        [65, 66, 67, 68, 69, 70, 71, 72, 73]
    } else {
        [65, 66, 67, 68, 69, 70]
    }
    List.fold(codes, 65, |best, code|
        if valid(m.b, code) and cpu_score(m.b, code) > cpu_score(m.b, best) { code } else { best })
}

# Every input path lands here: single keys, the declared button
# row in the view, and typed text commands all share this door.
# Canon lowercases and drops spaces/tabs, so " SOLO ", "Left" and
# "a left" mean the same as "solo", "left" and "a-left".
canon : Str -> Str
canon = |key| {
    bytes = List.keep_if(Str.to_utf8(key), |byte| byte != 32 and byte != 9)
    lowered = List.map(bytes, |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte })
    match Str.from_utf8(lowered) {
        Ok(text) => text
        Err(_) => key
    }
}

is_reset : Str -> Bool
is_reset = |cmd| cmd == "reset" or cmd == "rematch" or cmd == "restart" or cmd == "again"

is_solo : Str -> Bool
is_solo = |cmd|
    cmd == "c" or cmd == "solo" or cmd == "cpu" or cmd == "1p" or cmd == "one" or cmd == "single"

is_launch : Str -> Bool
is_launch = |cmd|
    cmd == "w" or cmd == "i" or cmd == "launch" or cmd == "start" or cmd == "2p" or
    cmd == "two" or cmd == "versus" or cmd == "vs" or cmd == "multiplayer" or cmd == "race"

# Word commands steer A; B takes the same words with a b- prefix,
# so two skippers sharing one text box never fight over "left".
a_letter : Str -> Str
a_letter = |cmd|
    if cmd == "w" or cmd == "straight" or cmd == "ahead" or cmd == "forward" or cmd == "up" or
        cmd == "arrowup" or cmd == "a-straight" or cmd == "astraight" { "w" }
    else if cmd == "a" or cmd == "left" or cmd == "arrowleft" or cmd == "a-left" or cmd == "aleft" { "a" }
    else if cmd == "d" or cmd == "right" or cmd == "arrowright" or cmd == "a-right" or cmd == "aright" { "d" }
    else if cmd == "s" or cmd == "winch" or cmd == "a-winch" or cmd == "awinch" { "s" }
    else if cmd == "x" or cmd == "burst" or cmd == "boost" or cmd == "dash" or
        cmd == "a-burst" or cmd == "aburst" { "x" }
    else { "" }

b_letter : Str -> Str
b_letter = |cmd|
    if cmd == "i" or cmd == "b-straight" or cmd == "bstraight" { "i" }
    else if cmd == "j" or cmd == "b-left" or cmd == "bleft" { "j" }
    else if cmd == "l" or cmd == "b-right" or cmd == "bright" { "l" }
    else if cmd == "k" or cmd == "b-winch" or cmd == "bwinch" { "k" }
    else if cmd == "m" or cmd == "b-burst" or cmd == "bburst" { "m" }
    else { "" }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if List.len(Str.to_utf8(key)) > 512 { m }
    else {
        cmd = canon(key)
        launched = { ..moored, helm: 65 }
        if is_reset(cmd) { init(0) }
        else if over(m) {
            # The finish line is not a dead end: solo/launch (or
            # w/i/c) start the rematch directly, reset re-moor.
            if is_solo(cmd) { { ..m, a: launched, b: moored, tape: [] } }
            else if is_launch(cmd) { { ..m, a: launched, b: launched, tape: [] } }
            else { m }
        } else if m.a.helm == 64 {
            if is_launch(cmd) {
                { ..m, a: launched, b: launched }
            } else if is_solo(cmd) {
                { ..m, a: launched, b: moored }
            } else { m }
        } else if a_letter(cmd) != "" {
            { ..m, a: steer(m.a, a_letter(cmd)) }
        } else if m.b.helm != 64 and b_letter(cmd) != "" {
            { ..m, b: steer(m.b, b_letter(cmd)) }
        } else if clock(cmd) {
            if m.b.helm == 64 {
                next = race(m, m.a.helm, cpu_code(m))
                { ..next, b: { ..next.b, helm: 64 } }
            } else {
                race(m, m.a.helm, m.b.helm)
            }
        } else { m }
    }

channel : Tug, Str, Str, U64 -> Str
channel = |boat, tug, tow, row| {
    cells = List.map([0, 1, 2, 3, 4], |col|
        if row == boat.distance + 1 and col == boat.bow { tug }
        else if row == boat.distance and col == boat.stern { tow }
        else if row >= 14 { "=" }
        else if pile(row, col) { "#" }
        else { "." })
    water = Str.join_with(cells, " ")
    "| ${water} |"
}

elapsed : Model -> U64
elapsed = |m| List.len(m.tape) / 2

# Score is derived, never stored, so D1 snapshots stay canonical:
# 100 a row, 25 a burst still in hand, -40 a snag, and a docking
# bonus that shrinks 10 a tick so a fast clean win grades S.
score : Model, Tug -> U64
score = |m, boat| {
    gross = boat.distance * 100 + boat.bursts * 25
    penalty = boat.hits * 40
    base = if gross > penalty { gross - penalty } else { 0 }
    bonus =
        if boat.distance == 14 and elapsed(m) < 50 { 500 - elapsed(m) * 10 }
        else { 0 }
    base + bonus
}

grade : U64 -> Str
grade = |points|
    if points >= 1750 { "S" }
    else if points >= 1650 { "A" }
    else if points >= 1500 { "B" }
    else { "C" }

# The tide quickens as the leader nears the dock: the clock the
# host is asked for drops 600 -> 480 -> 360ms, so the endgame is
# steered under real time pressure instead of at parade pace.
interval : Model -> U64
interval = |m| {
    leader = if m.a.distance > m.b.distance { m.a.distance } else { m.b.distance }
    if leader >= 10 { 360 } else if leader >= 5 { 480 } else { 600 }
}

panel : Model, Tug, Str -> Str
panel = |m, boat, name| {
    turn = boat.helm % 3
    heading =
        if boat.helm == 64 { if m.a.helm == 64 { "-" } else { "cpu" } }
        else if turn == 0 { "<" }
        else if turn == 1 { ">" }
        else { "^" }
    mode = if boat.helm >= 71 { "+" } else if boat.helm >= 68 { "~" } else { "" }
    notice = if boat.snag == "" { "" } else { " ${boat.snag}!" }
    dist = boat.distance.to_str()
    bursts = boat.bursts.to_str()
    points = score(m, boat).to_str()
    "${name} ${heading}${mode} ${dist}/14 x${bursts} ${points}${notice}"
}

# Declared button row for the default-controls deck: every label
# is a command update accepts verbatim, and the row only offers
# buttons that do something in the current state.
buttons : Model -> Str
buttons = |m|
    if over(m) { "[reset] [solo] [launch]" }
    else if m.a.helm == 64 { "[solo] [launch]" }
    else if m.b.helm == 64 { "[left] [right] [straight] [winch] [burst] [reset]" }
    else {
        "A [a-left] [a-right] [a-straight] [a-winch] [a-burst]\nB [b-left] [b-right] [b-straight] [b-winch] [b-burst] [reset]"
    }

status : Model -> Str
status = |m| {
    solo = m.b.helm == 64
    a_points = score(m, m.a)
    b_points = score(m, m.b)
    if over(m) {
        if winner(m) == "draw" {
            grade_text = grade(a_points)
            "Draw at the dock! Grade ${grade_text}. [reset] [solo] [launch] to race again"
        } else if solo and winner(m) == "A" {
            grade_text = grade(a_points)
            points = a_points.to_str()
            "You win ${points}! Grade ${grade_text}. [solo] rematch or [reset]"
        } else if solo {
            points = a_points.to_str()
            cpu_points = b_points.to_str()
            "CPU wins ${cpu_points}-${points} - you lose. [solo] rematch or [reset]"
        } else {
            winner_points = if winner(m) == "A" { a_points } else { b_points }
            grade_text = grade(winner_points)
            points = winner_points.to_str()
            "${winner(m)} wins ${points}! Grade ${grade_text}. [reset] [solo] [launch] to race again"
        }
    } else if m.a.helm == 64 {
        "Goal: tow your barge (a/b) to the = dock, row 14. [solo] vs CPU or [launch] two-player."
    } else if m.a.snag != "" and m.b.snag != "" {
        "Both snagged! Each loses the next tick - queue your next helm now."
    } else if m.a.snag != "" {
        "A snagged (${m.a.snag})! A loses the next tick - queue the next helm now."
    } else if m.b.snag != "" {
        if solo { "CPU snagged (${m.b.snag})! It loses the next tick - push on." }
        else { "B snagged (${m.b.snag})! B loses the next tick - queue the next helm now." }
    } else {
        leader = if m.a.distance > m.b.distance { m.a.distance } else { m.b.distance }
        to_go = (14 - leader).to_str()
        pace = interval(m).to_str()
        if m.a.distance == m.b.distance {
            "Level, ${to_go} rows to the dock. Tide tick ${pace}ms - queue a helm before it fires."
        } else if m.a.distance > m.b.distance {
            gap = (m.a.distance - m.b.distance).to_str()
            "A leads by ${gap}, ${to_go} rows to go. Tide tick ${pace}ms."
        } else if solo {
            gap = (m.b.distance - m.a.distance).to_str()
            "CPU leads by ${gap}, ${to_go} rows to go. Tide tick ${pace}ms - burst to catch up."
        } else {
            gap = (m.b.distance - m.a.distance).to_str()
            "B leads by ${gap}, ${to_go} rows to go. Tide tick ${pace}ms."
        }
    }
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 16), |_z, i| {
        a = channel(m.a, "A", "a", 15 - i)
        b = channel(m.b, "B", "b", 15 - i)
        "  ${a}    ${b}"
    })
    board = Str.join_with(rows, "\n")
    ticks = elapsed(m).to_str()
    left = panel(m, m.a, "A")
    right = panel(m, m.b, "B")
    deck = buttons(m)
    note = status(m)
    "DOCKYARD DASH   Tick ${ticks}\n  ${left}     ${right}\n${board}\n${deck}\nKeys: A w/a/d, s winch, x burst - B i/j/l, k winch, m burst. Words work too.\n${note}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m|
    if over(m) or m.a.helm == 64 { "{}" }
    else {
        pace = interval(m).to_str()
        "{\"v\":1,\"subscribe\":[\"time.tick:${pace}\"],\"requests\":[]}"
    }

records : Model -> Str
records = |m| {
    a = m.a.distance.to_str()
    b = m.b.distance.to_str()
    result = winner(m)
    ticks = elapsed(m).to_str()
    mode = if m.a.helm == 64 { "moored" } else if m.b.helm == 64 { "solo" } else { "2p" }
    score_a = score(m, m.a).to_str()
    score_b = score(m, m.b).to_str()
    "{\"a\":${a},\"b\":${b},\"ticks\":${ticks},\"a_hits\":${m.a.hits.to_str()},\"b_hits\":${m.b.hits.to_str()},\"mode\":\"${mode}\",\"score_a\":${score_a},\"score_b\":${score_b},\"app_result\":{\"app_id\":\"dockyard-dash\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${result}\",\"summary\":\"${result} after ${ticks} ticks, A ${a}/14, B ${b}/14\"}}"
}

# D1, both queued helms, then one pair per tick. Even with a snag
# after every move both barges cover 14 rows within 28 ticks.
snapshot : Model -> Str
snapshot = |m|
    match Str.from_utf8(List.concat([68, 49, m.a.helm, m.b.helm], m.tape)) {
        Ok(text) => text
        Err(_) => ""
    }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(code) => code
    Err(_) => 0
}

pending : Tug, U8 -> Tug
pending = |boat, code| { ..boat, helm: code }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 4 or n > 60 or n % 2 != 0 or byte_at(bytes, 0) != 68 or byte_at(bytes, 1) != 49 {
        init(0)
    } else {
        a = byte_at(bytes, 2)
        b = byte_at(bytes, 3)
        tape = List.drop_first(bytes, 4)
        indices = List.map_with_index(tape, |_z, i| i)
        m = List.fold(indices, init(0), |prior, i|
            if i % 2 == 0 { race(prior, byte_at(tape, i), byte_at(tape, i + 1)) } else { prior })
        candidate = if !(valid(m.a, a) or a == 64) or !(valid(m.b, b) or b == 64) { m } else {
            { ..m, a: pending(m.a, a), b: pending(m.b, b) }
        }
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

expect run(["tick", "a", "m"]) == init(0) and wants(init(0)) == "{}"
expect run(["w", "a", "m", "tick"]) == run(["i", "m", "a", "{\"cap\":\"time.tick\"}"])
expect run(["w", "d", "x", "tick"]).a.distance == 1
expect run(["w", "d", "x", "tick"]).a.snag == "hull"
# Second burst runs straight into a piling: snagged, second step
# denied, and the burst is refunded instead of silently spent.
expect run(["w", "x", "tick", "x", "tick"]).a.bursts == 1
expect run(["w", "d", "x", "tick"]).a.bursts == 2

# At (row 2, lane 3) a piling catches the stern alone as A turns
# left. Hauling it to the previous bow position prevents the snag.
expect {
    free = run(["w", "tick", "a", "tick"])
    tight = run(["w", "tick", "s", "a", "time.tick"])
    snagged = free.a.bow == 1 and free.a.stern == 3 and free.a.snag == "tow"
    snagged and tight.a.bow == 1 and tight.a.stern == 2 and tight.a.snag == ""
}
expect {
    caught = run(["w", "tick", "a", "tick", "x"])
    next = update(caught, 1, "tick")
    held = next.a.distance == 2 and next.b.distance == 3 and next.a.snag == ""
    held and next.a.helm == 71 and restore(snapshot(caught)) == caught
}

finish : Model
finish = run(List.concat(["w", "x"], List.repeat("tick", 17)))

expect winner(finish) == "A" and finish.a.distance == 14 and finish.b.distance == 13
expect finish.a.hits == 4 and finish.b.hits == 4
expect winner(run(List.concat(["i", "m"], List.repeat("tick", 17)))) == "B"
expect winner(run(List.concat(["w"], List.repeat("tick", 17)))) == "in_progress"
expect winner(run(List.concat(["w"], List.repeat("tick", 18)))) == "draw"
expect update(finish, 2, "tick") == finish and wants(finish) == "{}"
expect update(finish, 2, "reset") == init(0)
expect restore(snapshot(finish)) == finish
expect restore("D2AA") == init(0)
expect restore("D1AAA") == init(0)
expect restore("D1AAGAGAGA") != init(0) and snapshot(restore("D1AAGAGAGA")) == "D1AAGAGAGA"
expect restore("${snapshot(finish)}AA") == init(0)

# Solo CPU oracles: C launches a CPU tug that sails itself, avoids the
# opening pilings better than a straight helm, and replays canonically.
solo_dash : Model
solo_dash = run(List.concat(["c"], List.repeat("tick", 18)))
expect solo_dash.b.helm == 64 and solo_dash.b.distance >= 10
expect restore(snapshot(solo_dash)) == solo_dash
expect run(["c", "j", "tick"]).b.helm == 64
expect Str.contains(view(run(["c"])), "cpu") and Str.contains(view(run(["c"])), "[burst]")

# Solo played to completion both ways. Straight helm loses: the
# CPU docks clean on tick 14 while A is snagged back at row 11.
expect winner(solo_dash) == "B" and solo_dash.a.distance == 11 and elapsed(solo_dash) == 14
expect Str.contains(view(solo_dash), "you lose")
expect update(solo_dash, 1, "solo") == run(["c"])
expect update(finish, 1, "launch") == run(["w"])

# The winning solo line spends both bursts on clean water and
# winches the tow through the pile fields: docked on tick 12,
# no snags, grade S. Typed words play the identical race.
solo_win : Model
solo_win = run(["c", "tick", "tick", "a", "tick", "s", "tick", "a", "tick", "s", "tick", "s", "d", "tick", "a", "tick", "tick", "s", "d", "tick", "x", "a", "tick", "x", "tick"])
expect winner(solo_win) == "A" and solo_win.a.distance == 14 and solo_win.b.distance == 12
expect elapsed(solo_win) == 12 and solo_win.a.hits == 0 and solo_win.a.bursts == 0
expect score(solo_win, solo_win.a) == 1780 and grade(score(solo_win, solo_win.a)) == "S"
expect Str.contains(view(solo_win), "You win")
expect restore(snapshot(solo_win)) == solo_win
expect run(["solo", "tick", "tick", "left", "tick", "winch", "tick", "left", "tick", "winch", "tick", "winch", "right", "tick", "left", "tick", "tick", "winch", "right", "tick", "burst", "left", "tick", "burst", "tick"]) == solo_win

# Text commands share the key path: case, spaces and b- prefixes
# all land on the same helm, and the button row only ever offers
# commands that work in the current state.
expect run([" SOLO ", "Left", "tick"]) == run(["c", "a", "tick"])
expect run(["launch", "b-left", "tick"]) == run(["i", "j", "tick"])
expect run(["launch", "a left", "b right", "tick"]) == run(["w", "a", "l", "tick"])
expect Str.contains(view(init(0)), "[solo] [launch]")
expect Str.contains(view(run(["w"])), "[b-left]")
expect Str.contains(view(finish), "[reset] [solo] [launch]")
expect Str.contains(records(solo_win), "\"mode\":\"solo\"")
expect Str.contains(records(solo_win), "\"score_a\":1780")

# Repeated helm presses toggle back off instead of going dead.
expect run(["w", "a", "a"]).a.helm == 65
expect run(["w", "s", "s"]).a.helm == 65
expect run(["w", "x", "x"]).a.helm == 65 and run(["w", "x", "x"]).a.bursts == 2
expect run(["w", "s", "a", "s"]).a.helm == 66

# Bursting into the dock row keeps the burst: the winch line
# reaches row 13 with both bursts, then x docks without spending.
expect {
    docked = run(["w", "tick", "tick", "a", "tick", "s", "tick", "a", "tick", "s", "tick", "s", "d", "tick", "a", "tick", "tick", "s", "d", "tick", "a", "tick", "tick", "tick", "x", "tick"])
    winner(docked) == "A" and docked.a.distance == 14 and docked.a.bursts == 2
}

# The tide quickens as the leader closes on the dock.
expect Str.contains(wants(run(["w"])), "time.tick:600")
expect Str.contains(wants(run(List.concat(["w"], List.repeat("tick", 6)))), "time.tick:480")
expect Str.contains(wants(run(List.concat(["w"], List.repeat("tick", 13)))), "time.tick:360")
