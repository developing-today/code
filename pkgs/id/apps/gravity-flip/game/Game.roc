import lib.RocNum
import lib.RocText
import replay.Overlay
import primitives.Cohort

## Gravity Flip (#28450) — VVVVVV-inspired polarity-flipping precision platformer.
## Navigate 8 linked rooms without jumping: flip gravity between Down (+1) and Up (-1)
## while grounded (or via mid-air gravity lines `~`), ride conveyors (`<`, `>`) and
## moving platforms (`=`), avoid spikes (`^`, `v`, `X`), activate checkpoints (`C`),
## collect all 8 shiny trinkets (`*`), and reach the Goal Beacon (`G`).
## Records every death and clear in a persistent `id.replay-overlay/v1` ghost stack.

Model : {
    seed : U64,
    base_seed : U64,
    room : U64,
    rooms_cleared : U64,
    player_x : U64,
    player_y : U64,
    gravity_down : Bool,
    line_cooldown : U64,
    checkpoint_room : U64,
    checkpoint_x : U64,
    checkpoint_y : U64,
    checkpoint_down : Bool,
    trinket_mask : U64,
    ticks : U64,
    flips : U64,
    deaths : U64,
    total_deaths : U64,
    attempt : U64,
    score : U64,
    best_score : U64,
    best_ticks : U64,
    best_deaths : U64,
    best_trinkets : U64,
    clears : U64,
    over : Bool,
    won : Bool,
    phase : Str,
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
    difficulty : Str,
}

MovingPlat : {
    y : U64,
    min_x : U64,
    max_x : U64,
    width : U64,
    phase_bias : U64,
}

RoomDef : {
    index : U64,
    name : Str,
    spawn_x : U64,
    spawn_y : U64,
    rows : List(Str),
    platforms : List(MovingPlat),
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Room Definitions (8 Linked Rooms, 24x10 Grid Each)
# ---------------------------------------------------------------------------

seed_mod : U64
seed_mod = 1000000

room_width : U64
room_width = 24

room_height : U64
room_height = 10

total_rooms : U64
total_rooms = 8

max_command_log : U64
max_command_log = 4096

max_repeat_steps : U64
max_repeat_steps = 20

normalize_seed : U64 -> U64
normalize_seed = |raw| raw - (raw / seed_mod) * seed_mod

room_bit : U64 -> U64
room_bit = |r| match r {
    0 => 1
    1 => 2
    2 => 4
    3 => 8
    4 => 16
    5 => 32
    6 => 64
    7 => 128
    _ => 0
}

has_trinket : U64, U64 -> Bool
has_trinket = |mask, r| {
    bit = room_bit(r)
    if bit == 0 { Bool.False } else { ((mask / bit) % 2) == 1 }
}

set_trinket : U64, U64 -> U64
set_trinket = |mask, r| {
    if has_trinket(mask, r) { mask } else { mask + room_bit(r) }
}

count_trinkets : U64 -> U64
count_trinkets = |mask| {
    List.fold([0, 1, 2, 3, 4, 5, 6, 7], 0, |acc, r| {
        if has_trinket(mask, r) { acc + 1 } else { acc }
    })
}

room_def : U64 -> RoomDef
room_def = |idx| match idx {
    0 => {
        index: 0,
        name: "Polarity Lab",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "########################",
            "#.......*..............#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#....^^^^..C..^^^^....E#",
            "########################",
        ],
        platforms: [],
    }
    1 => {
        index: 1,
        name: "Conveyor Shaft",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "##############>>>>######",
            "#.....vvvvvv...........#",
            "#......................#",
            "#..........*...........#",
            "#....>>>#####..........#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#....^^^^..C..^^^^....E#",
            "#>>>##############>>>>##",
        ],
        platforms: [],
    }
    2 => {
        index: 2,
        name: "Flip-Line Chasm",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "########################",
            "#.........#....*.......#",
            "#.........#............#",
            "#.........#............#",
            "#......~~~~~~..........#",
            "#......................#",
            "#.............C........#",
            "#............###.......#",
            "#....^^^^^^^^^^^^^....E#",
            "########################",
        ],
        platforms: [],
    }
    3 => {
        index: 3,
        name: "Shuttle Bay",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "########################",
            "#...vvvvvv.C..vvvvvv...#",
            "#......................#",
            "#..........*...........#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#....^^^^^^^^^^^^^^...E#",
            "########################",
        ],
        platforms: [
            { y: 6, min_x: 3, max_x: 16, width: 4, phase_bias: 0 },
        ],
    }
    4 => {
        index: 4,
        name: "Sawtooth Corridor",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "########################",
            "#.......vvv.C...vvv....#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#...^^^.....^^^..*..^^E#",
            "########################",
        ],
        platforms: [],
    }
    5 => {
        index: 5,
        name: "Counter-Flow",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "####>>>>########>>>>####",
            "#.........vv...........#",
            "#......................#",
            "#......................#",
            "#.......~~~~...........#",
            "#...........*..........#",
            "#......................#",
            "#......................#",
            "#....^^^^..C..^^^^....E#",
            "####>>>>########>>>>####",
        ],
        platforms: [],
    }
    6 => {
        index: 6,
        name: "Pendulum Vault",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "########################",
            "#...vvvvvv....vvvv.....#",
            "#......................#",
            "#..........*...........#",
            "#..............~~~~....#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#....^^^^^^..C..^^^^..E#",
            "########################",
        ],
        platforms: [
            { y: 6, min_x: 3, max_x: 12, width: 4, phase_bias: 3 },
        ],
    }
    _ => {
        index: 7,
        name: "Polarity Core",
        spawn_x: 2,
        spawn_y: 8,
        rows: [
            "####>>>>################",
            "#........vvvv..........#",
            "#......................#",
            "#...............*......#",
            "#.......~~~~...........#",
            "#......................#",
            "#......................#",
            "#......................#",
            "#....^^^^..C..^^^^^^..G#",
            "########################",
        ],
        platforms: [
            { y: 6, min_x: 12, max_x: 17, width: 4, phase_bias: 1 },
        ],
    }
}

# ---------------------------------------------------------------------------
# Grid, Moving Platforms, and Tile Queries
# ---------------------------------------------------------------------------

platform_x_at : MovingPlat, U64, U64 -> U64
platform_x_at = |plat, seed, tick| {
    span = RocNum.sub_floor(plat.max_x, plat.min_x)
    if span == 0 {
        plat.min_x
    } else {
        cycle = span * 2
        offset = (seed + plat.phase_bias + tick) % cycle
        pos = if offset <= span { offset } else { cycle - offset }
        plat.min_x + pos
    }
}

on_moving_platform : RoomDef, U64, U64, U64, U64 -> Bool
on_moving_platform = |rdef, seed, tick, x, y| {
    List.any(rdef.platforms, |plat| {
        if plat.y != y {
            Bool.False
        } else {
            px = platform_x_at(plat, seed, tick)
            x >= px and x < px + plat.width
        }
    })
}

platform_dx_under : RoomDef, U64, U64, U64, U64 -> I64
platform_dx_under = |rdef, seed, tick, x, support_y| {
    List.fold(rdef.platforms, 0.I64, |acc, plat| {
        if acc != 0 or plat.y != support_y {
            acc
        } else {
            px_now = platform_x_at(plat, seed, tick)
            if x >= px_now and x < px_now + plat.width {
                px_next = platform_x_at(plat, seed, tick + 1)
                if px_next > px_now {
                    1
                } else if px_next < px_now {
                    -1
                } else {
                    0
                }
            } else {
                0
            }
        }
    })
}

static_byte_at : RoomDef, U64, U64 -> U8
static_byte_at = |rdef, x, y| {
    if x >= room_width or y >= room_height {
        35 # '#'
    } else {
        match List.get(rdef.rows, y) {
            Err(_) => 35
            Ok(row) => List.get(Str.to_utf8(row), x) ?? 35
        }
    }
}

is_solid_byte : U8 -> Bool
is_solid_byte = |b| b == 35 or b == 60 or b == 62 # '#', '<', '>'

is_spike_byte : U8 -> Bool
is_spike_byte = |b| b == 94 or b == 118 or b == 88 # '^', 'v', 'X'

is_solid_at : RoomDef, U64, U64, U64, U64 -> Bool
is_solid_at = |rdef, seed, tick, x, y| {
    if x >= room_width or y >= room_height {
        Bool.True
    } else if is_solid_byte(static_byte_at(rdef, x, y)) {
        Bool.True
    } else {
        on_moving_platform(rdef, seed, tick, x, y)
    }
}

support_y_for : U64, Bool -> U64
support_y_for = |y, grav_down| {
    if grav_down {
        y + 1
    } else {
        RocNum.sub_floor(y, 1)
    }
}

is_grounded : Model -> Bool
is_grounded = |m| {
    rdef = room_def(m.room)
    if m.gravity_down {
        is_solid_at(rdef, m.seed, m.ticks, m.player_x, m.player_y + 1)
    } else if m.player_y == 0 {
        Bool.True
    } else {
        is_solid_at(rdef, m.seed, m.ticks, m.player_x, m.player_y - 1)
    }
}

conveyor_dx_under : RoomDef, U64, U64, Bool -> I64
conveyor_dx_under = |rdef, x, y, grav_down| {
    sy = support_y_for(y, grav_down)
    b = static_byte_at(rdef, x, sy)
    if b == 60 {
        -1
    } else if b == 62 {
        1
    } else {
        0
    }
}

apply_dx : RoomDef, U64, U64, U64, U64, I64 -> U64
apply_dx = |rdef, seed, tick, x, y, dx| {
    if dx < 0 {
        if x == 0 {
            0
        } else if is_solid_at(rdef, seed, tick, x - 1, y) {
            x
        } else {
            x - 1
        }
    } else if dx > 0 {
        if x + 1 >= room_width {
            x
        } else if is_solid_at(rdef, seed, tick, x + 1, y) {
            x
        } else {
            x + 1
        }
    } else {
        x
    }
}

world_x : U64, U64 -> I64
world_x = |room, x| U64.to_i64_wrap(room * room_width + x)

make_frame : U64, U64, U64, U64, Str -> Overlay.Frame
make_frame = |tick, room, x, y, state| {
    tick,
    x: world_x(room, x),
    y: U64.to_i64_wrap(y),
    state,
}

# ---------------------------------------------------------------------------
# Initialization & Score / Overlay Lifecycle
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |raw_seed| {
    seed = normalize_seed(raw_seed)
    r0 = room_def(0)
    f0 = make_frame(0, 0, r0.spawn_x, r0.spawn_y, "down")
    {
        seed,
        base_seed: seed,
        room: 0,
        rooms_cleared: 0,
        player_x: r0.spawn_x,
        player_y: r0.spawn_y,
        gravity_down: Bool.True,
        line_cooldown: 0,
        checkpoint_room: 0,
        checkpoint_x: r0.spawn_x,
        checkpoint_y: r0.spawn_y,
        checkpoint_down: Bool.True,
        trinket_mask: 0,
        ticks: 0,
        flips: 0,
        deaths: 0,
        total_deaths: 0,
        attempt: 1,
        score: 0,
        best_score: 0,
        best_ticks: 0,
        best_deaths: 0,
        best_trinkets: 0,
        clears: 0,
        over: Bool.False,
        won: Bool.False,
        phase: "playing",
        current_frames: [f0],
        timeline: Overlay.empty,
        command_log: [],
        inspect: "",
        notice: "Room 1/8 Polarity Lab: left/right move, flip reverses gravity when grounded.",
        difficulty: "normal",
    }
}

stdio_init : U64 -> Model
stdio_init = init

compute_score : U64, U64, U64, U64, Bool -> U64
compute_score = |rooms_cleared, trinkets, deaths, ticks, won| {
    base = rooms_cleared * 100 + trinkets * 250
    win_bonus = if won {
        eff_ticks = RocNum.sub_floor(600, RocNum.min_u64(ticks, 600))
        eff_deaths = RocNum.sub_floor(300, RocNum.min_u64(deaths * 30, 300))
        500 + eff_ticks + eff_deaths
    } else {
        0
    }
    RocNum.sub_floor(base + win_bonus, RocNum.min_u64(deaths * 15, base))
}

archive_failed_life : Model, U64, U64, U64, Str -> Overlay.Timeline
archive_failed_life = |m, fail_tick, fail_x, fail_y, cause| {
    attempt : Overlay.Attempt
    attempt = {
        attempt_id: "a${m.attempt.to_str()}",
        player_id: "p1",
        label: "Life #${m.attempt.to_str()} R${(m.room + 1).to_str()} (s${m.seed.to_str()})",
        seed: m.seed,
        frames: m.current_frames,
        outcome: Failed({
            tick: fail_tick,
            x: world_x(m.room, fail_x),
            y: U64.to_i64_wrap(fail_y),
            cause,
        }),
    }
    Overlay.add_attempt(m.timeline, attempt)
}

archive_current_run : Model, Str -> Overlay.Timeline
archive_current_run = |m, reason| {
    if List.len(m.current_frames) <= 1 and !m.won {
        m.timeline
    } else {
        outcome : Overlay.Outcome
        outcome = if m.won {
            Cleared
        } else {
            Failed({
                tick: m.ticks,
                x: world_x(m.room, m.player_x),
                y: U64.to_i64_wrap(m.player_y),
                cause: reason,
            })
        }
        attempt : Overlay.Attempt
        attempt = {
            attempt_id: "a${m.attempt.to_str()}",
            player_id: "p1",
            label: "Run #${m.attempt.to_str()} R${(m.room + 1).to_str()} (s${m.seed.to_str()})",
            seed: m.seed,
            frames: m.current_frames,
            outcome,
        }
        Overlay.add_attempt(m.timeline, attempt)
    }
}

effective_timeline : Model -> Overlay.Timeline
effective_timeline = |m| {
    if m.won {
        m.timeline
    } else if List.len(m.current_frames) == 0 {
        m.timeline
    } else {
        attempt : Overlay.Attempt
        attempt = {
            attempt_id: "a${m.attempt.to_str()}",
            player_id: "p1",
            label: "Live #${m.attempt.to_str()} R${(m.room + 1).to_str()} (s${m.seed.to_str()})",
            seed: m.seed,
            frames: m.current_frames,
            outcome: Cleared,
        }
        Overlay.add_attempt(m.timeline, attempt)
    }
}

log_cmd : Model, Str -> List(Str)
log_cmd = |m, canonical| {
    if List.len(m.command_log) >= max_command_log {
        m.command_log
    } else {
        List.append(m.command_log, canonical)
    }
}

# ---------------------------------------------------------------------------
# Core Tick Physics & Interactions
# ---------------------------------------------------------------------------

step_once : Model, I64, Bool, Str -> Model
step_once = |m, move_dx, want_flip, canonical_cmd| {
    if m.over {
        { ..m, notice: "Run already cleared! Use [reset] or [seed <n>] to play again." }
    } else if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "ERROR: command tape full (${max_command_log.to_str()}). Use [reset]." }
    } else {
        rdef = room_def(m.room)
        grounded_now = is_grounded(m)
        if want_flip and !grounded_now {
            { ..m, notice: "Mid-air: cannot flip! Land on a surface or hit a gravity line (~)." }
        } else {
            grav_after_flip = if want_flip { !m.gravity_down } else { m.gravity_down }
            flips_after_flip = if want_flip { m.flips + 1 } else { m.flips }
            next_tick = m.ticks + 1

            # Conveyor and moving platform carry when grounded before step
            carry_dx = if grounded_now and !want_flip {
                conv = conveyor_dx_under(rdef, m.player_x, m.player_y, m.gravity_down)
                sy = support_y_for(m.player_y, m.gravity_down)
                pdx = platform_dx_under(rdef, m.seed, m.ticks, m.player_x, sy)
                conv + pdx
            } else {
                0.I64
            }

            # Apply player horizontal intent, then conveyor/platform carry
            x_after_player = apply_dx(rdef, m.seed, next_tick, m.player_x, m.player_y, move_dx)
            x1 = apply_dx(rdef, m.seed, next_tick, x_after_player, m.player_y, carry_dx)

            # Vertical movement under current gravity polarity
            y1 = if grav_after_flip {
                if m.player_y + 1 < room_height and !is_solid_at(rdef, m.seed, next_tick, x1, m.player_y + 1) {
                    m.player_y + 1
                } else {
                    m.player_y
                }
            } else {
                if m.player_y > 0 and !is_solid_at(rdef, m.seed, next_tick, x1, m.player_y - 1) {
                    m.player_y - 1
                } else {
                    m.player_y
                }
            }

            tile = static_byte_at(rdef, x1, y1)
            next_log = log_cmd(m, canonical_cmd)

            if is_spike_byte(tile) {
                # Lethal spike hit: archive death ghost and respawn at checkpoint
                cause = "spike_r${(m.room + 1).to_str()}"
                death_frame = make_frame(next_tick, m.room, x1, y1, "dead")
                with_death = { ..m, current_frames: List.append(m.current_frames, death_frame) }
                next_tl = archive_failed_life(with_death, next_tick, x1, y1, cause)
                cp_frame = make_frame(next_tick, m.checkpoint_room, m.checkpoint_x, m.checkpoint_y, if m.checkpoint_down { "down" } else { "up" })
                next_deaths = m.deaths + 1
                next_score = compute_score(m.rooms_cleared, count_trinkets(m.trinket_mask), next_deaths, next_tick, Bool.False)
                {
                    ..m,
                    room: m.checkpoint_room,
                    player_x: m.checkpoint_x,
                    player_y: m.checkpoint_y,
                    gravity_down: m.checkpoint_down,
                    line_cooldown: 0,
                    ticks: next_tick,
                    flips: flips_after_flip,
                    deaths: next_deaths,
                    total_deaths: m.total_deaths + 1,
                    attempt: m.attempt + 1,
                    score: next_score,
                    current_frames: [cp_frame],
                    timeline: next_tl,
                    command_log: next_log,
                    inspect: "",
                    notice: "SPIKE! Death #${next_deaths.to_str()} logged to ghost stack; respawned at Room ${(m.checkpoint_room + 1).to_str()} checkpoint.",
                }
            } else {
                # Mid-air gravity line '~' (126) auto-flips polarity
                hit_line = tile == 126 and m.line_cooldown == 0
                grav_final = if hit_line { !grav_after_flip } else { grav_after_flip }
                flips_final = if hit_line { flips_after_flip + 1 } else { flips_after_flip }
                next_cd = if tile == 126 { 1 } else { 0 }

                # Collectible shiny trinket '*' (42)
                got_trinket = tile == 42 and !has_trinket(m.trinket_mask, m.room)
                next_mask = if got_trinket { set_trinket(m.trinket_mask, m.room) } else { m.trinket_mask }
                trinket_total = count_trinkets(next_mask)

                # Checkpoint 'C' (67)
                hit_cp = tile == 67 and (m.checkpoint_room != m.room or m.checkpoint_x != x1 or m.checkpoint_y != y1 or m.checkpoint_down != grav_final)
                cp_room = if tile == 67 { m.room } else { m.checkpoint_room }
                cp_x = if tile == 67 { x1 } else { m.checkpoint_x }
                cp_y = if tile == 67 { y1 } else { m.checkpoint_y }
                cp_down = if tile == 67 { grav_final } else { m.checkpoint_down }

                # Exit 'E' (69) -> next room
                if tile == 69 and m.room + 1 < total_rooms {
                    next_room = m.room + 1
                    nrdef = room_def(next_room)
                    next_cleared = RocNum.max_u64(m.rooms_cleared, next_room)
                    next_score = compute_score(next_cleared, trinket_total, m.deaths, next_tick, Bool.False)
                    next_best_score = RocNum.max_u64(m.best_score, next_score)
                    next_best_trinkets = RocNum.max_u64(m.best_trinkets, trinket_total)
                    frame = make_frame(next_tick, next_room, nrdef.spawn_x, nrdef.spawn_y, "room_enter")
                    {
                        ..m,
                        room: next_room,
                        rooms_cleared: next_cleared,
                        player_x: nrdef.spawn_x,
                        player_y: nrdef.spawn_y,
                        gravity_down: Bool.True,
                        line_cooldown: 0,
                        checkpoint_room: next_room,
                        checkpoint_x: nrdef.spawn_x,
                        checkpoint_y: nrdef.spawn_y,
                        checkpoint_down: Bool.True,
                        trinket_mask: next_mask,
                        ticks: next_tick,
                        flips: flips_final,
                        score: next_score,
                        best_score: next_best_score,
                        best_trinkets: next_best_trinkets,
                        current_frames: List.append(m.current_frames, frame),
                        command_log: next_log,
                        inspect: "",
                        notice: "Entered Room ${(next_room + 1).to_str()}/8: ${nrdef.name}! Checkpoint set.",
                    }
                } else if tile == 71 {
                    # Goal Beacon 'G' (71) -> Victory!
                    next_cleared = total_rooms
                    final_score = compute_score(next_cleared, trinket_total, m.deaths, next_tick, Bool.True)
                    win_frame = make_frame(next_tick, m.room, x1, y1, "won")
                    frames_done = List.append(m.current_frames, win_frame)
                    won_attempt : Overlay.Attempt
                    won_attempt = {
                        attempt_id: "a${m.attempt.to_str()}",
                        player_id: "p1",
                        label: "CLEAR #${m.attempt.to_str()} (${trinket_total.to_str()}/8* ${m.deaths.to_str()}d)",
                        seed: m.seed,
                        frames: frames_done,
                        outcome: Cleared,
                    }
                    next_tl = Overlay.add_attempt(m.timeline, won_attempt)
                    next_best_score = RocNum.max_u64(m.best_score, final_score)
                    next_best_trinkets = RocNum.max_u64(m.best_trinkets, trinket_total)
                    next_best_ticks = if m.clears == 0 { next_tick } else { RocNum.min_u64(m.best_ticks, next_tick) }
                    next_best_deaths = if m.clears == 0 { m.deaths } else { RocNum.min_u64(m.best_deaths, m.deaths) }
                    {
                        ..m,
                        rooms_cleared: next_cleared,
                        player_x: x1,
                        player_y: y1,
                        gravity_down: grav_final,
                        line_cooldown: next_cd,
                        checkpoint_room: cp_room,
                        checkpoint_x: cp_x,
                        checkpoint_y: cp_y,
                        checkpoint_down: cp_down,
                        trinket_mask: next_mask,
                        ticks: next_tick,
                        flips: flips_final,
                        score: final_score,
                        best_score: next_best_score,
                        best_ticks: next_best_ticks,
                        best_deaths: next_best_deaths,
                        best_trinkets: next_best_trinkets,
                        clears: m.clears + 1,
                        over: Bool.True,
                        won: Bool.True,
                        phase: "won",
                        current_frames: frames_done,
                        timeline: next_tl,
                        command_log: next_log,
                        inspect: "",
                        notice: "CLEAR! All 8 rooms beat in ${next_tick.to_str()}t, ${m.deaths.to_str()} deaths, ${trinket_total.to_str()}/8 trinkets. Score ${final_score.to_str()}!",
                    }
                } else {
                    next_score = compute_score(m.rooms_cleared, trinket_total, m.deaths, next_tick, Bool.False)
                    next_best_score = RocNum.max_u64(m.best_score, next_score)
                    next_best_trinkets = RocNum.max_u64(m.best_trinkets, trinket_total)
                    f_state = if hit_line {
                        "line_flip"
                    } else if want_flip {
                        "flip"
                    } else if got_trinket {
                        "trinket"
                    } else if hit_cp {
                        "checkpoint"
                    } else if grav_final {
                        "down"
                    } else {
                        "up"
                    }
                    frame = make_frame(next_tick, m.room, x1, y1, f_state)
                    msg = if got_trinket {
                        "TRINKET! Collected ${trinket_total.to_str()}/8 (+250 pts)."
                    } else if hit_line {
                        "GRAVITY LINE! Polarity auto-flipped to ${if grav_final { "DOWN (+1)" } else { "UP (-1)" }}."
                    } else if hit_cp {
                        "CHECKPOINT activated at Room ${(m.room + 1).to_str()} (${x1.to_str()},${y1.to_str()})."
                    } else if want_flip {
                        "Flipped polarity to ${if grav_final { "DOWN (+1)" } else { "UP (-1)" }}."
                    } else {
                        "R${(m.room + 1).to_str()} (${x1.to_str()},${y1.to_str()}) ${if grav_final { "DOWN" } else { "UP" }} t${next_tick.to_str()}"
                    }
                    {
                        ..m,
                        player_x: x1,
                        player_y: y1,
                        gravity_down: grav_final,
                        line_cooldown: next_cd,
                        checkpoint_room: cp_room,
                        checkpoint_x: cp_x,
                        checkpoint_y: cp_y,
                        checkpoint_down: cp_down,
                        trinket_mask: next_mask,
                        ticks: next_tick,
                        flips: flips_final,
                        score: next_score,
                        best_score: next_best_score,
                        best_trinkets: next_best_trinkets,
                        current_frames: List.append(m.current_frames, frame),
                        command_log: next_log,
                        inspect: "",
                        notice: msg,
                    }
                }
            }
        }
    }
}

step_repeat : Model, I64, Str, U64 -> Model
step_repeat = |m, move_dx, canonical_cmd, remaining| {
    if remaining == 0 or m.over or List.len(m.command_log) >= max_command_log {
        m
    } else {
        prev_deaths = m.deaths
        prev_room = m.room
        after = step_once(m, move_dx, Bool.False, canonical_cmd)
        # Stop multi-step repeat immediately on death or room transition so player regains control
        if after.deaths != prev_deaths or after.room != prev_room or after.over {
            after
        } else {
            step_repeat(after, move_dx, canonical_cmd, remaining - 1)
        }
    }
}

restart_run : Model, U64, Str, Str -> Model
restart_run = |m, new_seed, canonical_cmd, reason| {
    if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "ERROR: command tape full." }
    } else {
        next_tl = if m.won { m.timeline } else { archive_current_run(m, reason) }
        r0 = room_def(0)
        f0 = make_frame(0, 0, r0.spawn_x, r0.spawn_y, "down")
        next_attempt = m.attempt + 1
        {
            ..m,
            seed: new_seed,
            room: 0,
            rooms_cleared: 0,
            player_x: r0.spawn_x,
            player_y: r0.spawn_y,
            gravity_down: Bool.True,
            line_cooldown: 0,
            checkpoint_room: 0,
            checkpoint_x: r0.spawn_x,
            checkpoint_y: r0.spawn_y,
            checkpoint_down: Bool.True,
            trinket_mask: 0,
            ticks: 0,
            flips: 0,
            deaths: 0,
            attempt: next_attempt,
            score: 0,
            over: Bool.False,
            won: Bool.False,
            phase: "playing",
            current_frames: [f0],
            timeline: next_tl,
            command_log: log_cmd(m, canonical_cmd),
            inspect: "",
            notice: "Attempt #${next_attempt.to_str()} started on seed ${new_seed.to_str()} (best score ${m.best_score.to_str()}, clears ${m.clears.to_str()}).",
        }
    }
}

# ---------------------------------------------------------------------------
# Command Parsing & Update
# ---------------------------------------------------------------------------

to_lower_ascii : Str -> Str
to_lower_ascii = |raw| {
    bytes = List.map(Str.to_utf8(raw), |b| {
        if b >= 65 and b <= 90 { b + 32 } else { b }
    })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => raw
    }
}

parse_canonical_u64 : Str -> Try(U64, [Invalid])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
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
id_cohort_base_update = |m, _actor, raw_input| {
    trimmed = Str.trim(raw_input)
    lower = to_lower_ascii(trimmed)
    parts = List.keep_if(Str.split_on(lower, " "), |p| p != "")
    match parts {
        [] => { ..m, notice: "ERROR: empty command. Try left, right, flip, wait, help." }
        ["left"] | ["l"] | ["a"] | ["h"] => step_once(m, -1, Bool.False, "left")
        ["right"] | ["d"] => step_once(m, 1, Bool.False, "right")
        ["r"] => {
            # Single-letter 'r' is right movement when playing, or reset if already won
            if m.over { restart_run(m, m.seed, "reset", "reset") } else { step_once(m, 1, Bool.False, "right") }
        }
        ["left", n_str] | ["l", n_str] | ["a", n_str] => {
            match parse_canonical_u64(n_str) {
                Ok(n) => if n >= 1 and n <= max_repeat_steps {
                    step_repeat(m, -1, "left", n)
                } else {
                    { ..m, notice: "ERROR: repeat count must be 1..${max_repeat_steps.to_str()}." }
                }
                Err(_) => { ..m, notice: "ERROR: invalid repeat count '${n_str}'." }
            }
        }
        ["right", n_str] | ["r", n_str] | ["d", n_str] => {
            match parse_canonical_u64(n_str) {
                Ok(n) => if n >= 1 and n <= max_repeat_steps {
                    step_repeat(m, 1, "right", n)
                } else {
                    { ..m, notice: "ERROR: repeat count must be 1..${max_repeat_steps.to_str()}." }
                }
                Err(_) => { ..m, notice: "ERROR: invalid repeat count '${n_str}'." }
            }
        }
        ["flip"] | ["f"] | ["space"] | ["up"] | ["down"] | ["w"] | ["s"] => step_once(m, 0, Bool.True, "flip")
        ["wait"] | ["tick"] | ["step"] | ["."] => step_once(m, 0, Bool.False, "wait")
        ["wait", n_str] | ["step", n_str] => {
            match parse_canonical_u64(n_str) {
                Ok(n) => if n >= 1 and n <= max_repeat_steps {
                    step_repeat(m, 0, "wait", n)
                } else {
                    { ..m, notice: "ERROR: repeat count must be 1..${max_repeat_steps.to_str()}." }
                }
                Err(_) => { ..m, notice: "ERROR: invalid repeat count '${n_str}'." }
            }
        }
        ["reset"] | ["retry"] | ["restart"] => restart_run(m, m.seed, "reset", "reset")
        ["seed", arg] => {
            match parse_canonical_u64(arg) {
                Ok(raw_s) => {
                    ns = normalize_seed(raw_s)
                    restart_run(m, ns, "seed ${ns.to_str()}", "seed_change")
                }
                Err(_) => { ..m, notice: "ERROR: seed requires a non-negative integer." }
            }
        }
        ["trace"] | ["replay"] | ["ghosts"] => {
            next_insp = if m.inspect == "trace" { "" } else { "trace" }
            { ..m, inspect: next_insp, notice: "Toggled death-ghost replay overlay trace." }
        }
        ["rooms"] | ["map"] => {
            next_insp = if m.inspect == "rooms" { "" } else { "rooms" }
            { ..m, inspect: next_insp, notice: "Toggled 8-room progress & trinket map." }
        }
        ["records"] => {
            next_insp = if m.inspect == "records" { "" } else { "records" }
            { ..m, inspect: next_insp, notice: "Toggled raw JSON records export." }
        }
        ["help"] | ["?"] | ["legend"] => {
            next_insp = if m.inspect == "help" { "" } else { "help" }
            { ..m, inspect: next_insp, notice: "Toggled controls & tile legend." }
        }
        ["back"] | ["look"] | ["board"] | ["close"] => {
            { ..m, inspect: "", notice: "Returned to Room ${(m.room + 1).to_str()}/8." }
        }
        _ => { ..m, notice: "ERROR: unknown command '${trimmed}'. Try left, right, flip, wait, trace, rooms, reset, help." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, cmd| update(m, 1, cmd)

# ---------------------------------------------------------------------------
# View & Layout (Escape-Free ASCII, <= 78 columns)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "rooms" {
        view_rooms(m)
    } else if m.inspect == "trace" {
        view_trace(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = view

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

clip_78 : Str -> Str
clip_78 = |line| {
    bytes = Str.to_utf8(line)
    if List.len(bytes) <= 78 {
        line
    } else {
        match Str.from_utf8(List.take_first(bytes, 78)) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

render_cell : Model, RoomDef, U64, U64 -> Str
render_cell = |m, rdef, x, y| {
    if x == m.player_x and y == m.player_y {
        if m.gravity_down { "V" } else { "A" }
    } else if on_moving_platform(rdef, m.seed, m.ticks, x, y) {
        "="
    } else {
        b = static_byte_at(rdef, x, y)
        if b == 42 and has_trinket(m.trinket_mask, m.room) {
            "."
        } else {
            match Str.from_utf8([b]) {
                Ok(s) => s
                Err(_) => "."
            }
        }
    }
}

render_row : Model, RoomDef, U64 -> Str
render_row = |m, rdef, y| {
    cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23]
    Str.join_with(List.map(cols, |x| render_cell(m, rdef, x, y)), "")
}

hud_side_line : Model, RoomDef, U64 -> Str
hud_side_line = |m, rdef, y| match y {
    0 => "Room ${(m.room + 1).to_str()}/8: ${rdef.name}"
    1 => "Gravity: ${if m.gravity_down { "DOWN (+1) [V]" } else { "UP (-1) [A]" }}"
    2 => "Surface: ${if is_grounded(m) { "GROUNDED (flip OK)" } else { "MID-AIR (no flip)" }}"
    3 => "Pos: (${m.player_x.to_str()},${m.player_y.to_str()})  Tick: ${m.ticks.to_str()}"
    4 => "Trinkets: ${count_trinkets(m.trinket_mask).to_str()}/8  Flips: ${m.flips.to_str()}"
    5 => "Deaths: ${m.deaths.to_str()} (total ${m.total_deaths.to_str()})"
    6 => "Checkpoint: R${(m.checkpoint_room + 1).to_str()} (${m.checkpoint_x.to_str()},${m.checkpoint_y.to_str()})"
    7 => "Score: ${m.score.to_str()}  Best: ${m.best_score.to_str()}"
    8 => "Ghosts: ${Overlay.attempt_count(m.timeline).to_str()}  Clears: ${m.clears.to_str()}"
    _ => "Legend: V/A=You ^v=Spike ~=Line *=Gem"
}

buttons_line : Model -> Str
buttons_line = |m| {
    if m.inspect != "" {
        "Buttons: [back] [rooms] [trace] [records] [help]"
    } else if m.over {
        "Buttons: [reset] [trace] [rooms] [records] [help]"
    } else {
        "Buttons: [left] [right] [flip] [wait] [rooms] [trace] [reset] [help]"
    }
}

view_main : Model -> Str
view_main = |m| {
    rdef = room_def(m.room)
    header = "=== GRAVITY FLIP === Seed ${m.seed.to_str()} | R${(m.room + 1).to_str()}/8 | ${if m.won { "CLEARED!" } else { "PLAYING" }}"
    row_indices = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    grid_lines = List.map(row_indices, |y| {
        "${render_row(m, rdef, y)}  | ${hud_side_line(m, rdef, y)}"
    })
    lines = List.concat(
        [header],
        List.concat(grid_lines, ["> ${m.notice}", buttons_line(m)]),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_rooms : Model -> Str
view_rooms = |m| {
    header = "=== GRAVITY FLIP: 8 LINKED ROOMS === (Best ${m.best_score.to_str()}, Clears ${m.clears.to_str()})"
    rows = List.map([0, 1, 2, 3, 4, 5, 6, 7], |idx| {
        rd = room_def(idx)
        cur = if idx == m.room { ">" } else { " " }
        got = if has_trinket(m.trinket_mask, idx) { "[*]" } else { "[ ]" }
        clr = if idx < m.rooms_cleared or m.won { "CLEARED" } else if idx == m.room { "ACTIVE " } else { "LOCKED " }
        "${cur} R${(idx + 1).to_str()} ${RocText.pad_right(rd.name, 19)} ${got} ${clr}"
    })
    lines = List.concat([header], List.concat(rows, ["> ${m.notice}", buttons_line(m)]))
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_trace : Model -> Str
view_trace = |m| {
    tl = effective_timeline(m)
    dur = Overlay.duration_ticks(tl)
    markers = Overlay.failure_markers(tl, dur)
    header = "=== DEATH-GHOST REPLAY OVERLAY (dur=${dur.to_str()}t, attempts=${Overlay.attempt_count(tl).to_str()}) ==="
    att_lines = List.map(tl.attempts, |att| {
        out_s = match att.outcome {
            Cleared => "CLEARED"
            Failed(info) => "DEAD:${info.cause}@t${info.tick.to_str()}"
        }
        "  ${att.attempt_id}: ${att.label} f=${List.len(att.frames).to_str()} ${out_s}"
    })
    mk_lines = if List.len(markers) == 0 {
        ["  Death markers: none yet"]
    } else {
        List.map(markers, |mk| {
            "  X ${mk.attempt_id} t${mk.tick.to_str()} (${I64.to_str(mk.x)},${I64.to_str(mk.y)}) ${mk.cause}"
        })
    }
    lines = List.concat([header], List.concat(att_lines, List.concat(mk_lines, ["> ${m.notice}", buttons_line(m)])))
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        "=== GRAVITY FLIP: HELP & LEGEND ===",
        "No jump! Flip polarity (Down +1 / Up -1) while grounded or via ~ lines.",
        "Commands: left/a [n], right/d [n], flip/f/space, wait/. [n]",
        "          rooms/map, trace/replay, records, reset, seed <n>, back",
        "Tiles: V/A = Player (Down/Up)  # = Wall  < > = Conveyors  = = Moving Plat",
        "       ^ v X = Lethal Spikes   ~ = Auto-Flip Line  C = Checkpoint",
        "       * = Shiny Trinket (+250)  E = Next Room  G = Goal Beacon (R8)",
        "> ${m.notice}",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

# ---------------------------------------------------------------------------
# JSON Export (records + app_result + id.replay-overlay/v1)
# ---------------------------------------------------------------------------

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 {
            List.concat(out, [92, 34])
        } else if b == 92 {
            List.concat(out, [92, 92])
        } else if b == 10 {
            List.concat(out, [92, 110])
        } else if b == 13 {
            List.concat(out, [92, 114])
        } else if b == 9 {
            List.concat(out, [92, 116])
        } else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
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
    trinkets = count_trinkets(m.trinket_mask)
    overlay_json = Overlay.encode_json(effective_timeline(m))
    grav_str = if m.gravity_down { "down" } else { "up" }
    summary = "Gravity Flip seed ${m.seed.to_str()}, room ${(m.room + 1).to_str()}/8, ticks ${m.ticks.to_str()}, deaths ${m.deaths.to_str()}, trinkets ${trinkets.to_str()}/8, score ${m.score.to_str()} (${m.phase})"
    app_result = Str.join_with([
        "{\"app_id\":\"gravity-flip\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"gravity-flip\"",
        "\"seed\":${m.seed.to_str()}",
        "\"base_seed\":${m.base_seed.to_str()}",
        "\"attempt\":${m.attempt.to_str()}",
        "\"phase\":${json_quote(m.phase)}",
        "\"over\":${if m.over { "true" } else { "false" }}",
        "\"won\":${if m.won { "true" } else { "false" }}",
        "\"room\":${m.room.to_str()}",
        "\"rooms_cleared\":${m.rooms_cleared.to_str()}",
        "\"rooms_total\":${total_rooms.to_str()}",
        "\"ticks\":${m.ticks.to_str()}",
        "\"flips\":${m.flips.to_str()}",
        "\"deaths\":${m.deaths.to_str()}",
        "\"total_deaths\":${m.total_deaths.to_str()}",
        "\"gravity\":${json_quote(grav_str)}",
        "\"grounded\":${if is_grounded(m) { "true" } else { "false" }}",
        "\"player_x\":${m.player_x.to_str()}",
        "\"player_y\":${m.player_y.to_str()}",
        "\"checkpoint_room\":${m.checkpoint_room.to_str()}",
        "\"checkpoint_x\":${m.checkpoint_x.to_str()}",
        "\"checkpoint_y\":${m.checkpoint_y.to_str()}",
        "\"trinkets\":${trinkets.to_str()}",
        "\"trinkets_total\":${total_rooms.to_str()}",
        "\"trinket_mask\":${m.trinket_mask.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"best_score\":${m.best_score.to_str()}",
        "\"best_ticks\":${m.best_ticks.to_str()}",
        "\"best_deaths\":${m.best_deaths.to_str()}",
        "\"best_trinkets\":${m.best_trinkets.to_str()}",
        "\"clears\":${m.clears.to_str()}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (GF1:<base_seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

valid_tape_cmd : Str -> Bool
valid_tape_cmd = |cmd| match Str.split_on(cmd, " ") {
    ["left"] | ["right"] | ["flip"] | ["wait"] | ["reset"] => Bool.True
    ["seed", arg] => match parse_canonical_u64(arg) {
        Ok(n) => n < seed_mod
        Err(_) => Bool.False
    }
    _ => Bool.False
}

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
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "GF1:${m.base_seed.to_str()}:${count.to_str()}:${tape}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    match Str.split_on(raw, ":") {
        ["GF1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_mod or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| !valid_tape_cmd(c)) {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, { model: init(seed), ok: Bool.True }, |acc, cmd| {
                                if !acc.ok {
                                    acc
                                } else {
                                    before_len = List.len(acc.model.command_log)
                                    after = update(acc.model, 1, cmd)
                                    after_len = List.len(after.command_log)
                                    last = if after_len == 0 { "" } else { List.get(after.command_log, after_len - 1) ?? "" }
                                    logged = after_len == before_len + 1 and last == cmd
                                    { model: after, ok: logged }
                                }
                            })
                            m = replayed.model
                            reachable = replayed.ok and
                                m.base_seed == seed and
                                m.room < total_rooms and
                                m.rooms_cleared <= total_rooms and
                                count_trinkets(m.trinket_mask) <= total_rooms and
                                m.attempt <= count + 1
                            if reachable { m } else { init(0) }
                        }
                    }
                }
                _ => init(0)
            }
        }
        _ => init(0)
    }
}

# ---------------------------------------------------------------------------
# Test Helpers & Comprehensive Expect Suite (>= 25 Tests)
# ---------------------------------------------------------------------------

play_cmds : Model, List(Str) -> Model
play_cmds = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

escape_free : Str -> Bool
escape_free = |text| !List.any(Str.to_utf8(text), |b| b == 27)

all_lines_fit : Str, U64 -> Bool
all_lines_fit = |text, max_cols| {
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= max_cols)
}

# Wait until moving platform covers target_x in current room (bounded helper for tests)
wait_for_plat : Model, U64, U64 -> Model
wait_for_plat = |m, target_x, max_w| {
    rdef = room_def(m.room)
    if max_w == 0 or on_moving_platform(rdef, m.seed, m.ticks + 4, target_x, 6) {
        m
    } else {
        wait_for_plat(update(m, 1, "wait"), target_x, max_w - 1)
    }
}

# 1. Initial state & grounded check in Room 1
expect {
    m = init(42)
    m.seed == 42 and m.room == 0 and m.player_x == 2 and m.player_y == 8 and m.gravity_down and is_grounded(m) and !m.over
}

# 2. Seed normalization wraps mod 1_000_000
expect {
    m = init(1000042)
    m.seed == 42 and m.base_seed == 42
}

# 3. Grounded flip reverses polarity and begins rising toward ceiling
expect {
    m0 = init(0)
    m1 = update(m0, 1, "flip")
    !m1.gravity_down and m1.player_y == 7 and m1.flips == 1 and !is_grounded(m1)
}

# 4. Mid-air flip is strictly refused (no jump / no air-flip)
expect {
    m0 = init(0)
    m1 = update(m0, 1, "flip") # now mid-air at y=7
    m2 = update(m1, 1, "flip") # refused!
    !m2.gravity_down and m2.player_y == 7 and m2.flips == 1 and m2.ticks == 1 and Str.contains(m2.notice, "Mid-air")
}

# 5. Falling to ceiling grounds the player so they can flip back Down
expect {
    m = play_cmds(init(0), ["flip", "wait 6"])
    m.player_y == 1 and !m.gravity_down and is_grounded(m)
}

# 6. Flipping back Down from ceiling returns to floor
expect {
    m = play_cmds(init(0), ["flip", "wait 6", "flip", "wait 6"])
    m.player_y == 8 and m.gravity_down and is_grounded(m) and m.flips == 2
}

# 7. Walking into spikes kills player, increments deaths, respawns at checkpoint, and logs ghost
expect {
    m = play_cmds(init(0), ["right 3"]) # (2,8)->(3,8)->(4,8)->(5,8) which is '^'
    m.deaths == 1 and m.total_deaths == 1 and m.player_x == 2 and m.player_y == 8 and Overlay.failed_count(m.timeline) == 1
}

# 8. Collecting Room 1 trinket awards +250 score and sets trinket bit 0
expect {
    m = play_cmds(init(0), ["right", "flip", "wait 6", "right 5"])
    has_trinket(m.trinket_mask, 0) and count_trinkets(m.trinket_mask) == 1 and m.score >= 250
}

# 9. Activating checkpoint in Room 1 updates respawn coordinates and persists across death
expect {
    m_cp = play_cmds(init(0), ["right", "flip", "wait 6", "right 8", "flip", "wait 6"]) # lands at (11,8) 'C'
    m_dead = play_cmds(m_cp, ["right 3"]) # hits spike at (14,8)
    m_cp.checkpoint_x == 11 and m_cp.checkpoint_y == 8 and m_dead.deaths == 1 and m_dead.player_x == 11 and m_dead.player_y == 8
}

# 10. Trinket persists even after dying on spikes
expect {
    m = play_cmds(init(0), ["right", "flip", "wait 6", "right 8", "flip", "wait 6", "right 3"])
    m.deaths == 1 and has_trinket(m.trinket_mask, 0) and count_trinkets(m.trinket_mask) == 1
}

# 11. Clearing Room 1 transitions into Room 2 (Conveyor Shaft) and sets Room 2 checkpoint
expect {
    m = play_cmds(init(0), ["right", "flip", "wait 6", "right 16", "flip", "wait 6", "right 3"])
    m.room == 1 and m.rooms_cleared == 1 and m.checkpoint_room == 1 and m.player_x == 2 and m.player_y == 8
}

# 12. Room 2 conveyor '>' pushes player right on wait
expect {
    r2 = play_cmds(init(0), ["right", "flip", "wait 6", "right 16", "flip", "wait 6", "right 3"])
    after_wait = update(r2, 1, "wait")
    r2.room == 1 and after_wait.player_x == 3 and after_wait.player_y == 8
}

# 13. Room 2 full clear + trinket collection enters Room 3 (Flip-Line Chasm)
expect {
    r2 = play_cmds(init(0), ["right", "flip", "wait 6", "right 16", "flip", "wait 6", "right 3"])
    # From (2,8): wait->(3,8), flip->Up->(3,1), right 2->(5,1)? wait row 1 has vvvvvv at cols 6..11; flip Down at (5,1) lands on row 4 '>>>#####' at (5,3)!
    r3 = play_cmds(r2, ["wait", "flip", "wait 6", "right 2", "flip", "wait 2", "right 5", "wait 5", "flip", "wait 6", "right 5", "flip", "wait 6", "right 3"])
    r3.room == 2 and has_trinket(r3.trinket_mask, 1)
}

# 14. Room 3 mid-air gravity line '~' auto-flips polarity from Down to Up
expect {
    m0 = { ..init(0), room: 2, player_x: 8, player_y: 1, gravity_down: Bool.False, checkpoint_room: 2, checkpoint_x: 2, checkpoint_y: 8 }
    # Flip Down at (8,1) -> (8,2), wait -> (8,3), wait -> (8,4) hits '~' and auto-flips back to Up!
    m1 = play_cmds(m0, ["flip", "wait 2"])
    m1.player_y == 4 and !m1.gravity_down and m1.flips == 2
}

# 15. Room 3 clear via gravity line under wall into Room 4 (Shuttle Bay)
expect {
    m0 = { ..init(0), room: 2, player_x: 2, player_y: 8, gravity_down: Bool.True, checkpoint_room: 2, checkpoint_x: 2, checkpoint_y: 8 }
    # (2,8)->right->(3,8)->flip->(3,1)->right 5->(8,1)->flip->(8,2)->right 6 passes under wall via '~' to (13,1)->right 6->(19,1)->flip->(19,8)->right 3->(22,8) E
    m1 = play_cmds(m0, ["right", "flip", "wait 6", "right 5", "flip", "right 6", "right 6", "flip", "wait 6", "right 3"])
    m1.room == 3 and has_trinket(m1.trinket_mask, 2)
}

# 16. Room 4 moving platform changes position over ticks and varies with seed
expect {
    r4 = room_def(3)
    p = List.get(r4.platforms, 0) ?? { y: 6, min_x: 3, max_x: 16, width: 4, phase_bias: 0 }
    x_t0 = platform_x_at(p, 0, 0)
    x_t5 = platform_x_at(p, 0, 5)
    x_s7 = platform_x_at(p, 7, 0)
    x_t0 != x_t5 and x_t0 != x_s7
}

# 17. Room 4 player lands on and rides moving platform safely across spikes
expect {
    m0 = { ..init(0), room: 3, player_x: 3, player_y: 1, gravity_down: Bool.False, checkpoint_room: 3, checkpoint_x: 2, checkpoint_y: 8 }
    m_ready = wait_for_plat(m0, 3, 40)
    m_land = play_cmds(m_ready, ["flip", "wait 4"])
    m_land.deaths == 0 and m_land.player_y == 5 and is_grounded(m_land)
}

# 18. Room 5 (Sawtooth Corridor) clear with trinket into Room 6
expect {
    m0 = { ..init(0), room: 4, player_x: 2, player_y: 8, gravity_down: Bool.True, checkpoint_room: 4, checkpoint_x: 2, checkpoint_y: 8 }
    # Flip columns: 2 -> 7 -> 11 -> 15 -> 19 -> 22 (drops directly onto E at (22,8))
    m1 = play_cmds(m0, ["flip", "wait 6", "right 5", "flip", "wait 6", "right 4", "flip", "wait 6", "right 4", "flip", "wait 6", "right 4", "flip", "wait 6", "right 3", "flip", "wait 6"])
    m1.room == 5 and m1.deaths == 0 and has_trinket(m1.trinket_mask, 4)
}

# 19. Room 6 (Counter-Flow) clear with gravity line & trinket into Room 7
expect {
    m0 = { ..init(0), room: 5, player_x: 2, player_y: 8, gravity_down: Bool.True, checkpoint_room: 5, checkpoint_x: 2, checkpoint_y: 8 }
    # (2,8)->right->(3,8)->flip->(3,1)->right 3 (boosted to 8,1)->flip->right 5 (auto-flips on '~' to 13,1)->left->(12,1)->flip->(12,8 collecting * at 12,5)->flip->(12,1)->right 6 (boosted to 20,1)->flip->(20,8)->right 2->E
    m1 = play_cmds(m0, ["right", "flip", "wait 6", "right 3", "flip", "right 5", "left", "flip", "wait 6", "flip", "wait 6", "right 6", "flip", "wait 6", "right 2"])
    m1.room == 6 and m1.deaths == 0 and has_trinket(m1.trinket_mask, 5)
}

# 20. Room 7 (Pendulum Vault) gravity line crosses ceiling spikes into Room 8
expect {
    m0 = { ..init(0), room: 6, player_x: 13, player_y: 1, gravity_down: Bool.False, checkpoint_room: 6, checkpoint_x: 2, checkpoint_y: 8 }
    # (13,1)->flip->(13,2)->right->(14,3)->right->(15,4 '~' auto-flip Up)->right 3->(18,1)->right 2->(20,1)->flip->(20,8)->right 2->(22,8) E
    m1 = play_cmds(m0, ["flip", "right 5", "right 2", "flip", "wait 6", "right 2"])
    m1.room == 7 and m1.deaths == 0
}

# 21. Room 8 (Polarity Core) Goal Beacon 'G' triggers victory, score, clears++, and Cleared overlay attempt
expect {
    m0 = { ..init(0), room: 7, rooms_cleared: 7, player_x: 20, player_y: 8, gravity_down: Bool.True, checkpoint_room: 7, checkpoint_x: 2, checkpoint_y: 8 }
    m1 = play_cmds(m0, ["right 2"])
    m1.won and m1.over and m1.phase == "won" and m1.clears == 1 and m1.best_score > 0 and m1.best_ticks == 2 and Overlay.cleared_count(m1.timeline) == 1
}

# 22. All 8 room definitions have exact 24x10 dimensions and distinct names
expect {
    List.all([0, 1, 2, 3, 4, 5, 6, 7], |idx| {
        rd = room_def(idx)
        List.len(rd.rows) == room_height and List.all(rd.rows, |r| List.len(Str.to_utf8(r)) == room_width)
    })
}

# 23. Determinism: identical seeds & commands produce bit-identical state, snapshot, view, and records
expect {
    cmds = ["right", "flip", "wait 6", "right 8", "flip", "wait 6", "right 3"]
    a = play_cmds(init(777), cmds)
    b = play_cmds(init(777), cmds)
    snapshot(a) == snapshot(b) and records(a) == records(b) and view(a) == view(b)
}

# 24. Persistent best_score, total_deaths, and death-ghost timeline survive reset and seed change
expect {
    m1 = play_cmds(init(5), ["right 3", "reset", "seed 99"])
    m1.seed == 99 and m1.base_seed == 5 and m1.total_deaths == 1 and m1.deaths == 0 and Overlay.failed_count(m1.timeline) >= 1 and m1.attempt >= 3
}

# 25. Canonical snapshot/restore round-trip preserves full state including deaths and overlay
expect {
    m1 = play_cmds(init(123), ["right", "flip", "wait 6", "right 8", "flip", "wait 6", "right 3"])
    snap = snapshot(m1)
    restored = restore(snap)
    Str.starts_with(snap, "GF1:123:") and snapshot(restored) == snap and records(restored) == records(m1) and restored.deaths == m1.deaths
}

# 26. Malformed and tampered snapshots are rejected cleanly to init(0)
expect {
    bad_prefix = restore("XX1:123:1:right")
    bad_count = restore("GF1:123:9:right")
    bad_cmd = restore("GF1:123:1:cheat")
    forged_air_flip = restore("GF1:123:2:flip;flip") # second flip is mid-air and rejected!
    bad_seed = restore("GF1:9999999:0:")
    bad_prefix.seed == 0 and bad_count.seed == 0 and bad_cmd.seed == 0 and forged_air_flip.seed == 0 and bad_seed.seed == 0
}

# 27. records JSON contains app_result, gravity-flip app_id, and id.replay-overlay/v1 fields
expect {
    m = play_cmds(init(11), ["right 3", "right", "flip"])
    rec = records(m)
    Str.contains(rec, "\"app_id\":\"gravity-flip\"")
    and Str.contains(rec, "\"app_result\":")
    and Str.contains(rec, "\"replay_overlay\":")
    and Str.contains(rec, "\"attemptId\":")
    and Str.contains(rec, "\"playerId\":")
    and Str.contains(rec, "\"frames\":[")
    and Str.contains(rec, "\"outcome\":")
    and Str.contains(rec, "\"spike_r1\"")
}

# 28. All views (main, rooms, trace, help) are escape-free and fit within 78 columns
expect {
    m = play_cmds(init(42), ["right 3"])
    v_main = view(m)
    v_rooms = view(update(m, 1, "rooms"))
    v_trace = view(update(m, 1, "trace"))
    v_help = view(update(m, 1, "help"))
    escape_free(v_main) and all_lines_fit(v_main, 78)
    and escape_free(v_rooms) and all_lines_fit(v_rooms, 78)
    and escape_free(v_trace) and all_lines_fit(v_trace, 78)
    and escape_free(v_help) and all_lines_fit(v_help, 78)
}

# 29. Pure wants returns "{}" and unknown commands do not mutate position or log
expect {
    m0 = init(1)
    m1 = update(m0, 1, "fly_to_moon")
    wants(m0) == "{}" and m1.player_x == m0.player_x and m1.player_y == m0.player_y and List.len(m1.command_log) == 0 and Str.contains(m1.notice, "ERROR")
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
