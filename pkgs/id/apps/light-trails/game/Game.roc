import lib.RocJson
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Two to four riders race on a 40 by 20 grid, each leaving a solid trail
# behind them. On every host tick every rider still in the race moves one
# cell in their heading, all at once. A rider who runs into a wall, any
# trail (their own included) or the same cell as another rider that tick is
# out. The last rider left wins; if the last riders go out together the
# race is a draw.
#
# Rider A steers with w/a/s/d, B with i/j/k/l, C with t/f/g/h and D with
# up/left/down/right (either case; the state-aware Buttons row steers A
# and its labels are exactly the typed commands). A turn takes effect on
# the next tick, and a rider cannot turn straight back on themselves.
# The clock does not run until [Start] (or a first "tick"), so there is
# time to choose riders: before the first tick, "players 3" / [3P] or
# "players 4" / [4P] adds riders (two race by default; changing the
# count after an escalated round is a new setup back at round 1, so the
# escalation cannot be kept with fewer riders). Steering a rider joins
# them as human and turns their CPU dodge off. "time.tick" events (or
# "tick"/[Tick]) advance the race, [Pause]/[Resume] stop and restart
# the clock, "reset" reruns the same round with the same riders and
# humans, and "rematch"/"next" after the race (or once A is out) starts
# the next one: an A win adds a rider up to four, speeds the clock up a
# step and makes the CPU react earlier; a loss or draw retries the
# round. The seed breaks CPU dodge ties. Scoring is A's: survival,
# riders outlasted and an A-win bonus, graded S-F once A is decided.
# Invalid input explains itself in the view instead of being silently
# dropped.

Rider : { x : U64, y : U64, heading : Str, want : Str, alive : Bool, human : Bool }

Model : {
    seed : U64,
    count : U64,
    ticks : U64,
    riders : List(Rider),
    grid : List(U64),
    round : U64,
    notice : U64,
    paused : Bool,
    difficulty : Str,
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

width : U64
width = 40

height : U64
height = 20

cell_count : U64
cell_count = 800

## The tick count a snapshot can hold; the count stops there.
tick_cap : U64
tick_cap = 9999999999

## Where each rider starts and which way they face: A on the left heading
## right, B on the right heading left, C at the top heading down, D at the
## bottom heading up.
starts : List({ x : U64, y : U64, heading : Str })
starts = [
    { x: 5, y: 10, heading: "r" },
    { x: 34, y: 10, heading: "l" },
    { x: 20, y: 2, heading: "d" },
    { x: 20, y: 17, heading: "u" },
]

empty_grid : List(U64)
empty_grid = List.repeat(0, 800)

names : List(Str)
names = ["A", "B", "C", "D"]

trail_names : List(Str)
trail_names = ["a", "b", "c", "d"]

init : U64 -> Model
init = |seed| setup(seed, 2, 1, [Bool.True, Bool.False, Bool.False, Bool.False])

## A race with `count` riders at their starting cells, keeping which
## riders a human has joined as (reset/rematch never drop them back to
## CPU) and the round the clock speed escalates with.
setup : U64, U64, U64, List(Bool) -> Model
setup = |seed, count, round, humans| {
    riders = List.map_with_index(
        starts,
        |s, i| {
            human = match List.get(humans, i) {
                Ok(joined) => joined
                Err(_) => Bool.False
            }
            { x: s.x, y: s.y, heading: s.heading, want: s.heading, alive: i < count, human: human }
        },
    )
    grid = List.fold(
        List.map_with_index(riders, |r, i| { rider: r, mark: i + 1 }),
        empty_grid,
        |cells, entry| if entry.rider.alive { mark(cells, entry.rider.y * width + entry.rider.x, entry.mark) } else { cells },
    )
    { seed: seed, count: count, ticks: 0, riders: riders, grid: grid, round: round, notice: 0, paused: Bool.False, difficulty: "normal", refused_caps: [] }
}

mark : List(U64), U64, U64 -> List(U64)
mark = |cells, index, value| List.map_with_index(cells, |v, j| if j == index { value } else { v })

cell : List(U64), U64, U64 -> U64
cell = |cells, x, y|
    match List.get(cells, y * width + x) {
        Ok(v) => v
        Err(_) => 0
    }

alive_count : Model -> U64
alive_count = |model| List.len(List.keep_if(model.riders, |r| r.alive))

over : Model -> Bool
over = |model| alive_count(model) <= 1

## The winner's name, "draw" when nobody is left, or "" while the race
## goes on.
winner : Model -> Str
winner = |model|
    if !over(model) {
        ""
    } else {
        List.fold(
            List.map_with_index(model.riders, |r, i| { rider: r, index: i }),
            "draw",
            |acc, entry| if entry.rider.alive { name_of(entry.index) } else { acc },
        )
    }

name_of : U64 -> Str
name_of = |index|
    match List.get(names, index) {
        Ok(n) => n
        Err(_) => "?"
    }

opposite : Str -> Str
opposite = |heading|
    if heading == "u" {
        "d"
    } else if heading == "d" {
        "u"
    } else if heading == "l" {
        "r"
    } else {
        "l"
    }

is_reset : Str -> Bool
is_reset = |k| k == "reset" or k == "RESET" or k == "Reset" or k == "[Reset]"

is_rematch : Str -> Bool
is_rematch = |k| k == "rematch" or k == "Rematch" or k == "REMATCH" or k == "[Rematch]" or k == "next" or k == "Next" or k == "NEXT" or k == "[Next]" or k == "again" or k == "Again" or k == "AGAIN" or k == "play again" or k == "Play again" or k == "PLAY AGAIN"

is_help : Str -> Bool
is_help = |k| k == "help" or k == "Help" or k == "HELP" or k == "[Help]" or k == "goal" or k == "Goal" or k == "GOAL" or k == "?"

is_step : Str -> Bool
is_step = |k| k == "tick" or k == "Tick" or k == "TICK" or k == "[Tick]" or k == "step" or k == "Step" or k == "STEP" or k == "[Step]"

is_start : Str -> Bool
is_start = |k| k == "start" or k == "Start" or k == "START" or k == "[Start]" or k == "go" or k == "Go" or k == "GO"

is_pause : Str -> Bool
is_pause = |k| k == "pause" or k == "Pause" or k == "PAUSE" or k == "[Pause]"

is_resume : Str -> Bool
is_resume = |k| k == "resume" or k == "Resume" or k == "RESUME" or k == "[Resume]" or k == "unpause" or k == "Unpause"

## The rider count a players command asks for, or 0 for anything else.
players_of : Str -> U64
players_of = |k|
    if k == "players 2" or k == "Players 2" or k == "PLAYERS 2" or k == "2" or k == "2p" or k == "2P" or k == "[2P]" {
        2
    } else if k == "players 3" or k == "Players 3" or k == "PLAYERS 3" or k == "3" or k == "3p" or k == "3P" or k == "[3P]" {
        3
    } else if k == "players 4" or k == "Players 4" or k == "PLAYERS 4" or k == "4" or k == "4p" or k == "4P" or k == "[4P]" {
        4
    } else {
        0
    }

humans_of : Model -> List(Bool)
humans_of = |model| List.map(model.riders, |r| r.human)

a_alive : Model -> Bool
a_alive = |model|
    match List.get(model.riders, 0) {
        Ok(r) => r.alive
        Err(_) => Bool.False
    }

## The race after this one: an A win adds a rider (up to four) and
## advances the round, which starts the clock a step faster; a loss, a
## draw, or bailing out once A is dead retries the same round.
next_round : Model -> Model
next_round = |model| {
    won = winner(model) == "A"
    count = if won and model.count < 4 { model.count + 1 } else { model.count }
    round = if won and model.round < 99 { model.round + 1 } else { model.round }
    { ..setup(model.seed, count, round, humans_of(model)), notice: if won { 9 } else { 20 } }
}


update : Model, U64, Str -> Model
update = |model, pid, ev| {
    trimmed_raw = Str.trim(ev)
    if Str.starts_with(trimmed_raw, "{") {
        cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
        if cap_res.handled {
            { ..model, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != model.refused_caps {
                { ..model, refused_caps: cap_res.refused_caps }
            } else {
                model
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else if Str.starts_with(RocText.lowercase(trimmed_raw), "difficulty ") {
        arg = Str.drop_prefix(RocText.lowercase(trimmed_raw), "difficulty ")
        match Cohort.parse_difficulty(arg) {
            Ok(d) =>
                if d == "easy" or d == "normal" or d == "hard" {
                    { ..model, difficulty: d }
                } else {
                    { ..id_raw_update(model, pid, ev), refused_caps: model.refused_caps, difficulty: model.difficulty }
                }
            Err(_) => { ..id_raw_update(model, pid, ev), refused_caps: model.refused_caps, difficulty: model.difficulty }
        }
    } else {
        { ..id_raw_update(model, pid, ev), refused_caps: model.refused_caps, difficulty: model.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    asked = players_of(trimmed)
    if is_reset(trimmed) {
        { ..setup(model.seed, model.count, model.round, humans_of(model)), difficulty: model.difficulty, refused_caps: model.refused_caps, notice: 19 }
    } else if is_rematch(trimmed) {
        if over(model) or !a_alive(model) { { ..next_round(model), difficulty: model.difficulty, refused_caps: model.refused_caps } } else { { ..model, notice: 7 } }
    } else if is_help(trimmed) {
        { ..model, notice: 6 }
    } else if is_pause(trimmed) {
        if over(model) {
            { ..model, notice: 4 }
        } else if model.ticks == 0 {
            { ..model, notice: 17 }
        } else {
            { ..model, paused: Bool.True, notice: 10 }
        }
    } else if is_resume(trimmed) {
        if over(model) {
            { ..model, notice: 4 }
        } else if model.paused {
            { ..model, paused: Bool.False, notice: 11 }
        } else {
            { ..model, notice: 16 }
        }
    } else if is_start(trimmed) {
        if over(model) {
            { ..model, notice: 4 }
        } else if model.ticks == 0 {
            { ..tick(model), notice: 0 }
        } else {
            { ..model, notice: 15 }
        }
    } else if asked != 0 {
        if model.ticks == 0 {
            # Changing the rider count is a new setup: it cannot keep an
            # escalated round (and its score bonus) with fewer riders.
            # Queued turns for riders still racing survive the change.
            fresh = setup(model.seed, asked, if asked == model.count { model.round } else { 1 }, humans_of(model))
            riders = List.map_with_index(
                fresh.riders,
                |r, i| {
                    queued = match List.get(model.riders, i) {
                        Ok(old) => old.want
                        Err(_) => r.want
                    }
                    if i < asked { { ..r, want: queued } } else { r }
                },
            )
            { ..fresh, riders: riders, notice: if asked != model.count and model.round > 1 { 18 } else { 5 } }
        } else {
            { ..model, notice: 3 }
        }
    } else if is_step(trimmed) {
        if over(model) { { ..model, notice: 4 } } else { { ..tick(model), notice: 0 } }
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                    if over(model) { { ..model, notice: 4 } } else { { ..tick(model), notice: 0 } }
                } else {
                    { ..model, notice: 1 }
                }

            Err(_) => steer(model, trimmed)
        }
    }
}

## Which rider a key steers and where.
key_of : Str -> { rider : U64, heading : Str }
key_of = |k|
    if k == "w" or k == "W" or k == "Up" or k == "UP" or k == "[Up]" or k == "↑" {
        { rider: 0, heading: "u" }
    } else if k == "a" or k == "A" or k == "Left" or k == "LEFT" or k == "[Left]" or k == "←" {
        { rider: 0, heading: "l" }
    } else if k == "s" or k == "S" or k == "Down" or k == "DOWN" or k == "[Down]" or k == "↓" {
        { rider: 0, heading: "d" }
    } else if k == "d" or k == "D" or k == "Right" or k == "RIGHT" or k == "[Right]" or k == "→" {
        { rider: 0, heading: "r" }
    } else if k == "i" or k == "I" {
        { rider: 1, heading: "u" }
    } else if k == "j" or k == "J" {
        { rider: 1, heading: "l" }
    } else if k == "k" or k == "K" {
        { rider: 1, heading: "d" }
    } else if k == "l" or k == "L" {
        { rider: 1, heading: "r" }
    } else if k == "t" or k == "T" {
        { rider: 2, heading: "u" }
    } else if k == "f" or k == "F" {
        { rider: 2, heading: "l" }
    } else if k == "g" or k == "G" {
        { rider: 2, heading: "d" }
    } else if k == "h" or k == "H" {
        { rider: 2, heading: "r" }
    } else if k == "up" or k == "ArrowUp" or k == "arrow-up" {
        { rider: 3, heading: "u" }
    } else if k == "left" or k == "ArrowLeft" or k == "arrow-left" {
        { rider: 3, heading: "l" }
    } else if k == "down" or k == "ArrowDown" or k == "arrow-down" {
        { rider: 3, heading: "d" }
    } else if k == "right" or k == "ArrowRight" or k == "arrow-right" {
        { rider: 3, heading: "r" }
    } else {
        { rider: 9, heading: "" }
    }

## Set a rider's next heading, unless it would turn them straight back.
## Every refusal says so (notice) instead of silently doing nothing.
steer : Model, Str -> Model
steer = |model, k| {
    wanted = key_of(k)
    rider = match List.get(model.riders, wanted.rider) {
        Ok(found) => found
        Err(_) => { x: 0, y: 0, heading: "u", want: "u", alive: Bool.False, human: Bool.False }
    }
    if over(model) {
        { ..model, notice: 4 }
    } else if wanted.rider == 9 {
        { ..model, notice: 1 }
    } else if wanted.rider >= model.count or !rider.alive {
        { ..model, notice: 8 }
    } else if wanted.heading == opposite(rider.heading) {
        { ..model, notice: 2 }
    } else {
        riders = List.map_with_index(
            model.riders,
            |r, i| if i == wanted.rider { { ..r, want: wanted.heading, human: Bool.True } } else { r },
        )
        # First steering a CPU rider joins them as human; say so, since
        # their automatic dodge switches off from that moment.
        joined = if !rider.human and wanted.rider > 0 { 11 + wanted.rider } else { 0 }
        { ..model, riders: riders, notice: joined }
    }
}

## The cell a rider moves into, and whether it is on the grid.
target : Rider -> { inside : Bool, x : U64, y : U64 }
target = |r|
    if r.want == "u" {
        { inside: r.y > 0, x: r.x, y: if r.y > 0 { r.y - 1 } else { 0 } }
    } else if r.want == "d" {
        { inside: r.y + 1 < height, x: r.x, y: r.y + 1 }
    } else if r.want == "l" {
        { inside: r.x > 0, x: if r.x > 0 { r.x - 1 } else { 0 }, y: r.y }
    } else {
        { inside: r.x + 1 < width, x: r.x + 1, y: r.y }
    }

## Move every rider still in the race at once; a rider who hits a wall, a
## trail or another rider's cell this tick goes out where they stand.
## How far a rider could ride in a heading before a wall or trail.
run_length : Model, Rider, Str -> U64
run_length = |model, r, heading| {
    probe = { ..r, want: heading }
    List.fold(
        List.map_with_index(List.repeat("", 16), |_z, i| i),
        { at: probe, n: 0, stopped: Bool.False },
        |acc, _i| {
            to = target(acc.at)
            if acc.stopped or !to.inside or cell(model.grid, to.x, to.y) != 0 {
                { ..acc, stopped: Bool.True }
            } else {
                { at: { ..acc.at, x: to.x, y: to.y }, n: acc.n + 1, stopped: Bool.False }
            }
        },
    ).n
}

left_of : Str -> Str
left_of = |h| if h == "u" { "l" } else if h == "l" { "d" } else if h == "d" { "r" } else { "u" }

right_of : Str -> Str
right_of = |h| if h == "u" { "r" } else if h == "r" { "d" } else if h == "d" { "l" } else { "u" }

## CPU riders (any rider no human has steered) turn away from a crash
## they are about to ride into, picking the heading with the most open
## road; the seed breaks an exact tie. Later rounds react earlier: in
## round 1 they turn only when the next cell is solid, by round 5 they
## turn with up to four clear cells still ahead if a side road is
## longer. A human-steered rider is never overridden.
cpu_steer : Model -> Model
cpu_steer = |model| {
    reaction = if model.round >= 5 { 4 } else { model.round - 1 }
    riders = List.map(
        model.riders,
        |r| {
            straight = run_length(model, r, r.want)
            if !r.alive or r.human or straight > reaction {
                r
            } else {
                left = left_of(r.heading)
                right = right_of(r.heading)
                left_run = run_length(model, r, left)
                right_run = run_length(model, r, right)
                if left_run > straight and (left_run > right_run or (left_run == right_run and model.seed % 2 == 1)) {
                    { ..r, want: left }
                } else if right_run > straight {
                    { ..r, want: right }
                } else {
                    r
                }
            }
        },
    )
    { ..model, riders: riders }
}

tick : Model -> Model
tick = |raw| {
    model = cpu_steer(raw)
    ticks = if model.ticks >= tick_cap { tick_cap } else { model.ticks + 1 }
    moves = List.map_with_index(model.riders, |r, i| { rider: r, index: i, to: target(r) })
    crashed = |entry| {
        clash = List.len(
            List.keep_if(
                moves,
                |other| other.index != entry.index and other.rider.alive and other.to.inside and other.to.x == entry.to.x and other.to.y == entry.to.y,
            ),
        )
        !entry.to.inside or cell(model.grid, entry.to.x, entry.to.y) != 0 or clash > 0
    }
    riders = List.map(
        moves,
        |entry| {
            r = entry.rider
            if !r.alive {
                r
            } else if crashed(entry) {
                { ..r, heading: r.want, alive: Bool.False }
            } else {
                { ..r, heading: r.want, x: entry.to.x, y: entry.to.y }
            }
        },
    )
    grid = List.fold(
        List.map_with_index(riders, |r, i| { rider: r, mark: i + 1 }),
        model.grid,
        |cells, entry| if entry.rider.alive { mark(cells, entry.rider.y * width + entry.rider.x, entry.mark) } else { cells },
    )
    { ..model, ticks: ticks, riders: riders, grid: grid, paused: model.paused and List.len(List.keep_if(riders, |r| r.alive)) > 1 }
}

## Clock interval: a step faster every 40 ticks, and a step faster
## again for each round an A win has advanced, down to 20ms.
interval : Model -> Str
interval = |model| {
    base = if model.ticks < 40 { 0 } else if model.ticks < 80 { 1 } else if model.ticks < 120 { 2 } else { 3 }
    diff_shift = if model.difficulty == "hard" { 1 } else { 0 }
    raw_stage = base + model.round - 1 + diff_shift
    adj_stage = if model.difficulty == "easy" and raw_stage > 0 { raw_stage - 1 } else { raw_stage }
    stage = if adj_stage > 9 { 9 } else { adj_stage }
    if model.difficulty == "easy" and base == 0 and model.round == 1 {
        "120"
    } else if stage == 0 {
        "100"
    } else if stage == 1 {
        "80"
    } else if stage == 2 {
        "65"
    } else if stage == 3 {
        "50"
    } else if stage == 4 {
        "45"
    } else if stage == 5 {
        "40"
    } else if stage == 6 {
        "35"
    } else if stage == 7 {
        "30"
    } else if stage == 8 {
        "25"
    } else {
        "20"
    }
}

## Why the last input did nothing, or what it changed, when it matters.
notice_text : Model -> Str
notice_text = |model|
    if model.notice == 1 {
        "Unknown input - steer with WASD/IJKL/TFGH/arrows, or use the Buttons row ([Help] lists the goal)."
    } else if model.notice == 2 {
        "No reversing: a rider cannot turn straight back on their own trail."
    } else if model.notice == 3 {
        "Rider count locks after the first tick - [Reset] or [Rematch] first, then [2P]/[3P]/[4P]."
    } else if model.notice == 4 {
        "Race over - [Rematch] for the next race or [Reset] to rerun this round."
    } else if model.notice == 5 {
        "${model.count.to_str()} riders ready - steer a rider to join them as human, then [Start]."
    } else if model.notice == 6 {
        "GOAL: outlast every rider. DANGER: walls and trails (yours too) are solid, and a head-on cell kills both. CPU riders dodge, human-steered riders do not. Score is A's survival, riders outlasted and an A-win bonus, graded S-F."
    } else if model.notice == 7 {
        "Finish this race first (or go out) - then [Rematch] starts the next one."
    } else if model.notice == 8 {
        "That rider is not racing (or is already out) - add riders with [3P]/[4P] before the first tick."
    } else if model.notice == 9 {
        "Round ${model.round.to_str()}: ${model.count.to_str()} riders, ${interval(model)}ms clock, CPU reacts earlier."
    } else if model.notice == 10 {
        "Paused - the clock is stopped; steer, [Tick] one step, or [Resume]."
    } else if model.notice == 11 {
        "Resumed - the clock is running again."
    } else if model.notice == 12 {
        "B joined as human - B's CPU dodge is now off."
    } else if model.notice == 13 {
        "C joined as human - C's CPU dodge is now off."
    } else if model.notice == 14 {
        "D joined as human - D's CPU dodge is now off."
    } else if model.notice == 15 {
        "Already racing - [Pause] stops the clock, [Reset] reruns the round."
    } else if model.notice == 16 {
        "The clock is not paused - [Pause] stops it mid-race."
    } else if model.notice == 17 {
        "Nothing to pause yet - the clock starts with [Start]."
    } else if model.notice == 18 {
        "New setup: ${model.count.to_str()} riders, back to round 1 - changing riders does not keep an escalated round. [Start] when ready."
    } else if model.notice == 19 {
        "Reset: same ${model.count.to_str()} riders, round ${model.round.to_str()}, humans kept - [Start] when ready."
    } else if model.notice == 20 {
        "Retry round ${model.round.to_str()}: ${model.count.to_str()} riders, ${interval(model)}ms clock - [Start] when ready."
    } else {
        ""
    }

## The goal, the danger, or the way out - always under the grid, and a
## notice about the last input never hides the danger or the result.
status : Model -> Str
status = |model| {
    told = notice_text(model)
    danger = match List.get(model.riders, 0) {
        Ok(r) => if r.alive { run_length(model, r, r.want) } else { 99 }
        Err(_) => 99
    }
    crash_in = danger + 1
    core = if over(model) {
        champion = winner(model)
        if champion == "A" {
            "GOAL REACHED: A wins! SCORE ${score(model).to_str()} GRADE ${grade(model)} - [Rematch] = next round (more riders, faster clock, earlier CPU)."
        } else if champion == "draw" {
            "DRAW - SCORE ${score(model).to_str()} GRADE ${grade(model)}. [Rematch] retries round ${model.round.to_str()}, [Reset] reruns it."
        } else {
            "${champion} wins - A is out. SCORE ${score(model).to_str()} GRADE ${grade(model)}. [Rematch] retries round ${model.round.to_str()}."
        }
    } else if !a_alive(model) {
        "A is out - final SCORE ${score(model).to_str()} GRADE ${grade(model)}; spectate, or [Rematch] now instead of watching the CPU finish."
    } else if model.paused {
        "PAUSED - GOAL: outlast every rider. [Resume] restarts the clock, [Tick] steps once."
    } else if model.ticks == 0 {
        "GOAL: outlast every rider. DANGER: walls and trails (yours too) are solid. Press [Start] when ready."
    } else if danger <= 2 {
        "DANGER A: solid ahead, crash in ${crash_in.to_str()} tick(s) - turn now! GOAL: outlast every rider."
    } else {
        "GOAL: outlast every rider - walls and trails (yours too) are solid."
    }
    if told != "" and told != core { "${told} ${core}" } else { core }
}

arrow_of : Str -> Str
arrow_of = |h| if h == "u" { "^" } else if h == "d" { "v" } else if h == "l" { "<" } else { ">" }

## The Buttons row for this exact state: every label is a typed command
## that works right now, so button-only play never hits a dead button.
buttons : Model -> Str
buttons = |model|
    if over(model) {
        "Buttons: [Rematch] [Reset] [Help]"
    } else if !a_alive(model) {
        if model.paused {
            "Buttons: [Rematch] [Resume] [Tick] [Reset] [Help]"
        } else {
            "Buttons: [Rematch] [Pause] [Tick] [Reset] [Help]"
        }
    } else if model.ticks == 0 {
        riders = if model.count == 2 {
            "[3P] [4P]"
        } else if model.count == 3 {
            "[2P] [4P]"
        } else {
            "[2P] [3P]"
        }
        "Buttons: [Up] [Left] [Down] [Right] ${riders} [Start] [Help] [Reset]"
    } else if model.paused {
        "Buttons: [Up] [Left] [Down] [Right] [Resume] [Tick] [Help] [Reset]"
    } else {
        "Buttons: [Up] [Left] [Down] [Right] [Tick] [Pause] [Help] [Reset]"
    }

## Who is still riding (an x marks a rider who is out, the arrow is the
## heading, a second arrow is a queued turn, and human/cpu says whether
## the automatic dodge is on), the grid (riders as capitals, trails as
## small letters), then the tick count, score and grade.
view : Model -> Str
view = |model| {
    racing = List.keep_if(List.map_with_index(model.riders, |r, i| { rider: r, index: i }), |entry| entry.index < model.count)
    roll = List.fold(
        racing,
        "",
        |acc, entry| {
            out = if entry.rider.alive { "" } else { "x" }
            queued = if entry.rider.alive and entry.rider.want != entry.rider.heading { arrow_of(entry.rider.want) } else { "" }
            kind = if entry.rider.human { "human" } else { "cpu" }
            gap = if acc == "" { "" } else { " " }
            "${acc}${gap}${name_of(entry.index)}${out}${arrow_of(entry.rider.heading)}${queued}(${kind})"
        },
    )
    result = if over(model) {
        champion = winner(model)
        if champion == "draw" { " winner=none" } else { " winner=${champion}" }
    } else {
        ""
    }
    board = List.fold(
        rows,
        "",
        |text, r| {
            line = List.fold(
                columns,
                "",
                |acc, c| {
                    head = List.keep_if(racing, |entry| entry.rider.alive and entry.rider.x == c and entry.rider.y == r)
                    ch = match List.first(head) {
                        Ok(entry) => name_of(entry.index)
                        Err(_) => {
                            v = cell(model.grid, c, r)
                            if v == 0 {
                                "."
                            } else {
                                match List.get(trail_names, v - 1) {
                                    Ok(n) => n
                                    Err(_) => "?"
                                }
                            }
                        }
                    }
                    "${acc}${ch}"
                },
            )
            "${text}\n${line}"
        },
    )
    "${roll}${result}${board}\nT=${model.ticks.to_str()}  SCORE ${score(model).to_str()}  GRADE ${grade(model)}  ROUND ${model.round.to_str()}  SPEED ${interval(model)}ms\n${status(model)}\nWASD=A IJKL=B TFGH=C arrows=D (steer to join; joining turns CPU dodge off)\n${buttons(model)}"
}

## How many cells of one rider's trail are on the grid.
trail_count : Model, U64 -> U64
trail_count = |model, color| List.len(List.keep_if(model.grid, |v| v == color))

## Ticks A actually survived: A's trail is one cell per survived tick
## plus the start, so spectating after A is out earns nothing more.
survival : Model -> U64
survival = |model| {
    trail = trail_count(model, 1)
    if trail == 0 { 0 } else { trail - 1 }
}

## Opponents who went out no later than A did (a dead rider's trail
## length is the tick they died on), so late CPU deaths while A is
## already out do not pay either.
eliminated : Model -> U64
eliminated = |model| {
    a_trail = trail_count(model, 1)
    List.len(
        List.keep_if(
            List.map_with_index(model.riders, |r, i| { rider: r, index: i }),
            |entry| entry.index > 0 and entry.index < model.count and !entry.rider.alive and trail_count(model, entry.index + 1) <= a_trail,
        ),
    )
}

## A's score: 10 a survived tick (capped at 40 ticks, so stalling or
## spectating cannot farm it), 150 per rider outlasted, and only an A
## win banks the win bonus, scaled by riders and round.
score : Model -> U64
score = |model| {
    survived = if survival(model) > 40 { 40 } else { survival(model) }
    bonus = if winner(model) == "A" { 500 + (model.count - 2) * 250 + (model.round - 1) * 100 } else { 0 }
    raw = survived * 10 + eliminated(model) * 150 + bonus
    if model.difficulty == "normal" { raw } else { Cohort.difficulty_score_bonus(raw, model.difficulty) }
}

## S-F grade once A's race is decided; "-" while A is still riding.
grade : Model -> Str
grade = |model|
    if a_alive(model) and !over(model) {
        "-"
    } else if score(model) >= 1000 {
        "S"
    } else if score(model) >= 850 {
        "A"
    } else if score(model) >= 700 {
        "B"
    } else if score(model) >= 500 {
        "C"
    } else if score(model) >= 300 {
        "D"
    } else if score(model) >= 150 {
        "E"
    } else {
        "F"
    }

columns : List(U64)
columns = List.map_with_index(List.repeat("", 40), |_z, i| i)

rows : List(U64)
rows = List.map_with_index(List.repeat("", 20), |_z, i| i)

## The riders move on the host's tick clock, faster the longer the race
## runs; there is no clock before [Start], while paused, or once the
## race is over.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if over(model) or model.ticks == 0 or model.paused { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${interval(model)}\"],\"requests\":[]}" }

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    champion = winner(model)
    outcome = if champion == "" { "in_progress" } else { champion }
    summary = if champion == "" {
        "In progress (${alive_count(model).to_str()} riders left)"
    } else if champion == "draw" {
        "Draw after ${model.ticks.to_str()} ticks"
    } else {
        "${champion} wins after ${model.ticks.to_str()} ticks"
    }
    players = List.map(List.keep_if(List.map_with_index(names, |n, i| { name: n, index: i }), |entry| entry.index < model.count), |entry| RocJson.String(entry.name))
    encode_or_crash(
        RocJson.Object([
            { key: "riders", value: RocJson.Number(model.count.to_str()) },
            { key: "left", value: RocJson.Number(alive_count(model).to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "round", value: RocJson.Number(model.round.to_str()) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "grade", value: RocJson.String(grade(model)) },
            { key: "survival", value: RocJson.Number(survival(model).to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("light-trails") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array(players) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the rider count, the ticks as ten digits,
## each of the four riders (column and row as two digits each, heading,
## next heading, 1 or 0 for still riding), the 800 grid cells (0 empty,
## 1-4 a rider's trail), the seed as twenty digits, which riders are
## human, then the round as two digits, the notice code as two digits
## and 1 or 0 for paused (868 bytes). The older 859-byte (no humans),
## 863-byte (no round/notice) and 866-byte (one-digit notice, never
## paused) forms still restore, as round 1 with no notice where absent.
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
id_raw_snapshot = |model| {
    riders = List.fold(
        model.riders,
        "",
        |acc, r| {
            alive = if r.alive { "1" } else { "0" }
            "${acc}${RocText.zero_pad(r.x, 2)}${RocText.zero_pad(r.y, 2)}${r.heading}${r.want}${alive}"
        },
    )
    cells = List.fold(model.grid, "", |acc, v| "${acc}${v.to_str()}")
    humans = List.fold(model.riders, "", |acc, r| "${acc}${if r.human { "1" } else { "0" }}")
    "${model.count.to_str()}${RocText.zero_pad(model.ticks, 10)}${riders}${cells}${RocText.zero_pad(model.seed, 20)}${humans}${RocText.zero_pad(model.round, 2)}${RocText.zero_pad(model.notice, 2)}${if model.paused { "1" } else { "0" }}"
}

## Cells of one trail mark in a raw grid.
grid_count : List(U64), U64 -> U64
grid_count = |grid, color| List.len(List.keep_if(grid, |v| v == color))

abs_diff : U64, U64 -> U64
abs_diff = |a, b| if a >= b { a - b } else { b - a }

## Cells reachable from `start` through one rider's own trail; a real
## trail is one connected path from the start cell to the rider.
reachable : List(U64), U64, U64 -> U64
reachable = |grid, color, start| {
    neighbours = |index| {
        x = index % width
        y = index / width
        List.keep_if(
            [
                { inside: x > 0, at: if x > 0 { index - 1 } else { 0 } },
                { inside: x + 1 < width, at: index + 1 },
                { inside: y > 0, at: if y > 0 { index - width } else { 0 } },
                { inside: y + 1 < height, at: index + width },
            ],
            |entry| entry.inside,
        )
    }
    first = if cell(grid, start % width, start / width) == color { [start] } else { [] }
    flooded = List.fold(
        grid_offsets,
        { seen: first, frontier: first },
        |state, _step| {
            fresh = List.fold(
                state.frontier,
                [],
                |found, index| List.fold(
                    neighbours(index),
                    found,
                    |grown, entry| {
                        v = match List.get(grid, entry.at) {
                            Ok(cell_value) => cell_value
                            Err(_) => 0
                        }
                        if v == color and List.all(state.seen, |seen_at| seen_at != entry.at) and List.all(grown, |seen_at| seen_at != entry.at) {
                            List.append(grown, entry.at)
                        } else {
                            grown
                        }
                    },
                ),
            )
            { seen: List.concat(state.seen, fresh), frontier: fresh }
        },
    )
    List.len(flooded.seen)
}

## A snapshot is only taken back if play could leave it. Beyond the
## shape checks: every numeric field is digits and the seed fits a U64;
## A is human (a forged CPU A would dodge by itself); nobody queues a
## reversal; a dead rider's heading is their last want and they stand
## on their own trail; riders not racing sit at their starts with no
## trail; an alive rider's trail is exactly ticks+1 cells (a dead
## rider's is at most the tick they died on), connected from their
## start cell to where they stand, with the cell behind them their own
## trail and a head position parity/distance a ride of that length can
## reach; the round and rider count agree with the escalation ladder;
## the notice and paused flag agree with the race state; and a finished
## race ended on its last tick. Anything else restores a new game, so a
## forged snapshot cannot bank ticks, score or a CPU-driven A.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    legacy = len == 859
    count = digit_at(bytes, 0)
    ticks = number_at(bytes, 1, 10)
    riders = List.map(
        rider_offsets,
        |i| {
            base = 11 + i * 7
            { x: number_at(bytes, base, 2), y: number_at(bytes, base + 2, 2), heading: byte_str(bytes, base + 4), want: byte_str(bytes, base + 5), alive: digit_at(bytes, base + 6) == 1, flag: digit_at(bytes, base + 6) }
        },
    )
    grid = List.map(grid_offsets, |i| digit_at(bytes, 39 + i))
    seed = number_at(bytes, 839, 20)
    round = if len == 866 or len == 868 { number_at(bytes, 863, 2) } else { 1 }
    notice = if len == 868 { number_at(bytes, 865, 2) } else if len == 866 { digit_at(bytes, 865) } else { 0 }
    paused = len == 868 and digit_at(bytes, 867) == 1
    humans = List.map(rider_offsets, |i| if legacy { Bool.True } else { digit_at(bytes, 859 + i) == 1 })
    known = |h| h == "u" or h == "d" or h == "l" or h == "r"
    alive_total = List.len(List.keep_if(riders, |r| r.alive))
    a_riding = match List.first(riders) {
        Ok(r) => r.alive
        Err(_) => Bool.False
    }
    digits_ok = digits_in(bytes, 0, 11) and (legacy or List.all(rider_offsets, |i| digit_at(bytes, 859 + i) <= 1)) and digits_in(bytes, 39, 800) and digits_in(bytes, 839, 20) and (legacy or digits_in(bytes, 859, 4)) and (len < 866 or digits_in(bytes, 863, 2)) and (len != 866 or digits_in(bytes, 865, 1)) and (len != 868 or (digits_in(bytes, 865, 2) and digit_at(bytes, 867) <= 1))
    riders_ok = List.all(
        List.map_with_index(riders, |r, i| { rider: r, index: i }),
        |entry| {
            r = entry.rider
            start = match List.get(starts, entry.index) {
                Ok(found) => found
                Err(_) => { x: 0, y: 0, heading: "u" }
            }
            trail = grid_count(grid, entry.index + 1)
            moves = if r.alive { ticks } else if trail == 0 { 0 } else { trail - 1 }
            distance = abs_diff(r.x, start.x) + abs_diff(r.y, start.y)
            behind = target({ x: r.x, y: r.y, heading: r.heading, want: opposite(r.heading), alive: r.alive, human: Bool.False })
            placed = digits_in(bytes, 11 + entry.index * 7, 4) and digits_in(bytes, 17 + entry.index * 7, 1) and r.x < width and r.y < height and known(r.heading) and known(r.want) and r.flag <= 1 and r.want != opposite(r.heading)
            racing = if entry.index < count {
                cell(grid, start.x, start.y) == entry.index + 1 and cell(grid, r.x, r.y) == entry.index + 1 and reachable(grid, entry.index + 1, start.y * width + start.x) == trail and distance <= moves and distance % 2 == moves % 2 and (if r.alive { trail == ticks + 1 } else { r.heading == r.want and trail >= 1 and trail <= ticks }) and (!r.alive or trail <= 1 or (behind.inside and cell(grid, behind.x, behind.y) == entry.index + 1)) and (ticks > 0 or (r.alive and r.x == start.x and r.y == start.y and r.heading == start.heading))
            } else {
                !r.alive and trail == 0 and r.x == start.x and r.y == start.y and r.heading == start.heading and r.want == start.heading
            }
            placed and racing
        },
    )
    grid_ok = List.all(grid, |v| v <= count)
    ladder_ok = round >= 1 and (round == 1 or count >= 3) and (round < 3 or count == 4)
    notice_ok = notice <= 20 and (notice != 2 or alive_total > 1) and (notice != 3 or ticks > 0) and (notice != 4 or alive_total <= 1) and (notice != 5 or ticks == 0) and (notice != 7 or (alive_total > 1 and a_riding)) and (notice != 8 or (alive_total > 1 and (count < 4 or alive_total < count))) and (notice != 9 or ticks == 0) and (notice != 10 or paused) and (notice != 11 or (!paused and ticks > 0 and alive_total > 1)) and (notice != 15 or (ticks > 0 and alive_total > 1)) and (notice != 16 or !paused) and (notice != 17 or ticks == 0) and (notice != 18 or ticks == 0) and (notice != 19 or ticks == 0) and (notice != 20 or ticks == 0) and (notice < 12 or notice > 14 or joined_ok(riders, humans, count, notice - 11))
    paused_ok = !paused or (ticks > 0 and alive_total > 1)
    finish_ok = if alive_total == 1 {
        List.len(List.keep_if(List.map_with_index(riders, |r, i| { rider: r, index: i }), |entry| entry.index < count and !entry.rider.alive and grid_count(grid, entry.index + 1) == ticks)) >= 1
    } else if alive_total == 0 {
        List.len(List.keep_if(List.map_with_index(riders, |_r, i| i), |i| i < count and grid_count(grid, i + 1) == ticks)) >= 2
    } else {
        Bool.True
    }
    a_human = match List.first(humans) {
        Ok(h) => h
        Err(_) => Bool.False
    }
    if !(legacy or len == 863 or len == 866 or len == 868) or count < 2 or count > 4 or !digits_ok or !seed_fits(bytes) or !riders_ok or !grid_ok or !ladder_ok or !notice_ok or !paused_ok or !finish_ok or !a_human {
        init(0)
    } else {
        restored = List.map_with_index(riders, |r, i| { x: r.x, y: r.y, heading: r.heading, want: r.want, alive: r.alive, human: match List.get(humans, i) { Ok(h) => h Err(_) => Bool.False } })
        { seed: seed, count: count, ticks: ticks, riders: restored, grid: grid, round: round, notice: notice, paused: paused, difficulty: "normal", refused_caps: [] }
    }
}

## A "joined as human" notice names a rider who is racing, alive, human.
joined_ok : List({ x : U64, y : U64, heading : Str, want : Str, alive : Bool, flag : U64 }), List(Bool), U64, U64 -> Bool
joined_ok = |riders, humans, count, index| {
    rider_ok = match List.get(riders, index) {
        Ok(r) => r.alive and index < count
        Err(_) => Bool.False
    }
    human_ok = match List.get(humans, index) {
        Ok(h) => h
        Err(_) => Bool.False
    }
    rider_ok and human_ok
}

rider_offsets : List(U64)
rider_offsets = [0, 1, 2, 3]

grid_offsets : List(U64)
grid_offsets = List.map_with_index(List.repeat("", 800), |_z, i| i)

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "light-trails attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
## Saturates at the largest U64 instead of overflowing on a forged
## twenty-digit seed (restore rejects those separately).
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| if acc > 1844674407370955161 or (acc == 1844674407370955161 and d > 5) { 18446744073709551615 } else { acc * 10 + d })
    } else {
        0
    }
}

## Whether `count` bytes at `start` are all decimal digits.
digits_in : List(U8), U64, U64 -> Bool
digits_in = |bytes, start, count| List.all(List.map_with_index(List.repeat("", count), |_z, i| i), |i| digit_at(bytes, start + i) <= 9)

## Whether the twenty seed digits fit in a U64.
seed_fits : List(U8) -> Bool
seed_fits = |bytes| {
    limit = Str.to_utf8("18446744073709551615")
    compared : U64
    compared = List.fold(
        List.map_with_index(limit, |_z, i| i),
        0,
        |acc, i| {
            digit = digit_at(bytes, 839 + i)
            bound = digit_at(limit, i)
            if acc != 0 or digit == bound { acc } else if digit < bound { 1 } else { 2 }
        },
    )
    compared != 2
}

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

expect snapshot(init(1)) == "200000000000510rr13410ll12002dd02017uu00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001100001000"
expect view(init(1)) == "A>(human) B<(cpu)\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n.....A............................B.....\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\nT=0  SCORE 0  GRADE -  ROUND 1  SPEED 100ms\nGOAL: outlast every rider. DANGER: walls and trails (yours too) are solid. Press [Start] when ready.\nWASD=A IJKL=B TFGH=C arrows=D (steer to join; joining turns CPU dodge off)\nButtons: [Up] [Left] [Down] [Right] [3P] [4P] [Start] [Help] [Reset]"
expect alive_count(init(1)) == 2 and alive_count(run(1, ["players 4"])) == 4

# Riders cannot turn straight back, and a turn waits for the next tick.
expect run(1, ["a"]).riders == init(1).riders and run(1, ["a"]).notice == 2 and Str.contains(view(run(1, ["a"])), "No reversing")
expect run(1, ["w"]).riders == List.map_with_index(init(1).riders, |r, i| if i == 0 { { ..r, want: "u" } } else { r })
expect run(1, ["up"]).riders == init(1).riders and run(1, ["up"]).notice == 8
expect run(1, ["x"]).riders == init(1).riders and run(1, ["x"]).notice == 1 and Str.contains(view(run(1, ["x"])), "Unknown input")

# A host tick and the manual fallback advance the same step.
expect run(1, ["tick"]) == run(1, [tick_ev])
expect run(1, ["tick", "players 4"]).riders == run(1, ["tick"]).riders and run(1, ["tick", "players 4"]).notice == 3

# Riding straight at each other, CPU B dodges A's trail at the last
# moment and A rides into B's: B wins. (A human B would draw or die.)
head_on : Model
head_on = run(1, List.repeat("tick", 20))

expect head_on.ticks == 15 and alive_count(head_on) == 1 and winner(head_on) == "B"
expect Str.contains(records(head_on), "\"summary\":\"B wins after 15 ticks\"")

# B turns up into the wall, and A wins.
expect {
    race = run(1, List.concat(["i"], List.repeat("tick", 11)))
    race.ticks == 11 and winner(race) == "A" and view(race) == "A>(human) Bx^(human) winner=A\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n.....aaaaaaaaaaaA.................b.....\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\nT=11  SCORE 760  GRADE B  ROUND 1  SPEED 100ms\nGOAL REACHED: A wins! SCORE 760 GRADE B - [Rematch] = next round (more riders, faster clock, earlier CPU).\nWASD=A IJKL=B TFGH=C arrows=D (steer to join; joining turns CPU dodge off)\nButtons: [Rematch] [Reset] [Help]"
}

# Four idle riders: the three CPU riders dodge their crashes and the
# race runs long before everyone is boxed in together.
expect {
    race = run(1, List.concat(["players 4"], List.repeat("tick", 60)))
    race.ticks == 38 and winner(race) == "draw" and restore(snapshot(race)) == race
}

## A test rider who turns (left first, then right) only when the cell
## ahead is taken.
free : Model, { inside : Bool, x : U64, y : U64 } -> Bool
free = |model, to| to.inside and cell(model.grid, to.x, to.y) == 0

key_for : U64, Str -> Str
key_for = |rider, h| {
    keys = if rider == 0 {
        ["w", "a", "s", "d"]
    } else if rider == 1 {
        ["i", "j", "k", "l"]
    } else if rider == 2 {
        ["t", "f", "g", "h"]
    } else {
        ["up", "left", "down", "right"]
    }
    slot = if h == "u" { 0 } else if h == "l" { 1 } else if h == "d" { 2 } else { 3 }
    match List.get(keys, slot) {
        Ok(k) => k
        Err(_) => ""
    }
}

auto_step : Model -> Model
auto_step = |model| {
    steered = List.fold(
        List.map_with_index(model.riders, |_r, i| { index: i }),
        model,
        |m, entry| {
            r = match List.get(m.riders, entry.index) {
                Ok(found) => found
                Err(_) => { x: 0, y: 0, heading: "u", want: "u", alive: Bool.False, human: Bool.False }
            }
            ahead = target({ ..r, want: r.heading })
            if !r.alive or free(m, ahead) {
                m
            } else if free(m, target({ ..r, want: left_of(r.heading) })) {
                update(m, 1, key_for(entry.index, left_of(r.heading)))
            } else if free(m, target({ ..r, want: right_of(r.heading) })) {
                update(m, 1, key_for(entry.index, right_of(r.heading)))
            } else {
                m
            }
        },
    )
    update(steered, 0, tick_ev)
}

autoplay : Model, U64 -> Model
autoplay = |start, steps| List.fold(List.repeat("", steps), start, |m, _z| auto_step(m))

duel : Model
duel = autoplay(init(1), 234)

melee : Model
melee = autoplay(run(1, ["players 4"]), 86)

expect duel.ticks == 234 and winner(duel) == "B" and snapshot(duel) == "200000002341515rr03004ll12002dd02017uu01111111111111111111122222222222222222222100000000000000000012222222222222222222210000000000000000001222222222222222222221000000000000000000122222222222222222222100000000000000000012222000000222222222210000000000000000001222200000000000222221000000000000000000122222222222222222222100000000000000000012222222222222222222210000000000000000001222222222222222222221000000000000000000122222222222222222222100001111111111111112222222222222220000211111111111111111111200000000000000000021111111111111111111120000000000000000002111111111111111111112000000000000000000211111111111111111111200000000000000000021111111111111111111120000000000000000002111111111111111111112000000000000000000211111111111111111111200000000000000000021111111111111111111120000000000000000002111111111111111111112222222222222222222200000000000000000001110001000"
expect melee.ticks == 86 and winner(melee) == "C" and snapshot(melee) == "400000000861510rr03712uu00012dd11710ll03333333333333333333333333333333333333333300000000000000000000000000000000000000330000000000000000000300000000000000000033000000000000000000030000000000000000003300000000000000000003000000000000000000330000000000000000000300000000000000000033000000000000000000030000000000000000003300000000000000000003000000000000000000330000000000000000000300000000000000000033000000000000000000033333333333333333333300001111111111104444222222222222222222230000000000000000000420000000000000222223000000000000000000042000000000000022222000000000000000000004200000000000002222200000000000000000000420000000000000222220000000000000000000042000000000000022222000000000000000000004200000000000002222200000000000000000000420000000000000222220000000000000000000002000000000000022222000000000000000000000222222222222222222200000000000000000001111101000"
expect view(melee) == "Ax>(human) Bx^(human) Cv(human) Dx<(human) winner=C\ncccccccccccccccccccccccccccccccccccccccc\nc......................................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................cccccccccccccccccccc\nc....aaaaaaaaaaa.ddddbbbbbbbbbbbbbbbbbbb\nc...................db.............bbbbb\nC...................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n.....................b.............bbbbb\n.....................bbbbbbbbbbbbbbbbbbb\nT=86  SCORE 250  GRADE E  ROUND 1  SPEED 65ms\nC wins - A is out. SCORE 250 GRADE E. [Rematch] retries round 1.\nWASD=A IJKL=B TFGH=C arrows=D (steer to join; joining turns CPU dodge off)\nButtons: [Rematch] [Reset] [Help]"
expect Str.contains(records(melee), "\"summary\":\"C wins after 86 ticks\"")
expect Str.contains(records(init(1)), "\"summary\":\"In progress (2 riders left)\"")
expect update(melee, 0, tick_ev).ticks == melee.ticks and update(melee, 0, tick_ev).notice == 4 and update(melee, 1, "w").notice == 4 and update(melee, 1, "w").riders == melee.riders
# Reset reruns the round but keeps every joined human human (the old
# reset silently handed B/C/D back to the CPU).
expect {
    again = update(melee, 1, "reset")
    again.count == 4 and again.ticks == 0 and again.round == 1 and List.map(again.riders, |r| r.human) == [Bool.True, Bool.True, Bool.True, Bool.True]
}

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(1))) == init(1)
expect restore(snapshot(autoplay(init(1), 100))) == autoplay(init(1), 100)
expect restore(snapshot(melee)) == melee
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("500000000000510rr13410ll12002dd02017uu00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001") == init(0)
expect restore("200000000000610rr13410ll12002dd02017uu00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001") == init(0)
expect restore("200000000000510rr13410ll12002dd02017uu03000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001") == init(0)

# Resume from a mid-race checkpoint: the rest of the race plays out the same
# as the race played straight through.
expect {
    restored = restore(snapshot(autoplay(init(1), 120)))
    finished = autoplay(restored, 234 - 120)
    finished == duel and records(finished) == records(duel)
}

## CPU riders dodge instead of suiciding: an idle B outlives the old
## straight-line death, speed escalates, and the clock stops at the end.
expect {
    idle = run(1, List.repeat("tick", 30))
    idle.ticks == 15 and winner(idle) == "B"
}
expect wants(init(1)) == "{}" and Str.contains(wants(run(1, ["[Start]"])), "time.tick:100") and Str.contains(wants(autoplay(init(1), 50)), "time.tick:80")
expect {
    race = run(1, List.concat(["i"], List.repeat("tick", 11)))
    over(race) and wants(race) == "{}" and score(race) == 760 and grade(race) == "B"
}
expect restore(snapshot(run(1, ["tick", "tick"]))) == run(1, ["tick", "tick"])

# --- arcade pass: buttons, aliases, feedback, rematch escalation ---------

# The declared button row and the advertised capitals actually steer A;
# Arrow* names steer D once D is racing.
expect run(1, ["[Up]"]) == run(1, ["w"]) and run(1, ["W"]) == run(1, ["w"]) and run(1, ["Up"]) == run(1, ["w"])
expect run(1, ["[3P]"]).count == 3 and run(1, ["4"]).count == 4 and run(1, ["[2P]"]).notice == 5
expect {
    race = run(1, ["players 4", "ArrowUp"])
    match List.get(race.riders, 3) {
        Ok(d) => d.want == "u" and d.human
        Err(_) => Bool.False
    }
}
expect Str.contains(view(init(1)), "Buttons: [Up] [Left] [Down] [Right] [3P] [4P] [Start] [Help] [Reset]")
expect Str.contains(view(run(1, ["help"])), "GOAL: outlast every rider")
expect run(1, ["rematch"]).notice == 7 and run(1, ["tick", "[Reset]"]).ticks == 0

# DANGER feedback, then losing to completion: A rides up into the wall.
expect {
    near = run(1, List.concat(["[Up]"], List.repeat("tick", 9)))
    Str.contains(view(near), "DANGER A: solid ahead, crash in 2 tick(s)")
}
expect {
    lost = run(1, List.concat(["w"], List.repeat("tick", 20)))
    lost.ticks == 11 and winner(lost) == "B" and Str.contains(view(lost), "B wins - A is out")
}
# Losing rematch retries the same round and rider count, humans kept.
expect {
    retry = run(1, List.concat(["w"], List.concat(List.repeat("tick", 20), ["[Rematch]"])))
    retry.ticks == 0 and retry.count == 2 and retry.round == 1 and alive_count(retry) == 2 and restore(snapshot(retry)) == retry
}
# Winning to completion, then rematch escalates: a third rider joins,
# round 2 starts a clock step faster, and B stays human.
expect {
    next = run(1, List.concat(["i"], List.concat(List.repeat("tick", 20), ["rematch"])))
    next.ticks == 0 and next.count == 3 and next.round == 2 and alive_count(next) == 3 and next.notice == 9 and wants(next) == "{}" and interval(next) == "80" and Str.contains(view(next), "Round 2: 3 riders") and List.map(next.riders, |r| r.human) == [Bool.True, Bool.True, Bool.False, Bool.False] and restore(snapshot(next)) == next
}
# A out early in a four-rider race is not a spectating dead-end.
expect {
    bailed = run(1, List.concat(["players 4", "w"], List.concat(List.repeat("tick", 11), ["next"])))
    bailed.ticks == 0 and bailed.count == 4 and bailed.round == 1 and alive_count(bailed) == 4
}
# Reset keeps a joined human human instead of returning them to the CPU.
expect List.map(run(1, ["i", "reset"]).riders, |r| r.human) == [Bool.True, Bool.True, Bool.False, Bool.False]

# Legacy snapshots still restore: 863 bytes as round 1/no notice, and
# the original 859 bytes with every rider human.
expect restore("200000000000510rr13410ll12002dd02017uu000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000011000") == init(1)
expect {
    old = restore("200000000000510rr13410ll12002dd02017uu00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001")
    old.count == 2 and old.round == 1 and old.notice == 0 and List.map(old.riders, |r| r.human) == [Bool.True, Bool.True, Bool.True, Bool.True]
}
expect restore("200000000000510rr13410ll12002dd02017uu000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000011000000") == init(0)

# --- second arcade pass: start gate, pause, buttons, score, forgery -----

# The clock waits for [Start]; pause stops it, [Tick] steps once while
# paused, and every refusal explains itself.
expect {
    paused = run(1, ["[Start]", "[Pause]"])
    stepped = update(paused, 1, "[Tick]")
    paused.ticks == 1 and paused.paused and wants(paused) == "{}" and stepped.ticks == 2 and stepped.paused and !update(stepped, 1, "RESUME").paused and update(stepped, 1, "RESUME").notice == 11
}
expect run(1, ["[Pause]"]).notice == 17 and run(1, ["[Resume]"]).notice == 16 and run(1, ["tick", "[Start]"]).notice == 15
expect run(1, ["HELP"]).notice == 6 and run(1, ["PLAYERS 3"]).count == 3 and run(1, ["TICK"]).ticks == 1 and run(1, ["UP"]) == run(1, ["w"])

# The Buttons row is state-aware and verbatim: no dead buttons.
expect Str.contains(view(run(1, ["tick"])), "Buttons: [Up] [Left] [Down] [Right] [Tick] [Pause] [Help] [Reset]") and !Str.contains(view(run(1, ["tick"])), "[3P]")
expect Str.contains(view(run(1, ["[Start]", "[Pause]"])), "Buttons: [Up] [Left] [Down] [Right] [Resume] [Tick] [Help] [Reset]")
expect {
    lost = run(1, List.concat(["[Up]", "[Start]"], List.repeat("[Tick]", 15)))
    lost.ticks == 11 and winner(lost) == "B" and score(lost) == 100 and grade(lost) == "F" and Str.contains(view(lost), "Buttons: [Rematch] [Reset] [Help]") and !Str.contains(view(lost), "[Up]") and Str.contains(view(update(lost, 1, "[Help]")), "GRADE F")
}
expect {
    bailed = run(1, List.concat(["players 4", "w"], List.repeat("tick", 11)))
    !a_alive(bailed) and !over(bailed) and Str.contains(view(bailed), "Buttons: [Rematch] [Pause] [Tick] [Reset] [Help]") and score(update(bailed, 0, tick_ev)) == score(bailed)
}

# Button-only win to completion: A buttons steer, [Start]/[Tick] step,
# CPU B is outlasted. Then [Rematch] escalates.
expect {
    won = run(1, ["[Up]", "[Start]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Up]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Down]", "[Tick]", "[Left]", "[Tick]", "[Down]", "[Tick]", "[Down]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]", "[Right]", "[Tick]"])
    next = update(won, 1, "[Rematch]")
    won.ticks == 21 and winner(won) == "A" and score(won) == 860 and grade(won) == "A" and Str.contains(records(won), "\"grade\":\"A\"") and next.round == 2 and next.count == 3 and next.ticks == 0 and !next.paused
}

# Queued turns and human/cpu status are visible; joining says so.
expect run(1, ["i"]).notice == 12 and Str.contains(view(run(1, ["i"])), "B<^(human)") and Str.contains(view(run(1, ["[Up]"])), "A>^(human) B<(cpu)")
expect {
    near = run(1, List.concat(["[Up]"], List.concat(List.repeat("tick", 9), ["x"])))
    Str.contains(view(near), "Unknown input") and Str.contains(view(near), "DANGER A: solid ahead, crash in 2 tick(s)")
}

# Changing riders keeps queued turns, but cannot keep an escalated
# round with a different rider count; re-picking the same count can.
expect {
    queued = run(1, ["[Up]", "[3P]"])
    match List.first(queued.riders) {
        Ok(a) => queued.count == 3 and a.want == "u"
        Err(_) => Bool.False
    }
}
expect {
    escalated = run(1, List.concat(["i"], List.concat(List.repeat("tick", 20), ["rematch"])))
    downgraded = update(escalated, 1, "[2P]")
    kept = update(escalated, 1, "[3P]")
    downgraded.count == 2 and downgraded.round == 1 and downgraded.notice == 18 and kept.count == 3 and kept.round == 2
}
expect {
    reset = run(1, ["[Start]", "[Pause]", "[Reset]"])
    reset.ticks == 0 and !reset.paused and reset.notice == 19 and reset.count == 2 and reset.round == 1 and restore(snapshot(reset)) == reset
}

## A CPU probe: B heading left with the given trail marks on the grid.
cpu_probe : U64, U64, List(U64) -> Model
cpu_probe = |seed, round, grid| { ..init(seed), round: round, grid: grid }

b_want : Model -> Str
b_want = |model| match List.get(model.riders, 1) {
    Ok(b) => b.want
    Err(_) => ""
}

# The seed breaks a CPU dodge tie (down on odd, up on even), later
# rounds react earlier, and the clock keeps speeding past 50ms.
expect b_want(cpu_steer(cpu_probe(1, 1, mark(mark(empty_grid, 433, 1), 34, 1)))) == "d" and b_want(cpu_steer(cpu_probe(2, 1, mark(mark(empty_grid, 433, 1), 34, 1)))) == "u"
expect b_want(cpu_steer(cpu_probe(1, 1, mark(empty_grid, 432, 1)))) == "l" and b_want(cpu_steer(cpu_probe(1, 2, mark(empty_grid, 432, 1)))) == "u"
expect Str.contains(wants({ ..run(1, ["tick"]), count: 4, round: 5 }), "time.tick:45")

## Replace one byte of a snapshot, for forgery tests.
poke : Str, U64, Str -> Str
poke = |text, index, ch| {
    replacement = match List.first(Str.to_utf8(ch)) {
        Ok(b) => b
        Err(_) => 48
    }
    RocText.text_of(List.map_with_index(Str.to_utf8(text), |b, i| if i == index { replacement } else { b }))
}

# Forged snapshots a race could not leave restore a new game: banked
# ticks, a CPU-driven A, a queued reversal, an off-ladder round, paused
# before the start, an unknown notice, a non-digit human flag, and a
# seed that does not fit a U64.
expect restore(poke(snapshot(init(1)), 10, "1")) == init(0)
expect restore(poke(snapshot(init(1)), 859, "0")) == init(0)
expect restore(poke(snapshot(init(1)), 16, "l")) == init(0)
expect restore(poke(snapshot(init(1)), 864, "3")) == init(0)
expect restore(poke(snapshot(init(1)), 867, "1")) == init(0)
expect restore(poke(poke(snapshot(init(1)), 865, "9"), 866, "9")) == init(0)
expect restore(poke(snapshot(init(1)), 860, "2")) == init(0)
expect restore(List.fold(List.map_with_index(List.repeat("", 20), |_z, i| 839 + i), snapshot(init(1)), |acc, i| poke(acc, i, "9"))) == init(0)
expect {
    lost = run(1, List.concat(["w"], List.repeat("tick", 20)))
    restore(poke(snapshot(lost), 15, "r")) == init(0) and restore(snapshot(lost)) == lost
}
# Paused mid-race snapshots round-trip; the 866-byte form still
# restores to the same state (its snapshot gains the additive suffix).
expect restore(snapshot(run(1, ["[Start]", "[Pause]"]))) == run(1, ["[Start]", "[Pause]"]) and restore(snapshot(run(1, ["[Up]", "[3P]"]))) == run(1, ["[Up]", "[3P]"])
expect {
    finished = run(1, List.concat(["w"], List.concat(List.repeat("tick", 10), ["[Pause]", "[Tick]"])))
    finished.ticks == 11 and winner(finished) == "B" and !finished.paused and restore(snapshot(finished)) == finished
}
# A rider who turns on their crash tick faces the crash, not where they
# came from; that snapshot still round-trips.
expect {
    crashed = run(1, ["tick", "tick", "w", "tick", "a", "tick", "a", "tick", "s", "tick"])
    winner(crashed) == "B" and restore(snapshot(crashed)) == crashed
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick in wants without crashing,
# and selectable difficulty scales tick speed, score, and emitted Cohort fields.
expect {
    started = update(init(1), 1, "start")
    refused = update(started, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(update(init(1), 1, "difficulty easy"), 1, "start")
    m_norm = started
    m_hard = update(update(init(1), 1, "difficulty hard"), 1, "start")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and wants(refused) == "{}"
        and view(refused) != ""
        and interval(m_easy) == "120"
        and interval(m_norm) == "100"
        and interval(m_hard) == "80"
        and score(m_hard) > score(m_norm)
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
