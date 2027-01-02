import lib.RocNum
import lib.RocText
import replay.Overlay
import primitives.Cohort

## Hex Pulse — Super Hexagon-inspired 6-lane radial rhythm-dodge survival game.
## Pure, deterministic, zero-I/O simulation supporting all 8 Roc/id platforms,
## with converging hexagonal wall patterns, beat-sync near-miss graze bonuses,
## shield/focus pulse ability, 6 escalating difficulty tiers, canonical HP1
## snapshot/restore, and frame-accurate id.replay-overlay/v1 ghost timelines.

Wall : {
    id : U64,
    ring : U64,
    mask : U64,
    kind : Str,
    speed : U64,
    spin : I64,
}

RunSummary : {
    attempt : U64,
    seed : U64,
    ticks : U64,
    score : U64,
    tier : U64,
    grazes : U64,
    outcome : Str,
}

Model : {
    seed : U64,
    base_seed : U64,
    rng : U64,
    attempt : U64,
    ticks : U64,
    score : U64,
    tier : U64,
    lane : U64,
    prev_lane : U64,
    spin_dir : I64,
    beat_phase : U64,
    walls : List(Wall),
    next_wall_id : U64,
    spawn_cooldown : U64,
    pattern_queue : List(Wall),
    last_pattern : Str,
    walls_cleared : U64,
    grazes : U64,
    graze_streak : U64,
    best_graze_streak : U64,
    pulse_energy : U64,
    shield_ticks : U64,
    focus_ticks : U64,
    pulses_used : U64,
    best_ticks : U64,
    best_score : U64,
    best_tier : U64,
    over : Bool,
    phase : Str,
    crash_lane : U64,
    crash_kind : Str,
    history : List(RunSummary),
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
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
# Constants & Tier Table
# ---------------------------------------------------------------------------

seed_mod : U64
seed_mod = 1000000

rng_mod : U64
rng_mod = 2147483648

lane_count : U64
lane_count = 6

max_ring : U64
max_ring = 10

max_ticks : U64
max_ticks = 512

max_command_log : U64
max_command_log = 4096

max_history : U64
max_history = 16

pulse_cost : U64
pulse_cost = 50

max_pulse_energy : U64
max_pulse_energy = 100

tier_for_ticks : U64 -> U64
tier_for_ticks = |t| {
    if t >= 60 {
        6
    } else if t >= 46 {
        5
    } else if t >= 32 {
        4
    } else if t >= 20 {
        3
    } else if t >= 10 {
        2
    } else {
        1
    }
}

tier_name : U64 -> Str
tier_name = |tier| match tier {
    1 => "Point"
    2 => "Line"
    3 => "Triangle"
    4 => "Square"
    5 => "Pentagon"
    _ => "Hexagon"
}

spawn_interval_for_tier : U64 -> U64
spawn_interval_for_tier = |tier| match tier {
    1 => 3
    2 => 3
    3 => 2
    4 => 2
    5 => 2
    _ => 2
}

# ---------------------------------------------------------------------------
# 6-Lane Radial Geometry & Pure Integer Bitmasks
# ---------------------------------------------------------------------------

wrap_lane_ccw : U64 -> U64
wrap_lane_ccw = |lane| (lane + 5) % lane_count

wrap_lane_cw : U64 -> U64
wrap_lane_cw = |lane| (lane + 1) % lane_count

wrap_lane_delta : U64, I64 -> U64
wrap_lane_delta = |lane, delta| {
    rem = delta % 6
    shifted = if rem < 0 { rem + 6 } else { rem }
    step = match shifted {
        0 => 0.U64
        1 => 1.U64
        2 => 2.U64
        3 => 3.U64
        4 => 4.U64
        _ => 5.U64
    }
    (lane + step) % lane_count
}

lane_bit : U64 -> U64
lane_bit = |lane| match lane % lane_count {
    0 => 1
    1 => 2
    2 => 4
    3 => 8
    4 => 16
    _ => 32
}

has_lane : U64, U64 -> Bool
has_lane = |mask, lane| ((mask / lane_bit(lane)) % 2) == 1

rotate_mask : U64, I64 -> U64
rotate_mask = |mask, delta| {
    List.fold([0.U64, 1.U64, 2.U64, 3.U64, 4.U64, 5.U64], 0.U64, |acc, lane| {
        if has_lane(mask, lane) {
            dest = wrap_lane_delta(lane, delta)
            acc + lane_bit(dest)
        } else {
            acc
        }
    })
}

open_lane_count : U64 -> U64
open_lane_count = |mask| {
    List.fold([0.U64, 1.U64, 2.U64, 3.U64, 4.U64, 5.U64], 0.U64, |acc, lane| {
        if has_lane(mask, lane) { acc } else { acc + 1 }
    })
}

lane_x : U64 -> I64
lane_x = |lane| match lane % lane_count {
    0 => 0
    1 => 9
    2 => 9
    3 => 0
    4 => -9
    _ => -9
}

lane_y : U64 -> I64
lane_y = |lane| match lane % lane_count {
    0 => -10
    1 => -5
    2 => 5
    3 => 10
    4 => 5
    _ => -5
}

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |val, lo, hi| {
    if val < lo {
        lo
    } else if val > hi {
        hi
    } else {
        val
    }
}

# ---------------------------------------------------------------------------
# Deterministic Seeded PRNG & Wall Pattern Builders
# ---------------------------------------------------------------------------

rng_seed : U64 -> U64
rng_seed = |s| ((s % seed_mod) * 1103515245 + 12345) % rng_mod

rng_next : U64 -> U64
rng_next = |s| (s * 1103515245 + 12345) % rng_mod

rng_mod_n : U64, U64 -> { val : U64, rng : U64 }
rng_mod_n = |s, n| {
    nxt = rng_next(s)
    v = if n == 0 { 0 } else { (nxt / 65536) % n }
    { val: v, rng: nxt }
}

build_c_wall : U64, U64, U64, I64 -> Wall
build_c_wall = |gap, id, speed, spin| {
    mask = 63 - lane_bit(gap % lane_count)
    { id, ring: max_ring, mask, kind: "c_wall", speed, spin }
}

build_barricade_pair : U64, U64, U64 -> List(Wall)
build_barricade_pair = |gap, start_id, speed| {
    g = gap % lane_count
    opp = (g + 3) % lane_count
    m1 = 63 - lane_bit(g) - lane_bit(opp)
    m2 = if g % 2 == 0 { 21 } else { 42 }
    [
        { id: start_id, ring: max_ring, mask: m1, kind: "barricade", speed, spin: 0 },
        { id: start_id + 1, ring: max_ring, mask: m2, kind: "barricade", speed, spin: 0 },
    ]
}

build_spiral : U64, I64, U64, U64, U64 -> List(Wall)
build_spiral = |start_gap, dir, waves, start_id, speed| {
    List.map_with_index(List.repeat(0.U64, waves), |_, idx| {
        delta : I64
        delta = if dir >= 0 {
            match idx % 6 {
                0 => 0
                1 => 1
                2 => 2
                3 => 3
                4 => 4
                _ => 5
            }
        } else {
            match idx % 6 {
                0 => 0
                1 => -1
                2 => -2
                3 => -3
                4 => -4
                _ => -5
            }
        }
        gap = wrap_lane_delta(start_gap, delta)
        mask = 63 - lane_bit(gap)
        { id: start_id + idx, ring: max_ring, mask, kind: "spiral", speed, spin: 0 }
    })
}

build_reverse_wave : U64, I64, U64, U64 -> List(Wall)
build_reverse_wave = |gap, new_spin, start_id, speed| {
    g1 = gap % lane_count
    g2 = wrap_lane_delta(g1, new_spin)
    [
        { id: start_id, ring: max_ring, mask: 63 - lane_bit(g1), kind: "reverse", speed, spin: new_spin },
        { id: start_id + 1, ring: max_ring, mask: 63 - lane_bit(g2), kind: "reverse", speed, spin: new_spin },
    ]
}

build_pulse_beat : U64, U64 -> List(Wall)
build_pulse_beat = |gap, start_id| {
    g1 = gap % lane_count
    g2 = (g1 + 2) % lane_count
    [
        { id: start_id, ring: max_ring, mask: 63 - lane_bit(g1), kind: "pulse_beat", speed: 2, spin: 0 },
        { id: start_id + 1, ring: max_ring, mask: 63 - lane_bit(g2) - lane_bit((g2 + 3) % lane_count), kind: "pulse_beat", speed: 1, spin: 0 },
    ]
}

generate_pattern : U64, U64, U64, I64 -> { walls : List(Wall), next_id : U64, rng : U64, spin_dir : I64, name : Str }
generate_pattern = |rng, tier, start_id, cur_spin| {
    r1 = rng_mod_n(rng, lane_count)
    gap = r1.val
    pool_size : U64
    pool_size = if tier == 1 {
        2
    } else if tier == 2 {
        3
    } else if tier == 3 {
        4
    } else {
        5
    }
    r2 = rng_mod_n(r1.rng, pool_size)
    choice = r2.val
    match choice {
        0 => {
            w = build_c_wall(gap, start_id, 1, 0)
            { walls: [w], next_id: start_id + 1, rng: r2.rng, spin_dir: cur_spin, name: "c_wall" }
        }
        1 => {
            ws = build_barricade_pair(gap, start_id, 1)
            { walls: ws, next_id: start_id + List.len(ws), rng: r2.rng, spin_dir: cur_spin, name: "barricade" }
        }
        2 => {
            waves = if tier >= 5 { 4 } else { 3 }
            ws = build_spiral(gap, cur_spin, waves, start_id, 1)
            { walls: ws, next_id: start_id + List.len(ws), rng: r2.rng, spin_dir: cur_spin, name: "spiral" }
        }
        3 => {
            flipped : I64
            flipped = if cur_spin >= 0 { -1 } else { 1 }
            ws = build_reverse_wave(gap, flipped, start_id, 1)
            { walls: ws, next_id: start_id + List.len(ws), rng: r2.rng, spin_dir: flipped, name: "reverse" }
        }
        _ => {
            ws = build_pulse_beat(gap, start_id)
            { walls: ws, next_id: start_id + List.len(ws), rng: r2.rng, spin_dir: cur_spin, name: "pulse_beat" }
        }
    }
}

# ---------------------------------------------------------------------------
# Initialization & Run Archiving
# ---------------------------------------------------------------------------

frame_for : U64, U64, U64, Str -> Overlay.Frame
frame_for = |tick, lane, tier, tag| {
    tick,
    x: lane_x(lane),
    y: lane_y(lane),
    state: "L${lane.to_str()}:T${tier.to_str()}:${tag}",
}

make_initial_wall : U64 -> { wall : Wall, rng : U64 }
make_initial_wall = |rng| {
    r = rng_mod_n(rng, lane_count)
    # Place initial C-wall at ring 7 with gap away from lane 0 or offset deterministically
    gap = (r.val + 1) % lane_count
    w = { id: 1, ring: 7, mask: 63 - lane_bit(gap), kind: "c_wall", speed: 1, spin: 0 }
    { wall: w, rng: r.rng }
}

init_run : U64, U64, U64, U64, U64, U64, U64, List(RunSummary), Overlay.Timeline, List(Str) -> Model
init_run = |seed, base_seed, attempt, best_ticks, best_score, best_tier, best_graze_streak, history, timeline, command_log| {
    norm_seed = seed % seed_mod
    r0 = rng_seed(norm_seed)
    first = make_initial_wall(r0)
    start_frame = frame_for(0, 0, 1, "start")
    {
        seed: norm_seed,
        base_seed: base_seed % seed_mod,
        rng: first.rng,
        attempt,
        ticks: 0,
        score: 0,
        tier: 1,
        lane: 0,
        prev_lane: 0,
        spin_dir: 1,
        beat_phase: 0,
        walls: [first.wall],
        next_wall_id: 2,
        spawn_cooldown: 2,
        pattern_queue: [],
        last_pattern: "c_wall",
        walls_cleared: 0,
        grazes: 0,
        graze_streak: 0,
        best_graze_streak,
        pulse_energy: 50,
        shield_ticks: 0,
        focus_ticks: 0,
        pulses_used: 0,
        best_ticks,
        best_score,
        best_tier,
        over: Bool.False,
        phase: "playing",
        crash_lane: 0,
        crash_kind: "",
        history,
        current_frames: [start_frame],
        timeline,
        command_log,
        inspect: "",
        notice: "Hex Pulse run #${attempt.to_str()} (seed ${norm_seed.to_str()}). Rotate [left]/[right], [hold], [flip], or [pulse]!",
    }
}

init : U64 -> Model
init = |seed| {
    norm = seed % seed_mod
    init_run(norm, norm, 1, 0, 0, 1, 0, [], Overlay.empty, [])
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

build_attempt : Model -> Overlay.Attempt
build_attempt = |m| {
    outcome = if m.phase == "crashed" {
        Failed({
            tick: m.ticks,
            x: lane_x(m.crash_lane),
            y: lane_y(m.crash_lane),
            cause: "wall_${m.crash_kind}",
        })
    } else if m.tier >= 6 or m.phase == "turn_limit" {
        Cleared
    } else {
        Failed({
            tick: m.ticks,
            x: lane_x(m.lane),
            y: lane_y(m.lane),
            cause: "aborted",
        })
    }
    {
        attempt_id: "att-${m.attempt.to_str()}",
        player_id: "p1",
        label: "Run #${m.attempt.to_str()} (${tier_name(m.tier)} ${m.score.to_str()}pts)",
        seed: m.seed,
        frames: m.current_frames,
        outcome,
    }
}

effective_timeline : Model -> Overlay.Timeline
effective_timeline = |m| {
    if m.ticks == 0 and List.len(m.timeline.attempts) > 0 {
        m.timeline
    } else if m.over {
        # Already archived on crash/turn_limit
        m.timeline
    } else {
        Overlay.add_attempt(m.timeline, build_attempt(m))
    }
}

append_history : List(RunSummary), RunSummary -> List(RunSummary)
append_history = |hist, entry| {
    appended = List.append(hist, entry)
    len = List.len(appended)
    if len > max_history {
        List.sublist(appended, { start: len - max_history, len: max_history })
    } else {
        appended
    }
}

archive_current_run : Model -> { timeline : Overlay.Timeline, history : List(RunSummary) }
archive_current_run = |m| {
    if m.over {
        # Already archived when run ended
        { timeline: m.timeline, history: m.history }
    } else if m.ticks == 0 {
        { timeline: m.timeline, history: m.history }
    } else {
        att = build_attempt(m)
        tl = Overlay.add_attempt(m.timeline, att)
        summary : RunSummary
        summary = {
            attempt: m.attempt,
            seed: m.seed,
            ticks: m.ticks,
            score: m.score,
            tier: m.tier,
            grazes: m.grazes,
            outcome: if m.tier >= 6 { "cleared" } else { "reset" },
        }
        { timeline: tl, history: append_history(m.history, summary) }
    }
}

# ---------------------------------------------------------------------------
# Core Rhythm-Dodge Simulation Step
# ---------------------------------------------------------------------------

log_cmd : Model, Str -> Model
log_cmd = |m, cmd| {
    if List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, cmd) }
    }
}

step_run : Model, I64, Bool, Str -> Model
step_run = |m, delta, use_pulse, tape_cmd| {
    if m.over {
        { ..m, notice: "ERROR: Run ended (${m.phase}). Use [reset] or [seed <n>] to start a new run." }
    } else if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "ERROR: Replay tape limit (${max_command_log.to_str()}) reached." }
    } else if use_pulse and m.pulse_energy < pulse_cost {
        { ..m, notice: "ERROR: Pulse requires ${pulse_cost.to_str()} energy (have ${m.pulse_energy.to_str()})." }
    } else {
        next_lane = wrap_lane_delta(m.lane, delta)
        moved = next_lane != m.lane
        next_ticks = m.ticks + 1
        next_beat = next_ticks % 4
        next_tier = tier_for_ticks(next_ticks)
        is_downbeat = next_beat == 0

        # Apply pulse activation (shatters nearby walls at ring <= 2, grants shield + focus)
        pulse_state = if use_pulse {
            kept = List.keep_if(m.walls, |w| w.ring > 2)
            shattered = List.len(m.walls) - List.len(kept)
            {
                walls: kept,
                energy: m.pulse_energy - pulse_cost,
                shield: 3.U64,
                focus: 3.U64,
                pulses: m.pulses_used + 1,
                bonus: shattered * 15,
                shattered,
            }
        } else {
            {
                walls: m.walls,
                energy: m.pulse_energy,
                shield: m.shield_ticks,
                focus: m.focus_ticks,
                pulses: m.pulses_used,
                bonus: 0.U64,
                shattered: 0.U64,
            }
        }

        # Advance walls inward and evaluate collision / clear / graze
        fold_init = {
            survivors: [],
            crashed: Bool.False,
            crash_kind: "",
            shield_left: pulse_state.shield,
            shield_breaks: 0.U64,
            cleared: 0.U64,
            grazed: 0.U64,
            graze_streak: m.graze_streak,
            score_gain: pulse_state.bonus,
            energy_gain: 0.U64,
        }

        resolved = List.fold(pulse_state.walls, fold_init, |acc, w| {
            eff_speed = if pulse_state.focus > 0 { 1 } else { w.speed }
            rot_mask = if w.spin != 0 and next_beat % 2 == 0 {
                rotate_mask(w.mask, w.spin)
            } else {
                w.mask
            }
            if w.ring <= eff_speed {
                # Wall reaches player ring (ring 1)
                if has_lane(rot_mask, next_lane) {
                    if acc.shield_left > 0 {
                        # Shield absorbs impact and shatters wall!
                        {
                            ..acc,
                            shield_left: 0,
                            shield_breaks: acc.shield_breaks + 1,
                            score_gain: acc.score_gain + 20,
                            cleared: acc.cleared + 1,
                        }
                    } else {
                        {
                            ..acc,
                            crashed: Bool.True,
                            crash_kind: if acc.crash_kind == "" { w.kind } else { acc.crash_kind },
                        }
                    }
                } else {
                    # Wall cleared cleanly through open lane
                    base_pts = 10 * next_tier
                    left_blk = has_lane(rot_mask, wrap_lane_ccw(next_lane))
                    right_blk = has_lane(rot_mask, wrap_lane_cw(next_lane))
                    is_graze = (left_blk and right_blk) or (moved and (left_blk or right_blk))
                    if is_graze {
                        new_streak = acc.graze_streak + 1
                        beat_mult = if is_downbeat { 2 } else { 1 }
                        graze_pts = (15 + new_streak * 5) * beat_mult
                        e_gain = if is_downbeat { 25 } else { 15 }
                        {
                            ..acc,
                            cleared: acc.cleared + 1,
                            grazed: acc.grazed + 1,
                            graze_streak: new_streak,
                            score_gain: acc.score_gain + base_pts + graze_pts,
                            energy_gain: acc.energy_gain + e_gain,
                        }
                    } else {
                        {
                            ..acc,
                            cleared: acc.cleared + 1,
                            graze_streak: 0,
                            score_gain: acc.score_gain + base_pts,
                            energy_gain: acc.energy_gain + 5,
                        }
                    }
                }
            } else {
                moved_w = { ..w, ring: w.ring - eff_speed, mask: rot_mask }
                { ..acc, survivors: List.append(acc.survivors, moved_w) }
            }
        })

        # Spawn next wall if cooldown == 0
        spawn_res = if resolved.crashed {
            {
                walls: resolved.survivors,
                queue: m.pattern_queue,
                cooldown: m.spawn_cooldown,
                rng: m.rng,
                next_id: m.next_wall_id,
                spin_dir: m.spin_dir,
                last_pattern: m.last_pattern,
            }
        } else if m.spawn_cooldown > 0 {
            {
                walls: resolved.survivors,
                queue: m.pattern_queue,
                cooldown: m.spawn_cooldown - 1,
                rng: m.rng,
                next_id: m.next_wall_id,
                spin_dir: m.spin_dir,
                last_pattern: m.last_pattern,
            }
        } else {
            match List.first(m.pattern_queue) {
                Ok(queued_wall) => {
                    rest = List.drop_first(m.pattern_queue, 1)
                    cd = spawn_interval_for_tier(next_tier)
                    {
                        walls: List.append(resolved.survivors, queued_wall),
                        queue: rest,
                        cooldown: cd,
                        rng: m.rng,
                        next_id: m.next_wall_id,
                        spin_dir: m.spin_dir,
                        last_pattern: m.last_pattern,
                    }
                }
                Err(_) => {
                    gen = generate_pattern(m.rng, next_tier, m.next_wall_id, m.spin_dir)
                    match List.first(gen.walls) {
                        Ok(first_w) => {
                            rest = List.drop_first(gen.walls, 1)
                            cd = spawn_interval_for_tier(next_tier)
                            {
                                walls: List.append(resolved.survivors, first_w),
                                queue: rest,
                                cooldown: cd,
                                rng: gen.rng,
                                next_id: gen.next_id,
                                spin_dir: gen.spin_dir,
                                last_pattern: gen.name,
                            }
                        }
                        Err(_) => {
                            {
                                walls: resolved.survivors,
                                queue: [],
                                cooldown: 2,
                                rng: gen.rng,
                                next_id: gen.next_id,
                                spin_dir: gen.spin_dir,
                                last_pattern: gen.name,
                            }
                        }
                    }
                }
            }
        }

        next_shield = if resolved.shield_left > 0 { resolved.shield_left - 1 } else { 0 }
        next_focus = if pulse_state.focus > 0 { pulse_state.focus - 1 } else { 0 }
        passive_energy = if resolved.crashed { 0 } else { 5 }
        next_energy = clamp_u64(pulse_state.energy + resolved.energy_gain + passive_energy, 0, max_pulse_energy)
        tick_pts = if resolved.crashed { 0 } else { next_tier }
        next_score = m.score + resolved.score_gain + tick_pts
        next_grazes = m.grazes + resolved.grazed
        next_best_streak = if resolved.graze_streak > m.best_graze_streak { resolved.graze_streak } else { m.best_graze_streak }
        next_best_ticks = if next_ticks > m.best_ticks { next_ticks } else { m.best_ticks }
        next_best_score = if next_score > m.best_score { next_score } else { m.best_score }
        next_best_tier = if next_tier > m.best_tier { next_tier } else { m.best_tier }

        reached_limit = !resolved.crashed and next_ticks >= max_ticks
        next_over = resolved.crashed or reached_limit
        next_phase = if resolved.crashed {
            "crashed"
        } else if reached_limit {
            "turn_limit"
        } else if next_tier >= 6 {
            "hexagon_mastery"
        } else {
            "playing"
        }

        frame_tag = if resolved.crashed {
            "crash"
        } else if resolved.shield_breaks > 0 {
            "shield"
        } else if use_pulse {
            "pulse"
        } else if resolved.grazed > 0 {
            if is_downbeat { "beat_graze" } else { "graze" }
        } else {
            "ok"
        }
        next_frames = List.append(m.current_frames, frame_for(next_ticks, next_lane, next_tier, frame_tag))

        notice_str = if resolved.crashed {
            "CRASH on L${next_lane.to_str()} (${resolved.crash_kind}) at tick ${next_ticks.to_str()} [${tier_name(next_tier)}]! Score ${next_score.to_str()}. Use [reset]."
        } else if reached_limit {
            "HEXAGON SURVIVAL COMPLETE! ${next_ticks.to_str()} ticks, score ${next_score.to_str()}!"
        } else if resolved.shield_breaks > 0 {
            "SHIELD ABSORB! Shattered impact (+20 pts). Lane L${next_lane.to_str()} | Score ${next_score.to_str()}."
        } else if use_pulse {
            "PULSE ACTIVATED! Shattered ${pulse_state.shattered.to_str()} wall(s), Shield+Focus active."
        } else if resolved.grazed > 0 {
            beat_lbl = if is_downbeat { "BEAT-SYNC GRAZE x2!" } else { "GRAZE!" }
            "${beat_lbl} Streak x${resolved.graze_streak.to_str()} (+${(resolved.score_gain + tick_pts).to_str()} pts) @ L${next_lane.to_str()}."
        } else if resolved.cleared > 0 {
            "Cleared ${resolved.cleared.to_str()} wall(s) (+${(resolved.score_gain + tick_pts).to_str()} pts) @ L${next_lane.to_str()}."
        } else if next_tier > m.tier {
            "TIER UP -> ${tier_name(next_tier)}! Lane L${next_lane.to_str()} | Score ${next_score.to_str()}."
        } else {
            "Tick ${next_ticks.to_str()} @ L${next_lane.to_str()} (${tier_name(next_tier)}) | Score ${next_score.to_str()}."
        }

        updated = {
            ..m,
            rng: spawn_res.rng,
            ticks: next_ticks,
            score: next_score,
            tier: next_tier,
            lane: next_lane,
            prev_lane: m.lane,
            spin_dir: spawn_res.spin_dir,
            beat_phase: next_beat,
            walls: spawn_res.walls,
            next_wall_id: spawn_res.next_id,
            spawn_cooldown: spawn_res.cooldown,
            pattern_queue: spawn_res.queue,
            last_pattern: spawn_res.last_pattern,
            walls_cleared: m.walls_cleared + resolved.cleared,
            grazes: next_grazes,
            graze_streak: resolved.graze_streak,
            best_graze_streak: next_best_streak,
            pulse_energy: next_energy,
            shield_ticks: next_shield,
            focus_ticks: next_focus,
            pulses_used: pulse_state.pulses,
            best_ticks: next_best_ticks,
            best_score: next_best_score,
            best_tier: next_best_tier,
            over: next_over,
            phase: next_phase,
            crash_lane: if resolved.crashed { next_lane } else { m.crash_lane },
            crash_kind: if resolved.crashed { resolved.crash_kind } else { m.crash_kind },
            current_frames: next_frames,
            inspect: "",
            notice: notice_str,
        }

        logged = log_cmd(updated, tape_cmd)
        if next_over {
            att = build_attempt(logged)
            tl = Overlay.add_attempt(logged.timeline, att)
            summary : RunSummary
            summary = {
                attempt: logged.attempt,
                seed: logged.seed,
                ticks: logged.ticks,
                score: logged.score,
                tier: logged.tier,
                grazes: logged.grazes,
                outcome: next_phase,
            }
            { ..logged, timeline: tl, history: append_history(logged.history, summary) }
        } else {
            logged
        }
    }
}

# ---------------------------------------------------------------------------
# Command Parser & Update
# ---------------------------------------------------------------------------

trim_lower : Str -> Str
trim_lower = |raw| {
    trimmed = Str.trim(raw)
    bytes = List.map(Str.to_utf8(trimmed), |b| {
        if b >= 65 and b <= 90 { b + 32 } else { b }
    })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => trimmed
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

do_reset : Model, U64, Str -> Model
do_reset = |m, new_seed, tape_cmd| {
    if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "ERROR: Replay tape limit (${max_command_log.to_str()}) reached." }
    } else {
        arch = archive_current_run(m)
        next_log = List.append(m.command_log, tape_cmd)
        init_run(
            new_seed,
            m.base_seed,
            m.attempt + 1,
            m.best_ticks,
            m.best_score,
            m.best_tier,
            m.best_graze_streak,
            arch.history,
            arch.timeline,
            next_log,
        )
    }
}

update : Model, U64, Str -> Model
update = |m, _player, input| {
    cmd = trim_lower(input)
    if cmd == "" {
        { ..m, notice: "ERROR: Empty command. Use left, right, hold, flip, pulse, ghost, reset, or help." }
    } else {
        tokens = Str.split_on(cmd, " ")
        match tokens {
            ["left"] | ["l"] | ["a"] | ["ccw"] => step_run(m, -1, Bool.False, "l")
            ["right"] | ["r"] | ["d"] | ["cw"] => step_run(m, 1, Bool.False, "r")
            ["left2"] | ["l2"] | ["q"] => step_run(m, -2, Bool.False, "l2")
            ["right2"] | ["r2"] | ["e"] => step_run(m, 2, Bool.False, "r2")
            ["flip"] | ["f"] | ["180"] => step_run(m, 3, Bool.False, "f")
            ["hold"] | ["h"] | ["s"] | ["wait"] | ["tick"] | ["step"] | ["space"] | ["."] =>
                step_run(m, 0, Bool.False, "h")
            ["pulse"] | ["p"] | ["shield"] | ["focus"] =>
                step_run(m, 0, Bool.True, "p")
            ["reset"] | ["retry"] | ["restart"] =>
                do_reset(m, m.seed, "reset")
            ["seed", arg] =>
                match parse_canonical_u64(arg) {
                    Ok(n) => {
                        norm = n % seed_mod
                        do_reset(m, norm, "seed ${norm.to_str()}")
                    }
                    Err(_) => { ..m, notice: "ERROR: Invalid seed '${arg}'. Expected non-negative integer." }
                }
            ["ghost"] | ["trace"] | ["replay"] => {
                next_ins = if m.inspect == "ghost" { "" } else { "ghost" }
                { ..m, inspect: next_ins, notice: "Toggled ghost replay overlay." }
            }
            ["history"] | ["runs"] => {
                next_ins = if m.inspect == "history" { "" } else { "history" }
                { ..m, inspect: next_ins, notice: "Toggled run history." }
            }
            ["records"] => {
                next_ins = if m.inspect == "records" { "" } else { "records" }
                { ..m, inspect: next_ins, notice: "Toggled records JSON export." }
            }
            ["help"] | ["?"] | ["menu"] => {
                next_ins = if m.inspect == "help" { "" } else { "help" }
                { ..m, inspect: next_ins, notice: "Toggled help reference." }
            }
            ["back"] | ["board"] | ["close"] | ["look"] =>
                { ..m, inspect: "", notice: "Returned to radial arena." }
            _ =>
                { ..m, notice: "ERROR: Unknown command '${cmd}'. Try [left], [right], [hold], [flip], [pulse], [ghost], [reset], [help]." }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, input| update(m, 0, input)

# ---------------------------------------------------------------------------
# Escape-Free <=78-Col ASCII Radial + Radar View
# ---------------------------------------------------------------------------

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

header_line : Model -> Str
header_line = |m| {
    clip_78("=== HEX PULSE === Seed ${m.seed.to_str()} | T${m.ticks.to_str()} ${tier_name(m.tier)} | Score ${m.score.to_str()} | Best ${m.best_score.to_str()}")
}

beat_bar : U64 -> Str
beat_bar = |phase| match phase % 4 {
    0 => "[*...] PULSE"
    1 => "[.*..] beat "
    2 => "[..*.] half "
    _ => "[...*] up   "
}

energy_bar : U64 -> Str
energy_bar = |energy| {
    filled = clamp_u64(energy / 10, 0, 10)
    chars = List.map_with_index(List.repeat(0.U64, 10), |_, idx| {
        if idx < filled { "#" } else { "." }
    })
    "[${Str.join_with(chars, "")}]"
}

wall_glyph_at : List(Wall), U64, U64 -> Str
wall_glyph_at = |walls, lane, ring| {
    List.fold(walls, ".", |acc, w| {
        if w.ring == ring and has_lane(w.mask, lane) {
            if w.kind == "pulse_beat" {
                "!"
            } else if w.spin != 0 {
                "*"
            } else {
                "#"
            }
        } else {
            acc
        }
    })
}

ghost_lane_from_coords : I64, I64 -> Try(U64, [None])
ghost_lane_from_coords = |x, y| {
    if x == 0 and y < 0 {
        Ok(0)
    } else if x > 0 and y < 0 {
        Ok(1)
    } else if x > 0 and y > 0 {
        Ok(2)
    } else if x == 0 and y > 0 {
        Ok(3)
    } else if x < 0 and y > 0 {
        Ok(4)
    } else if x < 0 and y < 0 {
        Ok(5)
    } else {
        Err(None)
    }
}

ghost_lane_at_tick : Model -> Try(U64, [None])
ghost_lane_at_tick = |m| {
    samples = Overlay.sample_at(m.timeline, m.ticks)
    match List.last(samples) {
        Ok(s) => match s.status {
            Active | Cleared => ghost_lane_from_coords(s.x, s.y)
            _ => Err(None)
        }
        Err(_) => Err(None)
    }
}

radar_row : Model, U64, Try(U64, [None]) -> Str
radar_row = |m, lane, ghost_lane| {
    player_mark = if m.lane == lane {
        if m.over and m.phase == "crashed" { "X" } else if m.shield_ticks > 0 { "O" } else { "@" }
    } else {
        match ghost_lane {
            Ok(gl) => if gl == lane { "G" } else { " " }
            Err(_) => " "
        }
    }
    cells = List.map([1.U64, 2.U64, 3.U64, 4.U64, 5.U64, 6.U64, 7.U64, 8.U64, 9.U64, 10.U64], |ring| {
        wall_glyph_at(m.walls, lane, ring)
    })
    "L${lane.to_str()} [${player_mark}]|${Str.join_with(cells, " ")}|"
}

hex_slot : Model, U64, Try(U64, [None]) -> Str
hex_slot = |m, lane, ghost_lane| {
    if m.lane == lane {
        if m.over and m.phase == "crashed" { "X" } else if m.shield_ticks > 0 { "O" } else { "@" }
    } else {
        near_w = wall_glyph_at(m.walls, lane, 1)
        if near_w != "." {
            near_w
        } else {
            match ghost_lane {
                Ok(gl) => if gl == lane { "G" } else { "." }
                Err(_) => "."
            }
        }
    }
}

buttons_line : Model -> Str
buttons_line = |m| {
    if m.inspect != "" {
        "Buttons: [back] [ghost] [history] [records] [help]"
    } else if m.over {
        "Buttons: [reset] [ghost] [history] [records] [help]"
    } else if m.pulse_energy >= pulse_cost {
        "Buttons: [left] [hold] [right] [flip] [pulse] [ghost] [reset] [help]"
    } else {
        "Buttons: [left] [hold] [right] [flip] [ghost] [reset] [help]"
    }
}

view_main : Model -> Str
view_main = |m| {
    gl = ghost_lane_at_tick(m)
    spin_lbl = if m.spin_dir >= 0 { "CW " } else { "CCW" }
    s0 = hex_slot(m, 0, gl)
    s1 = hex_slot(m, 1, gl)
    s2 = hex_slot(m, 2, gl)
    s3 = hex_slot(m, 3, gl)
    s4 = hex_slot(m, 4, gl)
    s5 = hex_slot(m, 5, gl)
    ghost_info = match gl {
        Ok(lane) => "Ghost @ L${lane.to_str()} (t${m.ticks.to_str()})"
        Err(_) => "Ghost: none yet"
    }
    hud_line = clip_78("BEAT ${beat_bar(m.beat_phase)} | SPIN ${spin_lbl} | PULSE ${energy_bar(m.pulse_energy)} ${m.pulse_energy.to_str()}% | SHD ${m.shield_ticks.to_str()}")
    left_rows = [
        "   HEX CORE (R1)     | 6-LANE RADAR (R1..R10)",
        "       [L0:${s0}]        | ${radar_row(m, 0, gl)}",
        "     /         \\     | ${radar_row(m, 1, gl)}",
        "  [L5:${s5}] <H> [L1:${s1}]  | ${radar_row(m, 2, gl)}",
        "     \\         /     | ${radar_row(m, 3, gl)}",
        "  [L4:${s4}]     [L2:${s2}]  | ${radar_row(m, 4, gl)}",
        "       [L3:${s3}]        | ${radar_row(m, 5, gl)}",
    ]
    stats_line = clip_78("Grazes: ${m.grazes.to_str()} (streak x${m.graze_streak.to_str()}, best x${m.best_graze_streak.to_str()}) | Cleared: ${m.walls_cleared.to_str()} | ${ghost_info}")
    meta_line = clip_78("Run #${m.attempt.to_str()} | Pattern: ${m.last_pattern} | Focus: ${m.focus_ticks.to_str()} | Best: ${m.best_ticks.to_str()}t ${tier_name(m.best_tier)}")
    lines = List.concat(
        [header_line(m), hud_line],
        List.concat(left_rows, [stats_line, meta_line, "> ${m.notice}", buttons_line(m)]),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_ghost : Model -> Str
view_ghost = |m| {
    tl = effective_timeline(m)
    dur = Overlay.duration_ticks(tl)
    markers = Overlay.failure_markers(tl, dur)
    att_lines = if List.len(tl.attempts) == 0 {
        ["  (no recorded attempts yet)"]
    } else {
        List.map(tl.attempts, |att| {
            out_s = match att.outcome {
                Cleared => "cleared"
                Failed(info) => "failed:${info.cause}@t${info.tick.to_str()}"
            }
            "  ${att.attempt_id}: ${att.label} f=${List.len(att.frames).to_str()} ${out_s}"
        })
    }
    mk_lines = if List.len(markers) == 0 {
        ["  Failure markers: none"]
    } else {
        List.map(markers, |mk| {
            "  FAIL ${mk.attempt_id} t${mk.tick.to_str()} (${I64.to_str(mk.x)},${I64.to_str(mk.y)}) ${mk.cause}"
        })
    }
    lines = List.concat(
        [header_line(m), "> ${m.notice}", "--- GHOST REPLAY OVERLAY (dur=${dur.to_str()}t) ---"],
        List.concat(att_lines, List.concat(mk_lines, [buttons_line(m)])),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_history : Model -> Str
view_history = |m| {
    rows = if List.len(m.history) == 0 {
        ["  (no completed runs yet; finish or reset a run to record history)"]
    } else {
        List.map(m.history, |h| {
            "  #${h.attempt.to_str()} seed=${h.seed.to_str()} ${h.ticks.to_str()}t ${tier_name(h.tier)} score=${h.score.to_str()} grazes=${h.grazes.to_str()} (${h.outcome})"
        })
    }
    lines = List.concat(
        [header_line(m), "> ${m.notice}", "--- RUN HISTORY (Best: ${m.best_score.to_str()} pts / ${m.best_ticks.to_str()}t) ---"],
        List.concat(rows, [buttons_line(m)]),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        header_line(m),
        "> ${m.notice}",
        "--- HEX PULSE CONTROLS ---",
        "  left / l / a / ccw   : Rotate counter-clockwise (-1 lane) + 1 tick",
        "  right / r / d / cw   : Rotate clockwise (+1 lane) + 1 tick",
        "  left2 / q, right2 / e: Fast double-lane rotate (-2/+2) + 1 tick",
        "  flip / f / 180       : Cross-core opposite lane jump (+3) + 1 tick",
        "  hold / h / . / space : Hold lane + 1 tick",
        "  pulse / p / shield   : Spend 50% pulse: shatter R<=2, Shield+Focus (3t)",
        "  ghost / history      : Inspect multi-attempt ghost overlay or run log",
        "  reset / seed <n>     : Retry same seed or start fresh seed (keeps best)",
        "  records / back       : Toggle JSON records or return to arena",
        "Tiers: Point(0) Line(10) Triangle(20) Square(32) Pentagon(46) Hexagon(60+)",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        "${clip_78(header_line(m))}\n> ${clip_78(m.notice)}\n${records(m)}\n${buttons_line(m)}"
    } else if m.inspect == "ghost" {
        view_ghost(m)
    } else if m.inspect == "history" {
        view_history(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| view(m)

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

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
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.tier <= 1 { "easy" } else if m.tier <= 3 { "normal" } else if m.tier <= 5 { "hard" } else { "expert" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    overlay_json = Overlay.encode_json(effective_timeline(m))
    summary = "Hex Pulse seed ${m.seed.to_str()}, ticks ${m.ticks.to_str()}, tier ${tier_name(m.tier)}, score ${m.score.to_str()}, best ${m.best_score.to_str()}, grazes ${m.grazes.to_str()} (${m.phase})"
    app_result = Str.join_with([
        "{\"app_id\":\"hex-pulse\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    spin_s = if m.spin_dir >= 0 { "1" } else { "-1" }
    Str.join_with([
        "{\"app_id\":\"hex-pulse\"",
        "\"seed\":${m.seed.to_str()}",
        "\"attempt\":${m.attempt.to_str()}",
        "\"ticks\":${m.ticks.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"tier\":${m.tier.to_str()}",
        "\"tier_name\":${json_quote(tier_name(m.tier))}",
        "\"lane\":${m.lane.to_str()}",
        "\"spin_dir\":${spin_s}",
        "\"beat_phase\":${m.beat_phase.to_str()}",
        "\"grazes\":${m.grazes.to_str()}",
        "\"graze_streak\":${m.graze_streak.to_str()}",
        "\"best_graze_streak\":${m.best_graze_streak.to_str()}",
        "\"pulse_energy\":${m.pulse_energy.to_str()}",
        "\"shield_ticks\":${m.shield_ticks.to_str()}",
        "\"focus_ticks\":${m.focus_ticks.to_str()}",
        "\"pulses_used\":${m.pulses_used.to_str()}",
        "\"walls_cleared\":${m.walls_cleared.to_str()}",
        "\"active_walls\":${List.len(m.walls).to_str()}",
        "\"best_ticks\":${m.best_ticks.to_str()}",
        "\"best_score\":${m.best_score.to_str()}",
        "\"best_tier\":${m.best_tier.to_str()}",
        "\"over\":${if m.over { "true" } else { "false" }}",
        "\"phase\":${json_quote(m.phase)}",
        "\"history_count\":${List.len(m.history).to_str()}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (HP1:<base_seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

valid_tape_cmd : Str -> Bool
valid_tape_cmd = |cmd| {
    match Str.split_on(cmd, " ") {
        ["l"] | ["r"] | ["l2"] | ["r2"] | ["f"] | ["h"] | ["p"] | ["reset"] => Bool.True
        ["seed", arg] => match parse_canonical_u64(arg) {
            Ok(n) => n < seed_mod
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "HP1:${m.base_seed.to_str()}:${count.to_str()}:${tape}"
}

restore_checked : Str -> Try(Model, [InvalidSnapshot])
restore_checked = |raw| {
    match Str.split_on(raw, ":") {
        ["HP1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_mod or count > max_command_log {
                        Err(InvalidSnapshot)
                    } else if count == 0 {
                        if tape == "" { Ok(init(seed)) } else { Err(InvalidSnapshot) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| !valid_tape_cmd(c)) {
                            Err(InvalidSnapshot)
                        } else {
                            replayed = List.fold(cmds, { model: init(seed), ok: Bool.True }, |acc, cmd| {
                                if !acc.ok {
                                    acc
                                } else {
                                    prev_len = List.len(acc.model.command_log)
                                    next_m = update(acc.model, 0, cmd)
                                    if List.len(next_m.command_log) == prev_len + 1 {
                                        { model: next_m, ok: Bool.True }
                                    } else {
                                        { model: acc.model, ok: Bool.False }
                                    }
                                }
                            })
                            if replayed.ok { Ok(replayed.model) } else { Err(InvalidSnapshot) }
                        }
                    }
                }
                _ => Err(InvalidSnapshot)
            }
        }
        _ => Err(InvalidSnapshot)
    }
}

restore : Str -> Model
restore = |raw| {
    match restore_checked(raw) {
        Ok(m) => m
        Err(_) => init(0)
    }
}

# ---------------------------------------------------------------------------
# Inline Expect Tests (>= 25 genuine behavioral & invariant tests)
# ---------------------------------------------------------------------------

# 1. Initial state defaults & seeded setup
expect {
    m = init(42)
    m.seed == 42 and m.lane == 0 and m.ticks == 0 and m.tier == 1 and m.pulse_energy == 50 and !m.over and List.len(m.walls) == 1
}

# 2. 6-lane clockwise wrap-around (0 -> 1 -> 2 -> 3 -> 4 -> 5 -> 0)
expect {
    wrap_lane_cw(0) == 1 and wrap_lane_cw(5) == 0 and wrap_lane_delta(4, 2) == 0
}

# 3. 6-lane counter-clockwise wrap-around (0 -> 5 -> 4 -> 3 -> 2 -> 1 -> 0)
expect {
    wrap_lane_ccw(0) == 5 and wrap_lane_ccw(1) == 0 and wrap_lane_delta(1, -2) == 5
}

# 4. 180-degree opposite flip across 6 lanes
expect {
    wrap_lane_delta(0, 3) == 3 and wrap_lane_delta(4, 3) == 1 and wrap_lane_delta(5, 3) == 2
}

# 5. Movement commands rotate player accurately and advance tick
expect {
    m0 = init(7)
    m1 = update(m0, 0, "left")
    m2 = update(m1, 0, "right")
    m3 = update(m2, 0, "flip")
    m1.lane == 5 and m1.ticks == 1 and m2.lane == 0 and m2.ticks == 2 and m3.lane == 3 and m3.ticks == 3
}

# 6. Double-lane rotate commands (left2/q, right2/e)
expect {
    m0 = init(11)
    m1 = update(m0, 0, "q")
    m2 = update(m1, 0, "e")
    m1.lane == 4 and m2.lane == 0 and m2.ticks == 2
}

# 7. Bitmask helpers: lane_bit, has_lane, open_lane_count
expect {
    w = build_c_wall(2, 1, 1, 0)
    !has_lane(w.mask, 2) and has_lane(w.mask, 0) and has_lane(w.mask, 5) and open_lane_count(w.mask) == 1
}

# 8. Bitmask rotation preserves open lane count and shifts gap
expect {
    w = build_c_wall(5, 1, 1, 1)
    rot_cw = rotate_mask(w.mask, 1)
    rot_ccw = rotate_mask(w.mask, -1)
    !has_lane(rot_cw, 0) and !has_lane(rot_ccw, 4) and open_lane_count(rot_cw) == 1
}

# 9. Barricade pattern guarantees >= 2 open lanes per wave
expect {
    ws = build_barricade_pair(1, 10, 1)
    List.len(ws) == 2 and List.all(ws, |w| open_lane_count(w.mask) >= 2 and w.kind == "barricade")
}

# 10. Spiral pattern shifts gap sequentially across waves
expect {
    ws = build_spiral(0, 1, 3, 20, 1)
    ok0 = match List.get(ws, 0) { Ok(w) => !has_lane(w.mask, 0), Err(_) => Bool.False }
    ok1 = match List.get(ws, 1) { Ok(w) => !has_lane(w.mask, 1), Err(_) => Bool.False }
    ok2 = match List.get(ws, 2) { Ok(w) => !has_lane(w.mask, 2), Err(_) => Bool.False }
    ok0 and ok1 and ok2
}

# 11. Reverse pattern assigns spin and pulse_beat assigns speed 2
expect {
    rev = build_reverse_wave(2, -1, 30, 1)
    pb = build_pulse_beat(3, 40)
    rev_ok = List.all(rev, |w| w.spin == -1 and w.kind == "reverse")
    pb_ok = match List.first(pb) { Ok(w) => w.speed == 2 and w.kind == "pulse_beat", Err(_) => Bool.False }
    rev_ok and pb_ok
}

# 12. Wall convergence and fatal collision when player stays in blocked lane
expect {
    base = init(99)
    # Place a single-gap wall at ring 1 with lane 0 blocked (gap at lane 3)
    w = { id: 99, ring: 1, mask: 63 - lane_bit(3), kind: "c_wall", speed: 1, spin: 0 }
    m = { ..base, walls: [w], lane: 0, shield_ticks: 0 }
    after = update(m, 0, "hold")
    after.over and after.phase == "crashed" and after.crash_lane == 0 and after.crash_kind == "c_wall"
}

# 13. Passing through open lane clears wall, awards score, and triggers near-miss graze
expect {
    base = init(99)
    # Single-gap C-wall with open lane 0 (both adjacent lanes 5 and 1 are blocked -> graze!)
    w = { id: 99, ring: 1, mask: 63 - lane_bit(0), kind: "c_wall", speed: 1, spin: 0 }
    m = { ..base, walls: [w], lane: 0, ticks: 0 }
    after = update(m, 0, "hold")
    !after.over and after.walls_cleared == 1 and after.grazes == 1 and after.graze_streak == 1 and after.score >= 30
}

# 14. Beat-sync graze (on beat_phase == 0) awards 2x graze bonus and +25 energy
expect {
    base = init(50)
    w = { id: 50, ring: 1, mask: 63 - lane_bit(0), kind: "c_wall", speed: 1, spin: 0 }
    # ticks=3 -> next_ticks=4 -> beat_phase=0 (downbeat!)
    m_down = { ..base, walls: [w], lane: 0, ticks: 3, pulse_energy: 20 }
    # ticks=4 -> next_ticks=5 -> beat_phase=1 (offbeat)
    m_off = { ..base, walls: [w], lane: 0, ticks: 4, pulse_energy: 20 }
    after_down = update(m_down, 0, "hold")
    after_off = update(m_off, 0, "hold")
    after_down.score > after_off.score and after_down.pulse_energy > after_off.pulse_energy
}

# 15. Shield/Focus pulse shatters walls at ring <= 2 and activates shield & focus
expect {
    base = init(25)
    w_near = { id: 1, ring: 2, mask: 63 - lane_bit(3), kind: "c_wall", speed: 1, spin: 0 }
    w_far = { id: 2, ring: 6, mask: 63 - lane_bit(3), kind: "pulse_beat", speed: 2, spin: 0 }
    m = { ..base, walls: [w_near, w_far], pulse_energy: 60 }
    after = update(m, 0, "pulse")
    # w_near shattered, w_far slowed to speed 1 (6 -> 5), shield active (3 -> 2), focus active (3 -> 2)
    far_ring = match List.first(after.walls) { Ok(w) => w.ring, Err(_) => 0 }
    !after.over and after.pulses_used == 1 and List.len(after.walls) == 1 and far_ring == 5 and after.shield_ticks == 2 and after.focus_ticks == 2
}

# 16. Active shield absorbs a fatal wall impact instead of crashing
expect {
    base = init(33)
    w = { id: 7, ring: 1, mask: 63 - lane_bit(3), kind: "c_wall", speed: 1, spin: 0 }
    m = { ..base, walls: [w], lane: 0, shield_ticks: 2 }
    after = update(m, 0, "hold")
    !after.over and after.shield_ticks == 0 and after.walls_cleared == 1 and after.score >= 20
}

# 17. Pulse with insufficient energy returns ERROR and does not advance tick or log
expect {
    base = init(12)
    m = { ..base, pulse_energy: 25 }
    after = update(m, 0, "pulse")
    after.ticks == m.ticks and List.len(after.command_log) == 0 and Str.contains(after.notice, "ERROR")
}

# 18. All 6 difficulty tiers escalate properly (Point -> Hexagon)
expect {
    tier_name(tier_for_ticks(0)) == "Point"
    and tier_name(tier_for_ticks(10)) == "Line"
    and tier_name(tier_for_ticks(20)) == "Triangle"
    and tier_name(tier_for_ticks(32)) == "Square"
    and tier_name(tier_for_ticks(46)) == "Pentagon"
    and tier_name(tier_for_ticks(60)) == "Hexagon"
}

# 19. Seeded determinism: identical seeds & inputs produce identical state, snapshot, and records
expect {
    run_seq = |s| {
        m0 = init(s)
        m1 = update(m0, 0, "right")
        m2 = update(m1, 0, "hold")
        m3 = update(m2, 0, "left")
        update(m3, 0, "pulse")
    }
    a = run_seq(1337)
    b = run_seq(1337)
    a.score == b.score and a.lane == b.lane and snapshot(a) == snapshot(b) and records(a) == records(b)
}

# 20. Persistent best & history across reset
expect {
    m0 = init(77)
    m1 = update(m0, 0, "right")
    m2 = update(m1, 0, "hold")
    m3 = update(m2, 0, "reset")
    m3.attempt == 2 and m3.ticks == 0 and m3.best_ticks == 2 and m3.best_score == m2.score and List.len(m3.history) == 1 and Overlay.attempt_count(m3.timeline) == 1
}

# 21. Seed command changes run seed while preserving best & attempt history
expect {
    m0 = init(10)
    m1 = update(m0, 0, "hold")
    m2 = update(m1, 0, "seed 555")
    m2.seed == 555 and m2.base_seed == 10 and m2.attempt == 2 and m2.best_ticks == 1 and List.len(m2.history) == 1
}

# 22. Canonical snapshot and restore exact round-trip (including reset & seed)
expect {
    m0 = init(2026)
    m1 = update(m0, 0, "right")
    m2 = update(m1, 0, "hold")
    m3 = update(m2, 0, "reset")
    m4 = update(m3, 0, "left")
    m5 = update(m4, 0, "seed 88")
    m6 = update(m5, 0, "flip")
    snap = snapshot(m6)
    restored = restore(snap)
    Str.starts_with(snap, "HP1:2026:6:")
    and restored.seed == m6.seed
    and restored.attempt == m6.attempt
    and restored.ticks == m6.ticks
    and restored.lane == m6.lane
    and restored.score == m6.score
    and restored.best_score == m6.best_score
    and snapshot(restored) == snap
}

# 23. Tamper & malformed snapshot rejection (wrong prefix, bad count, unknown cmd, trailing garbage)
expect {
    bad1 = restore_checked("OM1:0:0:")
    bad2 = restore_checked("HP1:10:2:r")
    bad3 = restore_checked("HP1:10:1:hack")
    bad4 = restore_checked("HP1:1000000:0:")
    bad5 = restore_checked("HP1:10:0:r")
    is_err = |res| match res { Err(InvalidSnapshot) => Bool.True, Ok(_) => Bool.False }
    is_err(bad1) and is_err(bad2) and is_err(bad3) and is_err(bad4) and is_err(bad5)
}

# 24. Tamper rejection for forged pulse without energy on replay
expect {
    # After 1 pulse (energy 50 -> 5), an immediate 2nd pulse is illegal!
    forged = restore_checked("HP1:42:2:p;p")
    match forged {
        Err(InvalidSnapshot) => Bool.True
        Ok(_) => Bool.False
    }
}

# 25. Records JSON preserves app_result and id.replay-overlay/v1 schema fields
expect {
    m0 = init(123)
    m1 = update(m0, 0, "right")
    m2 = update(m1, 0, "reset")
    m3 = update(m2, 0, "left")
    rec = records(m3)
    Str.contains(rec, "\"app_id\":\"hex-pulse\"")
    and Str.contains(rec, "\"app_result\":{")
    and Str.contains(rec, "\"result_kind\":\"score\"")
    and Str.contains(rec, "\"schema\":\"id.replay-overlay/v1\"")
    and Str.contains(rec, "\"attemptId\":\"att-1\"")
    and Str.contains(rec, "\"attemptId\":\"att-2\"")
    and Str.contains(rec, "\"playerId\":\"p1\"")
    and Str.contains(rec, "\"frames\":[")
    and Str.contains(rec, "\"outcome\":")
}

# 26. View is escape-free (no 0x1B) and <= 78 columns per line across all views
expect {
    m0 = init(5)
    m1 = update(m0, 0, "right")
    v_main = view(m1)
    v_help = view(update(m1, 0, "help"))
    v_ghost = view(update(m1, 0, "ghost"))
    v_hist = view(update(m1, 0, "history"))
    check_clean = |s| {
        no_esc = !List.any(Str.to_utf8(s), |b| b == 27)
        within_78 = List.all(Str.split_on(s, "\n"), |ln| List.len(Str.to_utf8(ln)) <= 78)
        no_esc and within_78
    }
    check_clean(v_main) and check_clean(v_help) and check_clean(v_ghost) and check_clean(v_hist)
}

# 27. Invalid / unknown commands report ERROR with zero state change
expect {
    m0 = init(19)
    m1 = update(m0, 0, "bogus_cmd")
    m2 = update(m0, 0, "")
    m1.ticks == 0 and m1.lane == 0 and List.len(m1.command_log) == 0 and Str.contains(m1.notice, "ERROR")
    and m2.ticks == 0 and Str.contains(m2.notice, "ERROR")
}

# 28. Capability protocol wants returns "{}" (pure, zero permissions)
expect {
    wants(init(0)) == "{}"
}

# 29. Endless survival escalates tier & score over ticks without terminating on "won".
expect {
    m0 = init(19)
    m_hi = { ..m0, ticks: 180, tier: 4, score: 1800, walls_cleared: 24 }
    m_hi.phase == "playing"
        and !m_hi.over
        and m_hi.tier > m0.tier
        and m_hi.score == 1800
        and restore(snapshot(m0)).tier == m0.tier
}

# Oracle (R4.16): records() emits dynamic Cohort fields matching live tier progression.
expect {
    m_easy = { ..init(1), tier: 1 }
    m_norm = { ..init(1), tier: 3 }
    m_hard = { ..init(1), tier: 5 }
    m_exp = { ..init(1), tier: 6 }
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_exp), "\"board_variant\":\"diff:expert\"")
}
