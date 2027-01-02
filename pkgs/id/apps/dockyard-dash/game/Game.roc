import lib.RocText
import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# The barge crosses the dock one row behind its tug. The two channels
# share a clock and a course. Neither skipper sees the other's new state.
# Level (0..3) escalates only through a win; course (0..4) is picked by
# the seed and rotates on every level-up, so no single memorised line
# survives. Junk input sets the notice; snapshots carry it as a
# trailing "!" so every reachable state round-trips exactly.
#
# ABI.md drift audit (20261228-052309, base `9cb51103d89b`, Refs #20792, Refs #20785):
# Verified pure Roc game logic (imports only `lib.RocText`, `lib.RocJson`) with
# zero hosted platform declarations or FFI/ABI shims; no drift against
# `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.
Tug : {
    bow : U64,
    stern : U64,
    distance : U64,
    hits : U64,
    snag : Str,
    bursts : U64,
    helm : U8,
}
Model : { a : Tug, b : Tug, tape : List(U8), level : U64, course : U64, notice : Str, paused : Bool, refused_caps : List(Str), difficulty : Str }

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

# The top level starts each crew with a single burst.
tug_for : U64 -> Tug
tug_for = |level| { ..moored, bursts: if level >= 3 { 1 } else { 2 } }

launched_for : U64 -> Tug
launched_for = |level| { ..tug_for(level), helm: 65 }

tug_for_diff : U64, Str -> Tug
tug_for_diff = |level, diff| { ..moored, bursts: turbo_limit_for(level, diff) }

launched_for_diff : U64, Str -> Tug
launched_for_diff = |level, diff| { ..tug_for_diff(level, diff), helm: 65 }

init : U64 -> Model
init = |seed| { a: moored, b: moored, tape: [], level: 0, course: seed % 5, notice: "", paused: Bool.False, refused_caps: [], difficulty: "normal" }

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

# Each course rotates the pile field by one lane, so the seed (and
# every level-up) deals a genuinely different channel to steer.
pile_at : U64, U64, U64 -> Bool
pile_at = |course, row, col| pile(row, (col + course) % 5)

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

advance : U64, Tug, U8, Bool -> Tug
advance = |course, boat, turn, winch| {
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
    hull_hit = front == 0 or front == 6 or pile_at(course, distance + 1, bow)
    tow_hit = rear == 0 or rear == 6 or (stern != boat.bow and pile_at(course, distance, stern))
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
sail : U64, Tug, U8 -> Tug
sail = |course, boat, code|
    if boat.snag != "" {
        { ..boat, snag: "", helm: code }
    } else {
        burst = code >= 71
        ready = { ..boat, helm: 65 }
        first = advance(course, ready, (code - 65) % 3, code >= 68 and code < 71)
        if burst and first.snag == "" and first.distance < 14 {
            second = advance(course, first, 0, Bool.False)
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
        raw_a = sail(m.course, m.a, a)
        raw_b = sail(m.course, m.b, b)
        bumped = !hull_bump(m.a, m.b) and hull_bump(raw_a, raw_b) and raw_a.distance > 0 and raw_a.distance < 14
        slow_on_bump = bumped and (m.difficulty == "hard" or m.difficulty == "insane")
        next_a = if slow_on_bump and raw_a.distance > m.a.distance { { ..raw_a, distance: raw_a.distance - 1 } } else { raw_a }
        next_b = if slow_on_bump and raw_b.distance > m.b.distance { { ..raw_b, distance: raw_b.distance - 1 } } else { raw_b }
        {
            ..m,
            a: next_a,
            b: next_b,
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
# with the fewest new snags (bursting only when trailing A; from level 1
# it bursts when trailing by just one row). A snag costs more than the
# extra row a snagging burst gains, so it never bursts into a piling on
# purpose. The chosen code enters the tape like any human command, so
# replays stay canonical.
cpu_score : U64, Tug, U8 -> U64
cpu_score = |course, boat, code| {
    next = sail(course, boat, code)
    gained = next.distance - boat.distance
    snagged = if next.snag == "" { 0 } else { 1 }
    20 + gained * 10 - snagged * 12
}

cpu_code : Model -> U8
cpu_code = |m| {
    trailing = if m.level == 0 { 2 } else { 1 }
    codes = if m.b.distance + trailing <= m.a.distance and m.b.bursts > 0 {
        [65, 66, 67, 68, 69, 70, 71, 72, 73]
    } else {
        [65, 66, 67, 68, 69, 70]
    }
    List.fold(codes, 65, |best, code|
        if valid(m.b, code) and cpu_score(m.course, m.b, code) > cpu_score(m.course, m.b, best) { code } else { best })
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

# Level-up is earned, never farmed: next only opens after a finish
# the player actually docked in (any two-player finish counts, since
# a crew docked), and never past the top level. Losing, resetting or
# rematching keeps the current level and course.
next_open : Model -> Bool
next_open = |m|
    over(m) and m.level < 3 and (m.b.helm != 64 or m.a.distance == 14)

# Junk, extra arguments and commands that do nothing in this state
# are loud: an ERROR notice, and zero change to the race itself.
# This is the only notice real play can show, so one snapshot bit
# (the trailing "!") is enough for restore to reproduce it.
error_notice : Str
error_notice = "ERROR: unknown or unavailable command here - use the Buttons row; nothing changed."

bad : Model -> Model
bad = |m| { ..m, notice: error_notice }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, a: tug_for_diff(m.level, d), b: tug_for_diff(m.level, d), tape: [], notice: "", paused: Bool.False, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else if trimmed_diff_ev == "ramp" or trimmed_diff_ev == "jump" {
        if m.a.bursts > 0 and !over(m) {
            on_ramp = ramp_at(m.course, m.a.distance, m.a.bow) or ramp_at(m.course, m.a.distance + 1, m.a.bow)
            boost_rows = if on_ramp { 3 } else { 2 }
            jumped_dist = if m.a.distance + boost_rows <= 14 { m.a.distance + boost_rows } else { 14 }
            bumped = hull_bump({ ..m.a, distance: jumped_dist }, m.b)
            final_dist = if bumped and jumped_dist > m.a.distance + 1 { jumped_dist - 1 } else { jumped_dist }
            {
                ..m,
                a: { ..m.a, distance: final_dist, bursts: m.a.bursts - 1, snag: "" },
                notice: if bumped { "Hull bump slowed jump!" } else if on_ramp { "Floating ramp launch! Boosted (+3 rows, 1 burst spent)." } else { "Ramp launch! Cleared piling (+2 rows, 1 burst spent)." },
            }
        } else {
            { ..m, notice: "No turbo bursts left for ramp launch." }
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
id_raw_update = |m, _pid, key|
    if List.len(Str.to_utf8(key)) > 512 { bad(m) }
    else {
        cmd = canon(key)
        if is_reset(cmd) {
            # Re-moor at the same level and course: reset can neither
            # reroll the seed's channel nor drop back to an easy level.
            { ..m, a: tug_for_diff(m.level, m.difficulty), b: tug_for_diff(m.level, m.difficulty), tape: [], notice: "", paused: Bool.False }
        } else if cmd == "pause" {
            if over(m) { bad(m) }
            else { { ..m, paused: !m.paused, notice: "" } }
        } else if cmd == "resume" {
            if over(m) { bad(m) }
            else { { ..m, paused: Bool.False, notice: "" } }
        } else if over(m) {
            # The finish line is not a dead end: solo/launch (or
            # w/i/c) start the rematch directly, next levels up.
            if is_solo(cmd) {
                { ..m, a: launched_for_diff(m.level, m.difficulty), b: tug_for_diff(m.level, m.difficulty), tape: [], notice: "", paused: Bool.False }
            } else if is_launch(cmd) {
                { ..m, a: launched_for_diff(m.level, m.difficulty), b: launched_for_diff(m.level, m.difficulty), tape: [], notice: "", paused: Bool.False }
            } else if cmd == "next" and next_open(m) {
                harder = m.level + 1
                rival = if m.b.helm == 64 { tug_for_diff(harder, m.difficulty) } else { launched_for_diff(harder, m.difficulty) }
                {
                    ..m,
                    a: launched_for_diff(harder, m.difficulty),
                    b: rival,
                    tape: [],
                    level: harder,
                    course: (m.course + 1) % 5,
                    notice: "",
                    paused: Bool.False,
                }
            } else { bad(m) }
        } else if m.a.helm == 64 {
            if is_launch(cmd) {
                { ..m, a: launched_for_diff(m.level, m.difficulty), b: launched_for_diff(m.level, m.difficulty), tape: [], notice: "", paused: Bool.False }
            } else if is_solo(cmd) {
                { ..m, a: launched_for_diff(m.level, m.difficulty), b: tug_for_diff(m.level, m.difficulty), tape: [], notice: "", paused: Bool.False }
            } else { bad(m) }
        } else if a_letter(cmd) != "" {
            if a_letter(cmd) == "x" and m.a.bursts == 0 { bad(m) }
            else { { ..m, a: steer(m.a, a_letter(cmd)), notice: "" } }
        } else if m.b.helm != 64 and b_letter(cmd) != "" {
            if b_letter(cmd) == "m" and m.b.bursts == 0 { bad(m) }
            else { { ..m, b: steer(m.b, b_letter(cmd)), notice: "" } }
        } else if clock(cmd) {
            if m.paused {
                m
            } else if m.b.helm == 64 {
                raced = race(m, m.a.helm, cpu_code(m))
                bump_note = if !hull_bump(m.a, m.b) and hull_bump(raced.a, raced.b) { "Hull bump in lane ${raced.a.bow.to_str()}!" } else { "" }
                { ..raced, b: { ..raced.b, helm: 64 }, notice: bump_note }
            } else {
                raced2 = race(m, m.a.helm, m.b.helm)
                bump_note2 = if !hull_bump(m.a, m.b) and hull_bump(raced2.a, raced2.b) { "Hull bump in lane ${raced2.a.bow.to_str()}!" } else { "" }
                { ..raced2, notice: bump_note2 }
            }
        } else { bad(m) }
    }

channel : U64, Tug, Str, Str, U64 -> Str
channel = |course, boat, tug, tow, row| {
    cells = List.map([0, 1, 2, 3, 4], |col|
        if row == boat.distance + 1 and col == boat.bow { tug }
        else if row == boat.distance and col == boat.stern { tow }
        else if row >= 14 { "=" }
        else if pile_at(course, row, col) { "#" }
        else { "." })
    water = Str.join_with(cells, " ")
    "| ${water} |"
}

elapsed : Model -> U64
elapsed = |m| List.len(m.tape) / 2

# Score is derived, never stored, so D1 snapshots stay canonical:
# 100 a row, 5 a burst still in hand, -80 a snag, and a docking
# bonus that shrinks 10 a tick. A burst in hand is worth less than
# the tick it would have saved, so dawdling cleanly to the dock
# can never outscore the fastest clean run.
score : Model, Tug -> U64
score = |m, boat| {
    gross = boat.distance * 100 + boat.bursts * 5
    penalty = boat.hits * 80
    base = if gross > penalty { gross - penalty } else { 0 }
    bonus =
        if boat.distance == 14 and elapsed(m) < 50 { 500 - elapsed(m) * 10 }
        else { 0 }
    base + bonus
}

# S is reserved for the fastest clean docking; every band down to
# F is reachable, including in a loss, and the finish always shows it.
grade : U64 -> Str
grade = |points|
    if points >= 1776 { "S" }
    else if points >= 1700 { "A" }
    else if points >= 1550 { "B" }
    else if points >= 1200 { "C" }
    else if points >= 800 { "D" }
    else if points >= 400 { "E" }
    else { "F" }

# The tide quickens as the leader nears the dock: the clock the
# host is asked for drops 600 -> 480 -> 360ms, so the endgame is
# steered under real time pressure instead of at parade pace.
# Each level shaves another 60ms off, down to a 240ms floor.
interval : Model -> U64
interval = |m| {
    leader = if m.a.distance > m.b.distance { m.a.distance } else { m.b.distance }
    base = if leader >= 10 { 360 } else if leader >= 5 { 480 } else { 600 }
    pace = base - m.level * 60
    if pace < 240 { 240 } else { pace }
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

# Declared button row for the default-controls deck: one verbatim
# Buttons: row, every bracketed label a command update accepts in
# exactly this state, and nothing offered that would do nothing
# (no burst button with no bursts, no next button after a loss).
buttons : Model -> Str
buttons = |m| {
    burst_a = if m.a.bursts > 0 { " [burst]" } else { "" }
    burst_2p_a = if m.a.bursts > 0 { " [a-burst]" } else { "" }
    burst_2p_b = if m.b.bursts > 0 { " [b-burst]" } else { "" }
    next_btn = if next_open(m) { " [next]" } else { "" }
    if over(m) { "Buttons: [reset] [solo] [launch]${next_btn}" }
    else if m.a.helm == 64 { "Buttons: [solo] [launch]" }
    else if m.b.helm == 64 { "Buttons: [left] [right] [straight] [winch]${burst_a} [reset]" }
    else {
        "Buttons: [a-left] [a-right] [a-straight] [a-winch]${burst_2p_a} [b-left] [b-right] [b-straight] [b-winch]${burst_2p_b} [reset]"
    }
}

status : Model -> Str
status = |m| {
    solo = m.b.helm == 64
    a_points = score(m, m.a)
    b_points = score(m, m.b)
    if over(m) {
        again = if next_open(m) {
            "Type next for a harder level, solo/launch to rematch, reset to re-moor."
        } else {
            "Type solo/launch to rematch or reset to re-moor."
        }
        if winner(m) == "draw" {
            best_points = if a_points > b_points { a_points } else { b_points }
            grade_text = grade(best_points)
            "Draw at the dock! Grade ${grade_text}. ${again}"
        } else if solo and winner(m) == "A" {
            grade_text = grade(a_points)
            points = a_points.to_str()
            "You win ${points}! Grade ${grade_text}. ${again}"
        } else if solo {
            grade_text = grade(a_points)
            points = a_points.to_str()
            cpu_points = b_points.to_str()
            "CPU wins ${cpu_points}-${points} - you lose. Grade ${grade_text}. ${again}"
        } else {
            winner_points = if winner(m) == "A" { a_points } else { b_points }
            grade_text = grade(winner_points)
            points = winner_points.to_str()
            "${winner(m)} wins ${points}! Grade ${grade_text}. ${again}"
        }
    } else if m.a.helm == 64 {
        "Moored: solo against the CPU or launch a two-player race from the Buttons row."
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
            "Neck and neck, ${to_go} rows to the dock. Tide tick ${pace}ms - queue a helm before it fires."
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
        a = channel(m.course, m.a, "A", "a", 15 - i)
        b = channel(m.course, m.b, "B", "b", 15 - i)
        "  ${a}    ${b}"
    })
    board = Str.join_with(rows, "\n")
    ticks = elapsed(m).to_str()
    lvl = (m.level + 1).to_str()
    crs = (m.course + 1).to_str()
    left = panel(m, m.a, "A")
    right = panel(m, m.b, "B")
    deck = buttons(m)
    note = status(m)
    alert = if m.notice == "" { "" } else { "${m.notice}\n" }
    legend = "Controls: A w/a/d, s winch, x burst - B i/j/l, k winch, m burst, pause/resume. Words work too."
    paused_line = if m.paused { "PAUSED - send resume or pause to continue.\n" } else { "" }
    "DOCKYARD DASH   Level ${lvl} Course ${crs}   Tick ${ticks}\nGOAL: dock your whole tow, barge included, at row 14 before the other tug; docking unlocks the next level.\nDANGER: # pilings and the quay walls snag hull or tow and cost a tick; the tide clock quickens near the dock.\n${paused_line}${alert}  ${left}     ${right}\n${board}\n${deck}\n${legend}\n${note}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if over(m) or m.a.helm == 64 or m.paused { "{}" }
    else {
        pace = interval(m).to_str()
        "{\"v\":1,\"subscribe\":[\"time.tick:${pace}\"],\"requests\":[]}"
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    a = m.a.distance.to_str()
    b = m.b.distance.to_str()
    result = winner(m)
    ticks = elapsed(m).to_str()
    mode = if m.a.helm == 64 { "moored" } else if m.b.helm == 64 { "solo" } else { "2p" }
    score_a = score(m, m.a).to_str()
    score_b = score(m, m.b).to_str()
    grade_a = grade(score(m, m.a))
    grade_b = grade(score(m, m.b))
    lvl = m.level.to_str()
    crs = m.course.to_str()
    "{\"a\":${a},\"b\":${b},\"ticks\":${ticks},\"a_hits\":${m.a.hits.to_str()},\"b_hits\":${m.b.hits.to_str()},\"mode\":\"${mode}\",\"score_a\":${score_a},\"score_b\":${score_b},\"grade_a\":\"${grade_a}\",\"grade_b\":\"${grade_b}\",\"level\":${lvl},\"course\":${crs},\"app_result\":{\"app_id\":\"dockyard-dash\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${result}\",\"summary\":\"${result} after ${ticks} ticks, A ${a}/14, B ${b}/14\"}}"
}

# D1, both queued helms, then one pair per tick. Even with a snag
# after every move both barges cover 14 rows within 28 ticks. A
# level/course suffix (|LC|) is appended only when either is
# nonzero, and a trailing "!" only while the ERROR notice shows,
# so legacy snapshots (neither suffix) stay byte-identical and
# still restore, while a noticed state round-trips exactly too.
digit_byte : U64 -> U8
digit_byte = |value|
    if value == 0 { 48 }
    else if value == 1 { 49 }
    else if value == 2 { 50 }
    else if value == 3 { 51 }
    else { 52 }

digit_value : U8 -> U64
digit_value = |byte|
    if byte == 48 { 0 }
    else if byte == 49 { 1 }
    else if byte == 50 { 2 }
    else if byte == 51 { 3 }
    else if byte == 52 { 4 }
    else { 9 }

snapshot : Model -> Str
snapshot = |m| {
    core = List.concat([68, 49, m.a.helm, m.b.helm], m.tape)
    leveled = if m.level == 0 and m.course == 0 { core } else {
        List.concat(core, [124, digit_byte(m.level), digit_byte(m.course), 124])
    }
    bytes = if m.notice == "" { leveled } else { List.append(leveled, 33) }
    match Str.from_utf8(bytes) {
        Ok(text) => if m.difficulty == "normal" { text } else { "${text}|diff:${m.difficulty}" }
        Err(_) => ""
    }
}

pending : Tug, U8 -> Tug
pending = |boat, code| { ..boat, helm: code }

# Restore replays the tape and accepts only states real play can
# reach: no moored tug carrying a tape, no solo tape the CPU would
# not have sailed, no queued helm past the finish line, no pairs
# after the race ended, and level/course inside their bounds. A
# trailing "!" is peeled first and puts the ERROR notice back.
restore : Str -> Model
restore = |text| {
    (core_text, diff, diff_ok) = match Str.split_last(text, "|diff:") {
        Ok(parts) => match Cohort.parse_difficulty(parts.after) {
            Ok(d) => if d != "normal" { (parts.before, d, Bool.True) } else { (parts.before, "normal", Bool.False) }
            Err(_) => (parts.before, "normal", Bool.False)
        }
        Err(_) => (text, "normal", Bool.True)
    }
    if !diff_ok {
        init(0)
    } else {
        bytes = Str.to_utf8(core_text)
        n = List.len(bytes)
        noticed = if n > 0 { RocText.byte_at(bytes, n - 1) == 33 } else { Bool.False }
        body_len = if noticed { n - 1 } else { n }
        suffixed = if body_len >= 8 {
            RocText.byte_at(bytes, body_len - 4) == 124 and RocText.byte_at(bytes, body_len - 1) == 124
        } else {
            Bool.False
        }
        core_len = if suffixed { body_len - 4 } else { body_len }
        level = if suffixed { digit_value(RocText.byte_at(bytes, body_len - 3)) } else { 0 }
        course = if suffixed { digit_value(RocText.byte_at(bytes, body_len - 2)) } else { 0 }
        suffix_ok = !suffixed or (level <= 3 and course <= 4 and !(level == 0 and course == 0))
        core = List.take_first(bytes, core_len)
        if core_len < 4 or core_len > 60 or core_len % 2 != 0 or !suffix_ok or
            RocText.byte_at(core, 0) != 68 or RocText.byte_at(core, 1) != 49 {
            init(0)
        } else {
            a = RocText.byte_at(core, 2)
            b = RocText.byte_at(core, 3)
            tape = List.drop_first(core, 4)
            solo = b == 64 and a != 64
            base = { a: tug_for_diff(level, diff), b: tug_for_diff(level, diff), tape: [], level: level, course: course, notice: "", paused: Bool.False, refused_caps: [], difficulty: diff }
            indices = List.map_with_index(tape, |_z, i| i)
            replayed = List.fold(indices, { m: base, ok: Bool.True }, |acc, i|
                if i % 2 != 0 or !acc.ok { acc }
                else {
                    code_a = RocText.byte_at(tape, i)
                    code_b = RocText.byte_at(tape, i + 1)
                    cpu_ok = if solo { code_b == cpu_code(acc.m) } else { Bool.True }
                    if over(acc.m) or !valid(acc.m.a, code_a) or !valid(acc.m.b, code_b) or !cpu_ok {
                        { ..acc, ok: Bool.False }
                    } else {
                        raced = race(acc.m, code_a, code_b)
                        fixed = if solo { { ..raced, b: { ..raced.b, helm: 64 } } } else { raced }
                        { m: fixed, ok: Bool.True }
                    }
                })
            m = replayed.m
            pending_ok =
                if a == 64 { b == 64 and List.len(tape) == 0 }
                else if !valid(m.a, a) { Bool.False }
                else if b == 64 { Bool.True }
                else { valid(m.b, b) }
            # A snag consumes the tick and retains the helm, even on
            # the beat when the other tug docks. Require the precise
            # helm from replay so no new input can follow a finish.
            finish_ok = !over(m) or (a == m.a.helm and b == m.b.helm)
            candidate = {
                ..m,
                a: pending(m.a, a),
                b: pending(m.b, b),
                notice: if noticed { error_notice } else { "" },
                difficulty: diff,
            }
            if replayed.ok and pending_ok and finish_ok and snapshot(candidate) == text {
                candidate
            } else {
                init(0)
            }
        }
    }
}

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

# Junk at the mooring is a loud ERROR with zero race change (this
# expect used to assert silent equality with init(0)).
expect snapshot(run(["tick", "a", "m"])) == "${snapshot(init(0))}!" and
    Str.contains(view(run(["tick", "a", "m"])), "ERROR") and wants(init(0)) == "{}"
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
# A tick past the finish line errors loudly, race untouched (this
# expect used to assert silent equality with finish).
expect snapshot(update(finish, 2, "tick")) == "${snapshot(finish)}!" and
    Str.contains(view(update(finish, 2, "tick")), "ERROR") and wants(finish) == "{}"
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
    # Clean but slow, bursts unspent: 1770 grades A, never S, so
    # dawdling cannot outscore the fastest clean docking.
    winner(docked) == "A" and docked.a.distance == 14 and docked.a.bursts == 2 and
        score(docked, docked.a) == 1770 and grade(score(docked, docked.a)) == "A"
}

# The tide quickens as the leader closes on the dock.
expect Str.contains(wants(run(["w"])), "time.tick:600")
expect Str.contains(wants(run(List.concat(["w"], List.repeat("tick", 6)))), "time.tick:480")
expect Str.contains(wants(run(List.concat(["w"], List.repeat("tick", 13)))), "time.tick:360")

# GOAL/DANGER lines and one verbatim state-aware Buttons: row.
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:") and
    Str.contains(view(init(0)), "Buttons: [solo] [launch]")
expect Str.contains(view(run(["c"])), "Buttons: [left] [right] [straight] [winch] [burst] [reset]")
expect Str.contains(view(run(["w"])),
    "Buttons: [a-left] [a-right] [a-straight] [a-winch] [a-burst] [b-left] [b-right] [b-straight] [b-winch] [b-burst] [reset]")
expect Str.contains(view(solo_win), "[next]") and !Str.contains(view(solo_dash), "[next]")

# Junk and extra arguments error loudly with zero race change
# (the snapshot gains only its trailing notice "!"), including
# B commands in solo and a burst with none in hand.
expect snapshot(run(["solo now"])) == "${snapshot(init(0))}!" and
    Str.contains(view(run(["solo now"])), "ERROR")
expect snapshot(run(["c", "left please"])) == "${snapshot(run(["c"]))}!" and
    Str.contains(view(run(["c", "left please"])), "ERROR")
expect snapshot(run(["c", "b-left"])) == "${snapshot(run(["c"]))}!" and
    Str.contains(view(run(["c", "b-left"])), "ERROR")
expect {
    base = run(["w"])
    spent = { ..base, a: { ..base.a, bursts: 0 } }
    !Str.contains(view(spent), "[a-burst]") and
        snapshot(update(spent, 1, "a-burst")) == "${snapshot(spent)}!" and
        Str.contains(view(update(spent, 1, "a-burst")), "ERROR")
}

# Every grade band S-F, and grades shown in a loss: the straight
# solo loss scores 870 (grade D); hugging the wall all race long
# scores 250 (grade F). Hugging it takes care with the toggle:
# left is queued while snagged, the clearing tick keeps that helm
# queued, and the next tick sails it into the wall - pressing "a"
# again after the clear would toggle left back off and run
# straight instead (the old alternating a/tick line did exactly
# that, reaching row 9 with 5 hits for 510, grade E).
wall : Model
wall = run([
    "c", "a", "tick", "a", "tick",
    "a", "tick", "tick", "a", "tick", "tick", "a", "tick", "tick",
    "a", "tick", "tick", "a", "tick", "tick", "a", "tick", "tick"
])
expect grade(1776) == "S" and grade(1775) == "A" and grade(1700) == "A" and
    grade(1699) == "B" and grade(1550) == "B" and grade(1549) == "C" and
    grade(1200) == "C" and grade(1199) == "D" and grade(800) == "D" and
    grade(799) == "E" and grade(400) == "E" and grade(399) == "F"
expect score(solo_dash, solo_dash.a) == 870 and Str.contains(view(solo_dash), "Grade D")
expect winner(wall) == "B" and wall.b.distance == 14
expect wall.a.distance == 8
expect wall.a.hits == 7
expect score(wall, wall.a) == 250
expect grade(score(wall, wall.a)) == "F" and Str.contains(view(wall), "Grade F")

# The seed deals the course; legacy snapshots stay byte-identical.
expect init(7).course == 2 and snapshot(init(7)) == "D1@@|02|" and
    restore("D1@@|02|") == init(7) and snapshot(init(0)) == "D1@@" and
    restore("D1@@") == init(0) and init(5) == init(0)
expect Str.contains(records(solo_win), "\"grade_a\":\"S\"") and
    Str.contains(records(solo_win), "\"level\":0") and
    Str.contains(records(solo_win), "\"course\":0")

# Winning unlocks next: level up, course rotates, tide quickens,
# and the harder race is still winnable to completion.
expect {
    harder = update(solo_win, 1, "next")
    events = ["a", "tick", "s", "a", "tick", "x", "tick", "s", "d", "tick", "a", "tick", "tick", "s", "d", "tick", "a", "tick", "tick", "s", "d", "tick", "a", "tick", "x", "tick"]
    won = List.fold(events, harder, |m, ev| update(m, 1, ev))
    harder.level == 1 and harder.course == 1 and harder.b.helm == 64 and
        Str.contains(wants(harder), "time.tick:540") and
        winner(won) == "A" and elapsed(won) == 12 and won.b.distance == 13 and won.a.hits == 0 and
        restore(snapshot(won)) == won
}

# Next cannot be farmed: a loss offers none, the top level offers
# none, and reset re-moors at the same level and course.
expect snapshot(update(solo_dash, 1, "next")) == snapshot(solo_dash) and
    Str.contains(view(update(solo_dash, 1, "next")), "ERROR")
expect {
    capped = { ..solo_win, level: 3 }
    !Str.contains(view(capped), "[next]") and
        snapshot(update(capped, 1, "next")) == "${snapshot(capped)}!" and
        Str.contains(view(update(capped, 1, "next")), "ERROR")
}
expect {
    harder = update(solo_win, 1, "next")
    remoored = update(harder, 1, "reset")
    remoored.level == 1 and remoored.course == 1 and remoored.a.helm == 64 and
        List.len(remoored.tape) == 0 and update(remoored, 1, "solo").level == 1
}

# Forged snapshots are bounded to reachable states: no tape at the
# mooring, no solo tape the CPU would not sail, no queued helm past
# the finish, no out-of-bounds or non-canonical level/course suffix.
expect restore("D1@@AA") == init(0) and restore("D1@AAA") == init(0)
expect restore("D1A@AB") == init(0) and snapshot(restore("D1A@AA")) == "D1A@AA"
expect restore("D1BAGAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA") == init(0)
expect restore("D1@@|90|") == init(0) and restore("D1@@|00|") == init(0) and
    restore("D1@@|30|").a.bursts == 1 and snapshot(restore("D1@@|10|")) == "D1@@|10|"

# The notice "!" round-trips, alone and after a level/course
# suffix; doubled or non-canonical markers are forged, not saved.
expect snapshot(run(["tick"])) == "D1@@!" and restore("D1@@!") == run(["tick"])
expect snapshot(update(init(7), 1, "junk")) == "D1@@|02|!" and
    restore("D1@@|02|!") == update(init(7), 1, "junk") and
    restore("D1@@!!") == init(0) and restore("D1@@|00|!") == init(0)

expect {
    saved = "D1CAAGADAAAAAAACAAAAAAADAAAGAGBACA|02|!"
    snapshot(restore(saved)) == saved
    and restore("D1BAAGADAAAAAAACAAAAAAADAAAGAGBACA|02|!") == init(0)
}

# Pause freezes tide clock and unsubscribes wants; resume continues.
expect {
    live = run(["w"])
    paused = update(live, 1, "pause")
    frozen = update(paused, 1, "tick")
    resumed = update(frozen, 1, "resume")
    paused.paused
        and frozen == paused
        and wants(paused) == "{}"
        and !resumed.paused
        and update(resumed, 1, "tick").a.distance == 1
        and Str.contains(view(live), "Controls:")
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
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

## R4.18 Powerboat Physics: floating dock ramps, hull-to-hull bump slowdown, and finite turbo limits.

ramp_at : U64, U64, U64 -> Bool
ramp_at = |course, row, col|
    !pile_at(course, row, col) and ((row + col + course) % 7 == 3) and row >= 2 and row <= 12

hull_bump : Tug, Tug -> Bool
hull_bump = |a, b|
    a.distance == b.distance and a.bow == b.bow

turbo_limit_for : U64, Str -> U64
turbo_limit_for = |level, diff|
    if diff == "easy" {
        3
    } else if diff == "hard" or diff == "insane" or diff == "expert" or level >= 3 {
        1
    } else {
        2
    }

expect {
    # R4.18 Powerboat ramps, hull-bump slowdown, and finite turbo limits verification.
    m0 = init(1)
    hard_m = update(m0, 1, "difficulty hard")
    easy_m = update(m0, 1, "difficulty easy")
    jumped = update(m0, 1, "ramp")
    bump_case = hull_bump({ ..m0.a, distance: 4, bow: 2 }, { ..m0.b, distance: 4, bow: 2 })
    no_bump = hull_bump({ ..m0.a, distance: 4, bow: 1 }, { ..m0.b, distance: 4, bow: 3 })
    on_ramp_m = { ..m0, course: 0, a: { ..m0.a, distance: 3, bow: 0, bursts: 2 } }
    # (0 + 3 + 0) % 7 == 3 -> check ramp_at(0, 2, 1): (2+1+0)%7 == 3
    ramp_cell_m = { ..m0, course: 0, a: { ..m0.a, distance: 2, bow: 1, bursts: 2 } }
    ramp_launched = update(ramp_cell_m, 1, "ramp")
    colliding_m = { ..hard_m, a: { ..hard_m.a, distance: 3, bow: 1, stern: 1, helm: 67 }, b: { ..hard_m.b, distance: 3, bow: 2, stern: 2, helm: 65 } }
    after_bump = race(colliding_m, 67, 65)
    turbo_limit_for(0, "easy") == 3
        and turbo_limit_for(0, "normal") == 2
        and turbo_limit_for(0, "hard") == 1
        and hard_m.a.bursts == 1
        and easy_m.a.bursts == 3
        and jumped.a.distance == 2
        and jumped.a.bursts == m0.a.bursts - 1
        and bump_case
        and !no_bump
        and (!ramp_at(0, 3, 0))
        and ramp_at(0, 2, 1)
        and ramp_launched.a.distance == 5
        and after_bump.a.distance == 3
        and on_ramp_m.a.distance == 3
}

# Regression (P4-I3): difficulty persists additively across snapshot/restore while normal stays byte-identical.
expect {
    m_norm = init(1)
    m_hard = update(m_norm, 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_bad = restore("${snapshot(m_norm)}|diff:bogus")
    !Str.contains(snapshot(m_norm), "|diff:")
        and r_hard.difficulty == "hard"
        and r_bad.difficulty == "normal"
}

# Regression (P4-I4): restore honors turbo_limit_for(level, diff) so hard restores 1 burst,
# easy restores 3 bursts, and an easy race spending all 3 bursts round-trips without wiping.
expect {
    m_hard = update(init(0), 1, "difficulty hard")
    m_easy = update(init(0), 1, "difficulty easy")
    spent3 = List.fold(["c", "x", "tick", "a", "x", "tick", "a", "x", "tick", "tick"], m_easy, |m, ev| update(m, 1, ev))
    r_hard = restore(snapshot(m_hard))
    r_easy = restore(snapshot(m_easy))
    r_spent3 = restore(snapshot(spent3))
    r_hard.a.bursts == 1
        and r_easy.a.bursts == 3
        and spent3.a.bursts == 0
        and spent3.a.distance == 6
        and r_spent3 == spent3
        and r_spent3.difficulty == "easy"
}

# Regression (P4-I5): mid-race difficulty change re-moors cleanly with tape == [] and exact bursts,
# preventing burst-refill exploits and ensuring restore(snapshot(m)) == m.
expect {
    mid_norm = run(["c", "x", "tick"])
    re_norm = update(mid_norm, 1, "difficulty normal")
    mid_easy = List.fold(["c", "x", "tick", "a", "x", "tick"], update(init(0), 1, "difficulty easy"), |m, ev| update(m, 1, ev))
    to_hard = update(mid_easy, 1, "difficulty hard")
    mid_norm.a.bursts == 1
        and List.is_empty(re_norm.tape)
        and re_norm.a.bursts == 2
        and re_norm.a.distance == 0
        and restore(snapshot(re_norm)) == re_norm
        and mid_easy.a.bursts == 1
        and to_hard.difficulty == "hard"
        and to_hard.a.bursts == 1
        and to_hard.b.bursts == 1
        and List.is_empty(to_hard.tape)
        and restore(snapshot(to_hard)) == to_hard
}
