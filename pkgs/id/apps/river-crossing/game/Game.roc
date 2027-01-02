import lib.RocCap
import kit.Tape
import rng.Rng
import lib.RocText
import kit.Record
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# River Crossing: hop over a road and a river to fill three home bays.
#
# The board is 11 columns by 9 rows. Row 8 is the start bank, rows 7 to 5
# are road lanes, row 4 is the middle bank, rows 3 to 1 are river lanes and
# row 0 is the far bank with three bays. Every lane is a fixed pattern that
# slides one column every few beats, so what sits in a square is a pure
# function of the beat count and the seeded phase of its lane. Turtles dive
# for three beats in every twelve, and the bonus fly moves to another bay
# every 20 beats. A rider on a river lane moves with it.
#
# A car, open water, a diving turtle, the river's edge, a hedge, a filled bay
# or the clock costs a life. The clock shrinks per home bay (40, then 35,
# then 30 beats) so each crossing is tighter than the last. Fill all three
# bays to win, then Next deals a new seed one level harder.
Model : {
    seed : U64, difficulty : U64, phases : List(U64), dive : U64, fly : U64,
    beat : U64, x : U64, y : U64, best : U64, lives : U64, clock : U64,
    filled : List(U64), points : U64, phase : Str, notice : Str, path : Str,
    hints : U64, floor : U64, paused : Bool,
    refused_caps : List(Str),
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

columns : U64
columns = 11

start_x : U64
start_x = 5

start_y : U64
start_y = 8

life_beats : U64
life_beats = 40

full_lives : U64
full_lives = 3

## Beats allowed for the current crossing: 40, then 35, then 30.
clock_limit : Model -> U64
clock_limit = |m| life_beats - 5 * List.len(m.filled)

## Score grade shown in the view and on the win/lose lines.
grade : U64 -> Str
grade = |points|
    if points >= 1200 { "S" }
    else if points >= 900 { "A" }
    else if points >= 600 { "B" }
    else if points >= 300 { "C" }
    else if points >= 150 { "D" }
    else { "F" }

## Accepted inputs, beats included, before the run times out.
max_path : U64
max_path = 600

seed_count : U64
seed_count = 90

missing : U64
missing = 99

## ---- lanes ---------------------------------------------------------------------

## L is a log, T a turtle, C a car; ~ is water and . open road.
pattern : U64 -> Str
pattern = |row|
    if row == 1 { "LLL~~LLL~~~" }
    else if row == 2 { "TT~~TTT~~~~" }
    else if row == 3 { "LLLL~~~LL~~" }
    else if row == 5 { "CC....C...." }
    else if row == 6 { "C...CC....." }
    else { "C....C....." }

rightward : U64 -> Bool
rightward = |row| row == 1 or row == 3 or row == 6

## Beats per column of movement: Easy is one slower, Hard one faster.
period : U64, U64 -> U64
period = |row, difficulty| {
    base = if row == 3 or row == 7 { 3 } else { 2 }
    if difficulty == 1 { base + 1 } else if difficulty == 3 and base > 1 { base - 1 } else { base }
}

is_river : U64 -> Bool
is_river = |row| row >= 1 and row <= 3

is_road : U64 -> Bool
is_road = |row| row >= 5 and row <= 7

## The lane's slot in `phases`: rivers first, then roads.
lane_slot : U64 -> U64
lane_slot = |row| if row <= 3 { row - 1 } else { row - 2 }

diving : Model -> Bool
diving = |m| (m.beat + m.dive) % 12 >= 9

## The bay (0, 1 or 2) whose visit earns the fly bonus right now.
fly_bay : Model -> U64
fly_bay = |m| (m.fly + m.beat / 20) % 3

## What occupies column `col` of `row` at this beat.
cell : Model, U64, U64 -> Str
cell = |m, row, col| {
    shift = m.beat / period(row, m.difficulty)
    offset = List.get(m.phases, lane_slot(row)) ?? 0
    i = if rightward(row) { (col + columns - shift % columns + offset) % columns } else { (col + shift + offset) % columns }
    found = RocText.text_of(List.sublist(Str.to_utf8(pattern(row)), { start: i, len: 1 }))
    if found == "T" and diving(m) { "~" } else { found }
}

bay_at : U64 -> U64
bay_at = |col| if col == 1 { 0 } else if col == 5 { 1 } else if col == 9 { 2 } else { missing }

## ---- seeded start --------------------------------------------------------------

## Hint debt: each hint costs 25 net points, capped at three per seed.
## Debt and the hint count survive Retry, easing and restore; only an
## earned Next clears them. `floor` is the lowest level this seed may be
## played at, so a win's escalation cannot be cycled away before hopping.
max_hints : U64
max_hints = 3

debt : Model -> U64
debt = |m| 25 * m.hints

net_points : Model, U64 -> U64
net_points = |m, total| if total >= debt(m) { total - debt(m) } else { 0 }

net : Model -> U64
net = |m| net_points(m, m.points)

## Points scale with level (Easy half, Normal full, Hard half again), so
## dropping a level cannot farm the same grade more safely.
gain : Model, U64 -> U64
gain = |m, amount| amount * m.difficulty / 2

start2 : U64, U64, U64, U64 -> Model
start2 = |seed, difficulty, floor, hints| {
    s = seed % seed_count
    lanes = List.fold(RocList.indices(6), { rng: s + 1, picks: [] }, |acc, _i| {
        pick = Rng.park_miller_sample(acc.rng, columns)
        { rng: pick.rng, picks: List.append(acc.picks, pick.index) }
    })
    dive = Rng.park_miller_sample(lanes.rng, 12)
    fly = Rng.park_miller_sample(dive.rng, 3)
    {
        seed: s, difficulty, phases: lanes.picks, dive: dive.index, fly: fly.index,
        beat: 0, x: start_x, y: start_y, best: start_y, lives: full_lives, clock: 0,
        filled: [], points: 0, phase: "in_progress", hints, floor, paused: Bool.False,
        refused_caps: [],
        notice: "Fill the three bays (_) on the far bank. The clock starts on your first hop. Press Help for controls.", path: "",
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| start2(seed, difficulty, 1, 0)

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## Every 500 points earns an extra life (max five), arcade style.
award : Model, U64 -> Model
award = |m, before| {
    gained = m.points / 500 - before / 500
    if gained > 0 and m.lives < 5 {
        lives = if m.lives + gained > 5 { 5 } else { m.lives + gained }
        { ..m, lives, notice: "${m.notice} Extra life!" }
    } else { m }
}

## Death keeps `best`: row points are paid once per bay, so hopping up
## and dying on purpose cannot farm points or extra lives. Only a home
## bay resets it (in judge).
respawn : Model -> Model
respawn = |m| { ..m, x: start_x, y: start_y, clock: 0 }

lose : Model, Str -> Model
lose = |m, why| {
    lives = m.lives - 1
    back = respawn({ ..m, lives })
    if lives == 0 { { ..back, phase: "lost", notice: "${why} No lives left. Grade ${grade(net(m))}. Press Retry, Level to ease, or Help." } } else { { ..back, notice: "${why} ${lives.to_str()} left." } }
}

## Checks the square the frog is on after a hop or a beat.
judge : Model -> Model
judge = |m|
    if m.y == 0 {
        bay = bay_at(m.x)
        if bay == missing or List.any(m.filled, |b| b == bay) {
            lose(m, "Hedge!")
        } else {
            bonus = if fly_bay(m) == bay { 150 } else { 0 }
            filled = List.append(m.filled, bay)
            points = m.points + gain(m, 50 + 2 * (clock_limit(m) - m.clock) + bonus)
            if List.len(filled) == 3 {
                total = points + gain(m, 100 * m.lives)
                award({ ..m, filled, points: total, phase: "won", notice: "WIN! All three bays are home. Grade ${grade(net_points(m, total))}. Press Next for a harder seed, or Retry." }, m.points)
            } else {
                caught = if bonus > 0 { " Caught the fly." } else { "" }
                award(respawn({ ..m, filled, points, best: start_y, notice: "Home!${caught} Next crossing: clock ${(life_beats - 5 * List.len(filled)).to_str()} beats." }), m.points)
            }
        }
    } else if is_river(m.y) and cell(m, m.y, m.x) == "~" {
        lose(m, "Splash!")
    } else if is_road(m.y) and cell(m, m.y, m.x) == "C" {
        lose(m, "Squashed!")
    } else {
        m
    }

tick : Model -> Model
tick = |m| {
    beat = m.beat + 1
    moved = { ..m, beat, clock: m.clock + 1, path: "${m.path}." }
    rides = is_river(m.y) and beat % period(m.y, m.difficulty) == 0
    edge = if rightward(m.y) { m.x == columns - 1 } else { m.x == 0 }
    off_edge = rides and edge
    if off_edge {
        lose(moved, "Swept away!")
    } else {
        carried = if !rides { moved } else if rightward(m.y) { { ..moved, x: m.x + 1 } } else { { ..moved, x: m.x - 1 } }
        if carried.clock >= clock_limit(carried) { lose(carried, "Out of time!") } else { judge(carried) }
    }
}

hop : Model, Str -> Model
hop = |m, key| {
    room = if key == "w" { m.y > 0 } else if key == "s" { m.y < start_y } else if key == "a" { m.x > 0 } else { m.x < columns - 1 }
    if !room {
        { ..m, notice: "ERROR: edge of the board - no hop that way. The Buttons row lists the hops available." }
    } else {
        x = if key == "a" { m.x - 1 } else if key == "d" { m.x + 1 } else { m.x }
        y = if key == "w" { m.y - 1 } else if key == "s" { m.y + 1 } else { m.y }
        ahead = y < m.best
        best = if ahead { y } else { m.best }
        points = if ahead { m.points + gain(m, 10) } else { m.points }
        award(judge({ ..m, x, y, best, points, path: "${m.path}${key}" }), m.points)
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of moves. Grade ${grade(net(m))}. Press Retry, Level to ease, or Help." } } else { m }

## ---- commands ------------------------------------------------------------------

## Buttons, the text box and the terminal all drive this one path: strip
## brackets/spaces and fold case, so [Up], Up, UP and w are the same hop.
normalize : Str -> Str
normalize = |key| RocText.text_of(List.keep_if(Str.to_utf8(RocText.lowercase(RocText.trim(key))), |byte| byte != 91 and byte != 93 and byte != 32 and byte != 9))

## The canonical tape key for a hop command, or "" when it is not a hop.
hop_key : Str -> Str
hop_key = |cmd|
    if cmd == "w" or cmd == "up" or cmd == "arrowup" or cmd == "north" or cmd == "n" or cmd == "k" { "w" }
    else if cmd == "s" or cmd == "down" or cmd == "arrowdown" or cmd == "south" or cmd == "j" { "s" }
    else if cmd == "a" or cmd == "left" or cmd == "arrowleft" or cmd == "west" or cmd == "h" { "a" }
    else if cmd == "d" or cmd == "right" or cmd == "arrowright" or cmd == "east" or cmd == "l" { "d" }
    else { "" }

help_text : Str
help_text = "Help: the Buttons row lists exactly the commands accepted right now; type them verbatim or use WASD / north/south/east/west. [Wait] lets lanes slide a beat. [p]/[Pause] freezes the clock and resumes on p/resume. [Level] cycles level before your first hop (never below this seed's floor) and eases one level after a loss. [Hint] suggests a move: at most 3 per seed, 25 pts debt each, surviving Retry. [Retry] restarts this seed. [Next] after a win deals a new seed one level harder and clears hint debt. Points scale Easy half / Normal full / Hard half again. Fill all 3 bays; cars, water, diving turtles, hedges, filled bays, the edge and the clock cost a life."

## Whether hopping onto (x, y) survives the lanes as they stand this beat.
safe_at : Model, U64, U64 -> Bool
safe_at = |m, x, y|
    if y == 0 {
        bay = bay_at(x)
        bay != missing and !List.any(m.filled, |b| b == bay)
    } else if is_river(y) { cell(m, y, x) != "~" }
    else if is_road(y) { cell(m, y, x) != "C" }
    else { Bool.True }

hint_text : Model -> Str
hint_text = |m|
    if m.path == "" { "Hint: bays sit in columns 2, 6 and 10 counting from 1; the fly (!) bay pays +150. Your first hop starts the clock." }
    else if is_river(m.y) and diving(m) { "Hint: turtles are diving - stay on logs (=) until they surface." }
    else if clock_limit(m) - m.clock <= 5 { "Hint: clock low - hop for the nearest empty bay, do not Wait." }
    else if m.y > 0 and safe_at(m, m.x, m.y - 1) { "Hint: Up looks safe right now; lanes slide every few beats, so recheck after Wait." }
    else if m.x > 0 and safe_at(m, m.x - 1, m.y) { "Hint: Up is blocked; Left looks safe, or Wait for the lane to slide." }
    else if m.x < columns - 1 and safe_at(m, m.x + 1, m.y) { "Hint: Up is blocked; Right looks safe, or Wait for the lane to slide." }
    else { "Hint: no safe hop - Wait a beat for the lanes to slide; banks are safe." }

## After a win: a fresh seed, one level harder (Hard stays Hard), with
## that level as the new floor and hint debt cleared - the only reset.
next_level : Model -> Model
next_level = |m| {
    difficulty = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
    start2((m.seed + 1) % seed_count, difficulty, difficulty, 0)
}

error : Model, Str -> Model
error = |m, why| { ..m, notice: "ERROR: ${why}" }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, ev), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key|
    if RocCap.is_beat(key) {
        if m.phase != "in_progress" or m.path == "" or m.paused { m } else { capped(tick(m)) }
    } else {
        cmd = normalize(key)
        if cmd == "retry" or cmd == "reset" or cmd == "restart" or cmd == "r" {
            start2(m.seed, m.difficulty, m.floor, m.hints)
        } else if cmd == "help" or cmd == "?" or cmd == "commands" {
            { ..m, notice: help_text }
        } else if cmd == "p" or cmd == "pause" or cmd == "resume" {
            if m.phase != "in_progress" {
                error(m, "run over - press Retry or Help.")
            } else if cmd == "resume" or m.paused {
                { ..m, paused: Bool.False, notice: "Resumed. Hop across to fill the bays." }
            } else {
                { ..m, paused: Bool.True, notice: "PAUSED - press [p] or resume to continue." }
            }
        } else if cmd == "hint" or cmd == "tip" {
            if m.phase != "in_progress" {
                error(m, "no hints once the run is over. Press ${if m.phase == "won" { "Next or Retry" } else { "Retry or Level" }}, or Help.")
            } else if m.hints >= max_hints {
                error(m, "hints exhausted (${max_hints.to_str()} per seed, debt ${debt(m).to_str()} pts). Retry does not refill them.")
            } else {
                used = m.hints + 1
                { ..m, hints: used, notice: "${hint_text(m)} (Hint ${used.to_str()} of ${max_hints.to_str()}, -25 pts debt; ${(max_hints - used).to_str()} left.)" }
            }
        } else if cmd == "next" or cmd == "continue" {
            if m.phase == "won" { next_level(m) } else { error(m, "Next unlocks when you fill all three bays. Retry restarts this seed.") }
        } else if (cmd == "level" or cmd == "v" or cmd == "difficulty") and m.phase == "lost" {
            if m.difficulty > 1 {
                eased = start2(m.seed, m.difficulty - 1, m.difficulty - 1, m.hints)
                { ..eased, notice: "Eased to ${level(eased)} for this seed. Hint debt kept. First hop starts the clock." }
            } else {
                error(m, "already Easy - no easier level. Press Retry.")
            }
        } else if m.phase != "in_progress" {
            if m.phase == "won" {
                error(m, "run won, grade ${grade(net(m))}. Press Next for a harder seed, or Retry.")
            } else {
                error(m, "run over, grade ${grade(net(m))}. Press Retry, Level to ease, or Help.")
            }
        } else if m.paused {
            { ..m, notice: "PAUSED - press [p] or resume to continue." }
        } else if cmd == "wait" or cmd == "." or cmd == "tick" or cmd == "time.tick" {
            if m.path == "" { error(m, "hop first: your first hop starts the clock, then Wait lets lanes slide.") } else { capped(tick(m)) }
        } else if cmd == "level" or cmd == "v" or cmd == "difficulty" {
            if m.path != "" {
                error(m, "Level is locked once hopping starts. Retry, then Level before your first hop.")
            } else if m.floor >= 3 {
                error(m, "this seed's floor is Hard, earned by your win. Level cannot ease it; lose first, then Level eases.")
            } else {
                start2(m.seed, if m.difficulty < 3 { m.difficulty + 1 } else { m.floor }, m.floor, m.hints)
            }
        } else if cmd == "easy" or cmd == "normal" or cmd == "hard" {
            picked = if cmd == "easy" { 1 } else if cmd == "normal" { 2 } else { 3 }
            if m.path != "" {
                error(m, "Level is locked once hopping starts. Retry, then pick a level before your first hop.")
            } else if picked < m.floor {
                error(m, "below this seed's floor (${Record.level_name(m.floor)}), earned by your win. Lose first, then Level eases.")
            } else {
                start2(m.seed, picked, m.floor, m.hints)
            }
        } else if hop_key(cmd) != "" {
            capped(hop(m, hop_key(cmd)))
        } else {
            error(m, "unknown command. Type Help for the controls; the Buttons row lists what works now.")
        }
    }

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 500)

## ---- view ----------------------------------------------------------------------

## Logs show as =, turtles as o, cars as C, banks as :, and the frog as Y.
square : Model, U64, U64 -> Str
square = |m, row, col|
    if row == m.y and col == m.x { "Y" }
    else if row == 0 {
        bay = bay_at(col)
        if bay == missing { "#" }
        else if List.any(m.filled, |b| b == bay) { "@" }
        else if fly_bay(m) == bay { "!" }
        else { "_" }
    }
    else if row == 4 or row == start_y { ":" }
    else {
        found = cell(m, row, col)
        if found == "L" { "=" } else if found == "T" { "o" } else { found }
    }

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(start_y + 1), |row| Str.join_with(List.map(RocList.indices(columns), |col| square(m, row, col)), "")), "\n")

view : Model -> Str
view = |m| {
    limit = clock_limit(m)
    left = if m.clock >= limit { 0 } else { limit - m.clock }
    status = "SCORE: ${net(m).to_str()} pts net (${m.points.to_str()} - ${debt(m).to_str()} hint debt)  Grade ${grade(net(m))}  Lives ${m.lives.to_str()}  Home ${List.len(m.filled).to_str()} of 3  Clock ${left.to_str()} of ${limit.to_str()}  Hints ${(max_hints - m.hints).to_str()} left"
    goal = "GOAL: fill all 3 far-bank bays (_) before lives or clock run out. Fly (!) bay pays bonus; clock shrinks 40 to 35 to 30."
    legend = "Y frog  = log  o turtle  C car  # hedge  @ home  ! fly  : bank  ~ water  . road"
    dive_phase = (m.beat + m.dive) % 12
    warn =
        if m.phase == "won" { "DANGER: none. Won, grade ${grade(net(m))}. Next deals a harder seed; Retry replays this one." }
        else if m.phase == "lost" { "DANGER: none. Lost, grade ${grade(net(m))}. Press Retry, or Level to ease this seed." }
        else if m.path != "" and left <= 5 { "DANGER: clock low, ${left.to_str()} beats left!" }
        else if m.path != "" and dive_phase >= 9 { "DANGER: turtles are diving now - logs (=) only!" }
        else if m.path != "" and dive_phase >= 7 { "DANGER: turtles dive in ${(9 - dive_phase).to_str()} beats!" }
        else if m.path == "" { "DANGER: cars, water and diving turtles cost a life. First hop starts the clock." }
        else { "DANGER: cars, water, diving turtles, hedges and the edge cost a life. Ride logs toward an empty bay." }
    buttons =
        if m.phase == "won" { "Buttons: [Next] [Retry] [Help]" }
        else if m.phase == "lost" { "Buttons: [Retry]${if m.difficulty > 1 { " [Level]" } else { "" }} [Help]" }
        else if m.paused { "Buttons: [Resume] [Retry] [Help]" }
        else {
            up = if m.y > 0 { " [Up]" } else { "" }
            down = if m.y < start_y { " [Down]" } else { "" }
            left_btn = if m.x > 0 { " [Left]" } else { "" }
            right_btn = if m.x < columns - 1 { " [Right]" } else { "" }
            wait_btn = if m.path != "" { " [Wait]" } else { "" }
            level_btn = if m.path == "" and m.floor < 3 { " [Level]" } else { "" }
            hint_btn = if m.hints < max_hints { " [Hint]" } else { "" }
            retry_btn = if m.path != "" { " [Retry]" } else { "" }
            "Buttons:${up}${down}${left_btn}${right_btn}${wait_btn}${level_btn}${hint_btn}${retry_btn} [Help]"
        }
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    "RIVER CROSSING  ${level(m)}  seed ${m.seed.to_str()}  ${net(m).to_str()} pts${pause_tag}\n${goal}\n${board(m)}\n${legend}\n${status}\n${m.notice}\n${warn}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = net(m).to_str()
    ar_elig_json = if m.hints == 0 { "true" } else { "false" }
    ar_summary = "River Crossing ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"river-crossing\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"ticks\":${m.beat.to_str()},\"lives\":${m.lives.to_str()},\"hints\":${m.hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"homes\":${List.len(m.filled).to_str()},\"lives\":${m.lives.to_str()},\"beats\":${m.beat.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore recomputes the lanes, the frog and the score. Hint
# count and level floor ride in an additive "|c<code>" suffix (code =
# hints * 3 + floor - 1, so 1..11); at the default (no hints, floor Easy)
# the snapshot is byte-identical to the legacy RC1 tape. A forged suffix,
# a floor above the header level, or a tape that does not re-snapshot to
# itself restores to a fresh game instead of granting anything.
snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write("RC1", m.seed, m.difficulty, m.path)
    code = m.hints * 3 + m.floor - 1
    with_code = if code == 0 { base } else { "${base}|c${code.to_str()}" }
    if m.paused { "${with_code}|paused" } else { with_code }
}

suffix_code : Str -> U64
suffix_code = |suffix|
    if suffix == "c1" { 1 }
    else if suffix == "c2" { 2 }
    else if suffix == "c3" { 3 }
    else if suffix == "c4" { 4 }
    else if suffix == "c5" { 5 }
    else if suffix == "c6" { 6 }
    else if suffix == "c7" { 7 }
    else if suffix == "c8" { 8 }
    else if suffix == "c9" { 9 }
    else if suffix == "c10" { 10 }
    else if suffix == "c11" { 11 }
    else { 99 }

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    raw_text = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    parts = Str.split_on(raw_text, "|")
    base = List.get(parts, 0) ?? ""
    code = if List.len(parts) == 1 { 0 } else if List.len(parts) == 2 { suffix_code(List.get(parts, 1) ?? "") } else { 99 }
    replayed = Tape.replay(base, "RC1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)
    hints = code / 3
    floor = code % 3 + 1
    if code > 11 or floor > replayed.difficulty or Tape.write("RC1", replayed.seed, replayed.difficulty, replayed.path) != base {
        init(0)
    } else {
        { ..replayed, hints, floor, paused: was_paused and replayed.phase == "in_progress" }
    }
}

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: three crossings with no lives lost.
route_zero : Str
route_zero = "w.w.w.w.a.w.a..w.w.wa.d.w.w.w.w.w.d.d.d.w.w.a.ww.w.d.d.w.w.a.a.a.a.w.w.a.w.w"

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect play(init(0), route_zero).phase == "won"
expect play(init(0), route_zero).points == 1326
expect play(init(0), route_zero).lives == 5
expect play(init(0), route_zero).beat == 37
expect play(init(0), route_zero).filled == [1, 2, 0]
expect restore(snapshot(play(init(0), route_zero))) == play(init(0), route_zero)
expect init(0).phases == [2, 7, 0, 4, 8, 8] and init(0).dive == 4 and init(0).fly == 1
expect {
    m = init(0)
    cell(m, 1, 0) == "L" and cell(m, 2, 4) == "T" and cell(m, 3, 4) == "~" and cell(m, 5, 2) == "C" and fly_bay(m) == 1
}
expect Str.contains(view(init(0)), "#_###!###_#\n=~~===~~~==\n~~~~oo~~ooo\n====~~~==~~\n:::::::::::\n..C....CC..\n...C...CC..\n...C....C..\n:::::Y:::::")
expect play(init(0), "....").beat == 0 and play(init(0), "....").path == ""
expect {
    stepped = play(init(0), "wwww")
    stepped.y == 4 and stepped.points == 40 and stepped.lives == 3
}
expect {
    splash = play(init(0), "wwwww")
    splash.lives == 2 and splash.y == start_y and splash.points == 50 and Str.contains(splash.notice, "Splash!")
}
expect {
    riding = play(init(0), "wwww......w...")
    riding.y == 3 and riding.x == 6 and riding.clock == 9
}
expect play(init(0), "wwww......w${dots(17)}").x == 10 and play(init(0), "wwww......w${dots(17)}").lives == 3
expect {
    swept = play(init(0), "wwww......w${dots(18)}")
    swept.lives == 2 and swept.x == start_x and Str.contains(swept.notice, "Swept away!")
}
expect play(init(0), "a${dots(39)}").lives == 3 and play(init(0), "a${dots(40)}").lives == 2 and Str.contains(play(init(0), "a${dots(40)}").notice, "Out of time!")
expect play(init(0), "aaaaaaaaaaaa").x == 0 and play(init(0), "aaaaaaaaaaaa").path == "aaaaa" and play(init(0), "s").path == ""
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and period(3, 3) == 2 and period(5, 3) == 1 and period(7, 1) == 4 and play(harder, "wv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "w").phase == "won" and Str.contains(update(play(init(0), route_zero), 1, "w").notice, "Next")
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "w."))}x") == init(0)
expect restore("RC1104") == init(0) and restore("RC1002") == init(0) and restore("RC1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")
expect award({ ..init(0), points: 500 }, 490).lives == 4
expect award({ ..init(0), points: 499 }, 490).lives == 3
expect award({ ..init(0), points: 1500, lives: 5 }, 1400).lives == 5

## Button labels parse verbatim (brackets stripped, case folded), and the
## same commands work as typed words and uppercase aliases.
expect update(init(0), 1, "[Up]").y == 7 and update(init(0), 1, "UP").y == 7 and update(init(0), 1, "W").y == 7 and update(init(0), 1, "north").y == 7
expect update(update(init(0), 1, "[Up]"), 1, "[Down]").y == start_y and update(init(0), 1, "[Left]").x == 4 and update(init(0), 1, "EAST").x == 6 and update(init(0), 1, "west").x == 4
expect update(update(init(0), 1, "Up"), 1, "[Wait]").beat == 1 and update(update(init(0), 1, "Up"), 1, "wait").clock == 1
expect update(init(0), 1, "[Level]").difficulty == 3 and update(init(0), 1, "Hard").difficulty == 3 and update(init(0), 1, "EASY").difficulty == 1
expect update(update(init(0), 1, "Up"), 1, "[Level]").difficulty == 2 and Str.contains(update(update(init(0), 1, "Up"), 1, "[Level]").notice, "locked")
expect Str.contains(update(init(0), 1, "[Help]").notice, "[Wait]") and update(init(0), 1, "[Help]").path == ""
expect Str.contains(update(init(0), 1, "[Hint]").notice, "bays sit in columns") and update(init(0), 1, "hint").path == ""
expect update(update(init(0), 1, "Up"), 1, "[Retry]") == init(0) and update(play(init(0), "v"), 1, "RETRY").difficulty == 3
expect Str.contains(update(init(0), 1, "[Next]").notice, "unlocks") and update(init(0), 1, "[Next]").phase == "in_progress"
expect Str.contains(update(init(0), 1, "frobnicate").notice, "Help") and update(init(0), 1, "frobnicate").path == ""
expect {
    won = play(init(0), route_zero)
    next = update(won, 1, "[Next]")
    next.seed == 1 and next.difficulty == 3 and next.phase == "in_progress" and restore(snapshot(next)) == next and grade(won.points) == "S"
}
expect Str.contains(view(init(0)), "GOAL: fill all 3") and Str.contains(view(init(0)), "DANGER:") and Str.contains(view(init(0)), "SCORE: 0 pts net") and Str.contains(view(init(0)), "Buttons: [Up] [Left] [Right] [Level] [Hint] [Help]")
expect Str.contains(view(play(init(0), route_zero)), "Grade S") and Str.contains(view(play(init(0), route_zero)), "Won, grade S")
## Losing to completion: three clocks run out, then Retry restarts.
expect {
    lost = play(init(0), "a${dots(120)}")
    lost.phase == "lost" and lost.lives == 0 and Str.contains(lost.notice, "Grade") and update(lost, 1, "[Retry]") == init(0) and Str.contains(view(lost), "Lost, grade")
}
## The clock shrinks as bays fill, and word commands snapshot canonically.
expect clock_limit(init(0)) == 40 and clock_limit({ ..init(0), filled: [1] }) == 35 and clock_limit({ ..init(0), filled: [1, 2] }) == 30
expect {
    stepped = update(update(init(0), 1, "[Up]"), 1, "[Wait]")
    snapshot(stepped) == "RC1102w." and restore(snapshot(stepped)) == stepped
}
expect restore("RC1102${route_zero}") == play(init(0), route_zero)
expect Str.contains(view({ ..init(0), path: "w", beat: 5 }), "turtles are diving")
expect update(update(init(0), 1, "ArrowUp"), 1, "Tick").beat == 1

## Regression: state-aware Buttons list only commands accepted right now.
expect !Str.contains(view(init(0)), "[Next]") and !Str.contains(view(init(0)), "[Wait]") and !Str.contains(view(init(0)), "[Down]") and !Str.contains(view(init(0)), "[Retry]")
expect {
    hopped = update(init(0), 1, "[Up]")
    Str.contains(view(hopped), "[Wait]") and Str.contains(view(hopped), "[Retry]") and !Str.contains(view(hopped), "[Level]") and !Str.contains(view(hopped), "[Next]")
}
expect !Str.contains(view(play(init(0), "aaaaa")), "[Left]") and Str.contains(view(play(init(0), "aaaaa")), "[Right]")
expect Str.contains(view(play(init(0), route_zero)), "Buttons: [Next] [Retry] [Help]")
expect {
    lost = play(init(0), "a${dots(120)}")
    Str.contains(view(lost), "Buttons: [Retry] [Level] [Help]") and update(lost, 1, "[Level]").difficulty == 1 and update(lost, 1, "[Level]").floor == 1 and update(lost, 1, "[Level]").phase == "in_progress"
}
## Regression: junk, empty and wall hops are loud ERRORs with zero change.
expect {
    junk = update(init(0), 1, "frobnicate")
    Str.starts_with(junk.notice, "ERROR:") and junk.path == "" and junk.points == 0 and junk.x == start_x and junk.y == start_y and Str.starts_with(update(init(0), 1, "").notice, "ERROR:")
}
expect {
    wall = update(init(0), 1, "[Down]")
    Str.starts_with(wall.notice, "ERROR:") and wall.y == start_y and wall.path == "" and Str.starts_with(update(init(0), 1, "[Wait]").notice, "ERROR:")
}
## Regression: hints cap at three, debt survives Retry and restore.
expect {
    h1 = update(init(0), 1, "[Hint]")
    h3 = update(update(h1, 1, "hint"), 1, "hint")
    h4 = update(h3, 1, "hint")
    h3.hints == 3 and debt(h3) == 75 and h4.hints == 3 and Str.starts_with(h4.notice, "ERROR:") and !Str.contains(view(h3), "[Hint]")
}
expect {
    hinted = update(update(init(0), 1, "[Hint]"), 1, "[Up]")
    retried = update(hinted, 1, "[Retry]")
    restored = restore(snapshot(hinted))
    retried.hints == 1 and debt(retried) == 25 and { ..restored, notice: hinted.notice } == hinted and Str.contains(snapshot(hinted), "|c3")
}
expect Str.starts_with(update(play(init(0), route_zero), 1, "[Hint]").notice, "ERROR:")
## Regression: Next clears debt, sets a floor Level cannot cycle below.
expect {
    won = { ..play(init(0), route_zero), hints: 2 }
    next = update(won, 1, "[Next]")
    next.hints == 0 and next.floor == 3 and next.difficulty == 3 and Str.starts_with(update(next, 1, "[Level]").notice, "ERROR:") and update(next, 1, "easy").difficulty == 3 and restore(snapshot(next)) == next and !Str.contains(view(next), "[Level]")
}
## Regression: dying cannot refarm row points; grades reach F.
expect {
    splashed = play(init(0), "wwwww")
    again = play(splashed, "wwww")
    splashed.points == 50 and again.points == 50 and again.y == 4
}
expect grade(0) == "F" and grade(149) == "F" and grade(150) == "D" and grade(300) == "C"
## Regression: points scale with level, so Easy cannot farm a Normal grade.
expect play(update(init(0), 1, "easy"), "w").points == 5 and play(update(init(0), 1, "hard"), "w").points == 15
## Regression: forged snapshot suffixes and floors restore to a fresh game.
expect restore("RC1102w|c99") == init(0) and restore("RC1102w|c2") == init(0) and restore("RC1102w|junk") == init(0) and restore("RC1102w|c3|c3") == init(0)
expect restore("RC1102w|c3").hints == 1 and restore("RC1102w|c3").floor == 1
## Button-only win and lose, using exactly the declared Buttons labels.
expect List.fold(["[Up]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Left]", "[Wait]", "[Up]", "[Wait]", "[Left]", "[Wait]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Left]", "[Wait]", "[Right]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Right]", "[Wait]", "[Right]", "[Wait]", "[Right]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Left]", "[Wait]", "[Up]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Right]", "[Wait]", "[Right]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Left]", "[Wait]", "[Left]", "[Wait]", "[Left]", "[Wait]", "[Left]", "[Wait]", "[Up]", "[Wait]", "[Up]", "[Wait]", "[Left]", "[Wait]", "[Up]", "[Wait]", "[Up]"], init(0), |m, b| update(m, 1, b)).phase == "won"
expect List.fold(List.repeat("[Wait]", 120), update(init(0), 1, "[Left]"), |m, b| update(m, 1, b)).phase == "lost"

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started = update(init(0), 1, "w")
    paused = update(started, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":500,\"now\":500}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":500,\"now\":1000}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.beat == paused.beat
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).beat == paused.beat
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.beat == resumed.beat + 1
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = update(init(0), 1, "d")
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records({ ..init(0), hints: 1 })
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"river-crossing\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
