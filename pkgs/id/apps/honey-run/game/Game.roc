import lib.RocNum
import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# A chain is the ordered list of fresh blooms since the last deposit.
# Three shifts: cumulative honey targets 10/24/40, tick limits 48/44/40.
# Clearing a shift banks 2 points per unused tick as bonus, resets the
# bee and blooms, and carries honey and hearts into the next shift.
# The alert field is a one-character feedback code; the notice line is
# always derived from it (plus the current state), so a checkpoint only
# needs the code to restore the exact feedback the player last saw.
# Hints are a scarce oracle, not an autopilot: at most 9 per run and
# each costs 10 points (hint+tick used to win hands-free for 560).
# Courses are seeds 0-9 (0/1 keep their exact legacy patrol/hive
# phases); Next advances to the following course, Reset replays this one.
Model : {
    difficulty : Str,
    refused_caps : List(Str),
    seed : U64,
    stage : U64,
    hearts : U64,
    bonus : U64,
    x : U64,
    y : U64,
    blooms : List(U64),
    honey : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    notice : Str,
    alert : Str,
    hints : U64,
    paused : Bool,
    endless_mode : Bool,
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

init : U64 -> Model
init = |seed| {
    difficulty: "normal",
    refused_caps: [],
    seed: seed % 10,
    stage: 1,
    hearts: 3,
    bonus: 0,
    x: 6,
    y: 5,
    blooms: [],
    honey: 0,
    ticks: 0,
    pending: ".",
    tape: "",
    phase: "in_progress",
    notice: "Fly B to * then meet H above",
    alert: ".",
    hints: 0,
    paused: Bool.False,
    endless_mode: Bool.False,
}

target : U64 -> U64
target = |stage|
    if stage <= 1 { 10 }
    else if stage == 2 { 24 }
    else if stage == 3 { 40 }
    else { 40 + (stage - 3) * 18 }

limit : U64 -> U64
limit = |stage|
    if stage <= 1 { 48 }
    else if stage == 2 { 44 }
    else if stage == 3 { 40 }
    else if stage < 8 { 40 - (stage - 3) * 2 }
    else { 30 }

beat_ms : U64 -> U64
beat_ms = |stage|
    if stage <= 1 { 460 }
    else if stage == 2 { 400 }
    else if stage == 3 { 340 }
    else {
        drop = (stage - 3) * 20
        if drop >= 140 { 200 } else { 340 - drop }
    }

flower : U64, U64 -> Bool
flower = |x, y|
    if y == 2 { x == 1 or x == 4 or x == 6 or x == 8 or x == 10 }
    else if y == 4 { x == 2 or x == 6 or x == 8 or x == 11 }
    else { y == 5 and (x == 4 or x == 9) }

# Every flower cell encoded as y * 13 + x, matching the chain list.
flowers : List(U64)
flowers = [27, 30, 32, 34, 36, 54, 58, 60, 63, 69, 74]

# The hive ping-pongs along row 0, x in 4..8: every 2 ticks on shifts
# 1-2, every tick on shift 3+. Odd seeds mirror its travel; courses
# 2-9 also phase-shift it (0/1 keep the legacy phase exactly).
hive : U64, U64, U64 -> U64
hive = |seed, stage, ticks| {
    offset = if seed < 2 { 0 } else { seed }
    p = if stage >= 3 { (ticks + offset) % 8 } else { (ticks / 2 + offset) % 8 }
    x = if p <= 4 { 4 + p } else { 12 - p }
    if seed % 2 == 0 { x } else { 12 - x }
}

# Wasps patrol rows 3 and 6 in opposite directions. From shift 2 a
# second pair joins, offset by 12 in the patrol phase, which mirrors
# each wasp's column (12 - col) on the same rows.
wasp : U64, U64, U64, U64, U64 -> Bool
wasp = |seed, stage, ticks, x, y| {
    offset = if seed == 0 { 0 } else if seed == 1 { 12 } else { (seed * 7) % 24 }
    p = (ticks + offset) % 24
    col = if p <= 12 { p } else { 24 - p }
    first = (y == 3 and x == col) or (y == 6 and x == 12 - col)
    second = stage >= 2 and ((y == 3 and x == 12 - col) or (y == 6 and x == col))
    first or second
}

spent : Model, U64, U64 -> Bool
spent = |m, x, y| List.any(m.blooms, |p| p == y * 13 + x)

pollen : List(U64) -> U64
pollen = |blooms| {
    n = List.len(blooms)
    n * (n + 1) / 2
}

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2| RocNum.abs_diff(x1, x2) + RocNum.abs_diff(y1, y2)

dest_x : Model, Str -> U64
dest_x = |m, key|
    if key == "a" and m.x > 0 { m.x - 1 }
    else if key == "d" and m.x < 12 { m.x + 1 }
    else { m.x }

dest_y : Model, Str -> U64
dest_y = |m, key|
    if key == "w" and m.y > 0 { m.y - 1 }
    else if key == "s" and m.y < 6 { m.y + 1 }
    else { m.y }

edge_bump : Model, Str -> Bool
edge_bump = |m, key|
    (key == "w" and m.y == 0) or (key == "s" and m.y == 6)
    or (key == "a" and m.x == 0) or (key == "d" and m.x == 12)

hint_budget : U64
hint_budget = 9

hint_cost : U64
hint_cost = 10

score : Model -> U64
score = |m| {
    gross = m.honey * 10 + m.bonus
    penalty = m.hints * hint_cost
    if gross > penalty { gross - penalty } else { 0 }
}

# S-F grade on net score. Provisional while flying; a lost run
# (stung/dusk) is capped at C however much honey it banked.
grade : Model -> Str
grade = |m| {
    points = score(m)
    raw =
        if points >= 570 { "S" }
        else if points >= 500 { "A" }
        else if points >= 430 { "B" }
        else if points >= 340 { "C" }
        else if points >= 220 { "D" }
        else if points >= 100 { "E" }
        else { "F" }
    if (m.phase == "stung" or m.phase == "dusk") and (raw == "S" or raw == "A" or raw == "B") { "C" }
    else { raw }
}

dir_word : Str -> Str
dir_word = |key|
    if key == "w" { "W" }
    else if key == "a" { "A" }
    else if key == "s" { "S" }
    else if key == "d" { "D" }
    else { "Hover" }

# The feedback line for every alert code, derived only from the code
# and the state it was raised in, so restore can rebuild it exactly.
notice_for : Model, Str -> Str
notice_for = |m, code| {
    dir_text = dir_word(m.pending)
    load = pollen(m.blooms)
    prev_stage = if m.stage > 1 { m.stage - 1 } else { 1 }
    points = score(m)
    hints_left = if m.hints < hint_budget { hint_budget - m.hints } else { 0 }
    left = if m.ticks <= limit(m.stage) { limit(m.stage) - m.ticks } else { 0 }
    if code == "W" { "Harvest complete! ${points.to_str()} pts, grade ${grade(m)} - [Next] next meadow or [Reset] same course" }
    else if code == "S" { "Stung out! ${points.to_str()} pts, grade ${grade(m)} - [Next] next meadow or [Reset] same course" }
    else if code == "D" { "Dusk fell at ${m.honey.to_str()}/${target(m.stage).to_str()} honey. [Next] next meadow or [Reset] same course - ${points.to_str()} pts, grade ${grade(m)}" }
    else if code == "c" { "Shift ${prev_stage.to_str()} cleared! Bonus banked (${m.bonus.to_str()} total), fly on" }
    else if code == "!" { "Wasp sting! Lost pollen and a heart - ${m.hearts.to_str()} left; flowers refreshed" }
    else if code == "k" { "Spent bloom! Chain broken, load lost; flowers refreshed" }
    else if code == "b" { "Honey banked! ${m.honey.to_str()}/${target(m.stage).to_str()} - flowers refreshed (${points.to_str()} pts)" }
    else if code == "o" { "Empty dock at H - collect fresh blooms (*) first" }
    else if code == "e" { "Edge bump! Bee stayed put, beat spent" }
    else if code == "g" { "Enough pollen! Dock at h (H next beat) to bank ${load.to_str()}" }
    else if code == "q" { "Queued ${dir_text} for the next beat" }
    else if code == "f" { "Hint (-${hint_cost.to_str()} pts, ${hints_left.to_str()} left): fly ${dir_text} - nearest fresh bloom" }
    else if code == "h" { "Hint (-${hint_cost.to_str()} pts, ${hints_left.to_str()} left): fly ${dir_text} - chain is enough, dock at H" }
    else if code == "u" { "Hint (-${hint_cost.to_str()} pts, ${hints_left.to_str()} left): fly ${dir_text} - dusk is close, dock at H" }
    else if code == "v" { "Hint (-${hint_cost.to_str()} pts, ${hints_left.to_str()} left): fly ${dir_text} - no fresh blooms left, dock at H" }
    else if code == "y" { "Hint: run over - [Next] next meadow or [Reset] same course" }
    else if code == "t" { "Run over (${m.phase}) - [Next] next meadow, [Reset] same course, [Hint] explains" }
    else if code == "z" { "No hints left (${hint_budget.to_str()} used) - fly [W] [A] [S] [D] or [Hover], [Tick] steps the beat" }
    else if code == "j" { "Hint already queued (${dir_text}) - [Tick] steps it; a repeat hint is not charged" }
    else if code == "n" { "Next locked until the run ends - bank ${m.honey.to_str()}/${target(m.stage).to_str()} honey first; [Reset] replays this course" }
    else if code == "i" and m.phase != "in_progress" { "Unknown command - run over, try [Hint] [Next] [Reset]" }
    else if code == "i" and m.hints >= hint_budget { "Unknown command - try [W] [A] [S] [D] [Hover] [Tick] [Reset]" }
    else if code == "i" { "Unknown command - try [W] [A] [S] [D] [Hover] [Hint] [Tick] [Reset]" }
    else if code == "." { "Fly B to * then meet H above" }
    else if code == "r" and flower(m.x, m.y) and spent(m, m.x, m.y) { "On a bloom - chain ${List.len(m.blooms).to_str()}, pollen ${load.to_str()}; keep chaining or dock at H" }
    else if code == "r" { "Beat spent - chain ${List.len(m.blooms).to_str()}, pollen ${load.to_str()}, dusk in ${left.to_str()}" }
    else { "* fresh   - spent   ! wasp" }
}

with_alert : Model, Str -> Model
with_alert = |m, code| { ..m, alert: code, notice: notice_for(m, code) }

# Hint: one greedy beat. Head for the nearest fresh bloom, or for the
# hive when the carried chain already reaches the target, dusk is
# close, or no fresh bloom remains. Landing cells are penalised for a
# wasp arriving next beat, a spent bloom, or an edge bump.
fresh_count : Model -> U64
fresh_count = |m|
    List.fold(flowers, 0, |n, p| if spent(m, p % 13, p / 13) { n } else { n + 1 })

nearest_fresh : Model -> U64
nearest_fresh = |m|
    List.fold(flowers, 999, |best, p|
        if spent(m, p % 13, p / 13) { best }
        else if best == 999 { p }
        else if manhattan(m.x, m.y, p % 13, p / 13) < manhattan(m.x, m.y, best % 13, best / 13) { p }
        else { best })

hint_mode : Model -> Str
hint_mode = |m| {
    left = if m.ticks <= limit(m.stage) { limit(m.stage) - m.ticks } else { 0 }
    if fresh_count(m) == 0 { "none" }
    else if m.honey + pollen(m.blooms) >= target(m.stage) { "target" }
    else if left <= 6 { "dusk" }
    else { "fresh" }
}

hint_code : Model -> Str
hint_code = |m| {
    mode = hint_mode(m)
    if mode == "target" { "h" }
    else if mode == "dusk" { "u" }
    else if mode == "none" { "v" }
    else { "f" }
}

move_score : Model, Str -> U64
move_score = |m, key| {
    dx = dest_x(m, key)
    dy = dest_y(m, key)
    near = nearest_fresh(m)
    gx = if hint_mode(m) == "fresh" { near % 13 } else { hive(m.seed, m.stage, m.ticks + 1) }
    gy = if hint_mode(m) == "fresh" { near / 13 } else { 0 }
    base = manhattan(dx, dy, gx, gy) * 10
    wasp_pen = if wasp(m.seed, m.stage, m.ticks + 1, dx, dy) { 1000 } else { 0 }
    spent_pen =
        if (dx != m.x or dy != m.y) and flower(dx, dy) and spent(m, dx, dy) { 500 }
        else { 0 }
    edge_pen = if edge_bump(m, key) { 100 } else { 0 }
    dock = dy == 0 and dx == hive(m.seed, m.stage, m.ticks + 1)
    landing_pen =
        if flower(dx, dy) and !spent(m, dx, dy) { 0 }
        else if dock and List.len(m.blooms) > 0 { 0 }
        else if dock { 3 }
        else { 5 }
    base + wasp_pen + spent_pen + edge_pen + landing_pen
}

hint_key : Model -> Str
hint_key = |m| {
    sw = move_score(m, "w")
    sa = move_score(m, "a")
    ss = move_score(m, "s")
    sd = move_score(m, "d")
    sx = move_score(m, "x")
    if sw <= sa and sw <= ss and sw <= sd and sw <= sx { "w" }
    else if sa <= ss and sa <= sd and sa <= sx { "a" }
    else if ss <= sd and ss <= sx { "s" }
    else if sd <= sx { "d" }
    else { "x" }
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or m.paused or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        ticks = m.ticks + 1
        key = m.pending
        x = dest_x(m, key)
        y = dest_y(m, key)
        landed = (m.x != x or m.y != y) and flower(x, y)
        sting = wasp(m.seed, m.stage, ticks, x, y)
        repeat_bloom = landed and spent(m, x, y)
        unload = y == 0 and x == hive(m.seed, m.stage, ticks) and List.len(m.blooms) > 0
        empty_dock = y == 0 and x == hive(m.seed, m.stage, ticks) and List.len(m.blooms) == 0
        bumped = edge_bump(m, key)
        blooms =
            if sting or repeat_bloom or unload { [] }
            else if landed { List.append(m.blooms, y * 13 + x) }
            else { m.blooms }
        honey = if unload { m.honey + pollen(m.blooms) } else { m.honey }
        hearts = if sting and m.hearts > 0 { m.hearts - 1 } else { m.hearts }
        # Only a deposit clears a shift, so an overshooting chain cannot
        # cascade through later targets without banking again.
        cleared = unload and honey >= target(m.stage)
        bonus =
            if cleared and ticks <= limit(m.stage) { m.bonus + 2 * (limit(m.stage) - ticks) }
            else { m.bonus }
        advance = cleared and (m.stage < 3 or m.endless_mode)
        phase =
            if sting and hearts == 0 { "stung" }
            else if cleared and m.stage == 3 and !m.endless_mode { "harvested" }
            else if ticks == limit(m.stage) and !cleared { "dusk" }
            else { "in_progress" }
        alert_code =
            if phase == "harvested" { "W" }
            else if advance { "c" }
            else if phase == "stung" { "S" }
            else if phase == "dusk" { "D" }
            else if sting { "!" }
            else if repeat_bloom { "k" }
            else if unload { "b" }
            else if empty_dock { "o" }
            else if bumped { "e" }
            else if pollen(blooms) + honey >= target(m.stage) { "g" }
            else { "r" }
        base = {
            ..m,
            x: if advance { 6 } else { x },
            y: if advance { 5 } else { y },
            stage: if advance { m.stage + 1 } else { m.stage },
            hearts: hearts,
            bonus: bonus,
            ticks: if advance { 0 } else { ticks },
            blooms: if advance { [] } else { blooms },
            honey: honey,
            phase: phase,
            notice: "",
            alert: alert_code,
            pending: ".",
            tape: "${m.tape}${m.pending}",
        }
        with_alert(base, alert_code)
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "w" or key == "s" or key == "x"

# Every accepted spelling canonicalises here, before anything reaches
# pending or the tape: capitals, button labels, arrows, and words.
# step is Tick, new is Next (next meadow), restart is Reset.
canonical_exact : Str -> Str
canonical_exact = |key|
    if key == "w" or key == "W" or key == "[w]" or key == "[W]" or key == "up" or key == "Up" or key == "UP" or key == "[up]" or key == "north" or key == "North" or key == "NORTH" or key == "[north]" or key == "[North]" or key == "[NORTH]" or key == "[Up]" or key == "[UP]" or key == "↑" or key == "[↑]" or key == "^" or key == "[^]" { "w" }
    else if key == "a" or key == "A" or key == "[a]" or key == "[A]" or key == "left" or key == "Left" or key == "LEFT" or key == "[left]" or key == "west" or key == "West" or key == "WEST" or key == "[west]" or key == "[West]" or key == "[WEST]" or key == "[Left]" or key == "[LEFT]" or key == "←" or key == "[←]" { "a" }
    else if key == "s" or key == "S" or key == "[s]" or key == "[S]" or key == "down" or key == "Down" or key == "DOWN" or key == "[down]" or key == "south" or key == "South" or key == "SOUTH" or key == "[south]" or key == "[South]" or key == "[SOUTH]" or key == "[Down]" or key == "[DOWN]" or key == "↓" or key == "[↓]" { "s" }
    else if key == "d" or key == "D" or key == "[d]" or key == "[D]" or key == "right" or key == "Right" or key == "RIGHT" or key == "[right]" or key == "east" or key == "East" or key == "EAST" or key == "[east]" or key == "[East]" or key == "[EAST]" or key == "[Right]" or key == "[RIGHT]" or key == "→" or key == "[→]" { "d" }
    else if key == "x" or key == "X" or key == "[x]" or key == "[X]" or key == "." or key == "hover" or key == "Hover" or key == "HOVER" or key == "[hover]" or key == "[Hover]" or key == "wait" or key == "Wait" or key == "WAIT" or key == "[wait]" or key == "[Wait]" or key == "[WAIT]" or key == "[HOVER]" { "x" }
    else if key == "hint" or key == "Hint" or key == "HINT" or key == "[hint]" or key == "[Hint]" or key == "[HINT]" { "hint" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "[next]" or key == "[Next]" or key == "new" or key == "New" or key == "NEW" or key == "[new]" or key == "[New]" or key == "[NEW]" or key == "[NEXT]" { "next" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "[reset]" or key == "[Reset]" or key == "restart" or key == "Restart" or key == "RESTART" or key == "[restart]" or key == "[Restart]" or key == "[RESTART]" or key == "[RESET]" { "reset" }
    else if key == "tick" or key == "Tick" or key == "TICK" or key == "[tick]" or key == "[Tick]" or key == "step" or key == "Step" or key == "STEP" or key == "[step]" or key == "[Step]" or key == "[STEP]" or key == "[TICK]" { "tick" }
    else if key == "p" or key == "P" or key == "pause" or key == "Pause" or key == "PAUSE" or key == "[pause]" or key == "[Pause]" { "pause" }
    else if key == "resume" or key == "Resume" or key == "RESUME" or key == "[resume]" or key == "[Resume]" { "resume" }
    else { "" }

# Surrounding whitespace from a text box is not a different command.
canonical : Str -> Str
canonical = |key| canonical_exact(Str.trim(key))

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    home = y == 0 and x == hive(m.seed, m.stage, m.ticks)
    # Docking is judged against where H will be on the beat that lands,
    # so mark that cell too; it is the cell a queued move must reach.
    home_next = y == 0 and x == hive(m.seed, m.stage, m.ticks + 1)
    if m.x == x and m.y == y { if home { "@" } else { "B" } }
    else if home { "H" }
    else if home_next { "h" }
    else if y == 0 and x >= 4 and x <= 8 { "=" }
    else if wasp(m.seed, m.stage, m.ticks, x, y) { "!" }
    else if flower(x, y) { if spent(m, x, y) { "-" } else { "*" } }
    else { "." }
}

# Warnings about the beat that is about to happen: a wasp sharing the
# queued landing cell next beat, a spent bloom or the meadow edge
# ahead, dusk within three beats, the last heart, or a READY dock prompt.
danger_lines : Model -> Str
danger_lines = |m| {
    dx = dest_x(m, m.pending)
    dy = dest_y(m, m.pending)
    left = if m.ticks <= limit(m.stage) { limit(m.stage) - m.ticks } else { 0 }
    live = m.phase == "in_progress"
    wasp_line =
        if live and wasp(m.seed, m.stage, m.ticks + 1, dx, dy) { "DANGER: wasp shares your next cell - change course\n" }
        else { "" }
    spent_line =
        if live and (dx != m.x or dy != m.y) and flower(dx, dy) and spent(m, dx, dy) { "DANGER: spent bloom ahead - landing breaks the chain\n" }
        else { "" }
    edge_line =
        if live and edge_bump(m, m.pending) { "DANGER: meadow edge ahead - a bump wastes the beat\n" }
        else { "" }
    dusk_line =
        if live and left > 0 and left <= 3 { "DANGER: dusk in ${left.to_str()} beat(s) - dock at H or the shift ends\n" }
        else { "" }
    heart_line =
        if live and m.hearts == 1 { "DANGER: last heart - one more sting ends the run\n" }
        else { "" }
    # The "enough pollen" alert is overwritten by the next queued move,
    # so the dock-now prompt also lives here, where it cannot be lost.
    ready_line =
        if live and List.len(m.blooms) > 0 and m.honey + pollen(m.blooms) >= target(m.stage) { "READY: enough pollen - dock at h (H next beat) to bank ${pollen(m.blooms).to_str()}\n" }
        else { "" }
    Str.concat(Str.concat(Str.concat(Str.concat(Str.concat(wasp_line, spent_line), edge_line), dusk_line), heart_line), ready_line)
}

# Verbatim state-aware buttons: every label is an exact typed command.
# Next is gated while a run is live, so it is not offered then; Hint
# disappears once the hint budget is spent. Typed [Next]/[Hint] in
# those states still answer with an ERROR and change nothing else.
button_row : Model -> Str
button_row = |m|
    if m.phase != "in_progress" { "[Hint] [Next] [Reset]" }
    else if m.paused { "[Resume] [Reset]" }
    else if m.hints >= hint_budget { "[W] [A] [S] [D] [Hover] [Tick] [Reset]" }
    else { "[W] [A] [S] [D] [Hover] [Hint] [Tick] [Reset]" }

feedback_label : Model -> Str
feedback_label = |m|
    if m.alert == "i" or m.alert == "n" or m.alert == "t" or m.alert == "z" or m.alert == "j" { "ERROR" }
    else { "NOTICE" }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 7), |_z, y| {
        cells = List.map_with_index(List.repeat("", 13), |_v, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "| ${line} |"
    })
    grid = Str.join_with(rows, "\n")
    left = if m.ticks <= limit(m.stage) { limit(m.stage) - m.ticks } else { 0 }
    load = pollen(m.blooms)
    chain = List.len(m.blooms)
    goal = "GOAL: bank ${target(m.stage).to_str()} honey before dusk (shifts 10/24/40); chain fresh blooms (*) and dock at H; unused beats bank bonus"
    shift_note =
        if m.stage == 2 { "Shift 2: a second wasp pair joins; dusk comes sooner" }
        else if m.stage >= 3 { "Shift ${m.stage.to_str()}: H steps every beat; dusk comes soonest (${beat_ms(m.stage).to_str()}ms)" }
        else { "Shift 1: one wasp pair patrols; H steps every 2 beats" }
    danger_text = danger_lines(m)
    # A fresh shift (start, or just cleared) is paused: the clock will
    # not move until a move is queued or [Tick] starts it hovering.
    queued =
        if m.paused { "PAUSED - press [p] or resume to continue" }
        else if m.phase == "in_progress" and m.ticks == 0 and m.pending == "." { "Paused - queue a direction/[Hover] or press [Tick] to start the beat" }
        else if m.pending == "." { "Hover (default)" }
        else { dir_word(m.pending) }
    buttons_text = button_row(m)
    hints_left = if m.hints < hint_budget { hint_budget - m.hints } else { 0 }
    shift_label = if m.endless_mode { "Wave ${m.stage.to_str()} [ENDLESS]" } else { "Shift ${m.stage.to_str()}/3" }
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    "HONEY RUN  Course ${m.seed.to_str()}  ${shift_label}  Honey ${m.honey.to_str()}/${target(m.stage).to_str()}  ${score(m).to_str()} pts  Grade ${grade(m)}${pause_tag}\n${goal}\n${shift_note}\n${grid}\nB bee  H hive  h hive next beat  @ docked  * fresh  - spent  ! wasp  = hive path\nChain ${chain.to_str()}  Pollen ${load.to_str()}  Dusk in ${left.to_str()}  Hearts ${m.hearts.to_str()}  Hints ${hints_left.to_str()} left (-${hint_cost.to_str()} pts each)\n${danger_text}${feedback_label(m)}: ${m.notice}\nQueued: ${queued}\nButtons: ${buttons_text}"
}

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.stage)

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
    points = score(m).to_str()
    honey = m.honey.to_str()
    stage = m.stage.to_str()
    "{\"honey\":${honey},\"stage\":${stage},\"hearts\":${m.hearts.to_str()},\"ticks\":${m.ticks.to_str()},\"hints\":${m.hints.to_str()},\"grade\":\"${grade(m)}\",\"score\":${points},\"app_result\":{\"app_id\":\"honey-run\",\"result_kind\":\"completion\",\"players\":[\"bee\"],\"outcome\":\"${m.phase}\",\"score\":${points},\"summary\":\"shift ${stage}, ${honey} honey, ${m.phase}\"}}"
}

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and command(key) { { ..m, pending: key } } else { m }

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

next_course : Model -> U64
next_course = |m| (m.seed + 1) % 10

# Reset replays the same course (preserving the setup). Next is gated
# while a run is live (it explains instead of acting) and, once the
# run has ended, starts the next course. Hints cost points from a
# 9-per-run budget; a repeat hint for the already-queued beat and a
# hint past the budget are refused with no charge and no state change
# beyond the ERROR line. Terminal Hint guidance is free. A manual
# Tick steps the queued beat and starts a paused shift by hovering; a clock tick leaves a paused shift idle.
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
id_raw_update = |m, _pid, key| {
    trimmed = Str.trim(key)
    canon = canonical(trimmed)
    # The clock is checked before the size cap: a time.tick payload
    # carrying extra host metadata is still the clock, not an unknown
    # command, however long it is.
    if trimmed == "time.tick" or clock(trimmed) { if m.paused { m } else { tick(m) } }
    else if List.len(Str.to_utf8(trimmed)) > 512 { with_alert(m, "i") }
    else if canon == "reset" { init(m.seed) }
    else if Cohort.is_endless_cmd(trimmed) {
        { ..m, endless_mode: Bool.True, notice: "Endless mode active: shifts escalate forever!" }
    }
    else if canon == "pause" or canon == "resume" {
        if m.phase != "in_progress" { with_alert(m, "t") }
        else if canon == "resume" or m.paused { { ..m, paused: Bool.False, notice: "Resumed" } }
        else { { ..m, paused: Bool.True, notice: "PAUSED - press [p] or resume to continue" } }
    }
    else if m.paused { { ..m, notice: "PAUSED - press [p] or resume to continue" } }
    else if canon == "next" {
        if m.phase == "in_progress" { with_alert(m, "n") } else { init(next_course(m)) }
    }
    else if canon == "hint" {
        if m.phase != "in_progress" { with_alert(m, "y") }
        else if m.hints >= hint_budget { with_alert(m, "z") }
        else if (m.alert == "f" or m.alert == "h" or m.alert == "u" or m.alert == "v") and m.pending == hint_key(m) { with_alert(m, "j") }
        else { with_alert({ ..queue(m, hint_key(m)), hints: m.hints + 1 }, hint_code(m)) }
    }
    else if canon == "tick" {
        if m.phase != "in_progress" { with_alert(m, "t") }
        else if m.pending == "." { tick(queue(m, "x")) }
        else { tick(m) }
    }
    else if command(canon) {
        if m.phase == "in_progress" { with_alert(queue(m, canon), "q") }
        else { with_alert(m, "t") }
    }
    else { with_alert(m, "i") }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase != "in_progress" or m.paused or (m.ticks == 0 and m.pending == ".") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:${beat_ms(m.stage).to_str()}\"],\"requests\":[]}" }

# Canonical replay has a version tag, course digit, queued key, the
# one-character alert code, the hints-used digit and one byte per
# completed beat across all three shifts (at most 48 + 44 + 40 = 132
# beats). No externally supplied score or timer. Legacy H2
# checkpoints (no hints digit; hints were free then, so they restore
# with 0 used) and H1 checkpoints (no alert code either; the alert is
# whatever the replayed tape last raised) still restore, validated
# against their own formats, and re-snapshot as H3. Legacy
# single-shift tapes replay under the three-shift rules: the old
# harvest route now clears shift 1 and continues into shift 2.
base_snapshot : Model -> Str
base_snapshot = |m| "H3${m.seed.to_str()}${m.pending}${m.alert}${m.hints.to_str()}${m.tape}"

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
    s0 = base_snapshot(m)
    s1 = if m.endless_mode { "${s0}|endless" } else { s0 }
    if m.paused { "${s1}|paused" } else { s1 }
}

h2_snapshot : Model -> Str
h2_snapshot = |m| "H2${m.seed.to_str()}${m.pending}${m.alert}${m.tape}"

legacy_snapshot : Model -> Str
legacy_snapshot = |m| "H1${m.seed.to_str()}${m.pending}${m.tape}"

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| tick(queue(m, key)))

# An alert code must be one the state could actually have raised:
# terminal codes only on their ending, hint codes only with the exact
# beat the hint would queue, and so on.
code_ok : Model, Str -> Bool
code_ok = |m, code|
    # A queued move may sit beside a beat-raised code: that is exactly
    # what a legacy H1 checkpoint with a queued key restores to, and
    # its H3 snapshot must round-trip. What is checked is that the
    # state could have raised the code at all, including where the bee
    # must be standing: a bank/empty-dock alert means on the hive cell,
    # a sting means sharing a wasp cell with an empty load, a spent
    # bloom means standing on a flower with the chain cleared, and an
    # edge bump means on the meadow edge. Hint codes allow 0 hints
    # used only because a legacy H2 hint checkpoint restores that way.
    if m.hints > hint_budget { Bool.False }
    else if code == "W" {
        m.phase == "harvested" and m.stage == 3 and m.honey >= 40
        and m.blooms == [] and m.y == 0 and m.x == hive(m.seed, m.stage, m.ticks)
    }
    else if code == "S" {
        m.phase == "stung" and m.hearts == 0 and m.blooms == []
        and wasp(m.seed, m.stage, m.ticks, m.x, m.y)
    }
    else if code == "D" { m.phase == "dusk" and m.ticks == limit(m.stage) }
    else if code == "y" or code == "t" { m.phase != "in_progress" }
    else if code == "n" { m.phase == "in_progress" }
    else if code == "z" { m.phase == "in_progress" and m.hints >= hint_budget }
    else if code == "j" {
        m.phase == "in_progress" and m.hints > 0 and m.pending == hint_key(m)
    }
    else if code == "f" or code == "h" or code == "u" or code == "v" {
        m.phase == "in_progress" and code == hint_code(m) and m.pending == hint_key(m)
    }
    else if code == "q" { m.phase == "in_progress" and command(m.pending) }
    else if code == "c" {
        m.phase == "in_progress" and m.stage > 1 and m.ticks == 0
        and m.x == 6 and m.y == 5 and m.blooms == []
        and m.honey >= target(m.stage - 1)
    }
    else if code == "." {
        m.tape == "" and m.stage == 1 and m.honey == 0 and m.hearts == 3
        and m.bonus == 0 and m.hints == 0 and m.x == 6 and m.y == 5
        and m.blooms == [] and m.ticks == 0 and m.phase == "in_progress"
    }
    else if code == "i" { Bool.True }
    else if code == "g" {
        m.phase == "in_progress" and m.ticks > 0
        and m.honey + pollen(m.blooms) >= target(m.stage)
    }
    else if code == "b" {
        m.phase == "in_progress" and m.ticks > 0 and m.blooms == []
        and m.honey > 0 and m.honey < target(m.stage)
        and m.y == 0 and m.x == hive(m.seed, m.stage, m.ticks)
    }
    else if code == "k" {
        m.phase == "in_progress" and m.ticks > 0 and m.blooms == []
        and flower(m.x, m.y)
    }
    else if code == "!" {
        m.phase == "in_progress" and m.ticks > 0 and m.hearts < 3
        and m.blooms == [] and wasp(m.seed, m.stage, m.ticks, m.x, m.y)
    }
    else if code == "o" {
        m.phase == "in_progress" and m.ticks > 0 and m.blooms == []
        and m.y == 0 and m.x == hive(m.seed, m.stage, m.ticks)
    }
    else if code == "e" {
        m.phase == "in_progress" and m.ticks > 0
        and (m.x == 0 or m.x == 12 or m.y == 0 or m.y == 6)
    }
    else if code == "r" { m.phase == "in_progress" and m.ticks > 0 }
    else { Bool.False }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    no_pause = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    was_endless = Str.ends_with(no_pause, "|endless")
    core = if was_endless { Str.drop_suffix(no_pause, "|endless") } else { no_pause }
    bytes = Str.to_utf8(core)
    if List.len(bytes) < 4 or List.len(bytes) > 140 {
        init(0)
    } else {
        version = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
        seed = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        pending_key = RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))
        # A checkpoint that fails validation restarts fresh, but on the
        # course its header named: a corrupt course-7 save must not
        # silently drop the player back onto the seed-0 course.
        fallback = init(seed)
        if version == "H1" {
            played = play(init(seed), RocText.text_of(List.drop_first(bytes, 4)))
            candidate = queue(played, pending_key)
            if legacy_snapshot(candidate) == core { candidate } else { fallback }
        } else if version == "H2" and List.len(bytes) >= 5 {
            alert_code = RocText.text_of(List.sublist(bytes, { start: 4, len: 1 }))
            played2 = play(init(seed), RocText.text_of(List.drop_first(bytes, 5)))
            candidate2 = with_alert(queue(played2, pending_key), alert_code)
            if code_ok(candidate2, alert_code) and h2_snapshot(candidate2) == core { candidate2 }
            else { fallback }
        } else if version == "H3" and List.len(bytes) >= 6 {
            alert3 = RocText.text_of(List.sublist(bytes, { start: 4, len: 1 }))
            hints_used = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 5, len: 1 }))) {
                Ok(n) => n
                Err(_) => 0
            }
            base_init = { ..init(seed), endless_mode: was_endless }
            played3 = play(base_init, RocText.text_of(List.drop_first(bytes, 6)))
            candidate3 = with_alert({ ..queue(played3, pending_key), hints: hints_used, paused: was_paused and played3.phase == "in_progress" }, alert3)
            if code_ok(candidate3, alert3) and base_snapshot(candidate3) == core { candidate3 }
            else { fallback }
        } else if version == "H1" or version == "H2" or version == "H3" {
            fallback
        } else {
            init(0)
        }
    }
}

# The old single-shift finish route now clears shift 1 in 12 ticks:
# bonus 2 * (48 - 12) = 72, score 10 * 10 + 72 = 172, into shift 2.
finish : Model
finish = play(init(0), "wddwwaaww...")

# BFS-found campaign route (per-shift shortest from the carried state):
# shift 1 in 10 ticks, shift 2 in 13, shift 3 in 14.
shift3 : Model
shift3 = play(init(0), "wddwwaawwdwddsdwwwaaaww")

win : Model
win = play(init(0), "wddwwaawwdwddsdwwwaaawwwddsdwwwaaawwx")

stung_run : Model
stung_run = List.fold(List.repeat("", 24), play(init(0), "ww...."), |m, _z| tick(m))

dusk_run : Model
dusk_run = List.fold(List.repeat("", 47), play(init(0), "x"), |m, _z| tick(m))

alias_run : Model
alias_run = update(update(update(update(update(update(init(0), 0, "[W]"), 0, "Tick"), 0, "Right"), 0, "step"), 0, "→"), 0, "[Tick]")

button_win : Model
button_win =
    List.fold(
        ["[W]", "[D]", "[D]", "[W]", "[W]", "[A]", "[A]", "[W]", "[W]",
         "[D]", "[W]", "[D]", "[D]", "[S]", "[D]", "[W]", "[W]", "[W]",
         "[A]", "[A]", "[A]", "[W]", "[W]", "[W]", "[D]", "[D]", "[S]",
         "[D]", "[W]", "[W]", "[W]", "[A]", "[A]", "[A]", "[W]", "[W]", "[Hover]"],
        init(0),
        |m, label| update(update(m, 0, label), 0, "[Tick]")
    )

expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect {
    unknown = update(init(1), 1, "?")
    unknown.alert == "i" and unknown.pending == "." and unknown.tape == ""
    and Str.contains(view(unknown), "ERROR: Unknown command")
}
expect update(queue(init(0), "s"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "s")
expect update(play(init(1), "s."), 1, "reset") == init(1)
expect {
    pending = queue(play(init(1), "s."), "a")
    restore(snapshot(pending)) == pending
}
expect finish.phase == "in_progress" and finish.stage == 2 and finish.ticks == 0 and finish.honey == 10 and finish.bonus == 72 and score(finish) == 172 and finish.hearts == 3 and finish.x == 6 and finish.y == 5 and finish.blooms == []
expect shift3.phase == "in_progress" and shift3.stage == 3 and shift3.ticks == 0 and shift3.honey == 25 and shift3.bonus == 138 and shift3.hearts == 3
expect win.phase == "harvested" and win.stage == 3 and win.ticks == 14 and win.honey == 40 and win.bonus == 190 and score(win) == 590 and win.hearts == 3
expect {
    after_win = update(win, 1, "a")
    after_win.alert == "t" and after_win.phase == "harvested" and after_win.tape == win.tape
    and Str.contains(view(after_win), "[Next] next meadow") and Str.contains(view(after_win), "ERROR: Run over")
    and tick(win) == win and wants(win) == "{}"
}
expect restore(snapshot(win)) == win and restore(snapshot(finish)) == finish and restore("${snapshot(win)}.") == init(0)
expect restore("H10.s?") == init(0) and restore("H20.s") == init(0) and restore("H12.s").seed == 2
expect play(init(0), "wddaa").blooms == []
expect pollen(play(init(0), "wxx").blooms) == 1
expect pollen(play(init(0), "wddwwaa").blooms) == 10
expect play(init(0), "ww....").hearts == 2 and play(init(0), "ww....").blooms == [] and play(init(0), "ww....").phase == "in_progress"
expect stung_run.phase == "stung" and stung_run.hearts == 0 and stung_run.stage == 1
expect dusk_run.phase == "dusk" and dusk_run.stage == 1 and dusk_run.hearts == 3
expect wants(queue(init(0), "x")) == "{\"v\":1,\"subscribe\":[\"time.tick:460\"],\"requests\":[]}" and wants(queue(finish, "x")) == "{\"v\":1,\"subscribe\":[\"time.tick:400\"],\"requests\":[]}" and wants(queue(shift3, "x")) == "{\"v\":1,\"subscribe\":[\"time.tick:340\"],\"requests\":[]}"
expect Str.contains(view(finish), "HONEY RUN  Course 0  Shift 2/3  Honey 10/24  172 pts  Grade E") and Str.contains(view(finish), "Hearts 3") and Str.contains(view(finish), "Shift 1 cleared!") and Str.contains(records(win), "\"stage\":3") and Str.contains(records(win), "\"hearts\":3") and Str.contains(records(win), "shift 3, 40 honey, harvested")
expect Str.contains(view(init(0)), "GOAL: bank 10 honey before dusk (shifts 10/24/40)") and Str.contains(view(init(0)), "Buttons: [W] [A] [S] [D] [Hover] [Hint] [Tick] [Reset]") and !Str.contains(view(init(0)), "[Next]") and Str.contains(view(win), "Buttons: [Hint] [Next] [Reset]") and !Str.contains(view(win), "[W]")
expect canonical("[W]") == "w" and canonical("↑") == "w" and canonical("north") == "w" and canonical("Left") == "a" and canonical("←") == "a" and canonical("DOWN") == "s" and canonical("east") == "d" and canonical("Hover") == "x" and canonical("wait") == "x" and canonical("Hint") == "hint" and canonical("[Hint]") == "hint" and canonical("Next") == "next" and canonical("new") == "next" and canonical("Reset") == "reset" and canonical("restart") == "reset" and canonical("Tick") == "tick" and canonical("step") == "tick" and canonical("[Hover]") == "x" and canonical("?") == ""
expect alias_run.tape == "wdd" and alias_run.x == 8 and alias_run.y == 4 and alias_run.pending == "."
expect {
    clock_idle = update(finish, 0, "{\"cap\":\"time.tick\"}")
    manual_start = update(finish, 0, "Tick")
    manual_queued = update(queue(init(0), "w"), 0, "[Tick]")
    clock_idle == finish and manual_start.ticks == 1 and manual_start.stage == 2
    and manual_start.tape == "${finish.tape}x"
    and manual_queued == play(init(0), "w")
    and update(init(0), 0, "time.tick") == init(0)
}
expect {
    hinted = update(init(0), 0, "Hint")
    hinted.pending == "w" and hinted.alert == "f"
    and Str.contains(view(hinted), "NOTICE: Hint (-10 pts, 8 left): fly W - nearest fresh bloom") and hinted.hints == 1 and score(hinted) == 0
    and snapshot(hinted) == "H30wf1" and restore(snapshot(hinted)) == hinted and restore("H20wf").pending == "w" and restore("H20wf").hints == 0
}
expect {
    enough_hint = update(play(init(0), "wddwwaa"), 0, "[Hint]")
    dusk_state = List.fold(List.repeat("", 44), play(init(0), "x"), |m, _z| tick(m))
    dusk_hint = update(dusk_state, 0, "hint")
    terminal_hint = update(win, 0, "Hint")
    enough_hint.pending == "w" and enough_hint.alert == "h"
    and Str.contains(view(enough_hint), "chain is enough, dock at H")
    and dusk_hint.pending == "w" and dusk_hint.alert == "u"
    and Str.contains(view(dusk_hint), "dusk is close, dock at H")
    and terminal_hint.alert == "y" and terminal_hint.pending == "."
    and Str.contains(view(terminal_hint), "[Next] next meadow or [Reset] same course") and terminal_hint.hints == 0
}
expect {
    wasp_state = play(init(0), "ww...")
    spent_state = queue(play(init(0), "wdda"), "a")
    dusk_state = List.fold(List.repeat("", 44), play(init(0), "x"), |m, _z| tick(m))
    heart_state = List.fold(List.repeat("", 12), play(init(0), "ww...."), |m, _z| tick(m))
    Str.contains(view(wasp_state), "DANGER: wasp shares your next cell")
    and Str.contains(view(spent_state), "DANGER: spent bloom ahead")
    and Str.contains(view(dusk_state), "DANGER: dusk in 3 beat(s)")
    and heart_state.hearts == 1
    and Str.contains(view(heart_state), "DANGER: last heart")
    and !Str.contains(view(init(0)), "DANGER")
}
expect {
    bumped = tick(queue(play(init(0), "aaaaaa"), "a"))
    empty = play(init(0), "awwwwwxxxxxxxx")
    banked = play(init(0), "wwwww")
    bumped.alert == "e" and bumped.x == 0 and bumped.ticks == 7
    and Str.contains(view(bumped), "Edge bump!")
    and empty.alert == "o" and empty.honey == 0 and empty.ticks == 14
    and Str.contains(view(empty), "Empty dock at H")
    and banked.alert == "b" and banked.honey == 3
    and Str.contains(view(banked), "Honey banked! 3/10")
}
expect {
    enough = play(init(0), "wddwwaa")
    stung_once = play(init(0), "ww....")
    broken = play(init(0), "wddaa")
    enough.alert == "g" and Str.contains(view(enough), "Enough pollen! Dock at h (H next beat) to bank 10")
    and stung_once.alert == "!" and Str.contains(view(stung_once), "a heart - 2 left")
    and broken.alert == "k" and Str.contains(view(broken), "Spent bloom! Chain broken")
    and finish.alert == "c" and win.alert == "W" and stung_run.alert == "S" and dusk_run.alert == "D"
    and Str.contains(view(dusk_run), "Dusk fell at 0/10 honey. [Next]")
}
expect {
    gated = update(queue(init(0), "w"), 0, "[Next]")
    gated.alert == "n" and gated.pending == "w" and gated.seed == 0 and gated.stage == 1
    and Str.contains(view(gated), "ERROR: Next locked until the run ends") and gated.tape == "" and gated.hints == 0
    and update(win, 0, "Next") == init(1)
    and update(win, 0, "Reset") == init(0)
}
expect update(stung_run, 0, "Next") == init(1) and update(dusk_run, 0, "new") == init(1) and update(stung_run, 0, "restart") == init(0) and update(update(win, 0, "Next"), 0, "x") != init(1)
expect {
    legacy_finish = restore("H10.wddwwaaww...")
    legacy_queued = restore("H10awddwwaaww...")
    legacy_seed = restore("H11.s")
    legacy_finish == finish
    and legacy_queued.pending == "a" and legacy_queued.alert == "c" and legacy_queued.stage == 2
    and restore(snapshot(legacy_queued)) == legacy_queued
    and legacy_seed.seed == 1 and legacy_seed.ticks == 1 and legacy_seed.y == 6
}
expect {
    queued = update(init(0), 0, "[W]")
    unknown = update(init(0), 0, "?")
    snapshot(init(0)) == "H30..0" and snapshot(finish) == "H30.c0wddwwaaww..." and restore("H20.cwddwwaaww...") == finish
    and queued.alert == "q" and restore(snapshot(queued)) == queued
    and unknown.alert == "i" and restore(snapshot(unknown)) == unknown
    and restore(snapshot(win)) == win and restore("H20.W") == init(0) and restore("H20.W${win.tape}") == win
}
expect button_win.phase == "harvested" and score(button_win) == 590 and button_win.tape == win.tape and button_win.alert == "W" and button_win.hearts == 3
expect {
    stung_manual = List.fold(List.repeat("", 24), play(init(0), "ww...."), |m, _z| update(m, 0, "Tick"))
    dusk_manual = List.fold(List.repeat("", 48), init(0), |m, _z| update(m, 0, "Tick"))
    stung_manual.phase == "stung" and stung_manual.hearts == 0 and stung_manual.alert == "S"
    and dusk_manual.phase == "dusk" and dusk_manual.ticks == 48 and dusk_manual.alert == "D"
    and List.len(Str.to_utf8(dusk_manual.tape)) == 48
}
expect canonical("[UP]") == "w" and canonical("[North]") == "w" and canonical("[LEFT]") == "a" and canonical("[West]") == "a" and canonical("[DOWN]") == "s" and canonical("[South]") == "s" and canonical("[RIGHT]") == "d" and canonical("[East]") == "d" and canonical("[HOVER]") == "x" and canonical("[WAIT]") == "x" and canonical("[HINT]") == "hint" and canonical("[NEXT]") == "next" and canonical("[NEW]") == "next" and canonical("[RESET]") == "reset" and canonical("[RESTART]") == "reset" and canonical("[TICK]") == "tick" and canonical("[STEP]") == "tick" and canonical("[↑]") == "w" and canonical("[←]") == "a" and canonical("[↓]") == "s" and canonical("[→]") == "d"
expect canonical("UP") == "w" and canonical("LEFT") == "a" and canonical("DOWN") == "s" and canonical("RIGHT") == "d" and canonical("NORTH") == "w" and canonical("WEST") == "a" and canonical("SOUTH") == "s" and canonical("EAST") == "d" and canonical("HOVER") == "x" and canonical("WAIT") == "x" and canonical("HINT") == "hint" and canonical("NEXT") == "next" and canonical("NEW") == "next" and canonical("RESET") == "reset" and canonical("RESTART") == "reset" and canonical("TICK") == "tick" and canonical("STEP") == "tick"
expect {
    padded = update(update(init(0), 0, "  [W]  "), 0, " Tick ")
    padded.tape == "w" and padded.y == 4 and padded.pending == "."
    and canonical("  north  ") == "w" and canonical("   ") == ""
}
expect {
    pad = List.fold(List.repeat("x", 600), "", |acc, s| Str.concat(acc, s))
    long_clock = update(queue(init(0), "w"), 0, "{\"cap\":\"time.tick\",\"pad\":\"${pad}\"}")
    long_clock == play(init(0), "w")
    and update(init(0), 0, pad).alert == "i"
}
expect {
    unknown_queued = update(queue(init(0), "w"), 0, "bogus")
    unknown_queued.alert == "i" and unknown_queued.pending == "w" and unknown_queued.tape == ""
    and Str.contains(view(unknown_queued), "ERROR: Unknown command")
    and Str.contains(view(unknown_queued), "Queued: W")
}
expect Str.contains(view(init(0)), "Paused - queue a direction/[Hover] or press [Tick]") and Str.contains(view(init(0)), "Shift 1: one wasp pair patrols") and Str.contains(view(init(0)), "h hive next beat") and Str.contains(view(finish), "Shift 2: a second wasp pair joins") and Str.contains(view(finish), "Paused - queue") and Str.contains(view(shift3), "Shift 3: H steps every beat") and Str.contains(view(shift3), "H h =")
expect {
    ready_queued = update(play(init(0), "wddwwaa"), 0, "[A]")
    ready_queued.alert == "q"
    and Str.contains(view(ready_queued), "READY: enough pollen - dock at h (H next beat) to bank 10")
}
expect {
    on_bloom = play(init(0), "w")
    plain_beat = play(init(0), "s")
    on_bloom.alert == "r" and Str.contains(view(on_bloom), "On a bloom - chain 1, pollen 1")
    and plain_beat.alert == "r" and Str.contains(view(plain_beat), "Beat spent - chain 0, pollen 0, dusk in 47")
    and restore(snapshot(on_bloom)) == on_bloom and restore(snapshot(plain_beat)) == plain_beat
}
expect Str.contains(view(win), "Harvest complete! 590 pts, grade S") and Str.contains(view(win), "Grade S") and Str.contains(records(win), "\"grade\":\"S\"") and Str.contains(view(finish), "Bonus banked (72 total)") and Str.contains(view(play(init(0), "ww....")), "2 left; flowers refreshed") and Str.contains(view(play(init(0), "wddaa")), "load lost; flowers refreshed")
expect restore("H20.gw") == init(0) and restore("H21.gw") == init(1) and restore("H11.s?") == init(1) and restore("H20wcwddwwaaww...").pending == "w" and restore("H30.e0w") == init(0) and restore("H30.o0w") == init(0) and restore("H30.k0w") == init(0) and restore("H30.!0w") == init(0) and restore("H30.b0w") == init(0)
expect update(update(win, 0, "[Next]"), 0, "[Reset]") == init(1)
expect {
    dusk_button = List.fold(List.repeat("", 48), init(0), |m, _z| update(m, 0, "[Tick]"))
    dusk_button.phase == "dusk" and dusk_button.alert == "D"
    and update(dusk_button, 0, "[Hint]").alert == "y"
    and update(dusk_button, 0, "[Next]") == init(1)
    and update(dusk_button, 0, "[Reset]") == init(0)
}

# Hint is no longer free autopilot: 9 charged hints per run, a repeat
# hint for the queued beat is refused uncharged, and the 10th distinct
# hint is refused with no state change beyond the ERROR line.
expect {
    dup = update(update(init(0), 0, "[Hint]"), 0, "[Hint]")
    dup.alert == "j" and dup.hints == 1 and dup.pending == "w" and dup.tape == ""
    and Str.contains(view(dup), "ERROR: Hint already queued")
    and restore(snapshot(dup)) == dup
}
expect {
    spent_hints = List.fold(List.repeat("", 9), init(0), |m, _z| update(update(m, 0, "[Hint]"), 0, "[Tick]"))
    refused = update(spent_hints, 0, "[Hint]")
    spent_hints.hints == 9 and spent_hints.phase == "in_progress"
    and refused.alert == "z" and refused.hints == 9
    and refused.tape == spent_hints.tape and refused.pending == spent_hints.pending
    and refused.honey == spent_hints.honey and refused.hearts == spent_hints.hearts
    and Str.contains(view(refused), "ERROR: No hints left")
    and Str.contains(view(spent_hints), "Buttons: [W] [A] [S] [D] [Hover] [Tick] [Reset]")
    and restore(snapshot(refused)) == refused
    and score({ ..win, hints: 9 }) == 500 and grade({ ..win, hints: 9 }) == "A"
}
expect grade(win) == "S" and grade(finish) == "E" and grade(dusk_run) == "F" and grade(stung_run) == "F" and grade({ ..win, phase: "dusk" }) == "C"
expect init(12).seed == 2 and init(9).seed == 9 and snapshot(init(7)) == "H37..0" and restore(snapshot(init(7))) == init(7) and hive(0, 1, 0) == 4 and hive(1, 1, 0) == 8 and wasp(0, 1, 0, 0, 3) and wasp(1, 1, 0, 12, 3)
expect {
    course9_dusk = List.fold(List.repeat("", 48), init(9), |m, _z| update(m, 0, "[Tick]"))
    course9_dusk.phase == "dusk" and course9_dusk.seed == 9
    and update(course9_dusk, 0, "[Next]") == init(0)
    and update(course9_dusk, 0, "[Reset]") == init(9)
    and restore(snapshot(course9_dusk)) == course9_dusk
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started_m = update(update(init(0), 1, "w"), 0, "time.tick")
    paused = update(started_m, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":460,\"now\":460}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":460,\"now\":920}")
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

# Endless mode escalates past shift 3 into wave 4+ preserving honey, bonus, and hearts while tightening limits & beat_ms.
expect {
    em = update(init(0), 1, "endless")
    at_shift3 = { ..em, stage: 3, honey: 38, bonus: 120, hearts: 3, x: 5, y: 1, blooms: [27, 30], ticks: 10, pending: "w" }
    # Dock on hive at tick 11: hive(0, 3, 11) = 7, so place bee at x=7, y=1 moving up.
    ready = { ..at_shift3, x: hive(0, 3, 11), y: 1 }
    next_wave = tick(ready)
    next_wave.phase == "in_progress"
    and next_wave.stage == 4
    and next_wave.honey > ready.honey
    and score(next_wave) > score(ready)
    and next_wave.hearts == 3
    and beat_ms(next_wave.stage) < beat_ms(3)
    and limit(next_wave.stage) < limit(3)
    and target(next_wave.stage) > target(3)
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

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
