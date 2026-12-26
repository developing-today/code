## Echo Spire — precision hazard course & Simultaneous Multi-Replay Overlay showcase.
## Pure, deterministic Roc game with 12 handcrafted rooms (`17x9`), instant respawn,
## automatic frame & death recording into `id-replay-overlay`, in-game ghost playback
## controls, canonical ID-graph JSON export, and exact snapshot/restore round-tripping.
import replay.Overlay
import lib.RocText

SawDef : {
    x0 : I64,
    y0 : I64,
    dx : I64,
    dy : I64,
    span : I64,
    period : U64,
    phase : U64,
}

LaserDef : {
    x : I64,
    y1 : I64,
    y2 : I64,
    period : U64,
    on_len : U64,
    phase : U64,
}

RoomDef : {
    id : U64,
    name : Str,
    par : U64,
    rows : List(Str),
    saws : List(SawDef),
    lasers : List(LaserDef),
}

Coord : { x : I64, y : I64 }

Model : {
    seed : U64,
    room_id : U64,
    px : I64,
    py : I64,
    facing_dx : I64,
    facing_dy : I64,
    dashes : U64,
    collected : List(Coord),
    attempt_tick : U64,
    current_frames : List(Overlay.Frame),
    room_timelines : List(Overlay.Timeline),
    best_ticks : List(U64),
    cleared_rooms : List(U64),
    attempts : U64,
    deaths : U64,
    run : U64,
    aborts : U64,
    hints_used : U64,
    debt : U64,
    restarts : U64,
    phase : Str,
    notice : Str,
    overlay_mode : Bool,
    overlay_ctrl : Overlay.Control,
    overlay_filter : Overlay.Filter,
    history : List(Str),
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init,
        update: |m, line| update(m, 1, line),
        view,
    }
}

room_width : U64
room_width = 17

room_height : U64
room_height = 9

total_rooms : U64
total_rooms = 12

max_ghost_cap : U64
max_ghost_cap = 64

# Arcade-quarter stakes: a run ends (phase "lost") at this many deaths,
# hints are capped for the lifetime of the save (debt survives wipe/rematch), and one attempt may last at most this many ticks
# (waiting/bumping forever to farm a hazard phase times out as a death).
max_deaths : U64
max_deaths = 30

max_hints : U64
max_hints = 24

attempt_tick_cap : U64
attempt_tick_cap = 99

# ---------------------------------------------------------------------------
# 12 Handcrafted Deterministic Precision Hazard Rooms (17x9)
# Static legend: '#' wall, '.' air, '@' start, 'E' exit, '^' spike,
#                'B' bounce pad, '*' dash crystal.
# Dynamic saws ('S') and timed lasers ('|' active, ':' safe) overlay at tick t.
# ---------------------------------------------------------------------------

rooms : List(RoomDef)
rooms = [
    {
        id: 1,
        name: "First Spark",
        par: 20,
        rows: [
            "#################",
            "#...............#",
            "#...............#",
            "#...............#",
            "#.......*.......#",
            "#...#...#...#...#",
            "#...#.......#...#",
            "#@..^...^...^..E#",
            "#################",
        ],
        saws: [],
        lasers: [],
    },
    {
        id: 2,
        name: "Twin Spikes",
        par: 22,
        rows: [
            "#################",
            "#.......^......E#",
            "#..###.....###..#",
            "#..#....*....#..#",
            "#..#..#####..#..#",
            "#..#..^...^..#..#",
            "#.....#...#.....#",
            "#@.^..#...#..^..#",
            "#################",
        ],
        saws: [],
        lasers: [],
    },
    {
        id: 3,
        name: "Saw Mill",
        par: 20,
        rows: [
            "#################",
            "#...............#",
            "#..###..*..###..#",
            "#...............#",
            "#@.....###.....E#",
            "#...............#",
            "#..###..^..###..#",
            "#...............#",
            "#################",
        ],
        saws: [
            { x0: 5, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 0 },
            { x0: 11, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 6 },
        ],
        lasers: [],
    },
    {
        id: 4,
        name: "Spring Vault",
        par: 17,
        rows: [
            "#################",
            "#...............#",
            "#.......*......E#",
            "#...###...###...#",
            "#...^.......^...#",
            "#...#..###..#...#",
            "#...#.......#...#",
            "#@B.^^^^^^^^^.B.#",
            "#################",
        ],
        saws: [],
        lasers: [],
    },
    {
        id: 5,
        name: "Pulse Gates",
        par: 18,
        rows: [
            "#################",
            "#...............#",
            "#.#...#...#...#.#",
            "#...............#",
            "#@....^...^....E#",
            "#...............#",
            "#.#...#...#...#.#",
            "#...............#",
            "#################",
        ],
        saws: [],
        lasers: [
            { x: 4, y1: 1, y2: 7, period: 4, on_len: 2, phase: 0 },
            { x: 8, y1: 1, y2: 7, period: 4, on_len: 2, phase: 2 },
            { x: 12, y1: 1, y2: 7, period: 4, on_len: 2, phase: 1 },
        ],
    },
    {
        id: 6,
        name: "Crystal Dash",
        par: 16,
        rows: [
            "#################",
            "#...............#",
            "#..###.....###..#",
            "#..#....^....#..#",
            "#@..*...*...*..E#",
            "#..#....^....#..#",
            "#..###.....###..#",
            "#...............#",
            "#################",
        ],
        saws: [
            { x0: 6, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 1 },
            { x0: 10, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 5 },
        ],
        lasers: [
            { x: 8, y1: 1, y2: 7, period: 5, on_len: 2, phase: 0 },
        ],
    },
    {
        id: 7,
        name: "Pendulum Hall",
        par: 22,
        rows: [
            "#################",
            "#..^...^...^...E#",
            "#...............#",
            "#..#...#...#...##",
            "#...............#",
            "#..#...#...#....#",
            "#...............#",
            "#@.^...^...^....#",
            "#################",
        ],
        saws: [
            { x0: 1, y0: 2, dx: 1, dy: 0, span: 13, period: 1, phase: 0 },
            { x0: 1, y0: 4, dx: 1, dy: 0, span: 13, period: 1, phase: 13 },
            { x0: 1, y0: 6, dx: 1, dy: 0, span: 13, period: 1, phase: 6 },
            { x0: 5, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 3 },
            { x0: 9, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 9 },
        ],
        lasers: [],
    },
    {
        id: 8,
        name: "Ricochet Shaft",
        par: 22,
        rows: [
            "#################",
            "#......###.....E#",
            "#..###..*..###..#",
            "#..#.........#..#",
            "#..#..#...#..#..#",
            "#..#..^...^..#..#",
            "#.....#...#.....#",
            "#@B.^.B...B.^...#",
            "#################",
        ],
        saws: [],
        lasers: [
            { x: 5, y1: 1, y2: 6, period: 5, on_len: 2, phase: 0 },
            { x: 11, y1: 1, y2: 6, period: 5, on_len: 2, phase: 2 },
        ],
    },
    {
        id: 9,
        name: "Laser Lattice",
        par: 20,
        rows: [
            "#################",
            "#...^..^..^..^..#",
            "#.#..#..#..#..#.#",
            "#...*...*...*...#",
            "#@.............E#",
            "#...^..^..^..^..#",
            "#.#..#..#..#..#.#",
            "#...............#",
            "#################",
        ],
        saws: [],
        lasers: [
            { x: 3, y1: 2, y2: 6, period: 4, on_len: 2, phase: 0 },
            { x: 6, y1: 2, y2: 6, period: 5, on_len: 2, phase: 1 },
            { x: 9, y1: 2, y2: 6, period: 4, on_len: 2, phase: 2 },
            { x: 12, y1: 2, y2: 6, period: 5, on_len: 2, phase: 3 },
        ],
    },
    {
        id: 10,
        name: "Saw Canyon",
        par: 22,
        rows: [
            "#################",
            "#...............#",
            "#..###.###.###..#",
            "#...............#",
            "#@..^...*...^..E#",
            "#...............#",
            "#..###.###.###..#",
            "#.B...........B.#",
            "#################",
        ],
        saws: [
            { x0: 6, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 0 },
            { x0: 10, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 6 },
            { x0: 1, y0: 3, dx: 1, dy: 0, span: 14, period: 1, phase: 4 },
            { x0: 1, y0: 5, dx: 1, dy: 0, span: 14, period: 1, phase: 12 },
        ],
        lasers: [],
    },
    {
        id: 11,
        name: "Spire Ascent",
        par: 26,
        rows: [
            "#################",
            "#..^...^...^...E#",
            "#..#...........##",
            "#....###.###.#..#",
            "#..*...^...*....#",
            "#..###.#.#.###..#",
            "#......#.#......#",
            "#@B.^.B...B.^.B.#",
            "#################",
        ],
        saws: [
            { x0: 4, y0: 2, dx: 1, dy: 0, span: 10, period: 1, phase: 0 },
        ],
        lasers: [
            { x: 8, y1: 1, y2: 4, period: 4, on_len: 2, phase: 1 },
        ],
    },
    {
        id: 12,
        name: "Apex Echo",
        par: 14,
        rows: [
            "#################",
            "#....#..E..#....#",
            "#..#.#^...^#.#..#",
            "#..*...#.#...*..#",
            "#..#..*...*..#..#",
            "#..#..^...^..#..#",
            "#..#...#.#...#..#",
            "#@B.^...B...^.B.#",
            "#################",
        ],
        saws: [
            { x0: 4, y0: 3, dx: 1, dy: 0, span: 8, period: 1, phase: 0 },
            { x0: 4, y0: 4, dx: 1, dy: 0, span: 8, period: 1, phase: 8 },
        ],
        lasers: [
            { x: 4, y1: 2, y2: 6, period: 5, on_len: 2, phase: 2 },
            # on_len 1 (was 2): with 2 the exit shaft had only 2 safe ticks for a
            # >=3-tick traverse, making Room 12 (and the game) unwinnable.
            { x: 8, y1: 2, y2: 6, period: 4, on_len: 1, phase: 0 },
            { x: 12, y1: 2, y2: 6, period: 5, on_len: 2, phase: 4 },
        ],
    },
]

fallback_room : RoomDef
fallback_room = {
    id: 1,
    name: "First Spark",
    par: 20,
    rows: [
        "#################",
        "#@.............E#",
        "#################",
        "#################",
        "#################",
        "#################",
        "#################",
        "#################",
        "#################",
    ],
    saws: [],
    lasers: [],
}

get_room : U64 -> RoomDef
get_room = |room_id| {
    idx = if room_id >= 1 and room_id <= total_rooms { room_id - 1 } else { 0 }
    match List.get(rooms, idx) {
        Ok(r) => r
        Err(_) => fallback_room
    }
}

room_byte : RoomDef, I64, I64 -> U8
room_byte = |room, x, y| {
    if x < 0 or y < 0 or I64.to_u64_wrap(x) >= room_width or I64.to_u64_wrap(y) >= room_height {
        35 # '#'
    } else {
        match List.get(room.rows, I64.to_u64_wrap(y)) {
            Ok(row_str) =>
                match List.get(Str.to_utf8(row_str), I64.to_u64_wrap(x)) {
                    Ok(b) => b
                    Err(_) => 35
                }
            Err(_) => 35
        }
    }
}

find_marker : RoomDef, U8 -> Coord
find_marker = |room, target|
    find_marker_row(room, target, 0)

find_marker_row : RoomDef, U8, I64 -> Coord
find_marker_row = |room, target, y| {
    if y >= 9 {
        { x: 1, y: 1 }
    } else {
        match find_marker_col(room, target, 0, y) {
            Ok(c) => c
            Err(_) => find_marker_row(room, target, y + 1)
        }
    }
}

find_marker_col : RoomDef, U8, I64, I64 -> [Ok(Coord), Err({})]
find_marker_col = |room, target, x, y| {
    if x >= 17 {
        Err({})
    } else if room_byte(room, x, y) == target {
        Ok({ x, y })
    } else {
        find_marker_col(room, target, x + 1, y)
    }
}

count_marker : RoomDef, U8 -> U64
count_marker = |room, target|
    List.fold(room.rows, 0, |acc, row_str|
        acc + List.len(List.keep_if(Str.to_utf8(row_str), |b| b == target))
    )

# ---------------------------------------------------------------------------
# Dynamic Hazard Evaluation (100% Integer, Pure, Deterministic)
# ---------------------------------------------------------------------------

saw_pos_at : SawDef, U64 -> Coord
saw_pos_at = |saw, tick| {
    if saw.span <= 0 {
        { x: saw.x0, y: saw.y0 }
    } else {
        span_u = I64.to_u64_wrap(saw.span)
        period = if saw.period == 0 { 1 } else { saw.period }
        cycle = span_u * 2
        step = ((tick + saw.phase) / period) % cycle
        offset = if step <= span_u { step } else { cycle - step }
        off_i = U64.to_i64_wrap(offset)
        {
            x: saw.x0 + saw.dx * off_i,
            y: saw.y0 + saw.dy * off_i,
        }
    }
}

has_saw_at : RoomDef, U64, I64, I64 -> Bool
has_saw_at = |room, tick, x, y|
    List.any(room.saws, |saw| {
        pos = saw_pos_at(saw, tick)
        pos.x == x and pos.y == y
    })

laser_covers : LaserDef, I64, I64 -> Bool
laser_covers = |laser, x, y|
    laser.x == x and y >= laser.y1 and y <= laser.y2

laser_active_at : LaserDef, U64 -> Bool
laser_active_at = |laser, tick| {
    period = if laser.period == 0 { 1 } else { laser.period }
    ((tick + laser.phase) % period) < laser.on_len
}

has_active_laser_at : RoomDef, U64, I64, I64 -> Bool
has_active_laser_at = |room, tick, x, y|
    List.any(room.lasers, |laser| laser_covers(laser, x, y) and laser_active_at(laser, tick))

has_inactive_laser_at : RoomDef, U64, I64, I64 -> Bool
has_inactive_laser_at = |room, tick, x, y|
    List.any(room.lasers, |laser| laser_covers(laser, x, y) and !laser_active_at(laser, tick))

has_coord : List(Coord), I64, I64 -> Bool
has_coord = |coords, x, y|
    List.any(coords, |c| c.x == x and c.y == y)

# ---------------------------------------------------------------------------
# Initialization & Timeline Helpers
# ---------------------------------------------------------------------------

empty_timelines : List(Overlay.Timeline)
empty_timelines =
    List.repeat(Overlay.empty_with_cap(max_ghost_cap), total_rooms)

room_timeline : Model, U64 -> Overlay.Timeline
room_timeline = |m, room_id| {
    idx = if room_id >= 1 and room_id <= total_rooms { room_id - 1 } else { 0 }
    match List.get(m.room_timelines, idx) {
        Ok(tl) => tl
        Err(_) => Overlay.empty_with_cap(max_ghost_cap)
    }
}

set_room_timeline : List(Overlay.Timeline), U64, Overlay.Timeline -> List(Overlay.Timeline)
set_room_timeline = |timelines, room_id, tl| {
    idx = if room_id >= 1 and room_id <= total_rooms { room_id - 1 } else { 0 }
    match List.set(timelines, idx, tl) {
        Ok(next) => next
        Err(_) => timelines
    }
}

active_timeline : Model -> Overlay.Timeline
active_timeline = |m| room_timeline(m, m.room_id)

best_for_room : Model, U64 -> U64
best_for_room = |m, room_id| {
    idx = if room_id >= 1 and room_id <= total_rooms { room_id - 1 } else { 0 }
    match List.get(m.best_ticks, idx) {
        Ok(v) => v
        Err(_) => 0
    }
}

set_best_for_room : List(U64), U64, U64 -> List(U64)
set_best_for_room = |bests, room_id, ticks| {
    idx = if room_id >= 1 and room_id <= total_rooms { room_id - 1 } else { 0 }
    prev = match List.get(bests, idx) {
        Ok(v) => v
        Err(_) => 0
    }
    if prev == 0 or ticks < prev {
        match List.set(bests, idx, ticks) {
            Ok(next) => next
            Err(_) => bests
        }
    } else {
        bests
    }
}

insert_unique_sorted : List(U64), U64 -> List(U64)
insert_unique_sorted = |items, val| {
    if List.any(items, |x| x == val) {
        items
    } else {
        smaller = List.keep_if(items, |x| x < val)
        larger = List.keep_if(items, |x| x > val)
        List.concat(List.append(smaller, val), larger)
    }
}

filter_name : Overlay.Filter -> Str
filter_name = |filter| match filter {
    All => "all"
    LastN(_) => "last25"
    WinnersOnly => "winners"
    FailuresOnly => "failures"
    ByPlayer(p) => p
}

parse_filter : Str -> [Ok(Overlay.Filter), Err({})]
parse_filter = |name|
    if name == "all" { Ok(All) }
    else if name == "last25" { Ok(LastN(25)) }
    else if name == "winners" { Ok(WinnersOnly) }
    else if name == "failures" { Ok(FailuresOnly) }
    else { Err({}) }

init : U64 -> Model
init = |seed| {
    room = get_room(1)
    start = find_marker(room, 64) # '@'
    {
        seed,
        room_id: 1,
        px: start.x,
        py: start.y,
        facing_dx: 1,
        facing_dy: 0,
        dashes: 1,
        collected: [],
        attempt_tick: 0,
        current_frames: [{ tick: 0, x: start.x, y: start.y, state: "start" }],
        room_timelines: empty_timelines,
        best_ticks: List.repeat(0, total_rooms),
        cleared_rooms: [],
        attempts: 0,
        deaths: 0,
        run: 1,
        aborts: 0,
        hints_used: 0,
        debt: 0,
        restarts: 0,
        phase: "in_progress",
        notice: "Room 1: First Spark. Reach E in every room - clear all 12 to win. You have 30 lives; type help for commands.",
        overlay_mode: Bool.False,
        overlay_ctrl: Overlay.control_init,
        overlay_filter: All,
        history: [],
    }
}

lives_left : Model -> U64
lives_left = |m| if m.deaths >= max_deaths { 0 } else { max_deaths - m.deaths }

# Deaths cost more on each rematch run (Run 1: 10, Run 2: 20, ...).
death_penalty : Model -> U64
death_penalty = |m| 10 * (if m.run == 0 { 1 } else if m.run > 100 { 100 } else { m.run })

# Lifetime debt: hint/abort/restart charges accumulate in `debt`, survive
# wipe/rematch/retry-after-loss and snapshot/restore (ES3), block grade S,
# and are subtracted from every run's score. Hint and restart charges
# escalate with lifetime use, so farming assists gets dearer, never free.
hint_cost : Model -> U64
hint_cost = |m| 5 + m.hints_used

restart_charge : Model -> U64
restart_charge = |m| 5 + m.restarts

carry_debt : Model, Model -> Model
carry_debt = |fresh, old|
    { ..fresh, debt: old.debt, hints_used: old.hints_used, aborts: old.aborts, restarts: old.restarts }

unlocked_room : Model -> U64
unlocked_room = |m|
    List.fold(m.cleared_rooms, 1, |acc, rid| if rid + 1 > acc { rid + 1 } else { acc })

next_seed : U64 -> U64
next_seed = |seed| if seed == 18446744073709551615 { 0 } else { seed + 1 }

respawn_in_room : Model, U64, Str -> Model
respawn_in_room = |m, room_id, notice| {
    room = get_room(room_id)
    start = find_marker(room, 64)
    {
        ..m,
        room_id,
        px: start.x,
        py: start.y,
        facing_dx: 1,
        facing_dy: 0,
        dashes: 1,
        collected: [],
        attempt_tick: 0,
        current_frames: [{ tick: 0, x: start.x, y: start.y, state: "start" }],
        phase: "in_progress",
        notice,
    }
}

commit_attempt : Model, List(Overlay.Frame), Overlay.Outcome -> Model
commit_attempt = |m, frames, outcome| {
    tl = room_timeline(m, m.room_id)
    seq = m.attempts + 1
    attempt_id = "r${U64.to_str(m.room_id)}-a${U64.to_str(seq)}"
    label = "R${U64.to_str(m.room_id)} #${U64.to_str(seq)}"
    attempt : Overlay.Attempt
    attempt = {
        attempt_id,
        player_id: "local",
        label,
        seed: m.seed,
        frames,
        outcome,
    }
    updated_tl = Overlay.add_attempt(tl, attempt)
    {
        ..m,
        room_timelines: set_room_timeline(m.room_timelines, m.room_id, updated_tl),
        attempts: seq,
    }
}

record_history : Model, Str -> Model
record_history = |m, token|
    { ..m, history: List.append(m.history, token) }

# ---------------------------------------------------------------------------
# Movement, Dash, Bounce, Crystal, Hazard & Outcome Resolution
# ---------------------------------------------------------------------------

StepOutcome : [
    Alive({ x : I64, y : I64, dashes : U64, collected : List(Coord), state : Str, notice : Str }),
    Dead({ x : I64, y : I64, cause : Str }),
    ReachedExit({ x : I64, y : I64 }),
]

hazard_at : RoomDef, U64, I64, I64 -> [Ok(Str), Err({})]
hazard_at = |room, tick, x, y| {
    tile = room_byte(room, x, y)
    if tile == 94 { # '^'
        Ok("spike")
    } else if has_saw_at(room, tick, x, y) {
        Ok("saw")
    } else if has_active_laser_at(room, tick, x, y) {
        Ok("laser")
    } else {
        Err({})
    }
}

## Resolve entering cell `(nx, ny)` at `next_tick` (with bounce recursion capped).
resolve_cell : RoomDef, U64, I64, I64, U64, List(Coord), Str, U64 -> StepOutcome
resolve_cell = |room, next_tick, nx, ny, dashes, collected, move_state, bounces_left| {
    match hazard_at(room, next_tick, nx, ny) {
        Ok(cause) => Dead({ x: nx, y: ny, cause })
        Err(_) => {
            tile = room_byte(room, nx, ny)
            if tile == 69 { # 'E'
                ReachedExit({ x: nx, y: ny })
            } else if tile == 42 and !has_coord(collected, nx, ny) { # '*'
                Alive({
                    x: nx,
                    y: ny,
                    dashes: 1,
                    collected: List.append(collected, { x: nx, y: ny }),
                    state: "crystal",
                    notice: "Dash crystal! Charge restored.",
                })
            } else if tile == 66 and bounces_left > 0 { # 'B'
                apply_bounce(room, next_tick, nx, ny, [], collected, 2)
            } else {
                Alive({
                    x: nx,
                    y: ny,
                    dashes,
                    collected,
                    state: move_state,
                    notice: "",
                })
            }
        }
    }
}

apply_bounce : RoomDef, U64, I64, I64, List(Coord), List(Coord), U64 -> StepOutcome
apply_bounce = |room, next_tick, x, y, _unused, collected, steps_left| {
    if steps_left == 0 {
        Alive({
            x,
            y,
            dashes: 1,
            collected,
            state: "bounce",
            notice: "Bounce! Dash refreshed.",
        })
    } else {
        ny = y - 1
        if room_byte(room, x, ny) == 35 { # '#'
            Alive({
                x,
                y,
                dashes: 1,
                collected,
                state: "bounce",
                notice: "Bounce! Dash refreshed.",
            })
        } else {
            match hazard_at(room, next_tick, x, ny) {
                Ok(cause) => Dead({ x, y: ny, cause })
                Err(_) => {
                    tile = room_byte(room, x, ny)
                    if tile == 69 {
                        ReachedExit({ x, y: ny })
                    } else {
                        next_collected =
                            if tile == 42 and !has_coord(collected, x, ny) {
                                List.append(collected, { x, y: ny })
                            } else {
                                collected
                            }
                        apply_bounce(room, next_tick, x, ny, [], next_collected, steps_left - 1)
                    }
                }
            }
        }
    }
}

apply_step_outcome : Model, RoomDef, U64, StepOutcome -> Model
apply_step_outcome = |m, room, next_tick, raw_outcome| {
    # Attempt clock: still alive at the cap means the attempt times out and
    # counts as a death; reaching E on the cap tick still clears (below).
    outcome = match raw_outcome {
        Alive(st) =>
            if next_tick >= attempt_tick_cap {
                Dead({ x: st.x, y: st.y, cause: "timeout" })
            } else {
                raw_outcome
            }
        _ => raw_outcome
    }
    match outcome {
        Dead(info) => {
            frames = List.append(m.current_frames, { tick: next_tick, x: info.x, y: info.y, state: "dead" })
            fail_info : Overlay.FailureInfo
            fail_info = { tick: next_tick, x: info.x, y: info.y, cause: info.cause }
            committed = commit_attempt(m, frames, Failed(fail_info))
            deaths = m.deaths + 1
            if deaths >= max_deaths {
                {
                    ..committed,
                    deaths,
                    px: info.x,
                    py: info.y,
                    attempt_tick: next_tick,
                    current_frames: frames,
                    phase: "lost",
                    notice: "GAME OVER: died (${info.cause}) at t=${U64.to_str(next_tick)} - that was life ${U64.to_str(max_deaths)}/${U64.to_str(max_deaths)}. Cleared ${U64.to_str(List.len(m.cleared_rooms))}/12. Grade F. Type rematch/next to retry Run ${U64.to_str(m.run)} at the same death cost, retry/reset for a fresh same-seed run, or overlay to study your ghosts. Debt ${U64.to_str(m.debt)} carries over.",
                }
            } else {
                death_notice = "Died (${info.cause}) at t=${U64.to_str(next_tick)} (${I64.to_str(info.x)},${I64.to_str(info.y)}). #${U64.to_str(committed.attempts)} saved to overlay. Lives left: ${U64.to_str(max_deaths - deaths)}/${U64.to_str(max_deaths)}."
                respawn_in_room({ ..committed, deaths }, m.room_id, death_notice)
            }
        }
        ReachedExit(pos) => {
            frames = List.append(m.current_frames, { tick: next_tick, x: pos.x, y: pos.y, state: "cleared" })
            committed = commit_attempt(m, frames, Cleared)
            cleared_rooms = insert_unique_sorted(m.cleared_rooms, m.room_id)
            best_ticks = set_best_for_room(m.best_ticks, m.room_id, next_tick)
            all_done = List.len(cleared_rooms) >= total_rooms
            phase = if all_done { "won" } else { "room_cleared" }
            par_tag = if next_tick <= room.par { " [PAR!]" } else { "" }
            msg =
                if all_done {
                    "APEX CLEARED! All 12 rooms conquered! Last: R${U64.to_str(m.room_id)} in ${U64.to_str(next_tick)}t${par_tag}. Type rematch/next for Run ${U64.to_str(m.run + 1)} (deaths cost ${U64.to_str(death_penalty({ ..m, run: m.run + 1 }))}), retry to replay this room, or overlay."
                } else {
                    "Cleared Room ${U64.to_str(m.room_id)} in ${U64.to_str(next_tick)}t (par ${U64.to_str(room.par)})${par_tag}! Type next, retry, or overlay."
                }
            {
                ..committed,
                px: pos.x,
                py: pos.y,
                attempt_tick: next_tick,
                current_frames: frames,
                best_ticks,
                cleared_rooms,
                phase,
                notice: msg,
            }
        }
        Alive(st) => {
            frames = List.append(m.current_frames, { tick: next_tick, x: st.x, y: st.y, state: st.state })
            msg =
                if st.notice != "" {
                    st.notice
                } else if st.state == "bump" {
                    "Blocked by wall - the tick still passes and hazards move."
                } else {
                    "Tick ${U64.to_str(next_tick)} (${I64.to_str(st.x)},${I64.to_str(st.y)})"
                }
            {
                ..m,
                px: st.x,
                py: st.y,
                dashes: st.dashes,
                collected: st.collected,
                attempt_tick: next_tick,
                current_frames: frames,
                notice: msg,
            }
        }
    }
}

# Moving after a clear starts a replay attempt in the same room (progress,
# bests and ghosts kept) - say so instead of silently respawning.
prefix_replay_notice : Model, Model -> Model
prefix_replay_notice = |before, after|
    if (before.phase == "room_cleared" or before.phase == "won") and after.phase == "in_progress" {
        { ..after, notice: "Replay attempt in Room ${U64.to_str(after.room_id)} (progress kept). ${after.notice}" }
    } else {
        after
    }

step_move : Model, I64, I64, Str, Str -> Model
step_move = |m, dx, dy, state_label, token| {
    base = if m.phase != "in_progress" {
        respawn_in_room(m, m.room_id, "")
    } else {
        m
    }
    room = get_room(base.room_id)
    next_tick = base.attempt_tick + 1
    facing_dx = if dx == 0 and dy == 0 { base.facing_dx } else { dx }
    facing_dy = if dx == 0 and dy == 0 { base.facing_dy } else { dy }
    tx = base.px + dx
    ty = base.py + dy
    moved =
        if dx == 0 and dy == 0 {
            resolve_cell(room, next_tick, base.px, base.py, base.dashes, base.collected, "wait", 0)
        } else if room_byte(room, tx, ty) == 35 { # '#'
            resolve_cell(room, next_tick, base.px, base.py, base.dashes, base.collected, "bump", 0)
        } else {
            resolve_cell(room, next_tick, tx, ty, base.dashes, base.collected, state_label, 1)
        }
    updated = apply_step_outcome({ ..base, facing_dx, facing_dy, overlay_mode: Bool.False }, room, next_tick, moved)
    record_history(prefix_replay_notice(m, updated), token)
}

dash_step_loop : RoomDef, U64, I64, I64, I64, I64, List(Coord), U64 -> StepOutcome
dash_step_loop = |room, next_tick, x, y, dx, dy, collected, remaining| {
    if remaining == 0 {
        Alive({ x, y, dashes: 0, collected, state: "dash", notice: "Dashed!" })
    } else {
        nx = x + dx
        ny = y + dy
        if room_byte(room, nx, ny) == 35 {
            match hazard_at(room, next_tick, x, y) {
                Ok(cause) => Dead({ x, y, cause })
                Err(_) => Alive({ x, y, dashes: 0, collected, state: "dash", notice: "Dash stopped at wall." })
            }
        } else {
            match hazard_at(room, next_tick, nx, ny) {
                Ok(cause) => Dead({ x: nx, y: ny, cause })
                Err(_) => {
                    tile = room_byte(room, nx, ny)
                    if tile == 69 {
                        ReachedExit({ x: nx, y: ny })
                    } else if tile == 66 { # 'B'
                        apply_bounce(room, next_tick, nx, ny, [], collected, 2)
                    } else if tile == 42 and !has_coord(collected, nx, ny) { # '*'
                        next_col = List.append(collected, { x: nx, y: ny })
                        if remaining == 1 {
                            Alive({ x: nx, y: ny, dashes: 1, collected: next_col, state: "crystal", notice: "Dash crystal! Charge restored." })
                        } else {
                            dash_step_loop(room, next_tick, nx, ny, dx, dy, next_col, remaining - 1)
                        }
                    } else {
                        dash_step_loop(room, next_tick, nx, ny, dx, dy, collected, remaining - 1)
                    }
                }
            }
        }
    }
}

step_dash : Model -> Model
step_dash = |m| {
    base = if m.phase != "in_progress" {
        respawn_in_room(m, m.room_id, "")
    } else {
        m
    }
    if base.dashes == 0 {
        # Recorded like any other command: it still closes the overlay, and a
        # replay that missed it would open the overlay where play closed it.
        record_history({ ..base, overlay_mode: Bool.False, notice: "ERROR: No dash charge! Touch * or B to recharge." }, "dash")
    } else {
        room = get_room(base.room_id)
        next_tick = base.attempt_tick + 1
        outcome = dash_step_loop(room, next_tick, base.px, base.py, base.facing_dx, base.facing_dy, base.collected, 2)
        updated = apply_step_outcome({ ..base, overlay_mode: Bool.False }, room, next_tick, outcome)
        record_history(prefix_replay_notice(m, updated), "dash")
    }
}

# retry/reset/restart all land here (recorded canonically as "retry" so old
# tapes replay identically). Abandoning a live attempt is an abort: it is
# recorded as a failed ghost and costs 5 score, so retrying a tick before a
# hazard cannot farm a flawless grade. Cleared rooms, bests, ghosts, score
# setup and the seed are always preserved - only `wipe confirm` erases a run.
cmd_retry : Model, Str -> Model
cmd_retry = |m, verb| {
    if m.phase == "lost" {
        fresh = carry_debt({ ..init(m.seed), run: m.run }, m)
        {
            ..fresh,
            restarts: m.restarts + 1,
            debt: m.debt + restart_charge(m),
            notice: "Fresh Run ${U64.to_str(m.run)} on the same seed: 30 lives, Room 1. Restart #${U64.to_str(m.restarts + 1)} charged ${U64.to_str(restart_charge(m))} debt (total ${U64.to_str(m.debt + restart_charge(m))}); hints/aborts/debt carry over, they are never wiped.",
        }
    } else {
        aborted = m.phase == "in_progress" and m.attempt_tick > 0
        committed =
            if aborted {
                frames = List.append(m.current_frames, { tick: m.attempt_tick, x: m.px, y: m.py, state: "retry" })
                aborted_model = commit_attempt(m, frames, Failed({ tick: m.attempt_tick, x: m.px, y: m.py, cause: "retry" }))
                { ..aborted_model, aborts: m.aborts + 1, debt: m.debt + 5 }
            } else {
                m
            }
        room = get_room(m.room_id)
        abort_note = if aborted { " Attempt aborted (-5 score, ghost saved)." } else { "" }
        charged = { ..committed, restarts: m.restarts + 1, debt: committed.debt + restart_charge(m) }
        next = respawn_in_room(
            { ..charged, overlay_mode: Bool.False },
            m.room_id,
            "${verb} Room ${U64.to_str(m.room_id)}: ${room.name}.${abort_note} Restart #${U64.to_str(m.restarts + 1)} charged ${U64.to_str(restart_charge(m))} debt (total ${U64.to_str(charged.debt)}). Cleared rooms, bests and ghosts kept.",
        )
        record_history(next, "retry")
    }
}

# rematch/again (and next after won/lost): next run, seed advances and the
# death penalty escalates. Rejected with an explanation mid-run.
cmd_rematch : Model -> Model
cmd_rematch = |m| {
    if m.phase == "won" {
        run = m.run + 1
        fresh = carry_debt({ ..init(next_seed(m.seed)), run }, m)
        { ..fresh, notice: "Run ${U64.to_str(run)}: same 12 rooms, 30 lives, but deaths now cost ${U64.to_str(death_penalty({ ..m, run }))} score. Debt ${U64.to_str(m.debt)} carries over. Clear all 12 to win again." }
    } else if m.phase == "lost" {
        # Loss eases: same run number and death cost (no escalation), but the
        # retry is counted/charged and lifetime debt/hints/aborts carry.
        fresh = carry_debt({ ..init(next_seed(m.seed)), run: m.run }, m)
        {
            ..fresh,
            restarts: m.restarts + 1,
            debt: m.debt + restart_charge(m),
            notice: "Run ${U64.to_str(m.run)} retried at the same death cost ${U64.to_str(death_penalty(m))}: 30 lives, Room 1. Restart #${U64.to_str(m.restarts + 1)} charged ${U64.to_str(restart_charge(m))} debt (total ${U64.to_str(m.debt + restart_charge(m))}).",
        }
    } else {
        { ..m, notice: "ERROR: Rematch starts the next run only after you win (clear all 12) or lose (30 deaths). Mid-run, retry/reset restarts this room and wipe confirm erases the run. Nothing changed." }
    }
}

# wipe is the only full erase, and it needs an explicit confirm; the seed
# (the setup) is preserved.
cmd_wipe : Model, Str -> Model
cmd_wipe = |m, arg| {
    if arg == "confirm" {
        fresh = carry_debt(init(m.seed), m)
        wipe_charge = restart_charge(m) + 20
        {
            ..fresh,
            restarts: m.restarts + 1,
            debt: m.debt + wipe_charge,
            notice: "Wiped: fresh Run 1 on the same seed - cleared rooms, bests and ghosts erased, but lifetime debt/hints/aborts survive (wipe charged ${U64.to_str(wipe_charge)}, debt total ${U64.to_str(m.debt + wipe_charge)}). Room 1: First Spark.",
        }
    } else if arg == "" {
        { ..m, notice: "ERROR: wipe needs confirm - it erases cleared rooms, bests and ghosts (seed and lifetime debt kept). Nothing erased yet - type wipe confirm to do it, or retry/reset to restart just this room." }
    } else {
        { ..m, notice: "ERROR: Usage: wipe confirm (erases the run, keeps the seed and debt). Got wipe ${arg} - nothing erased." }
    }
}

cmd_room : Model, U64 -> Model
cmd_room = |m, target_id| {
    unlocked = unlocked_room(m)
    if target_id < 1 or target_id > total_rooms {
        { ..m, notice: "ERROR: Room ${U64.to_str(target_id)} does not exist - choose a room from 1 to 12 (unlocked up to Room ${U64.to_str(unlocked)})." }
    } else if target_id > unlocked {
        { ..m, notice: "ERROR: Room ${U64.to_str(target_id)} is locked. Clear Room ${U64.to_str(unlocked)} first (cleared ${U64.to_str(List.len(m.cleared_rooms))}/12). Nothing changed." }
    } else {
        aborted = m.phase == "in_progress" and m.attempt_tick > 0
        committed =
            if aborted {
                frames = List.append(m.current_frames, { tick: m.attempt_tick, x: m.px, y: m.py, state: "abort" })
                aborted_model = commit_attempt(m, frames, Failed({ tick: m.attempt_tick, x: m.px, y: m.py, cause: "switch" }))
                { ..aborted_model, aborts: m.aborts + 1, debt: m.debt + 5 }
            } else {
                m
            }
        room = get_room(target_id)
        abort_note = if aborted { " Previous attempt aborted (-5 score, ghost saved)." } else { "" }
        same_note = if target_id == m.room_id { " (restarted the same room)" } else { "" }
        next = respawn_in_room(
            {
                ..committed,
                overlay_mode: Bool.False,
                overlay_ctrl: Overlay.seek(Overlay.pause(committed.overlay_ctrl), 0),
            },
            target_id,
            "Room ${U64.to_str(target_id)}: ${room.name} (par ${U64.to_str(room.par)})${same_note}.${abort_note}",
        )
        record_history(next, "room ${U64.to_str(target_id)}")
    }
}

cmd_next : Model -> Model
cmd_next = |m| {
    if m.room_id >= total_rooms {
        { ..m, notice: "ERROR: Already at Room 12 (Apex Echo), cleared ${U64.to_str(List.len(m.cleared_rooms))}/12 - there is no Room 13. Use room <1-12> to revisit an uncleared room or retry to replay this one." }
    } else {
        cmd_room(m, m.room_id + 1)
    }
}

# ---------------------------------------------------------------------------
# Overlay Playback Commands
# ---------------------------------------------------------------------------

filtered_timeline : Model -> Overlay.Timeline
filtered_timeline = |m|
    Overlay.filter_attempts(active_timeline(m), m.overlay_filter)

is_valid_speed : U64 -> Bool
is_valid_speed = |s|
    s == 25 or s == 50 or s == 100 or s == 200 or s == 400 or s == 800 or s == 1600

format_speed : U64 -> Str
format_speed = |s| {
    whole = s / 100
    frac = s % 100
    frac_str = if frac < 10 { "0${U64.to_str(frac)}" } else { U64.to_str(frac) }
    "${U64.to_str(whole)}.${frac_str}x"
}

cmd_overlay_toggle : Model -> Model
cmd_overlay_toggle = |m| {
    next_mode = !m.overlay_mode
    tl = filtered_timeline(m)
    count = List.len(tl.attempts)
    msg =
        if next_mode and count == 0 {
            "Overlay ON: no attempts recorded in this room yet - die, retry or clear once and your ghost appears here. Type overlay to return to live play."
        } else if next_mode {
            "Overlay ON: ${U64.to_str(count)} ghost(s), filter=${filter_name(m.overlay_filter)}, t=${U64.to_str(Overlay.playhead_tick(m.overlay_ctrl))}/${U64.to_str(Overlay.duration_ticks(tl))}. play/pause/step/scrub/filter/loop/speed drive it."
        } else {
            "Overlay OFF. Back to live play."
        }
    record_history({ ..m, overlay_mode: next_mode, notice: msg }, "overlay")
}

cmd_play : Model -> Model
cmd_play = |m| {
    ctrl = Overlay.play(m.overlay_ctrl)
    ghost_count = List.len(filtered_timeline(m).attempts)
    msg =
        if ghost_count == 0 {
            "Overlay playing at ${format_speed(ctrl.speed_x100)}, but no attempts are recorded in this room yet - finish or fail an attempt first."
        } else if m.overlay_ctrl.playing {
            "Overlay already playing at ${format_speed(ctrl.speed_x100)} (${U64.to_str(ghost_count)} ghost(s)). pause holds it; step/scrub move the playhead."
        } else {
            "Overlay playing at ${format_speed(ctrl.speed_x100)} (${U64.to_str(ghost_count)} ghost(s))."
        }
    record_history({ ..m, overlay_mode: Bool.True, overlay_ctrl: ctrl, notice: msg }, "play")
}

cmd_pause : Model -> Model
cmd_pause = |m| {
    ctrl = Overlay.pause(m.overlay_ctrl)
    msg =
        if m.overlay_ctrl.playing {
            "Overlay paused at tick ${U64.to_str(Overlay.playhead_tick(ctrl))}. play resumes."
        } else {
            "Overlay already paused at tick ${U64.to_str(Overlay.playhead_tick(ctrl))}. play resumes; step/scrub move the playhead."
        }
    record_history({ ..m, overlay_ctrl: ctrl, notice: msg }, "pause")
}

cmd_speed : Model, U64 -> Model
cmd_speed = |m, speed| {
    if !is_valid_speed(speed) {
        { ..m, notice: "ERROR: Speed ${U64.to_str(speed)} is not available - valid speeds: 25, 50, 100, 200, 400, 800, 1600 (hundredths, so 100 = 1.00x). Speed unchanged." }
    } else {
        ctrl = Overlay.set_speed_x100(m.overlay_ctrl, speed)
        record_history(
            { ..m, overlay_ctrl: ctrl, notice: "Overlay speed set to ${format_speed(ctrl.speed_x100)}." },
            "speed ${U64.to_str(speed)}",
        )
    }
}

cmd_step : Model, I64 -> Model
cmd_step = |m, delta| {
    dur = Overlay.duration_ticks(filtered_timeline(m))
    stepped = Overlay.step_ticks(m.overlay_ctrl, delta)
    clamped = Overlay.seek_clamped(stepped, dur, Overlay.playhead_tick(stepped))
    at = Overlay.playhead_tick(clamped)
    clamp_note =
        if (delta < 0 and at == 0) or (delta > 0 and at == dur) {
            " (clamped to the 0..${U64.to_str(dur)} range)"
        } else if delta == 0 {
            " (step 0 moves nothing - try step 1 or step -1)"
        } else {
            ""
        }
    record_history(
        { ..m, overlay_mode: Bool.True, overlay_ctrl: clamped, notice: "Overlay tick ${U64.to_str(at)}/${U64.to_str(dur)}${clamp_note}." },
        "step ${I64.to_str(delta)}",
    )
}

cmd_scrub : Model, U64 -> Model
cmd_scrub = |m, tick| {
    dur = Overlay.duration_ticks(filtered_timeline(m))
    ctrl = Overlay.seek_clamped(m.overlay_ctrl, dur, tick)
    clamp_note = if tick > dur { " (clamped: the timeline ends at ${U64.to_str(dur)})" } else { "" }
    record_history(
        { ..m, overlay_mode: Bool.True, overlay_ctrl: ctrl, notice: "Scrubbed overlay to tick ${U64.to_str(Overlay.playhead_tick(ctrl))}/${U64.to_str(dur)}${clamp_note}." },
        "scrub ${U64.to_str(tick)}",
    )
}

cmd_filter : Model, Str -> Model
cmd_filter = |m, name| match parse_filter(name) {
    Err(_) => { ..m, notice: if name == "" { "ERROR: Usage: filter <all|last25|winners|failures>. Filter unchanged." } else { "ERROR: Unknown filter ${name} - valid filters: all, last25, winners, failures. Filter unchanged." } }
    Ok(f) => {
        tl = Overlay.filter_attempts(active_timeline(m), f)
        dur = Overlay.duration_ticks(tl)
        ctrl = Overlay.seek_clamped(m.overlay_ctrl, dur, Overlay.playhead_tick(m.overlay_ctrl))
        record_history(
            { ..m, overlay_filter: f, overlay_ctrl: ctrl, notice: "Overlay filter: ${name} (${U64.to_str(List.len(tl.attempts))} ghost(s))." },
            "filter ${name}",
        )
    }
}

cmd_loop : Model, Str -> Model
cmd_loop = |m, mode| {
    if mode == "on" {
        record_history(
            { ..m, overlay_ctrl: Overlay.set_loop(m.overlay_ctrl, Bool.True), notice: "Overlay loop ON." },
            "loop on",
        )
    } else if mode == "off" {
        record_history(
            { ..m, overlay_ctrl: Overlay.set_loop(m.overlay_ctrl, Bool.False), notice: "Overlay loop OFF." },
            "loop off",
        )
    } else {
        { ..m, notice: if mode == "" { "ERROR: Usage: loop <on|off>. Loop unchanged." } else { "ERROR: Unknown loop mode ${mode} - usage: loop <on|off>. Loop unchanged." } }
    }
}

cmd_tick : Model -> Model
cmd_tick = |m| {
    if m.overlay_mode and m.overlay_ctrl.playing {
        dur = Overlay.duration_ticks(filtered_timeline(m))
        ctrl = Overlay.advance(m.overlay_ctrl, dur, 100)
        record_history(
            { ..m, overlay_ctrl: ctrl, notice: "Overlay tick ${U64.to_str(Overlay.playhead_tick(ctrl))}/${U64.to_str(dur)}." },
            "tick",
        )
    } else if !m.overlay_mode {
        { ..m, notice: "ERROR: tick only advances a playing overlay, and the overlay is off. Type overlay, then play." }
    } else {
        { ..m, notice: "ERROR: tick only advances a playing overlay, and it is paused at tick ${U64.to_str(Overlay.playhead_tick(m.overlay_ctrl))}. Type play, or step/scrub to move by hand." }
    }
}

# ---------------------------------------------------------------------------
# Pure Byte-Based String Helpers (Wasm32 safe — avoids Str.split_on reuse)
# ---------------------------------------------------------------------------

ascii_lower_byte : U8 -> U8
ascii_lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

trim_bytes : List(U8) -> List(U8)
trim_bytes = |bytes| {
    trimmed_left = trim_left_bytes(bytes, 0)
    trim_right_bytes(trimmed_left, List.len(trimmed_left))
}

trim_left_bytes : List(U8), U64 -> List(U8)
trim_left_bytes = |bytes, idx| {
    match List.get(bytes, idx) {
        Err(_) => []
        Ok(b) =>
            if RocText.is_space(b) {
                trim_left_bytes(bytes, idx + 1)
            } else {
                List.drop_first(bytes, idx)
            }
    }
}

trim_right_bytes : List(U8), U64 -> List(U8)
trim_right_bytes = |bytes, end| {
    if end == 0 {
        []
    } else {
        match List.get(bytes, end - 1) {
            Err(_) => []
            Ok(b) =>
                if RocText.is_space(b) {
                    trim_right_bytes(bytes, end - 1)
                } else {
                    List.take_first(bytes, end)
                }
        }
    }
}

split_bytes_on : List(U8), U8 -> List(Str)
split_bytes_on = |bytes, sep|
    split_bytes_loop(bytes, sep, 0, [], [])

split_bytes_loop : List(U8), U8, U64, List(U8), List(Str) -> List(Str)
split_bytes_loop = |bytes, sep, idx, cur, out| {
    match List.get(bytes, idx) {
        Err(_) => List.append(out, RocText.text_of(cur))
        Ok(b) =>
            if b == sep {
                split_bytes_loop(bytes, sep, idx + 1, [], List.append(out, RocText.text_of(cur)))
            } else {
                split_bytes_loop(bytes, sep, idx + 1, List.append(cur, b), out)
            }
    }
}

split_words_lower : Str -> List(Str)
split_words_lower = |raw| {
    bytes = List.map(trim_bytes(Str.to_utf8(raw)), ascii_lower_byte)
    if List.len(bytes) == 0 {
        []
    } else {
        words = List.keep_if(split_bytes_on(bytes, 32), |w| w != "")
        # Button labels work exactly as typed, brackets included: "[dash]"
        # and "[step 1]" drive the same commands as dash / step 1.
        List.map(words, |w| RocText.text_of(List.keep_if(Str.to_utf8(w), |b| b != 91 and b != 93)))
    }
}

# ---------------------------------------------------------------------------
# Command Dispatcher
# ---------------------------------------------------------------------------

# Exit gate position in a room (every room has exactly one 'E').
exit_coord : RoomDef -> Coord
exit_coord = |room| {
    found = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8], { x: 0, y: 0 }, |acc, y|
        List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], acc, |a, x|
            if room_byte(room, x, y) == 69 { { x, y } } else { a }))
    found
}

grade_label : Model -> Str
grade_label = |m| {
    cleared = List.len(m.cleared_rooms)
    # S is flawless for the save's lifetime: no deaths this run and zero
    # debt (any hint/abort/restart/wipe ever blocks it). A loss is grade F
    # however many rooms were cleared before the 30th death.
    if m.phase == "lost" { "F" }
    else if cleared == 12 and m.deaths == 0 and m.debt == 0 { "S" }
    else if cleared == 12 { "A" }
    else if cleared >= 8 { "B" }
    else if cleared >= 4 { "C" }
    else if cleared >= 1 { "D" }
    else { "-" }
}

# Hazard on a neighbouring cell next tick: name it before stepping.
danger_line : Model -> Str
danger_line = |m| {
    room = get_room(m.room_id)
    tick = m.attempt_tick + 1
    spots = [
        { x: m.px - 1, y: m.py, dir: "left" },
        { x: m.px + 1, y: m.py, dir: "right" },
        { x: m.px, y: m.py - 1, dir: "up" },
        { x: m.px, y: m.py + 1, dir: "down" },
    ]
    hits = List.keep_if(spots, |sp| match hazard_at(room, tick, sp.x, sp.y) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    })
    if List.is_empty(hits) {
        ""
    } else {
        "DANGER next tick: ${Str.join_with(List.map(hits, |sp| sp.dir), "/")}"
    }
}

hint_line : Model -> Str
hint_line = |m| {
    room = get_room(m.room_id)
    exit = exit_coord(room)
    dx = exit.x - m.px
    dy = exit.y - m.py
    horiz = if dx > 0 { "${I64.to_str(dx)} right" } else if dx < 0 { "${I64.to_str(0 - dx)} left" } else { "aligned x" }
    vert = if dy > 0 { "${I64.to_str(dy)} down" } else if dy < 0 { "${I64.to_str(0 - dy)} up" } else { "aligned y" }
    dash = if m.dashes > 0 { "dash ready" } else { "dash empty - find * or B" }
    danger = danger_line(m)
    danger_note = if danger == "" { "" } else { " ${danger}." }
    "Exit ${horiz}, ${vert}; par ${U64.to_str(room.par)}t, tick ${U64.to_str(m.attempt_tick)}/${U64.to_str(attempt_tick_cap)}; ${dash}.${danger_note} (No route is given - read the hazards.)"
}

# Hint debt escalates (5, 6, 7, ... by lifetime use), is capped at
# max_hints for the save's lifetime, survives wipe/rematch/restore, and is
# tape-recorded so a snapshot cannot refund it. It never gives a route.
cmd_hint : Model -> Model
cmd_hint = |m| {
    if m.phase == "won" or m.phase == "lost" {
        { ..m, notice: "ERROR: No hint needed - the run is over. Type rematch/next, retry/reset for a fresh same-seed run, or overlay to study your ghosts. Nothing charged." }
    } else if m.hints_used >= max_hints {
        { ..m, notice: "ERROR: Hint cap reached (${U64.to_str(max_hints)} lifetime) - no hint given and nothing charged. Wipe/rematch do not reset the cap." }
    } else {
        used = m.hints_used + 1
        cost = hint_cost(m)
        record_history(
            { ..m, hints_used: used, debt: m.debt + cost, notice: "Hint (-${U64.to_str(cost)} debt, ${U64.to_str(used)}/${U64.to_str(max_hints)} lifetime used, debt total ${U64.to_str(m.debt + cost)}): ${hint_line(m)}" },
            "hint",
        )
    }
}

help_text : Str
help_text = "Commands (case-insensitive; button labels work exactly as typed, brackets included; text box and ~ terminal drive the same commands): left/right/up/down (l/r/u/d, WASD, arrows ^<v>, north/south/east/west, jump), dash (space), wait (.) | hint (escalating debt 5,6,7..., cap ${U64.to_str(max_hints)} lifetime, survives wipe/rematch), retry/reset/restart (restart room, progress kept; counted and charged escalating debt, aborting a live attempt +5 debt), next, rematch/again (after win: harder run; after loss: same-cost retry, charged), room <1-12 unlocked>, score/status, help | overlay, play, pause, speed <25|50|100|200|400|800|1600>, step <n>, scrub <tick>, filter <all|last25|winners|failures>, loop <on|off>, tick | wipe confirm (erase run, seed and lifetime debt kept). Goal: reach E in all 12 rooms before 30 deaths (loss = grade F); one attempt lasts at most ${U64.to_str(attempt_tick_cap)} ticks."

is_zero_arg_cmd : Str -> Bool
is_zero_arg_cmd = |cmd|
    cmd == "left" or cmd == "l" or cmd == "a" or cmd == "<" or cmd == "west" or
        cmd == "right" or cmd == "r" or cmd == "d" or cmd == ">" or cmd == "east" or
        cmd == "up" or cmd == "u" or cmd == "w" or cmd == "jump" or cmd == "^" or cmd == "north" or
        cmd == "down" or cmd == "s" or cmd == "v" or cmd == "south" or
        cmd == "dash" or cmd == "space" or cmd == "wait" or cmd == "." or
        cmd == "hint" or cmd == "?" or cmd == "help" or cmd == "commands" or
        cmd == "retry" or cmd == "reset" or cmd == "restart" or
        cmd == "next" or cmd == "rematch" or cmd == "again" or
        cmd == "overlay" or cmd == "play" or cmd == "pause" or cmd == "tick" or
        cmd == "score" or cmd == "status"

is_one_arg_cmd : Str -> Bool
is_one_arg_cmd = |cmd|
    cmd == "room" or cmd == "speed" or cmd == "step" or cmd == "scrub" or
        cmd == "filter" or cmd == "loop" or cmd == "wipe"

is_move_cmd : Str -> Bool
is_move_cmd = |cmd|
    cmd == "left" or cmd == "l" or cmd == "a" or cmd == "<" or cmd == "west" or
        cmd == "right" or cmd == "r" or cmd == "d" or cmd == ">" or cmd == "east" or
        cmd == "up" or cmd == "u" or cmd == "w" or cmd == "jump" or cmd == "^" or cmd == "north" or
        cmd == "down" or cmd == "s" or cmd == "v" or cmd == "south" or
        cmd == "dash" or cmd == "space" or cmd == "wait" or cmd == "."

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    words = split_words_lower(raw)
    match List.get(words, 0) {
        Err(_) => { ..m, notice: "ERROR: No command given - nothing happened. Move with left/right/up/down (or the Buttons row), dash, wait, or type help for every command." }
        Ok(cmd) => {
            arg1 = match List.get(words, 1) {
                Ok(a) => a
                Err(_) => ""
            }
            extra_args = (is_zero_arg_cmd(cmd) and List.len(words) > 1) or (is_one_arg_cmd(cmd) and List.len(words) > 2)
            if extra_args {
                { ..m, notice: "ERROR: Too many words for '${cmd}' - nothing happened. Type help for exact forms (e.g. room 2, step -1, wipe confirm)." }
            } else if m.phase == "lost" and (is_move_cmd(cmd) or cmd == "room") {
                { ..m, notice: "ERROR: GAME OVER - '${cmd}' cannot move a finished run. Type rematch/next to retry at the same death cost, retry/reset for a fresh same-seed run, overlay to study your ghosts, or wipe confirm to erase. Nothing changed." }
            } else if cmd == "left" or cmd == "l" or cmd == "a" or cmd == "<" or cmd == "west" {
                step_move(m, -1, 0, "run", "left")
            } else if cmd == "right" or cmd == "r" or cmd == "d" or cmd == ">" or cmd == "east" {
                step_move(m, 1, 0, "run", "right")
            } else if cmd == "up" or cmd == "u" or cmd == "w" or cmd == "jump" or cmd == "^" or cmd == "north" {
                step_move(m, 0, -1, "jump", "up")
            } else if cmd == "down" or cmd == "s" or cmd == "v" or cmd == "south" {
                step_move(m, 0, 1, "fall", "down")
            } else if cmd == "dash" or cmd == "space" {
                step_dash(m)
            } else if cmd == "wait" or cmd == "." {
                step_move(m, 0, 0, "wait", "wait")
            } else if cmd == "hint" or cmd == "?" {
                cmd_hint(m)
            } else if cmd == "help" or cmd == "commands" {
                { ..m, notice: help_text }
            } else if cmd == "score" or cmd == "status" {
                { ..m, notice: "Run ${U64.to_str(m.run)}: score ${U64.to_str(score(m))}, grade ${grade_label(m)}, cleared ${U64.to_str(List.len(m.cleared_rooms))}/12, lives ${U64.to_str(lives_left(m))}/${U64.to_str(max_deaths)}, deaths ${U64.to_str(m.deaths)} (-${U64.to_str(death_penalty(m))} each), aborts ${U64.to_str(m.aborts)}, hints ${U64.to_str(m.hints_used)}/${U64.to_str(max_hints)} lifetime, restarts ${U64.to_str(m.restarts)}, debt ${U64.to_str(m.debt)} (subtracted, survives wipe/rematch). Phase: ${m.phase}." }
            } else if cmd == "wipe" {
                cmd_wipe(m, arg1)
            } else if cmd == "retry" {
                cmd_retry(m, "Retried")
            } else if cmd == "reset" {
                cmd_retry(m, "Reset")
            } else if cmd == "restart" {
                cmd_retry(m, "Restarted")
            } else if cmd == "rematch" or cmd == "again" {
                cmd_rematch(m)
            } else if cmd == "next" and (m.phase == "won" or m.phase == "lost") {
                cmd_rematch(m)
            } else if cmd == "next" {
                cmd_next(m)
            } else if cmd == "room" {
                match U64.from_str(arg1) {
                    Ok(n) => cmd_room(m, n)
                    Err(_) => { ..m, notice: if arg1 == "" { "ERROR: Usage: room <1-12> for an unlocked room (e.g. room 1). Nothing changed." } else { "ERROR: Room '${arg1}' is not a number - usage: room <1-12> for an unlocked room. Nothing changed." } }
                }
            } else if cmd == "overlay" {
                cmd_overlay_toggle(m)
            } else if cmd == "play" {
                cmd_play(m)
            } else if cmd == "pause" {
                cmd_pause(m)
            } else if cmd == "speed" {
                match U64.from_str(arg1) {
                    Ok(sp) => cmd_speed(m, sp)
                    Err(_) => { ..m, notice: if arg1 == "" { "ERROR: Usage: speed <25|50|100|200|400|800|1600> (hundredths; 100 = 1.00x). Speed unchanged." } else { "ERROR: Speed '${arg1}' is not a number - usage: speed <25|50|100|200|400|800|1600>. Speed unchanged." } }
                }
            } else if cmd == "step" {
                match I64.from_str(arg1) {
                    Ok(n) => cmd_step(m, n)
                    Err(_) => { ..m, notice: if arg1 == "" { "ERROR: Usage: step <n> (e.g. step 1, step -2). Playhead unchanged." } else { "ERROR: Step '${arg1}' is not a signed number - usage: step <n> (e.g. step 1, step -2). Playhead unchanged." } }
                }
            } else if cmd == "scrub" {
                match U64.from_str(arg1) {
                    Ok(t) => cmd_scrub(m, t)
                    Err(_) => { ..m, notice: if arg1 == "" { "ERROR: Usage: scrub <tick> (clamped to the timeline). Playhead unchanged." } else { "ERROR: Scrub '${arg1}' is not a tick number - usage: scrub <tick>. Playhead unchanged." } }
                }
            } else if cmd == "filter" {
                cmd_filter(m, arg1)
            } else if cmd == "loop" {
                cmd_loop(m, arg1)
            } else if cmd == "tick" {
                cmd_tick(m)
            } else {
                { ..m, notice: "ERROR: Unknown command '${cmd}' - nothing happened. Type help for every command; button labels work exactly as typed (e.g. [dash])." }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Rendering (Live Play View & Simultaneous Multi-Replay Overlay View)
# ---------------------------------------------------------------------------

byte_glyph : U8 -> Str
byte_glyph = |b| RocText.text_of([b])

render_static_glyph : Model, RoomDef, U64, I64, I64 -> Str
render_static_glyph = |m, room, tick, x, y| {
    if has_saw_at(room, tick, x, y) {
        "S"
    } else if has_active_laser_at(room, tick, x, y) {
        "|"
    } else {
        tile = room_byte(room, x, y)
        if tile == 64 { # '@' start marker
            "."
        } else if tile == 42 and has_coord(m.collected, x, y) { # collected '*'
            "."
        } else if has_inactive_laser_at(room, tick, x, y) and tile == 46 {
            ":"
        } else {
            byte_glyph(tile)
        }
    }
}

count_glyph : U64 -> Str
count_glyph = |n|
    if n <= 9 { U64.to_str(n) } else { "+" }

render_play_row : Model, RoomDef, I64 -> Str
render_play_row = |m, room, y| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], |x| {
        if m.px == x and m.py == y {
            "@"
        } else {
            render_static_glyph(m, room, m.attempt_tick, x, y)
        }
    })
    Str.join_with(cells, "")
}

render_overlay_row : RoomDef, U64, List(Overlay.GhostSample), List(Overlay.FailureMarker), I64 -> Str
render_overlay_row = |room, tick, ghosts, markers, y| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], |x| {
        here = List.keep_if(ghosts, |g| g.x == x and g.y == y)
        count = List.len(here)
        if count > 1 {
            count_glyph(count)
        } else if count == 1 {
            match List.get(here, 0) {
                Ok(g) => match g.status {
                    Waiting => "W"
                    Active => "G"
                    Cleared => "C"
                    Failed => "X"
                }
                Err(_) => "G"
            }
        } else if List.any(markers, |mk| mk.x == x and mk.y == y) {
            "x"
        } else if has_saw_at(room, tick, x, y) {
            "S"
        } else if has_active_laser_at(room, tick, x, y) {
            "|"
        } else {
            tile = room_byte(room, x, y)
            if tile == 64 {
                "."
            } else if has_inactive_laser_at(room, tick, x, y) and tile == 46 {
                ":"
            } else {
                byte_glyph(tile)
            }
        }
    })
    Str.join_with(cells, "")
}

timeline_bar : U64, U64 -> Str
timeline_bar = |tick, dur| {
    width = 16
    pos = if dur == 0 { 0 } else { (tick * width) / dur }
    cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |i| {
        if i < pos { "=" }
        else if i == pos { ">" }
        else { "-" }
    })
    "[${Str.join_with(cells, "")}]"
}

# State-aware verbatim buttons: every label is an exact command the parser
# accepts in this state; spent/invalid actions (empty dash, capped hint,
# locked next, bare wipe, play while playing, step past either end) hide.
buttons_row : List(Str) -> Str
buttons_row = |labels|
    "Buttons: ${Str.join_with(List.map(labels, |label| "[${label}]"), " ")}"

view_overlay : Model, RoomDef -> Str
view_overlay = |m, room| {
    tl = filtered_timeline(m)
    dur = Overlay.duration_ticks(tl)
    playhead = Overlay.playhead_tick(m.overlay_ctrl)
    clamped_tick = if playhead > dur { dur } else { playhead }
    ghosts = Overlay.sample_at(tl, clamped_tick)
    markers = Overlay.failure_markers(tl, clamped_tick)
    grid = Str.join_with(
        List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |y| render_overlay_row(room, clamped_tick, ghosts, markers, y)),
        "\n",
    )
    play_lbl = if m.overlay_ctrl.playing { "PLAY" } else { "PAUSE" }
    loop_lbl = if m.overlay_ctrl.loop { "on" } else { "off" }
    header = "ECHO SPIRE [OVERLAY]  R${U64.to_str(room.id)}/12: ${room.name}  par ${U64.to_str(room.par)}"
    bar = "${timeline_bar(clamped_tick, dur)} t=${U64.to_str(clamped_tick)}/${U64.to_str(dur)}"
    hud = "${play_lbl} | ${format_speed(m.overlay_ctrl.speed_x100)} | loop:${loop_lbl} | filter:${filter_name(m.overlay_filter)} | ghosts:${U64.to_str(List.len(ghosts))} | deaths:${U64.to_str(List.len(markers))}"
    legend_rows = List.map(List.take_first(ghosts, 5), |g| {
        extra = if g.cause != "" { " (${g.cause})" } else { "" }
        "  ${g.label} [${Overlay.status_label(g.status)}] (${I64.to_str(g.x)},${I64.to_str(g.y)})${extra}"
    })
    legend = if List.len(legend_rows) == 0 {
        "  (No recorded attempts yet in this room.)"
    } else {
        Str.join_with(legend_rows, "\n")
    }
    hint = "G:active W:wait C:clear X/x:fail 2+:overlap | typed: speed <25|50|100|200|400|800|1600> scrub <tick> filter <all|last25|winners|failures> loop <on|off> tick"
    goal = "GOAL: study every attempt ghost at once, then overlay off and beat the room. DANGER: X/x marks where attempts died."
    play_btn = if m.overlay_ctrl.playing { ["pause"] } else if dur > 0 { ["play"] } else { [] }
    back_btn = if clamped_tick > 0 { ["step -1"] } else { [] }
    fwd_btn = if clamped_tick < dur { ["step 1"] } else { [] }
    buttons = buttons_row(List.concat(List.concat(play_btn, back_btn), List.concat(fwd_btn, ["overlay", "help"])))
    "${header}\n${bar}\n${hud}\n${grid}\n${legend}\n${m.notice}\n${goal}\n${hint}\n${buttons}"
}

view_play : Model, RoomDef -> Str
view_play = |m, room| {
    best = best_for_room(m, m.room_id)
    best_str = if best == 0 { "-" } else { "${U64.to_str(best)}t" }
    dash_str = if m.dashes > 0 { "READY" } else { "EMPTY" }
    ghost_count = List.len(active_timeline(m).attempts)
    header = "ECHO SPIRE  Room ${U64.to_str(room.id)}/12: ${room.name}  par ${U64.to_str(room.par)}  best ${best_str}"
    stats = "Run ${U64.to_str(m.run)}  Score ${U64.to_str(score(m))}  Grade ${grade_label(m)}  Lives ${U64.to_str(lives_left(m))}/${U64.to_str(max_deaths)}  Tick ${U64.to_str(m.attempt_tick)}/${U64.to_str(attempt_tick_cap)}  Dash:${dash_str}  Cleared:${U64.to_str(List.len(m.cleared_rooms))}/12  Att:${U64.to_str(m.attempts)}  Deaths:${U64.to_str(m.deaths)}  Aborts:${U64.to_str(m.aborts)}  Hints:${U64.to_str(m.hints_used)}/${U64.to_str(max_hints)}  Debt:${U64.to_str(m.debt)}  Restarts:${U64.to_str(m.restarts)}  Ghosts:${U64.to_str(ghost_count)}${if m.phase == "won" { "  APEX CLEARED" } else if m.phase == "lost" { "  GAME OVER" } else { "" }}"
    grid = Str.join_with(
        List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |y| render_play_row(m, room, y)),
        "\n",
    )
    hint = "Text (same commands in text box / ~ terminal): l/r/u/d WASD arrows dash wait | room <unlocked> retry/reset next rematch overlay score help wipe confirm"
    dash_btn = if m.dashes > 0 or m.phase == "room_cleared" { ["dash"] } else { [] }
    hint_btn = if m.hints_used < max_hints { ["hint"] } else { [] }
    retry_btn = if m.attempt_tick > 0 or m.phase == "room_cleared" { ["retry"] } else { [] }
    next_btn = if m.room_id < total_rooms and m.room_id + 1 <= unlocked_room(m) { ["next"] } else { [] }
    buttons =
        if m.phase == "won" or m.phase == "lost" {
            buttons_row(["rematch", "retry", "overlay", "help", "wipe confirm"])
        } else {
            buttons_row(List.concat(
                List.concat(["up", "left", "down", "right"], dash_btn),
                List.concat(List.concat(["wait"], hint_btn), List.concat(retry_btn, List.concat(next_btn, ["overlay", "help"]))),
            ))
        }
    goal =
        if m.phase == "won" {
            "GOAL: Apex cleared - rematch/next starts Run ${U64.to_str(m.run + 1)} (deaths cost ${U64.to_str(death_penalty({ ..m, run: m.run + 1 }))}); retry replays this room; wipe confirm erases progress, never debt."
        } else if m.phase == "lost" {
            "GOAL: Game over (grade F) - rematch/next retries Run ${U64.to_str(m.run)} at the same death cost (charged); retry/reset starts a fresh same-seed Run ${U64.to_str(m.run)} (charged); wipe confirm erases progress but never debt."
        } else {
            "GOAL: Reach E in Room ${U64.to_str(room.id)}/12 (par ${U64.to_str(room.par)}t, +50 score at/under par); clear all 12 rooms to win before your ${U64.to_str(max_deaths)} lives run out."
        }
    danger_static = "DANGER: ^ spikes, S saws and | lasers kill (1 life, -${U64.to_str(death_penalty(m))} score); : is a safe laser; aborting a live attempt +5 debt, hint debt escalates 5,6,7... (cap ${U64.to_str(max_hints)} lifetime), restart debt escalates and survives wipe/rematch, attempt limit ${U64.to_str(attempt_tick_cap)} ticks."
    danger = danger_line(m)
    danger_row = if danger == "" { "" } else { "\n${danger}" }
    "${header}\n${stats}\n${grid}\n${m.notice}${danger_row}\n${goal}\n${danger_static}\n${hint}\n${buttons}"
}

view : Model -> Str
view = |m| {
    room = get_room(m.room_id)
    if m.overlay_mode {
        view_overlay(m, room)
    } else {
        view_play(m, room)
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# Scoring & Canonical JSON / ID-Graph Export (`records`)
# ---------------------------------------------------------------------------

score : Model -> U64
score = |m| {
    base = List.fold(m.cleared_rooms, 0, |acc, rid| {
        room = get_room(rid)
        best = best_for_room(m, rid)
        par_bonus = if best > 0 and best <= room.par { 50 } else { 0 }
        acc + 100 + par_bonus
    })
    # Penalties saturate at zero: deaths cost death_penalty each this run
    # (10 on Run 1, escalating per won rematch) plus lifetime debt (hints,
    # aborts, restarts, wipes), which no reset can refund.
    capped = |count, per| if count > 1000 { 1000 * per } else { count * per }
    penalty = capped(m.deaths, death_penalty(m)) + (if m.debt > 1000000 { 1000000 } else { m.debt })
    if base > penalty { base - penalty } else { 0 }
}

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    RocText.text_of(List.append(escaped, 34))
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

records : Model -> Str
records = |m| {
    room = get_room(m.room_id)
    pts = score(m)
    cleared_count = List.len(m.cleared_rooms)
    cleared_json = Str.join_with(List.map(m.cleared_rooms, U64.to_str), ",")
    overlay_json = Overlay.encode_json(active_timeline(m))
    summary = "Echo Spire room ${U64.to_str(m.room_id)}/12 (${room.name}), ${U64.to_str(cleared_count)}/12 cleared, ${U64.to_str(m.deaths)} deaths"
    app_result = Str.join_with([
        "{\"app_id\":\"echo-spire\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${U64.to_str(pts)}",
        "\"outcome\":${quote_json(m.phase)}",
        "\"summary\":${quote_json(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"echo-spire\"",
        "\"room\":${U64.to_str(m.room_id)}",
        "\"roomName\":${quote_json(room.name)}",
        "\"par\":${U64.to_str(room.par)}",
        "\"attempts\":${U64.to_str(m.attempts)}",
        "\"deaths\":${U64.to_str(m.deaths)}",
        "\"run\":${U64.to_str(m.run)}",
        "\"livesLeft\":${U64.to_str(lives_left(m))}",
        "\"maxDeaths\":${U64.to_str(max_deaths)}",
        "\"aborts\":${U64.to_str(m.aborts)}",
        "\"hintsUsed\":${U64.to_str(m.hints_used)}",
        "\"debt\":${U64.to_str(m.debt)}",
        "\"restarts\":${U64.to_str(m.restarts)}",
        "\"clearedRooms\":[${cleared_json}]",
        "\"clearedCount\":${U64.to_str(cleared_count)}",
        "\"totalRooms\":${U64.to_str(total_rooms)}",
        "\"score\":${U64.to_str(pts)}",
        "\"overlayFilter\":${quote_json(filter_name(m.overlay_filter))}",
        "\"overlaySpeedX100\":${U64.to_str(m.overlay_ctrl.speed_x100)}",
        "\"overlayTick\":${U64.to_str(Overlay.playhead_tick(m.overlay_ctrl))}",
        "\"overlayPlaying\":${if m.overlay_ctrl.playing { "true" } else { "false" }}",
        "\"overlayLoop\":${if m.overlay_ctrl.loop { "true" } else { "false" }}",
        "\"overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Snapshot / Restore (Deterministic Canonical Replay Tape)
# ---------------------------------------------------------------------------

# ES3 adds lifetime debt/hints/aborts/restarts totals so a wipe/rematch
# cannot shed penalties through save/restore. ES2 (seed+run+tape) and ES1
# (seed+tape, run = 1) still restore; their debt is whatever the tape
# itself accrues on replay (a legacy post-wipe empty tape has none left to
# recover). Canonical tokens are unchanged, so old tapes replay to the
# same history. One legacy exception: ES1 had no lives limit, so an ES1
# tape with more than max_deaths deaths now ends at game over mid-tape -
# accept that replay instead of rejecting the whole save. Forged totals
# are bounded to reachable ranges and debt must cover the minimum the
# hint/abort/restart counts imply, or the save is rejected.
snapshot : Model -> Str
snapshot = |m|
    "ES3|${U64.to_str(m.seed)}|${U64.to_str(m.run)}|${U64.to_str(m.debt)}|${U64.to_str(m.hints_used)}|${U64.to_str(m.aborts)}|${U64.to_str(m.restarts)}|${Str.join_with(m.history, ";")}"

legacy_snapshot : Model -> Str
legacy_snapshot = |m|
    "ES1|${U64.to_str(m.seed)}|${Str.join_with(m.history, ";")}"

es2_snapshot : Model -> Str
es2_snapshot = |m|
    "ES2|${U64.to_str(m.seed)}|${U64.to_str(m.run)}|${Str.join_with(m.history, ";")}"

# Minimum debt a given lifetime count set must have accrued: hints cost
# 5,6,7..., restarts 5,6,7..., aborts 5 flat (wipes only add more).
min_debt : U64, U64, U64 -> U64
min_debt = |hints, aborts, restarts| {
    hint_sum = if hints == 0 { 0 } else { 5 * hints + hints * (hints - 1) / 2 }
    restart_sum = if restarts == 0 { 0 } else { 5 * restarts + restarts * (restarts - 1) / 2 }
    hint_sum + 5 * aborts + restart_sum
}

num_or_huge : Str -> U64
num_or_huge = |text| match U64.from_str(text) {
    Ok(n) => n
    Err(_) => 18446744073709551615
}

restore : Str -> Model
restore = |raw| {
    parts = split_bytes_on(Str.to_utf8(raw), 124) # '|'
    part = |idx| match List.get(parts, idx) {
        Ok(v) => v
        Err(_) => ""
    }
    ver = part(0)
    valid_shape = (ver == "ES1" and List.len(parts) == 3) or (ver == "ES2" and List.len(parts) == 4) or (ver == "ES3" and List.len(parts) == 8)
    if !valid_shape {
        init(0)
    } else {
        run = if ver == "ES1" { 1 } else { num_or_huge(part(2)) }
        tape = if ver == "ES1" { part(2) } else if ver == "ES2" { part(3) } else { part(7) }
        match U64.from_str(part(1)) {
            Err(_) => init(0)
            Ok(seed) =>
                if run == 0 or run > 99 {
                    init(0)
                } else {
                    cmds = if tape == "" {
                        []
                    } else {
                        split_bytes_on(Str.to_utf8(tape), 59) # ';'
                    }
                    replayed = List.fold(cmds, { ..init(seed), run }, |acc, cmd| update(acc, 1, cmd))
                    if ver == "ES3" {
                        total_debt = num_or_huge(part(3))
                        total_hints = num_or_huge(part(4))
                        total_aborts = num_or_huge(part(5))
                        total_restarts = num_or_huge(part(6))
                        bounded = total_hints <= max_hints and total_aborts <= 100000 and total_restarts <= 100000 and total_debt <= 10000000000 and total_debt >= min_debt(total_hints, total_aborts, total_restarts)
                        counts_ok = total_hints >= replayed.hints_used and total_aborts >= replayed.aborts and total_restarts >= replayed.restarts
                        if !bounded or !counts_ok {
                            init(0)
                        } else {
                            # Counts carried into the tape shift hint/restart
                            # prices, so replay again from the carried counts;
                            # the remaining debt is what was carried in.
                            carried_start = {
                                ..init(seed),
                                run,
                                hints_used: total_hints - replayed.hints_used,
                                aborts: total_aborts - replayed.aborts,
                                restarts: total_restarts - replayed.restarts,
                            }
                            replayed2 = List.fold(cmds, carried_start, |acc, cmd| update(acc, 1, cmd))
                            restored_model = { ..replayed2, debt: total_debt }
                            if total_debt >= replayed2.debt and snapshot(restored_model) == raw {
                                restored_model
                            } else {
                                init(0)
                            }
                        }
                    } else if es2_snapshot(replayed) == raw or legacy_snapshot(replayed) == raw or (ver == "ES1" and replayed.phase == "lost") {
                        replayed
                    } else {
                        init(0)
                    }
                }
        }
    }
}

run_cmds : Model, List(Str) -> Model
run_cmds = |start, cmds|
    List.fold(cmds, start, |m, c| update(m, 1, c))

# ---------------------------------------------------------------------------
# Tests (oracles named explicitly)
# ---------------------------------------------------------------------------

# Oracle: a dash with no charge left is replayed too, so a save made after one
# opens with the overlay where play left it.
expect {
    m = run_cmds(init(1766560007919), ["dash", "overlay", "dash", "overlay", "play", "tick"])
    m.overlay_mode and restore(snapshot(m)) == m
}

# Oracle: all 12 rooms are valid 17x9 grids with closed outer walls, one '@', one 'E', and positive par.
expect List.len(rooms) == total_rooms and List.all(rooms, |r| {
    dims_ok = List.len(r.rows) == room_height and List.all(r.rows, |row_str| List.len(Str.to_utf8(row_str)) == room_width)
    walls_ok = List.all([0, 1, 2, 3, 4, 5, 6, 7, 8], |y|
        room_byte(r, 0, y) == 35 and room_byte(r, 16, y) == 35
    ) and List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], |x|
        room_byte(r, x, 0) == 35 and room_byte(r, x, 8) == 35
    )
    dims_ok and walls_ok and r.par > 0 and count_marker(r, 64) == 1 and count_marker(r, 69) == 1
})

# Oracle: moving straight right in Room 1 hits spike at (4,7) on tick 3, records exact death marker, and respawns.
expect {
    dead = run_cmds(init(42), ["right", "right", "right"])
    tl = active_timeline(dead)
    markers = Overlay.failure_markers(tl, 10)
    marker_ok = match List.get(markers, 0) {
        Ok(mk) => mk.tick == 3 and mk.x == 4 and mk.y == 7 and mk.cause == "spike"
        Err(_) => Bool.False
    }
    dead.deaths == 1 and dead.attempts == 1 and dead.px == 1 and dead.py == 7 and
        dead.attempt_tick == 0 and dead.phase == "in_progress" and
        List.len(tl.attempts) == 1 and marker_ok
}

# Oracle: clearing Room 1 along the upper corridor records a Cleared attempt, updates cleared_rooms, and awards par bonus.
room1_clear_cmds : List(Str)
room1_clear_cmds = [
    "u", "u", "u",
    "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r",
    "down", "down", "down",
]
expect {
    won = run_cmds(init(7), room1_clear_cmds)
    tl = active_timeline(won)
    outcome_ok = match List.get(tl.attempts, 0) {
        Ok(a) => match a.outcome {
            Cleared => Bool.True
            Failed(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    won.phase == "room_cleared" and won.cleared_rooms == [1] and
        best_for_room(won, 1) == 20 and score(won) == 150 and
        won.attempts == 1 and won.deaths == 0 and outcome_ok and
        restore(snapshot(won)) == won and
        Str.contains(records(won), "\"app_result\"") and
        Str.contains(records(won), "\"clearedRooms\":[1]") and
        Str.contains(records(won), "\"schema\":\"id.replay-overlay/v1\"")
}

# Oracle: multi-attempt overlay samples both failed and cleared ghosts simultaneously at tick 3.
expect {
    after_fail = run_cmds(init(1), ["r", "r", "r"])
    after_clear = run_cmds(after_fail, room1_clear_cmds)
    with_overlay = run_cmds(after_clear, ["overlay", "scrub 3"])
    tl = filtered_timeline(with_overlay)
    ghosts = Overlay.sample_at(tl, 3)
    both_ok = match (List.get(ghosts, 0), List.get(ghosts, 1)) {
        (Ok(g1), Ok(g2)) =>
            g1.status == Failed and g1.x == 4 and g1.y == 7 and g1.cause == "spike" and
                g2.status == Active and g2.x == 1 and g2.y == 4
        _ => Bool.False
    }
    List.len(ghosts) == 2 and both_ok and with_overlay.overlay_mode and
        Str.contains(view(with_overlay), "[OVERLAY]") and
        Str.contains(view(with_overlay), "t=3/20")
}

# Oracle: overlay playback commands (play, pause, speed, step, scrub, filter, loop) update controller & filter accurately.
expect {
    m0 = run_cmds(init(9), ["r", "r", "r"])
    m1 = run_cmds(m0, room1_clear_cmds)
    m2 = run_cmds(m1, ["play", "speed 400", "loop on", "scrub 10", "step -2", "pause"])
    only_win = update(m2, 1, "filter winners")
    only_fail = update(m2, 1, "filter failures")
    last_25 = update(m2, 1, "filter last25")
    bad_speed = update(m2, 1, "speed 999")
    m2.overlay_ctrl.speed_x100 == 400 and
        m2.overlay_ctrl.loop and
        !m2.overlay_ctrl.playing and
        Overlay.playhead_tick(m2.overlay_ctrl) == 8 and
        List.len(filtered_timeline(only_win).attempts) == 1 and
        List.len(filtered_timeline(only_fail).attempts) == 1 and
        List.len(filtered_timeline(last_25).attempts) == 2 and
        bad_speed.overlay_ctrl.speed_x100 == 400
}

# Oracle: dash consumes charge, moves 2 cells, refreshes on crystal '*', and Room 4 bounce pad 'B' vaults 2 cells upward.
expect {
    dashed = run_cmds(init(0), ["u", "u", "u", "r", "dash"])
    no_dash = update(dashed, 1, "dash")
    recharged = run_cmds(dashed, ["r", "r", "r", "r"])
    dashed_again = update(recharged, 1, "dash")
    vaulted = run_cmds({ ..init(0), cleared_rooms: [1, 2, 3] }, ["room 4", "right"])
    dashed.px == 4 and dashed.py == 4 and dashed.dashes == 0 and dashed.attempt_tick == 5 and
        no_dash.attempt_tick == 5 and
        recharged.px == 8 and recharged.py == 4 and recharged.dashes == 1 and
        dashed_again.px == 10 and dashed_again.py == 4 and dashed_again.dashes == 0 and
        vaulted.room_id == 4 and vaulted.px == 2 and vaulted.py == 5 and vaulted.dashes == 1
}

# Oracle: snapshot/restore round-trips full game state, overlay timelines, and playback settings; rejects invalid data.
expect {
    played = run_cmds(run_cmds(init(1337), room1_clear_cmds), [
        "room 2", "r", "u", "u",
        "room 1", "overlay", "speed 200", "loop on", "scrub 2",
    ])
    snap = snapshot(played)
    restored = restore(snap)
    restored == played and
        restore("garbage") == init(0) and
        restore("ES1|notanumber|") == init(0) and
        restore("${snap};bogus") == init(0)
}

# Oracle: dynamic saws and lasers oscillate deterministically and timed laser kills on active tick in Room 5.
expect {
    saw_room = run_cmds({ ..init(0), cleared_rooms: [1, 2] }, ["room 3"])
    saw_start = saw_pos_at({ x0: 5, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 0 }, 0)
    saw_mid = saw_pos_at({ x0: 5, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 0 }, 6)
    saw_ret = saw_pos_at({ x0: 5, y0: 1, dx: 0, dy: 1, span: 6, period: 1, phase: 0 }, 12)
    laser_on = laser_active_at({ x: 4, y1: 1, y2: 7, period: 4, on_len: 2, phase: 0 }, 1)
    laser_off = laser_active_at({ x: 4, y1: 1, y2: 7, period: 4, on_len: 2, phase: 0 }, 2)
    # In Room 5, start=(1,4); waiting 2 ticks then walking right 3 hits laser at x=4 on tick 5 (5%4=1 < 2 -> ON).
    zapped = run_cmds({ ..init(0), cleared_rooms: [1, 2, 3, 4] }, ["room 5", "wait", "wait", "r", "r", "r"])
    z_markers = Overlay.failure_markers(active_timeline(zapped), 10)
    zapped_ok = match List.get(z_markers, 0) {
        Ok(mk) => mk.tick == 5 and mk.x == 4 and mk.y == 4 and mk.cause == "laser"
        Err(_) => Bool.False
    }
    saw_room.room_id == 3 and
        saw_start.y == 1 and saw_mid.y == 7 and saw_ret.y == 1 and
        laser_on and !laser_off and
        zapped.deaths == 1 and zapped_ok
}

# Oracle: room 4 clears cleanly via bounce pad vault, and advancing via `next` increments room ID without erasing room 1 timeline.
expect {
    r1 = run_cmds(init(5), ["r", "r", "r"])
    r4_won = run_cmds({ ..r1, cleared_rooms: [1, 2, 3] }, [
        "room 4", "r", "u", "u", "u",
        "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r", "r",
    ])
    back_r1 = update(r4_won, 1, "room 1")
    r4_won.phase == "room_cleared" and
        r4_won.cleared_rooms == [1, 2, 3, 4] and
        List.len(active_timeline(back_r1).attempts) == 1 and
        Str.starts_with(wants(back_r1), "{") and
        layout(back_r1, 80, 24) == view(back_r1)
}

# Quarter fixes: Room 12 is actually clearable (was unwinnable), rooms unlock
# in order, score is visible and deaths cost points.
expect {
    m = run_cmds({ ..init(0), cleared_rooms: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
        ["room 12", "right", "up", "up", "right", "right", "dash", "down", "right", "right", "up", "dash"])
    m.phase == "won" and List.len(m.cleared_rooms) == 12
}
expect {
    update(init(0), 1, "room 12").room_id == 1 and
        Str.contains(view(init(0)), "Score 0") and
        score({ ..init(0), cleared_rooms: [1], deaths: 3 }) < score({ ..init(0), cleared_rooms: [1] })
}

# Lane RY oracles: arrows canonicalise, hint points at the exit,
# grade/buttons/danger surface in the view.
expect update(init(0), 1, ">").px == update(init(0), 1, "right").px
expect update(init(0), 1, "^").py == update(init(0), 1, "up").py
expect {
    hinted = update(init(0), 1, "hint")
    Str.contains(hinted.notice, "Exit") and hinted.history == ["hint"] and hinted.hints_used == 1
}
expect Str.contains(view(init(0)), "[dash]") and Str.contains(view(init(0)), "Grade -")
expect grade_label({ ..init(0), cleared_rooms: [1, 2, 3, 4] }) == "C"

expect {
    rematched = update({ ..init(0), phase: "won" }, 1, "next")
    rematched.seed == 1 and rematched.run == 2 and rematched.phase == "in_progress" and rematched.deaths == 0
}

# ---------------------------------------------------------------------------
# Lane XA tranche FW oracles: win/lose to completion, verbatim buttons,
# explanatory rejections, hint/abort stakes, reset vs wipe, legacy saves.
# ---------------------------------------------------------------------------

# Full win from a fresh run: all 12 rooms in order, every clear at/under
# par, no deaths/aborts/hints, so score is 12 * (100 + 50) and grade is S.
full_win_cmds : List(Str)
full_win_cmds = [
    "right", "right", "up", "up", "up", "right", "right", "right", "dash", "right", "right", "right", "right", "right", "right", "right", "down", "dash", "next",
    "right", "up", "right", "right", "right", "up", "up", "up", "right", "dash", "right", "right", "up", "up", "right", "right", "right", "dash", "next",
    "right", "right", "right", "right", "right", "up", "right", "right", "right", "right", "right", "right", "right", "dash", "down", "next",
    "right", "right", "up", "up", "up", "right", "right", "right", "dash", "right", "right", "right", "right", "right", "dash", "next",
    "right", "right", "right", "right", "up", "right", "right", "right", "right", "right", "right", "down", "right", "right", "dash", "next",
    "left", "left", "right", "dash", "right", "right", "dash", "right", "right", "dash", "right", "dash", "next",
    "right", "up", "right", "right", "right", "right", "right", "right", "right", "right", "right", "right", "right", "right", "up", "up", "up", "dash", "right", "next",
    "right", "up", "up", "up", "up", "right", "right", "dash", "down", "right", "right", "right", "right", "up", "right", "right", "right", "dash", "next",
    "left", "right", "dash", "up", "right", "right", "dash", "right", "right", "dash", "right", "dash", "down", "next",
    "right", "right", "up", "right", "right", "right", "right", "right", "right", "right", "right", "right", "right", "dash", "down", "next",
    "right", "up", "right", "right", "up", "up", "right", "right", "right", "right", "right", "dash", "right", "right", "right", "up", "right", "next",
    "right", "up", "up", "right", "right", "dash", "down", "right", "right", "up", "dash",
]
expect {
    won = run_cmds(init(11), full_win_cmds)
    won.phase == "won" and List.len(won.cleared_rooms) == 12 and
        won.deaths == 0 and won.aborts == 0 and won.hints_used == 0 and
        won.attempts == 12 and score(won) == 1800 and grade_label(won) == "S" and
        restore(snapshot(won)) == won and
        Str.contains(view(won), "Buttons: [rematch] [retry] [overlay] [help] [wipe confirm]") and
        Str.contains(records(won), "\"run\":1") and
        Str.contains(records(won), "\"livesLeft\":30")
}

# Lose to completion: 30 spike deaths end the run (grade F); movement is
# then refused, rematch eases (same Run 1 death cost, charged restart),
# retry restarts same-seed (also charged).
expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    blocked = update(lost, 1, "right")
    rematched = update(lost, 1, "rematch")
    fresh = update(lost, 1, "retry")
    lost.phase == "lost" and lost.deaths == 30 and lives_left(lost) == 0 and
        Str.contains(view(lost), "GAME OVER") and
        Str.contains(view(lost), "Buttons: [rematch] [retry] [overlay] [help] [wipe confirm]") and grade_label(lost) == "F" and
        blocked.phase == "lost" and blocked.deaths == 30 and
        Str.contains(blocked.notice, "GAME OVER") and
        rematched.run == 1 and rematched.seed == 8 and rematched.phase == "in_progress" and
        rematched.deaths == 0 and lives_left(rematched) == 30 and
        rematched.restarts == 1 and rematched.debt == 5 and death_penalty(rematched) == 10 and
        restore(snapshot(rematched)) == rematched and
        fresh.run == 1 and fresh.seed == 7 and fresh.phase == "in_progress" and fresh.deaths == 0 and
        fresh.restarts == 1 and fresh.debt == 5
}

# Attempt clock: waiting out the 99-tick cap times out as a death.
expect {
    timed_out = run_cmds(init(0), List.repeat("wait", 99))
    timed_out.deaths == 1 and timed_out.attempt_tick == 0 and timed_out.px == 1 and
        Str.contains(timed_out.notice, "timeout") and
        Str.contains(timed_out.notice, "Lives left: 29/30")
}

# Verbatim Buttons rows, bracketed labels, and case-insensitive aliases.
expect {
    dead = run_cmds(init(0), ["r", "r", "r"])
    overlayed = update(dead, 1, "overlay")
    stepped = update(overlayed, 1, "[STEP 1]")
    Str.contains(view(init(0)), "Buttons: [up] [left] [down] [right] [dash] [wait] [hint] [overlay] [help]") and
        Str.contains(view(init(0)), "GOAL: Reach E in Room 1/12") and
        Str.contains(view(init(0)), "DANGER: ^ spikes") and
        update(init(0), 1, "[RIGHT]").px == 2 and
        update(init(0), 1, "[Dash]").px == 3 and
        update(init(0), 1, "NORTH").py == 6 and
        Str.contains(view(overlayed), "Buttons: [play] [step 1] [overlay] [help]") and
        Str.contains(view(overlayed), "GOAL: study every attempt ghost") and
        Overlay.playhead_tick(stepped.overlay_ctrl) == 1
}

# No silent invalid input: empty, extra words, unknown and malformed
# commands all explain themselves and change nothing.
expect {
    m = init(0)
    Str.contains(update(m, 1, "").notice, "No command given") and
        Str.contains(update(m, 1, "   ").notice, "No command given") and
        update(m, 1, "left please").px == 1 and
        Str.contains(update(m, 1, "left please").notice, "Too many words") and
        Str.contains(update(m, 1, "bogus").notice, "Unknown command 'bogus'") and
        Str.contains(update(m, 1, "room abc").notice, "not a number") and
        Str.contains(update(m, 1, "room").notice, "ERROR: Usage: room <1-12>") and
        Str.contains(update(m, 1, "speed 999").notice, "not available") and
        Str.contains(update(m, 1, "filter bogus").notice, "Unknown filter bogus") and
        Str.contains(update(m, 1, "loop maybe").notice, "Unknown loop mode maybe") and
        Str.contains(update(m, 1, "tick").notice, "overlay is off") and
        Str.contains(update(m, 1, "help").notice, "wipe confirm") and
        Str.contains(update(m, 1, "score").notice, "lives 30/30")
}

# Hint debt escalates from 5, is lifetime-capped, gives no route, and
# is tape-recorded so restore cannot refund it.
expect {
    cleared = run_cmds(init(3), room1_clear_cmds)
    hinted = update(cleared, 1, "hint")
    capped = update({ ..init(3), hints_used: 24 }, 1, "hint")
    score(cleared) == 150 and score(hinted) == 145 and hinted.hints_used == 1 and
        Str.contains(hinted.notice, "Hint (-5 debt, 1/24 lifetime used") and
        Str.contains(hinted.notice, "No route is given") and
        restore(snapshot(hinted)) == hinted and
        capped.hints_used == 24 and Str.contains(capped.notice, "Hint cap reached")
}

# Reset restarts the room and preserves setup; aborting a live attempt
# costs 5; wipe needs confirm and is the only erase (seed preserved).
expect {
    moved = update(init(9), 1, "right")
    reset = update(moved, 1, "reset")
    reset_again = update(reset, 1, "retry")
    cleared = run_cmds(init(9), room1_clear_cmds)
    in_room2 = run_cmds(cleared, ["next", "right"])
    reset2 = update(in_room2, 1, "reset")
    wipe_asked = update(cleared, 1, "wipe")
    wiped = update(cleared, 1, "wipe confirm")
    reset.px == 1 and reset.aborts == 1 and reset.attempts == 1 and
        Str.contains(reset.notice, "Attempt aborted (-5 score") and
        Str.contains(reset.notice, "kept") and
        reset_again.aborts == 1 and
        reset2.room_id == 2 and reset2.cleared_rooms == [1] and
        best_for_room(reset2, 1) == 20 and score(reset2) == 140 and reset2.debt == 10 and reset2.restarts == 1 and
        wipe_asked.cleared_rooms == [1] and Str.contains(wipe_asked.notice, "wipe confirm") and
        wiped.cleared_rooms == [] and wiped.seed == 9 and wiped.phase == "in_progress" and
        Str.contains(update(cleared, 1, "wipe bogus").notice, "Usage: wipe confirm")
}

# Legacy ES1 saves restore (run defaults to 1), including an over-30-deaths
# tape that now ends at game over; new saves are ES3; tampered tapes reject.
expect {
    legacy_dead = restore("ES1|42|right;right;right")
    legacy_tape = Str.join_with(List.repeat("right", 93), ";")
    legacy_lost = restore("ES1|5|${legacy_tape}")
    hinted = run_cmds(init(3), ["hint", "right"])
    legacy_dead.deaths == 1 and legacy_dead.px == 1 and legacy_dead.run == 1 and
        restore("ES1|7|") == init(7) and
        legacy_lost.phase == "lost" and legacy_lost.deaths == 30 and
        Str.contains(snapshot(hinted), "ES3|3|1|5|1|0|0|hint;right") and
        restore(snapshot(hinted)) == hinted and
        restore("ES2|5|1|bogus") == init(0) and
        restore("ES2|5|0|") == init(0)
}

# Overlay feedback: empty timeline, already-paused, and clamp notes.
expect {
    dead = run_cmds(init(0), ["r", "r", "r"])
    scrubbed = update(dead, 1, "scrub 999")
    stepped = update(scrubbed, 1, "step -99")
    Str.contains(update(init(0), 1, "play").notice, "no attempts are recorded") and
        Str.contains(update(init(0), 1, "pause").notice, "already paused") and
        Str.contains(update(init(0), 1, "overlay").notice, "no attempts recorded") and
        Overlay.playhead_tick(scrubbed.overlay_ctrl) == 3 and
        Str.contains(scrubbed.notice, "clamped") and
        Overlay.playhead_tick(stepped.overlay_ctrl) == 0 and
        Str.contains(stepped.notice, "clamped")
}

# Locked next, end-of-course next, replay-after-clear, mid-run rematch.
expect {
    cleared = run_cmds(init(0), room1_clear_cmds)
    replaying = update(cleared, 1, "right")
    at_apex = run_cmds({ ..init(0), cleared_rooms: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] }, ["room 12"])
    update(init(0), 1, "next").room_id == 1 and
        Str.contains(update(init(0), 1, "next").notice, "Room 2 is locked") and
        Str.contains(update(at_apex, 1, "next").notice, "no Room 13") and
        replaying.phase == "in_progress" and replaying.cleared_rooms == [1] and
        Str.contains(replaying.notice, "Replay attempt in Room 1") and
        Str.contains(update(init(0), 1, "rematch").notice, "only after you win")
}

# Scoring stakes: S needs flawless, aborts/hints cost 5, Run 2 deaths cost 20.
expect {
    grade_label({ ..init(0), cleared_rooms: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] }) == "S" and
        grade_label({ ..init(0), cleared_rooms: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], aborts: 1, debt: 5 }) == "A" and
        score({ ..init(0), cleared_rooms: [1], aborts: 1, hints_used: 1, debt: 10 }) == 90 and
        score({ ..init(0), cleared_rooms: [1], deaths: 1, run: 2 }) == 80
}

# Bump and empty-dash feedback: a wall still costs the tick.
expect {
    bumped = update(init(0), 1, "left")
    dashed = run_cmds(init(0), ["up", "up", "up", "right", "dash"])
    no_dash = update(dashed, 1, "dash")
    bumped.px == 1 and bumped.attempt_tick == 1 and
        Str.contains(bumped.notice, "Blocked by wall - the tick still passes") and
        no_dash.attempt_tick == dashed.attempt_tick and
        Str.contains(no_dash.notice, "No dash charge")
}

# ---------------------------------------------------------------------------
# Lane AAA tranche IW oracles: lifetime debt, state-aware buttons, junk
# zero-change, loss grade cap, forged-save bounds.
# ---------------------------------------------------------------------------

# Junk/invalid/wrong-state input: loud ERROR and zero state change beyond
# the notice itself (no tick, score, debt, history or position mutation).
expect {
    m = run_cmds(init(4), ["right", "hint"])
    junk = ["", "bogus", "left please", "room abc", "room 99", "room 12", "speed 999", "filter bogus", "loop maybe", "wipe bogus", "wipe", "rematch", "hint extra", "step x"]
    List.all(junk, |cmd| {
        after = update(m, 1, cmd)
        { ..after, notice: m.notice } == m and Str.starts_with(after.notice, "ERROR:")
    })
}

# Hint debt escalates 5,6,7... and survives wipe + restore; the lifetime
# cap and count survive too, so wipe cannot farm fresh cheap hints.
expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    hinted_again = update(wiped, 1, "hint")
    hinted.debt == 11 and hinted.hints_used == 2 and
        wiped.debt == 36 and wiped.hints_used == 2 and wiped.restarts == 1 and wiped.cleared_rooms == [] and
        hinted_again.debt == 43 and hinted_again.hints_used == 3 and
        restore(snapshot(hinted_again)) == hinted_again and
        restore(snapshot(wiped)) == wiped
}

# Restarts are counted and charged escalating debt even at tick 0, and
# abort debt survives a lost-run rematch (loss eases, debt does not).
expect {
    restarted = run_cmds(init(2), ["retry", "reset"])
    lost = run_cmds(init(2), List.concat(["hint"], List.repeat("right", 90)))
    rematched = update(lost, 1, "rematch")
    restarted.restarts == 2 and restarted.debt == 11 and
        lost.phase == "lost" and lost.debt == 5 and grade_label(lost) == "F" and
        rematched.run == 1 and rematched.hints_used == 1 and rematched.debt == 10 and
        grade_label({ ..init(0), phase: "lost", cleared_rooms: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] }) == "F"
}

# State-aware buttons: spent/invalid labels hide, valid ones execute
# verbatim (including the two-word [wipe confirm]).
expect {
    moved = update(init(0), 1, "right")
    dashed = run_cmds(init(0), ["up", "up", "up", "right", "dash"])
    capped = { ..init(0), hints_used: 24 }
    cleared = run_cmds(init(0), room1_clear_cmds)
    dead = run_cmds(init(0), ["r", "r", "r"])
    playing = run_cmds(dead, ["overlay", "play"])
    !Str.contains(view(init(0)), "[retry]") and !Str.contains(view(init(0)), "[next]") and
        Str.contains(view(moved), "[retry]") and !Str.contains(view(moved), "[next]") and
        dashed.dashes == 0 and !Str.contains(view(dashed), "[dash]") and
        !Str.contains(view(capped), "[hint]") and
        Str.contains(view(cleared), "[next]") and Str.contains(view(cleared), "[retry]") and
        update(cleared, 1, "[next]").room_id == 2 and
        Str.contains(view(playing), "[pause]") and !Str.contains(view(playing), "[play]") and
        update(init(0), 1, "[wipe confirm]").restarts == 1
}

# Forged ES3 totals are bounded to reachable ranges; legacy ES2 tapes
# still restore with their tape-accrued debt.
expect {
    carried = restore("ES3|5|1|36|2|0|1|")
    legacy_es2 = restore("ES2|5|1|hint")
    carried.debt == 36 and carried.hints_used == 2 and carried.restarts == 1 and
        restore("ES3|5|1|0|1|0|0|") == init(0) and
        restore("ES3|5|100|0|0|0|0|") == init(0) and
        restore("ES3|5|1|500|25|0|0|") == init(0) and
        restore("ES3|5|1|5|0|0|0|hint") == init(0) and
        legacy_es2.hints_used == 1 and legacy_es2.debt == 5
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), seed: rematched.seed } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), room_id: rematched.room_id } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), px: rematched.px } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), py: rematched.py } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), facing_dx: rematched.facing_dx } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), facing_dy: rematched.facing_dy } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), dashes: rematched.dashes } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), collected: rematched.collected } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), attempt_tick: rematched.attempt_tick } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), current_frames: rematched.current_frames } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), room_timelines: rematched.room_timelines } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), best_ticks: rematched.best_ticks } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), cleared_rooms: rematched.cleared_rooms } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), attempts: rematched.attempts } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), deaths: rematched.deaths } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), run: rematched.run } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), aborts: rematched.aborts } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), hints_used: rematched.hints_used } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), debt: rematched.debt } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), restarts: rematched.restarts } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), phase: rematched.phase } == rematched
}

expect {
    lost = run_cmds(init(7), List.repeat("right", 90))
    rematched = update(lost, 1, "rematch")
    { ..restore(snapshot(rematched)), notice: rematched.notice } == rematched
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), seed: wiped.seed } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), room_id: wiped.room_id } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), px: wiped.px } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), py: wiped.py } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), facing_dx: wiped.facing_dx } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), facing_dy: wiped.facing_dy } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), dashes: wiped.dashes } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), collected: wiped.collected } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), attempt_tick: wiped.attempt_tick } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), current_frames: wiped.current_frames } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), room_timelines: wiped.room_timelines } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), best_ticks: wiped.best_ticks } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), cleared_rooms: wiped.cleared_rooms } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), attempts: wiped.attempts } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), deaths: wiped.deaths } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), run: wiped.run } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), aborts: wiped.aborts } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), hints_used: wiped.hints_used } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), debt: wiped.debt } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), restarts: wiped.restarts } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), phase: wiped.phase } == wiped
}

expect {
    hinted = run_cmds(init(3), ["hint", "hint"])
    wiped = update(hinted, 1, "wipe confirm")
    { ..restore(snapshot(wiped)), notice: wiped.notice } == wiped
}