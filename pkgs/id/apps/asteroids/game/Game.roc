import lib.RocNum
import lib.Key
import lib.RocJson
import lib.Screen
import graph.RunGraph
import sim.SimSnapshot
import lib.RocText
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Asteroids: deterministic fixed-point integer physics arcade game.
#
# All coordinates, velocities, headings, and PRNG draws are pure 64-bit integers
# (zero floats), ensuring byte-identical deterministic replay across fresh
# instances and mid-run snapshot/restore checkpoints.
#
# Arena: 4000 x 2000 fixed-point units (mapped to 40 x 20 cells in Screen view).
# Goal: clear wave 5 to WIN (lose all ships and the run is lost). Waves grow
# (2..6 large rocks) and speed up; UFOs hunt from tick 180.
# Controls: W/Up = thrust, A/Left & D/Right = rotate, S/Down = brake,
# Space/fire = shoot, H/hyperspace = jump (3 per wave), P/pause, resume,
# next_tick = assisted single-step, hint/help, R/restart, next (after a run).
# Word commands are case-insensitive and may be bracketed ("[Fire]" == "fire"),
# so the declared Buttons rows, the text box and the terminal share one path.
# Wave-1 opening physics & PRNG draws stay 100% backward-compatible; UFO saucers
# (Large 200 pts / Small Hunter 1000 pts) spawn only at ticks >= 180.
# Arcade quarter: grade S-F, win escalates tier / loss eases it, hint and
# next_tick assists are capped and create debt repaid from score gains,
# debt survives restart/next/restore, replaying a touched seed adds debt,
# junk is ERROR with zero gameplay change, and snapshots carry an additive
# integrity tag (legacy snapshots restore playable but assisted + in debt).

Asteroid : {
    x : I64,
    y : I64,
    vx : I64,
    vy : I64,
    size : U64, # 3 = large, 2 = medium, 1 = small
}

Shot : { x : I64, y : I64, vx : I64, vy : I64, ttl : U64 }

Ufo : {
    active : Bool,
    kind : Str, # "large" | "small"
    x : I64,
    y : I64,
    vx : I64,
    vy : I64,
    fire_cd : U64,
}

Model : {
    seed : U64,
    rng : U64,
    ship_x : I64,
    ship_y : I64,
    ship_vx : I64,
    ship_vy : I64,
    angle : U64, # 0..15 (22.5 deg steps, 0 = East)
    invuln : U64,
    asteroids : List(Asteroid),
    shots : List(Shot),
    cooldown : U64,
    ufo : Ufo,
    ufo_shots : List(Shot),
    score : U64,
    next_extra_life : U64,
    lives : U64,
    wave : U64,
    ticks : U64,
    paused : Bool,
    next_tick_assisted : Bool,
    phase : Str, # "playing" | "won" | "lost"
    jumps : U64, # hyperspace charges left this wave (refilled on wave clear)
    notice : Str, # last feedback line; "" = none (derived goal line shown)
    tier : I64, # difficulty -2..5: win +1 on [next], loss -1 (0 = legacy)
    debt : U64, # assist/replay debt, repaid first from score gains
    hints : U64, # hints used this run (cap 6, 25 debt each)
    steps : U64, # next_tick steps used this run (cap 60, 5 debt each)
}

Game := {}.{
    State : EndlessState
    program : {
        init : U64 -> EndlessState,
        update : EndlessState, U64, Str -> EndlessState,
        view : EndlessState -> Str,
        layout : EndlessState, U64, U64 -> Str,
        records : EndlessState -> Str,
        wants : EndlessState -> Str,
        snapshot : EndlessState -> Str,
        restore : Str -> EndlessState,
    }
    program = { init: endless_init, update: endless_update, view: endless_view, layout: endless_layout, records: endless_records, wants: endless_wants, snapshot: endless_snapshot, restore: endless_restore }
}

arena_w : I64
arena_w = 4000

arena_h : I64
arena_h = 2000

max_speed : I64
max_speed = 80

final_wave : U64
final_wave = 5

jumps_per_wave : U64
jumps_per_wave = 3

max_hints : U64
max_hints = 6

max_steps : U64
max_steps = 60

jumps_for : I64 -> U64
jumps_for = |tier| if tier >= 2 { 2 } else if tier < 0 { 4 } else { jumps_per_wave }

lives_for : I64 -> U64
lives_for = |tier| if tier < 0 { (3 - tier).to_u64_wrap() } else { 3 }

next_seed : U64 -> U64
next_seed = |seed| if seed >= 9223372036854775807 { 1 } else { seed + 1 }

## Grade S-F from outcome, debt-adjusted score, wave and lives left.
grade_of : Model -> Str
grade_of = |model| {
    eff = model.score - RocNum.min_u64(model.score, model.debt)
    if model.phase == "won" and eff >= 8000 and model.lives >= 2 {
        "S"
    } else if model.phase == "won" and eff >= 5500 {
        "A"
    } else if (model.phase == "won" and eff >= 3000) or (model.wave >= 5 and eff >= 4500) {
        "B"
    } else if model.phase == "won" or model.wave >= 4 or eff >= 2500 {
        "C"
    } else if model.wave >= 3 or eff >= 1000 {
        "D"
    } else if model.wave >= 2 or eff >= 200 or model.ticks >= 180 {
        "E"
    } else {
        "F"
    }
}

inactive_ufo : Ufo
inactive_ufo = { active: Bool.False, kind: "large", x: 0, y: 0, vx: 0, vy: 0, fire_cd: 0 }

init : U64 -> Model
init = |seed| init_tier(seed, 0)

init_tier : U64, I64 -> Model
init_tier = |seed, tier_in| {
    tier = clamp_i64(tier_in, -2, 5)
    r0 = if seed == 0 { 2685821657736338717 } else { seed }
    r1 = Rng.step(r0)
    r2 = Rng.step(r1)
    r3 = Rng.step(r2)
    r4 = Rng.step(r3)
    a1 = {
        x: 600 + (r1 % 2600).to_i64_wrap(),
        y: 250 + (r2 % 250).to_i64_wrap(),
        vx: 8 + (r1 % 12).to_i64_wrap(),
        vy: 5 + (r2 % 8).to_i64_wrap(),
        size: 3,
    }
    a2 = {
        x: 800 + (r3 % 2400).to_i64_wrap(),
        y: 1550 + (r4 % 250).to_i64_wrap(),
        vx: -8 - (r3 % 12).to_i64_wrap(),
        vy: -5 - (r4 % 8).to_i64_wrap(),
        size: 3,
    }
    base = {
        seed: seed,
        rng: r4,
        ship_x: 2000,
        ship_y: 1000,
        ship_vx: 0,
        ship_vy: 0,
        angle: 0,
        invuln: 120,
        shots: [],
        cooldown: 0,
        ufo: inactive_ufo,
        ufo_shots: [],
        asteroids: [a1, a2],
        score: 0,
        next_extra_life: 10000,
        lives: lives_for(tier),
        wave: 1,
        ticks: 0,
        paused: Bool.False,
        next_tick_assisted: Bool.False,
        phase: "playing",
        jumps: jumps_for(tier),
        notice: "",
        tier: tier,
        debt: 0,
        hints: 0,
        steps: 0,
    }
    if tier == 0 {
        base
    } else {
        field = spawn_wave_tier(1, tier, r4)
        { ..base, asteroids: field.list, rng: field.rng }
    }
}

## [restart] replays the same seed/tier: a touched run pays 50 debt and
## keeps its assist counters, so reset cannot farm hints/steps/grade.
restart_run : Model -> Model
restart_run = |model| {
    fresh = init_tier(model.seed, model.tier)
    touched = model.ticks > 0 or model.score > 0 or model.wave > 1 or model.hints > 0 or model.steps > 0
    total = model.debt + (if touched { 50 } else { 0 })
    {
        ..fresh,
        debt: total,
        hints: model.hints,
        steps: model.steps,
        next_tick_assisted: model.next_tick_assisted,
        notice: if touched { "Replay same seed, tier ${model.tier.to_str()}: +50 debt (${total.to_str()} owed)." } else { "" },
    }
}

## [next] after a run: a win escalates the tier, a loss eases it.
## Debt carries into the new run and is repaid from its score gains.
next_run : Model -> Model
next_run = |model| {
    tier2 =
        if model.phase == "won" {
            clamp_i64(model.tier + 1, -2, 5)
        } else {
            clamp_i64(model.tier - 1, -2, 5)
        }
    fresh = init_tier(next_seed(model.seed), tier2)
    shift = if model.phase == "won" { "Win escalates" } else { "Loss eases" }
    debt_note = if model.debt > 0 { " Debt ${model.debt.to_str()} carries." } else { "" }
    {
        ..fresh,
        debt: model.debt,
        notice: "${shift}: tier ${tier2.to_str()}, clear wave ${final_wave.to_str()} to win.${debt_note}",
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, ev|
    match RocJson.decode(ev) {
        Ok(event) =>
            if RocJson.get_string_or(event, "cap", "") == "time.tick" {
                if model.paused { model } else { tick(model) }
            } else {
                handle_input(model, ev)
            }
        Err(_) => handle_input(model, ev)
    }

## Normalise a word command: trim, lowercase, strip one pair of
## surrounding brackets, so "[Fire]", "FIRE" and "fire" are one command.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    lowered = RocText.lowercase(RocText.trim(raw))
    if Str.starts_with(lowered, "[") and RocText.ends_with(lowered, "]") {
        RocText.trim(RocText.drop_suffix(RocText.drop_prefix(lowered, "["), "]"))
    } else {
        lowered
    }
}

is_movement : Str -> Bool
is_movement = |cmd|
    cmd == "left" or cmd == "right" or cmd == "thrust" or cmd == "brake" or
    cmd == "fire" or cmd == "shoot" or cmd == "hyperspace" or cmd == "jump" or
    cmd == "warp" or cmd == "up" or cmd == "down" or cmd == "tick" or
    Str.starts_with(cmd, "tick ")

help_text : Model -> Str
help_text = |model|
    if model.phase == "won" {
        "Grade ${grade_of(model)}: wave ${final_wave.to_str()} cleared! [next] harder tier, [restart] replay (+debt)."
    } else if model.phase == "lost" {
        "Grade ${grade_of(model)}: lost wave ${model.wave.to_str()}. [next] easier tier, [restart] replay (+debt)."
    } else if model.paused {
        "Paused. [resume] play, [next_tick] step (5 debt), [restart] replay."
    } else {
        "GOAL clear wave ${final_wave.to_str()} (tier ${model.tier.to_str()}, debt ${model.debt.to_str()}). A/D turn W thrust S brake space fire H jump P pause; [hint] 25 debt."
    }

## Contextual hint: nearest rock, whether the nose is lined up on it,
## and the cheaper turn when it is not. Never reveals hidden state:
## every rock it names is already drawn on the screen.
hint_text : Model -> Str
hint_text = |model|
    if model.phase != "playing" or model.paused {
        help_text(model)
    } else if model.ufo.active {
        pts = if model.ufo.kind == "small" { "1000" } else { "200" }
        "Hint: DANGER UFO (${pts} pts) firing: shoot it or [hyperspace] (${model.jumps.to_str()} jumps left)."
    } else {
        nearest = List.fold(model.asteroids, { rock: { x: 0, y: 0, vx: 0, vy: 0, size: 0 }, dist2: 99999999 }, |best, rock| {
            dx = delta(rock.x - model.ship_x, arena_w)
            dy = delta(rock.y - model.ship_y, arena_h)
            d2 = dx * dx + dy * dy
            if d2 < best.dist2 { { rock: rock, dist2: d2 } } else { best }
        })
        if nearest.rock.size == 0 {
            "Hint: field clear. Hold on for the next wave."
        } else {
            aim = aim_angle_to(model.ship_x, model.ship_y, nearest.rock.x, nearest.rock.y)
            turn = (aim + 16 - model.angle) % 16
            cells = root(nearest.dist2) / 100
            size_word = if nearest.rock.size == 3 { "large" } else if nearest.rock.size == 2 { "medium" } else { "small" }
            move =
                if turn == 0 {
                    "lined up: [fire]"
                } else if turn <= 8 {
                    "[right] x${turn.to_str()} then [fire]"
                } else {
                    "[left] x${(16 - turn).to_str()} then [fire]"
                }
            danger = if model.invuln == 0 and cells <= 3 { "DANGER! " } else { "" }
            "Hint: ${danger}nearest ${size_word} rock ${cells.to_str()} cells, ${List.len(model.asteroids).to_str()} left: ${move}."
        }
    }

fire_or_notice : Model -> Model
fire_or_notice = |model|
    if model.cooldown > 0 {
        { ..model, notice: "ERROR: guns recharging: wait a beat, then [fire]." }
    } else if List.len(model.shots) >= 4 {
        { ..model, notice: "ERROR: four shots already out: let one land or fade." }
    } else {
        { ..fire(model), notice: "" }
    }

jump_or_notice : Model -> Model
jump_or_notice = |model|
    if model.jumps == 0 {
        { ..model, notice: "ERROR: no jumps left this wave: turn, thrust or brake clear." }
    } else {
        jumped = hyperspace(model)
        { ..jumped, notice: "Hyperspace! ${jumped.jumps.to_str()} jumps left this wave, shield up." }
    }

handle_input : Model, Str -> Model
handle_input = |model, ev|
    if ev == " " {
        if model.phase != "playing" {
            { ..model, notice: help_text(model) }
        } else if model.paused {
            { ..model, notice: "Paused: [resume] or [next_tick] to step." }
        } else {
            fire_or_notice(model)
        }
    } else if (ev == "\r" or ev == "\n") and model.phase != "playing" {
        restart_run(model)
    } else {
        cmd = normalize_cmd(ev)
        if cmd == "" {
            { ..model, notice: "ERROR: empty command. Try [fire] [thrust] [hint] [help]." }
        } else if cmd == "help" or cmd == "?" or cmd == "commands" {
            { ..model, notice: help_text(model) }
        } else if cmd == "hint" or cmd == "tip" {
            if model.phase != "playing" or model.paused {
                { ..model, notice: hint_text(model) }
            } else if model.hints >= max_hints {
                { ..model, notice: "ERROR: hint cap ${max_hints.to_str()}/run reached; fly it yourself, pilot." }
            } else {
                { ..model, hints: model.hints + 1, debt: model.debt + 25, notice: "${hint_text(model)} [+25 debt]" }
            }
        } else if cmd == "restart" or cmd == "reset" or cmd == "retry" or cmd == "r" {
            restart_run(model)
        } else if cmd == "next" or cmd == "n" {
            if model.phase == "playing" {
                { ..model, notice: "ERROR: [next] unlocks after the run: win wave ${final_wave.to_str()} or lose all ships first." }
            } else {
                next_run(model)
            }
        } else if cmd == "pause" or cmd == "p" {
            if model.phase != "playing" {
                { ..model, notice: help_text(model) }
            } else {
                toggle_pause(model)
            }
        } else if cmd == "resume" {
            if model.paused {
                { ..model, paused: Bool.False, notice: "Resumed. Clear wave ${final_wave.to_str()} to win." }
            } else {
                { ..model, notice: "ERROR: not paused: [pause] freezes the clock." }
            }
        } else if cmd == "next_tick" or cmd == "next tick" or cmd == "step" {
            if model.phase != "playing" {
                { ..model, notice: help_text(model) }
            } else if model.steps >= max_steps {
                { ..model, notice: "ERROR: next_tick cap ${max_steps.to_str()}/run reached; [resume] and fly." }
            } else {
                tick({ ..model, next_tick_assisted: Bool.True, steps: model.steps + 1, debt: model.debt + 5 })
            }
        } else if model.phase != "playing" and is_movement(cmd) {
            { ..model, notice: help_text(model) }
        } else if model.paused and is_movement(cmd) {
            { ..model, notice: "Paused: [resume] to fly, [next_tick] to step once." }
        } else if cmd == "thrust" or cmd == "up" or cmd == "w" {
            { ..thrust(model), notice: "" }
        } else if cmd == "brake" or cmd == "down" or cmd == "s" {
            { ..brake(model), notice: "" }
        } else if cmd == "fire" or cmd == "shoot" or cmd == "space" {
            fire_or_notice(model)
        } else if cmd == "left" or cmd == "a" {
            { ..rotate_left(model), notice: "" }
        } else if cmd == "right" or cmd == "d" {
            { ..rotate_right(model), notice: "" }
        } else if cmd == "hyperspace" or cmd == "jump" or cmd == "warp" or cmd == "h" {
            jump_or_notice(model)
        } else if cmd == "tick" {
            tick(model)
        } else if Str.starts_with(cmd, "tick ") {
            n_str = RocText.trim(Str.drop_prefix(cmd, "tick "))
            match U64.from_str(n_str) {
                Ok(n) =>
                    if n == 0 {
                        { ..model, notice: "ERROR: tick 0 does nothing: use tick or tick N (1-60)." }
                    } else if n > 60 {
                        { ..advance_ticks(model, 60), notice: "Capped at tick 60 per command." }
                    } else {
                        advance_ticks(model, n)
                    }
                Err(_) => { ..model, notice: "ERROR: use tick or tick N with N from 1 to 60." }
            }
        } else if is_key_stream(cmd) {
            List.fold(Key.parse(RocText.trim(ev)), model, apply_key)
        } else {
            { ..model, notice: "ERROR: unknown command \"${notice_chunk(RocText.trim(ev), 0)}\": try [fire] [thrust] [hint] [help]." }
        }
    }

## A raw key stream ("wwd", arrow escape sequences) still drives the
## ship key by key, exactly as before word commands existed.
is_key_stream : Str -> Bool
is_key_stream = |cmd| {
    bytes = Str.to_utf8(cmd)
    len = List.len(bytes)
    len >= 2 and len <= 8 and
    ((List.first(bytes) ?? 0) == 27 or
    List.all(bytes, |b|
        b == 32 or b == 119 or b == 97 or b == 115 or b == 100 or b == 104))
}

advance_ticks : Model, U64 -> Model
advance_ticks = |model, n|
    if n == 0 or model.phase != "playing" or model.paused {
        model
    } else {
        advance_ticks(tick(model), n - 1)
    }

toggle_pause : Model -> Model
toggle_pause = |model|
    if model.phase != "playing" {
        model
    } else if model.paused {
        { ..model, paused: Bool.False, notice: "Resumed. Clear wave ${final_wave.to_str()} to win." }
    } else {
        { ..model, paused: Bool.True, notice: "Paused. [resume] play, [next_tick] step once (assisted)." }
    }

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.phase != "playing" {
        match key {
            Enter | Char("r") | Char("R") => restart_run(model)
            Char("n") | Char("N") => next_run(model)
            _ => model
        }
    } else {
        match key {
            Char("p") | Char("P") => toggle_pause(model)
            Char("r") | Char("R") => restart_run(model)
            _ =>
                if model.paused {
                    model
                } else {
                    match key {
                        Up | Char("w") | Char("W") => thrust(model)
                        Down | Char("s") | Char("S") => brake(model)
                        Left | Char("a") | Char("A") => rotate_left(model)
                        Right | Char("d") | Char("D") => rotate_right(model)
                        Char(" ") => fire_or_notice(model)
                        Char("h") | Char("H") => jump_or_notice(model)
                        _ => model
                    }
                }
        }
    }

rotate_left : Model -> Model
rotate_left = |model|
    if model.phase != "playing" { model } else { { ..model, angle: (model.angle + 15) % 16 } }

rotate_right : Model -> Model
rotate_right = |model|
    if model.phase != "playing" { model } else { { ..model, angle: (model.angle + 1) % 16 } }

thrust : Model -> Model
thrust = |model|
    if model.phase != "playing" {
        model
    } else {
        dx = cos16(model.angle) / 12
        dy = sin16(model.angle) / 12
        {
            ..model,
            ship_vx: clamp_i64(model.ship_vx + dx, 0 - max_speed, max_speed),
            ship_vy: clamp_i64(model.ship_vy + dy, 0 - max_speed, max_speed),
        }
    }

## Brake halves drift so thrust overshoot is recoverable without a
## full opposite burn (the old ship could only accelerate).
brake : Model -> Model
brake = |model|
    if model.phase != "playing" { model } else { { ..model, ship_vx: model.ship_vx / 2, ship_vy: model.ship_vy / 2 } }

hyperspace : Model -> Model
hyperspace = |model|
    if model.phase != "playing" or model.jumps == 0 {
        model
    } else {
        r1 = Rng.step(model.rng)
        r2 = Rng.step(r1)
        nx = (r1 % arena_w.to_u64_wrap()).to_i64_wrap()
        ny = (r2 % arena_h.to_u64_wrap()).to_i64_wrap()
        {
            ..model,
            rng: r2,
            ship_x: nx,
            ship_y: ny,
            ship_vx: 0,
            ship_vy: 0,
            invuln: 24,
            jumps: if model.jumps > 0 { model.jumps - 1 } else { 0 },
        }
    }

fire : Model -> Model
fire = |model|
    if model.phase != "playing" or model.cooldown > 0 or List.len(model.shots) >= 4 {
        model
    } else {
        dx = cos16(model.angle)
        dy = sin16(model.angle)
        shot = {
            x: wrap_i64(model.ship_x + dx / 2, arena_w),
            y: wrap_i64(model.ship_y + dy / 2, arena_h),
            vx: model.ship_vx + (dx * 145) / 100,
            vy: model.ship_vy + (dy * 145) / 100,
            ttl: 22,
        }
        { ..model, shots: List.append(model.shots, shot), cooldown: 6 }
    }

delta : I64, I64 -> I64
delta = |v, lim| wrap_i64(v + lim / 2, lim) - lim / 2

root : I64 -> I64
root = |value| {
    bounds = List.fold(List.repeat(0, 17), { lo: 0, hi: 131072 }, |range, _| {
        mid = (range.lo + range.hi) / 2
        if mid * mid > value { { ..range, hi: mid } } else { { ..range, lo: mid } }
    })
    bounds.lo
}

contact : I64, I64, I64, I64, I64, Asteroid -> I64
contact = |x, y, vx, vy, radius, rock| {
    dx = delta(rock.x - x, arena_w)
    dy = delta(rock.y - y, arena_h)
    ux = vx - rock.vx
    uy = vy - rock.vy
    r = radius + 45 * rock.size.to_i64_wrap()
    gap = dx * dx + dy * dy - r * r
    along = dx * ux + dy * uy
    speed2 = ux * ux + uy * uy
    if gap <= 0 {
        0
    } else if along <= 0 or speed2 == 0 {
        1025
    } else {
        disc = along * along - speed2 * gap
        if disc < 0 {
            1025
        } else {
            entry = along - root(disc)
            if entry > speed2 { 1025 } else { (entry * 1024) / speed2 }
        }
    }
}

contact_circle : I64, I64, I64, I64, I64, I64, I64, I64, I64 -> Bool
contact_circle = |x1, y1, vx1, vy1, x2, y2, vx2, vy2, combined_r| {
    dx = delta(x2 - x1, arena_w)
    dy = delta(y2 - y1, arena_h)
    ux = vx1 - vx2
    uy = vy1 - vy2
    gap = dx * dx + dy * dy - combined_r * combined_r
    along = dx * ux + dy * uy
    speed2 = ux * ux + uy * uy
    if gap <= 0 {
        Bool.True
    } else if along <= 0 or speed2 == 0 {
        Bool.False
    } else {
        disc = along * along - speed2 * gap
        if disc < 0 {
            Bool.False
        } else {
            entry = along - root(disc)
            entry <= speed2
        }
    }
}

move_rock : Asteroid -> Asteroid
move_rock = |a| { ..a, x: wrap_i64(a.x + a.vx, arena_w), y: wrap_i64(a.y + a.vy, arena_h) }

Volley : {
    rocks : List(Asteroid),
    children : List(Asteroid),
    shots : List(Shot),
    ufo : Ufo,
    rng : U64,
    score : U64,
}

advance_shot : Volley, Shot -> Volley
advance_shot = |v, shot| {
    # Check player shot vs active UFO first if UFO is active
    hit_ufo =
        v.ufo.active
        and contact_circle(shot.x, shot.y, shot.vx, shot.vy, v.ufo.x, v.ufo.y, v.ufo.vx, v.ufo.vy, 65)
    if hit_ufo {
        ufo_pts = if v.ufo.kind == "small" { 1000 } else { 200 }
        { ..v, ufo: inactive_ufo, score: v.score + ufo_pts }
    } else {
        first = List.fold_with_index(v.rocks, { idx: 0, time: 1025 }, |best, rock, i| {
            t = contact(shot.x, shot.y, shot.vx, shot.vy, 10, rock)
            if t < best.time { { idx: i, time: t } } else { best }
        })
        if first.time > 1024 {
            if shot.ttl <= 1 {
                v
            } else {
                moved = {
                    ..shot,
                    x: wrap_i64(shot.x + shot.vx, arena_w),
                    y: wrap_i64(shot.y + shot.vy, arena_h),
                    ttl: shot.ttl - 1,
                }
                { ..v, shots: List.append(v.shots, moved) }
            }
        } else {
            match List.get(v.rocks, first.idx) {
                Err(_) => v
                Ok(impact) => {
                    hit = move_rock(impact)
                    others = remove_at(v.rocks, first.idx)
                    if hit.size == 1 {
                        { ..v, rocks: others, score: v.score + 100 }
                    } else {
                        r1 = Rng.step(v.rng)
                        r2 = Rng.step(r1)
                        kx = 6 + (r1 % 8).to_i64_wrap()
                        ky = 6 + (r2 % 8).to_i64_wrap()
                        c1 = {
                            x: wrap_i64(hit.x + 50, arena_w),
                            y: wrap_i64(hit.y + 40, arena_h),
                            vx: clamp_i64(hit.vx + kx, -48, 48),
                            vy: clamp_i64(hit.vy - ky, -48, 48),
                            size: hit.size - 1,
                        }
                        c2 = {
                            x: wrap_i64(hit.x - 50, arena_w),
                            y: wrap_i64(hit.y - 40, arena_h),
                            vx: clamp_i64(hit.vx - kx, -48, 48),
                            vy: clamp_i64(hit.vy + ky, -48, 48),
                            size: hit.size - 1,
                        }
                        points = if hit.size == 3 { 20 } else { 50 }
                        { ..v, rocks: others, score: v.score + points, rng: r2, children: List.concat(v.children, [c1, c2]) }
                    }
                }
            }
        }
    }
}

remove_at : List(Asteroid), U64 -> List(Asteroid)
remove_at = |asts, drop_idx|
    List.fold_with_index(asts, [], |acc, ast, i|
        if i == drop_idx { acc } else { List.append(acc, ast) })

spawn_wave : U64, U64 -> { list : List(Asteroid), rng : U64 }
spawn_wave = |wave, rng_in| spawn_wave_tier(wave, 0, rng_in)

spawn_wave_tier : U64, I64, U64 -> { list : List(Asteroid), rng : U64 }
spawn_wave_tier = |wave, tier, rng_in| {
    base_count = if wave >= 5 { RocNum.min_u64(6 + (wave - 5), 12) } else { wave + 1 }
    count =
        if tier > 0 {
            base_count + RocNum.min_u64(tier.to_u64_wrap(), 2)
        } else if tier <= -2 and wave == 1 {
            1
        } else {
            base_count
        }
    List.fold_with_index(List.repeat(0, count), { list: [], rng: rng_in }, |acc, _, i| {
        r1 = Rng.step(acc.rng)
        r2 = Rng.step(r1)
        side : I64
        side = if i % 2 == 0 { 1 } else { -1 }
        raw_boost = ((wave - 1) * 3).to_i64_wrap() + tier * 2
        boost = if raw_boost > 42 { 42 } else { raw_boost }
        mag_x = 8 + boost + (r1 % 14).to_i64_wrap()
        mag_y = 6 + boost + (r2 % 10).to_i64_wrap()
        a = {
            x: wrap_i64(i.to_i64_wrap() * 650 + (r1 % 400).to_i64_wrap(), arena_w),
            y: 1000 - side * (600 + (r2 % 300).to_i64_wrap()),
            vx: side * (if mag_x < 4 { 4 } else { mag_x }),
            vy: side * (if mag_y < 3 { 3 } else { mag_y }),
            size: 3,
        }
        { list: List.append(acc.list, a), rng: r2 }
    })
}

# --- UFO Saucer AI (active only when ticks >= 180 or already active) -------

aim_angle_to : I64, I64, I64, I64 -> U64
aim_angle_to = |fx, fy, tx, ty| {
    dx = delta(tx - fx, arena_w)
    dy = delta(ty - fy, arena_h)
    best = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], { ang: 0, dot: -1000000000 }, |acc, a| {
        d = dx * cos16(a) + dy * sin16(a)
        if d > acc.dot { { ang: a, dot: d } } else { acc }
    })
    best.ang
}

step_ufo : Ufo, List(Shot), U64, U64, U64, I64, I64, I64 -> { ufo : Ufo, ufo_shots : List(Shot), rng : U64 }
step_ufo = |ufo, existing_shots, rng_in, next_ticks, wave, ship_x, ship_y, tier| {
    # Advance existing UFO shots first
    moved_shots = List.fold(existing_shots, [], |acc, s|
        if s.ttl <= 1 {
            acc
        } else {
            List.append(acc, {
                ..s,
                x: wrap_i64(s.x + s.vx, arena_w),
                y: wrap_i64(s.y + s.vy, arena_h),
                ttl: s.ttl - 1,
            })
        })

    if !ufo.active {
        # Spawn UFO ONLY when ticks >= 180 (wave-1 short traces are 100% untouched!);
        # late waves call them in more often.
        interval = if tier >= 2 { 120 } else if wave >= 4 or tier >= 1 { 150 } else { 180 }
        start_tick = if tier >= 2 { 120 } else if tier < 0 { 240 } else { 180 }
        if next_ticks >= start_tick and next_ticks % interval == 0 {
            r1 = Rng.step(rng_in)
            r2 = Rng.step(r1)
            kind = if (wave >= 3 or tier >= 2) and (r1 % 2 == 0) { "small" } else { "large" }
            dir : I64
            dir = if r1 % 2 == 0 { 1 } else { -1 }
            spd : I64
            spd = if kind == "small" { 36 } else { 26 }
            spawn_x : I64
            spawn_x = if dir > 0 { 100 } else { 3900 }
            spawn_y : I64
            spawn_y = 200 + (r2 % 1600).to_i64_wrap()
            new_ufo = { active: Bool.True, kind: kind, x: spawn_x, y: spawn_y, vx: dir * spd, vy: 0, fire_cd: 35 }
            { ufo: new_ufo, ufo_shots: moved_shots, rng: r2 }
        } else {
            { ufo: ufo, ufo_shots: moved_shots, rng: rng_in }
        }
    } else {
        # Move active UFO; jink vertically every 30 ticks; leaves after one crossing
        r1 = if next_ticks % 30 == 0 { Rng.step(rng_in) } else { rng_in }
        next_vy =
            if next_ticks % 30 == 0 {
                rem = r1 % 3
                if rem == 0 { -18 } else if rem == 1 { 0 } else { 18 }
            } else {
                ufo.vy
            }
        nx = wrap_i64(ufo.x + ufo.vx, arena_w)
        ny = wrap_i64(ufo.y + next_vy, arena_h)
        crossed = (ufo.vx > 0 and nx < ufo.x) or (ufo.vx < 0 and nx > ufo.x)
        if crossed {
            # One crossing per saucer: it leaves instead of wrapping forever.
            { ufo: inactive_ufo, ufo_shots: moved_shots, rng: r1 }
        } else if ufo.fire_cd <= 1 and List.len(moved_shots) < 3 {
            r2 = Rng.step(r1)
            ang =
                if ufo.kind == "small" {
                    aim_angle_to(nx, ny, ship_x, ship_y)
                } else {
                    r2 % 16
                }
            bolt = {
                x: nx,
                y: ny,
                vx: (cos16(ang) * 95) / 100,
                vy: (sin16(ang) * 95) / 100,
                ttl: 24,
            }
            {
                ufo: { ..ufo, x: nx, y: ny, vy: next_vy, fire_cd: if ufo.kind == "small" { 36 } else { 48 } },
                ufo_shots: List.append(moved_shots, bolt),
                rng: r2,
            }
        } else {
            {
                ufo: { ..ufo, x: nx, y: ny, vy: next_vy, fire_cd: if ufo.fire_cd > 0 { ufo.fire_cd - 1 } else { 0 } },
                ufo_shots: moved_shots,
                rng: r1,
            }
        }
    }
}

award_extra_lives : U64, U64, U64 -> { lives : U64, next_extra_life : U64 }
award_extra_lives = |score, lives, threshold|
    if score >= threshold {
        gained = (score - threshold) / 10000 + 1
        capped = if lives + gained > 9 { 9 } else { lives + gained }
        { lives: capped, next_extra_life: threshold + gained * 10000 }
    } else {
        { lives: lives, next_extra_life: threshold }
    }

tick : Model -> Model
tick = |model|
    if model.phase != "playing" {
        model
    } else {
        volley = List.fold(model.shots, {
            rocks: model.asteroids,
            children: [],
            shots: [],
            ufo: model.ufo,
            rng: model.rng,
            score: model.score,
        }, advance_shot)
        moved = List.concat(List.map(volley.rocks, move_rock), volley.children)
        next_ticks = model.ticks + 1
        ufo_step = step_ufo(volley.ufo, model.ufo_shots, volley.rng, next_ticks, model.wave, model.ship_x, model.ship_y, model.tier)
        gain = volley.score - model.score
        pay = RocNum.min_u64(model.debt, gain)
        score1 = volley.score - pay
        debt1 = model.debt - pay
        life_check = award_extra_lives(score1, model.lives, model.next_extra_life)

        next = {
            ..model,
            ship_x: wrap_i64(model.ship_x + model.ship_vx, arena_w),
            ship_y: wrap_i64(model.ship_y + model.ship_vy, arena_h),
            ship_vx: (model.ship_vx * 99) / 100,
            ship_vy: (model.ship_vy * 99) / 100,
            invuln: if model.invuln > 0 { model.invuln - 1 } else { 0 },
            cooldown: if model.cooldown > 0 { model.cooldown - 1 } else { 0 },
            asteroids: moved,
            shots: volley.shots,
            ufo: ufo_step.ufo,
            ufo_shots: ufo_step.ufo_shots,
            score: score1,
            debt: debt1,
            lives: life_check.lives,
            next_extra_life: life_check.next_extra_life,
            rng: ufo_step.rng,
            ticks: next_ticks,
            notice:
                if ufo_step.ufo.active and !model.ufo.active {
                    "DANGER: UFO saucer inbound! Shoot it (200/1000 pts) or jump."
                } else if life_check.lives > model.lives {
                    "Extra ship at ${score1.to_str()} pts! Lives: ${life_check.lives.to_str()}."
                } else {
                    model.notice
                },
        }
        if List.is_empty(moved) {
            wave = model.wave + 1
            milestone = model.wave % final_wave == 0
            wave_bonus = (if model.wave >= 2 { model.wave * 100 } else { 0 }) + (if model.wave > final_wave and milestone { 500 } else { 0 })
            pay2 = RocNum.min_u64(next.debt, wave_bonus)
            bonus_score = next.score + wave_bonus - pay2
            bonus_debt = next.debt - pay2
            bonus_lives = award_extra_lives(bonus_score, next.lives, next.next_extra_life)
            bonus_text = if wave_bonus > 0 { " +${wave_bonus.to_str()} bonus" } else { "" }
            field_spawn = spawn_wave_tier(wave, model.tier, ufo_step.rng)
            wave_label =
                if wave > final_wave {
                    cycle = (wave - 1) / final_wave + 1
                    "Wave ${wave.to_str()} (OVERCLOCK C${cycle.to_str()})"
                } else {
                    "Wave ${wave.to_str()}/${final_wave.to_str()}"
                }
            milestone_text = if milestone { " Milestone!" } else { "" }
            {
                ..next,
                wave: wave,
                score: bonus_score,
                debt: bonus_debt,
                lives: bonus_lives.lives,
                next_extra_life: bonus_lives.next_extra_life,
                asteroids: field_spawn.list,
                rng: field_spawn.rng,
                shots: [],
                ufo_shots: [],
                invuln: 60,
                jumps: jumps_for(model.tier),
                notice: "Wave ${model.wave.to_str()} cleared${bonus_text}!${milestone_text} ${wave_label}: ${List.len(field_spawn.list).to_str()} rocks, faster. Jumps refilled.",
            }
        } else {
            rock_hit = List.any(volley.rocks, |rock|
                contact(model.ship_x, model.ship_y, model.ship_vx, model.ship_vy, 45, rock) <= 1024)
            ufo_hit =
                ufo_step.ufo.active
                and contact_circle(model.ship_x, model.ship_y, model.ship_vx, model.ship_vy, ufo_step.ufo.x, ufo_step.ufo.y, ufo_step.ufo.vx, ufo_step.ufo.vy, 90)
            bolt_hit = List.any(ufo_step.ufo_shots, |b|
                contact_circle(model.ship_x, model.ship_y, model.ship_vx, model.ship_vy, b.x, b.y, b.vx, b.vy, 55))
            if model.invuln == 0 and (rock_hit or ufo_hit or bolt_hit) {
                if next.lives <= 1 {
                    lost_model = {
                        ..next,
                        lives: 0,
                        ship_vx: 0,
                        ship_vy: 0,
                        phase: "lost",
                        paused: Bool.False,
                        shots: [],
                        ufo_shots: [],
                        notice: "",
                    }
                    { ..lost_model, notice: "GAME OVER grade ${grade_of(lost_model)} wave ${model.wave.to_str()}/${final_wave.to_str()}, score ${next.score.to_str()}. [next] easier or [restart]." }
                } else {
                    {
                        ..next,
                        ship_x: 2000,
                        ship_y: 1000,
                        ship_vx: 0,
                        ship_vy: 0,
                        invuln: 90,
                        lives: next.lives - 1,
                        shots: [],
                        ufo_shots: [],
                        cooldown: 0,
                        notice: "Ship destroyed! ${(next.lives - 1).to_str()} ships left, shield up: clear the rocks.",
                    }
                }
            } else {
                next
            }
        }
    }

# --- fixed-point integer math ----------------------------------------------

cos16 : U64 -> I64
cos16 = |a|
    match a % 16 {
        0 => 100
        1 => 92
        2 => 71
        3 => 38
        4 => 0
        5 => -38
        6 => -71
        7 => -92
        8 => -100
        9 => -92
        10 => -71
        11 => -38
        12 => 0
        13 => 38
        14 => 71
        _ => 92
    }

sin16 : U64 -> I64
sin16 = |a|
    match a % 16 {
        0 => 0
        1 => 38
        2 => 71
        3 => 92
        4 => 100
        5 => 92
        6 => 71
        7 => 38
        8 => 0
        9 => -38
        10 => -71
        11 => -92
        12 => -100
        13 => -92
        14 => -71
        _ => -38
    }

wrap_i64 : I64, I64 -> I64
wrap_i64 = |v, lim| {
    r = v % lim
    if r < 0 { r + lim } else { r }
}

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

# --- rendering -------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

## Nearest rock distance in cells, for the DANGER line.
nearest_rock_cells : Model -> U64
nearest_rock_cells = |model| {
    best = List.fold(model.asteroids, 99999999, |acc, rock| {
        dx = delta(rock.x - model.ship_x, arena_w)
        dy = delta(rock.y - model.ship_y, arena_h)
        d2 = dx * dx + dy * dy
        if d2 < acc { d2 } else { acc }
    })
    (root(best) / 100).to_u64_wrap()
}

status_line : Model -> Str
status_line = |model|
    if model.phase == "won" {
        "YOU WIN! Grade ${grade_of(model)} score ${model.score.to_str()} tier ${model.tier.to_str()}"
    } else if model.phase == "lost" {
        "GAME OVER grade ${grade_of(model)} wave ${model.wave.to_str()}/${final_wave.to_str()} score ${model.score.to_str()}"
    } else if model.paused {
        "PAUSED wave ${model.wave.to_str()}/${final_wave.to_str()} debt:${model.debt.to_str()}"
    } else if model.ufo.active {
        "DANGER: UFO firing! Shoot it or [hyperspace]"
    } else if model.invuln == 0 and nearest_rock_cells(model) <= 3 {
        "DANGER: rock close! Turn, thrust or [hyperspace]"
    } else {
        tier_note = if model.tier != 0 { " T${model.tier.to_str()}" } else { "" }
        debt_note = if model.debt > 0 { " debt:${model.debt.to_str()}" } else { "" }
        "GOAL clear wave ${final_wave.to_str()} (W${model.wave.to_str()}/${final_wave.to_str()}) j:${model.jumps.to_str()}${tier_note}${debt_note}"
    }

## Declared button rows: every label is an accepted command verbatim,
## and the rows are state-aware so no button is dead.
button_rows : Model -> List(Str)
button_rows = |model|
    if model.phase != "playing" {
        ["Buttons: [next] [restart] [hint] [help]"]
    } else if model.paused {
        step_btn = if model.steps >= max_steps { "[help]" } else { "[next_tick]" }
        ["Buttons: [resume] ${step_btn} [restart]", "Buttons: [hint] [help]"]
    } else {
        jump_btn = if model.jumps > 0 { "[hyperspace]" } else { "[tick]" }
        hint_btn = if model.hints >= max_hints { "[tick]" } else { "[hint]" }
        [
            "Buttons: [left] [right] [thrust] [brake]",
            "Buttons: [fire] ${jump_btn} [restart]",
            "Buttons: [pause] ${hint_btn} [help]",
        ]
    }

notice_line : Model -> Str
notice_line = |model|
    if model.notice != "" {
        model.notice
    } else {
        "Break rocks 20/50/100 pts, UFO 200/1000, extra ship every 10000."
    }

## First 40 bytes / next 40 bytes of a notice, for the two text rows.
notice_chunk : Str, U64 -> Str
notice_chunk = |text, start| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= start {
        ""
    } else {
        RocText.text_of(List.sublist(bytes, { start: start, len: 40 }))
    }
}

view : Model -> Str
view = |model| {
    badge = if model.paused { " [PAUSED]" } else if model.invuln > 0 { " [SHLD]" } else { "" }
    hud = "ASTEROIDS S:${model.score.to_str()} L:${model.lives.to_str()} W${model.wave.to_str()}/${final_wave.to_str()} ROCKS:${List.len(model.asteroids).to_str()}${badge}"
    s0 = Screen.put_text(Screen.new(40, 28), 0, 0, hud, { fg: 226, bg: 0, bold: Bool.True })
    s1 = List.fold(model.asteroids, s0, |scr, a| {
        cx = (a.x / 100).to_u64_wrap()
        cy = 1 + (a.y / 100).to_u64_wrap()
        glyph = if a.size == 3 { "O" } else if a.size == 2 { "o" } else { "." }
        col = if a.size == 3 { 208 } else if a.size == 2 { 220 } else { 250 }
        Screen.put_text(scr, cx, cy, glyph, { fg: col, bg: 0, bold: a.size == 3 })
    })
    s_ufo =
        if model.ufo.active {
            ux = (model.ufo.x / 100).to_u64_wrap()
            uy = 1 + (model.ufo.y / 100).to_u64_wrap()
            ug = if model.ufo.kind == "small" { "<>" } else { "<=>" }
            Screen.put_text(s1, ux, uy, ug, { fg: 196, bg: 0, bold: Bool.True })
        } else {
            s1
        }
    s_ub = List.fold(model.ufo_shots, s_ufo, |scr, b|
        Screen.put_text(scr, (b.x / 100).to_u64_wrap(), 1 + (b.y / 100).to_u64_wrap(), "+", { fg: 196, bg: 0, bold: Bool.True }))
    trails = List.fold(model.shots, s_ub, |scr, shot|
        Screen.put_text(scr, (shot.x / 100).to_u64_wrap(), 1 + (shot.y / 100).to_u64_wrap(), "*", { fg: 227, bg: 0, bold: Bool.True }))
    sx = (model.ship_x / 100).to_u64_wrap()
    sy = 1 + (model.ship_y / 100).to_u64_wrap()
    ship_ch = ship_glyph(model.angle)
    s2 = Screen.put_text(trails, sx, sy, ship_ch, { fg: 51, bg: 0, bold: Bool.True })
    s3 = Screen.put_text(s2, 0, 21, status_line(model), { fg: 208, bg: 0, bold: Bool.True })
    s4 = Screen.put_text(s3, 0, 22, notice_chunk(notice_line(model), 0), plain)
    s5 = Screen.put_text(s4, 0, 23, notice_chunk(notice_line(model), 40), plain)
    rows = button_rows(model)
    s6 = Screen.put_text(s5, 0, 24, List.get(rows, 0) ?? "", plain)
    s7 = Screen.put_text(s6, 0, 25, List.get(rows, 1) ?? "", plain)
    s8 = Screen.put_text(s7, 0, 26, List.get(rows, 2) ?? "", plain)
    controls_line = "Controls: A/D turn W/S move Spc fire P"
    Screen.render_json(Screen.put_text(s8, 0, 27, controls_line, plain))
}

ship_glyph : U64 -> Str
ship_glyph = |a|
    if a <= 1 or a >= 15 {
        ">"
    } else if a >= 2 and a <= 6 {
        "v"
    } else if a >= 7 and a <= 10 {
        "<"
    } else {
        "^"
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- records, wants, snapshot ----------------------------------------------

count_size : List(Asteroid), U64 -> U64
count_size = |asts, sz| List.count_if(asts, |a| a.size == sz)

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    vals = [
        model.seed,
        model.rng,
        model.ship_x.to_u64_wrap(),
        model.ship_y.to_u64_wrap(),
        model.angle,
        model.score,
        model.lives,
        model.wave,
        model.ticks,
        List.len(model.asteroids),
        if model.ufo.active { 1 } else { 0 },
        (model.tier + 2).to_u64_wrap(),
        model.debt,
        model.hints,
        model.steps,
    ]
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(vals))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "asteroids-s${model.seed.to_str()}-t${model.tier.to_str()}-w${model.wave.to_str()}"
    if model.phase != "playing" and !model.next_tick_assisted and model.debt == 0 {
        match RunGraph.plan_leaderboard_entry({
            app_id: "asteroids",
            run_id: run_id,
            player_id: "pilot",
            cohort: "default",
            score: model.score,
            metric: "score",
            provenance: "self_reported",
            next_tick_assisted: model.next_tick_assisted,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "asteroids",
            build_sha256: "asteroids-v3",
            seed: model.seed,
            cohort: "default",
            offline: Bool.False,
            started_at: model.ticks,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |model| {
    first_ast = match List.first(model.asteroids) {
        Ok(a) => a
        Err(_) => { x: 0, y: 0, vx: 0, vy: 0, size: 0 }
    }
    outcome = if model.phase == "lost" { "game_over" } else if model.phase == "won" { "won" } else { "in_progress" }
    eligible = !model.next_tick_assisted and model.debt == 0
    milestone = model.phase != "playing" or (model.wave > 1 and model.invuln == 60)
    encode_or_crash(
        RocJson.Object([
            { key: "arena_w", value: RocJson.Number(arena_w.to_str()) },
            { key: "arena_h", value: RocJson.Number(arena_h.to_str()) },
            { key: "ship_x", value: RocJson.Number(model.ship_x.to_str()) },
            { key: "ship_y", value: RocJson.Number(model.ship_y.to_str()) },
            { key: "ship_vx", value: RocJson.Number(model.ship_vx.to_str()) },
            { key: "ship_vy", value: RocJson.Number(model.ship_vy.to_str()) },
            { key: "angle", value: RocJson.Number(model.angle.to_str()) },
            { key: "invuln", value: RocJson.Number(model.invuln.to_str()) },
            { key: "cooldown", value: RocJson.Number(model.cooldown.to_str()) },
            { key: "asteroids", value: RocJson.Array(List.map(model.asteroids, ast_json)) },
            { key: "shots", value: RocJson.Array(List.map(model.shots, shot_json)) },
            { key: "ast_x", value: RocJson.Number(first_ast.x.to_str()) },
            { key: "ast_y", value: RocJson.Number(first_ast.y.to_str()) },
            { key: "large_count", value: RocJson.Number(count_size(model.asteroids, 3).to_str()) },
            { key: "medium_count", value: RocJson.Number(count_size(model.asteroids, 2).to_str()) },
            { key: "small_count", value: RocJson.Number(count_size(model.asteroids, 1).to_str()) },
            { key: "asteroids_count", value: RocJson.Number(List.len(model.asteroids).to_str()) },
            { key: "ufo_active", value: RocJson.Bool(model.ufo.active) },
            { key: "ufo_kind", value: RocJson.String(model.ufo.kind) },
            { key: "ufo_shots_count", value: RocJson.Number(List.len(model.ufo_shots).to_str()) },
            { key: "lives", value: RocJson.Number(model.lives.to_str()) },
            { key: "wave", value: RocJson.Number(model.wave.to_str()) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "paused", value: RocJson.Bool(model.paused) },
            { key: "next_tick_assisted", value: RocJson.Bool(model.next_tick_assisted) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "goal_wave", value: RocJson.Number(final_wave.to_str()) },
            { key: "jumps", value: RocJson.Number(model.jumps.to_str()) },
            { key: "grade", value: RocJson.String(grade_of(model)) },
            { key: "tier", value: RocJson.Number(model.tier.to_str()) },
            { key: "debt", value: RocJson.Number(model.debt.to_str()) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "steps", value: RocJson.Number(model.steps.to_str()) },
            { key: "notice", value: RocJson.String(model.notice) },
            { key: "run_schema", value: RocJson.String("id.run/v1") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "persistence_hint", value: RocJson.String("auto_saved") },
            { key: "autosave_milestone", value: RocJson.Bool(milestone) },
            { key: "state_hash", value: RocJson.String(state_hash_hex(model)) },
            { key: "graph_proposal", value: RocJson.String(graph_proposal_json(model)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("asteroids") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("pilot")]) },
                    { key: "score", value: RocJson.Number(model.score.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
                    { key: "summary", value: RocJson.String("Asteroids wave ${model.wave.to_str()} score ${model.score.to_str()} (${model.phase})") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |m| OptionalCap.guard_wants(Bool.True, id_raw_wants(m))

id_raw_wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:33\"],\"requests\":[]}"

## Integrity tag over every gameplay field. Additive: legacy snapshots
## without it still restore, but as assisted + 100 debt (no leaderboard
## farming from hand-crafted score/lives/wave), while tagged snapshots
## round-trip exactly, debt and assist counters included.
snapshot_tag : Model -> U64
snapshot_tag = |model| {
    base_vals = [
        model.seed, model.rng,
        model.ship_x.to_u64_wrap(), model.ship_y.to_u64_wrap(),
        model.ship_vx.to_u64_wrap(), model.ship_vy.to_u64_wrap(),
        model.angle, model.invuln, model.cooldown, model.score,
        model.next_extra_life, model.lives, model.wave, model.ticks,
        if model.paused { 1 } else { 0 },
        if model.next_tick_assisted { 1 } else { 0 },
        if model.phase == "won" { 2 } else if model.phase == "lost" { 1 } else { 0 },
        model.jumps, (model.tier + 2).to_u64_wrap(), model.debt,
        model.hints, model.steps, Str.count_utf8_bytes(model.notice),
        if model.ufo.active { 1 } else { 0 },
        if model.ufo.kind == "small" { 1 } else { 0 },
        model.ufo.x.to_u64_wrap(), model.ufo.y.to_u64_wrap(),
        model.ufo.vx.to_u64_wrap(), model.ufo.vy.to_u64_wrap(), model.ufo.fire_cd,
    ]
    with_rocks = List.fold(model.asteroids, base_vals, |acc, a|
        List.concat(acc, [a.x.to_u64_wrap(), a.y.to_u64_wrap(), a.vx.to_u64_wrap(), a.vy.to_u64_wrap(), a.size]))
    with_shots = List.fold(model.shots, with_rocks, |acc, sh|
        List.concat(acc, [sh.x.to_u64_wrap(), sh.y.to_u64_wrap(), sh.vx.to_u64_wrap(), sh.vy.to_u64_wrap(), sh.ttl]))
    all_vals = List.fold(model.ufo_shots, with_shots, |acc, sh|
        List.concat(acc, [sh.x.to_u64_wrap(), sh.y.to_u64_wrap(), sh.vx.to_u64_wrap(), sh.vy.to_u64_wrap(), sh.ttl]))
    SimSnapshot.checksum_u64s(all_vals)
}

snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "v", value: RocJson.Number("3") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "ship_x", value: RocJson.Number(model.ship_x.to_str()) },
        { key: "ship_y", value: RocJson.Number(model.ship_y.to_str()) },
        { key: "ship_vx", value: RocJson.Number(model.ship_vx.to_str()) },
        { key: "ship_vy", value: RocJson.Number(model.ship_vy.to_str()) },
        { key: "angle", value: RocJson.Number(model.angle.to_str()) },
        { key: "invuln", value: RocJson.Number(model.invuln.to_str()) },
        { key: "asteroids", value: RocJson.Array(List.map(model.asteroids, ast_json)) },
        { key: "cooldown", value: RocJson.Number(model.cooldown.to_str()) },
        { key: "shots", value: RocJson.Array(List.map(model.shots, shot_json)) },
        { key: "ufo", value: ufo_json(model.ufo) },
        { key: "ufo_shots", value: RocJson.Array(List.map(model.ufo_shots, shot_json)) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "next_extra_life", value: RocJson.Number(model.next_extra_life.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "paused", value: RocJson.Bool(model.paused) },
        { key: "next_tick_assisted", value: RocJson.Bool(model.next_tick_assisted) },
        { key: "phase", value: RocJson.String(model.phase) },
    ]
    with_jumps =
        if model.jumps == jumps_for(model.tier) {
            base
        } else {
            List.append(base, { key: "jumps", value: RocJson.Number(model.jumps.to_str()) })
        }
    with_notice =
        if model.notice == "" {
            with_jumps
        } else {
            List.append(with_jumps, { key: "notice", value: RocJson.String(model.notice) })
        }
    # Tier/debt/assist counters are additive and omitted at their legacy
    # defaults, so a pristine tier-0 snapshot gains only the tag key.
    with_tier = if model.tier == 0 { with_notice } else { List.append(with_notice, { key: "tier", value: RocJson.Number(model.tier.to_str()) }) }
    with_debt = if model.debt == 0 { with_tier } else { List.append(with_tier, { key: "debt", value: RocJson.Number(model.debt.to_str()) }) }
    with_hints = if model.hints == 0 { with_debt } else { List.append(with_debt, { key: "hints", value: RocJson.Number(model.hints.to_str()) }) }
    with_steps = if model.steps == 0 { with_hints } else { List.append(with_hints, { key: "steps", value: RocJson.Number(model.steps.to_str()) }) }
    full = List.append(with_steps, { key: "tag", value: RocJson.Number(snapshot_tag(model).to_str()) })
    encode_or_crash(RocJson.Object(full))
}

ufo_json : Ufo -> RocJson
ufo_json = |u| RocJson.Object([
    { key: "active", value: RocJson.Bool(u.active) },
    { key: "kind", value: RocJson.String(u.kind) },
    { key: "x", value: RocJson.Number(u.x.to_str()) },
    { key: "y", value: RocJson.Number(u.y.to_str()) },
    { key: "vx", value: RocJson.Number(u.vx.to_str()) },
    { key: "vy", value: RocJson.Number(u.vy.to_str()) },
    { key: "fire_cd", value: RocJson.Number(u.fire_cd.to_str()) },
])

parse_ufo : RocJson -> Ufo
parse_ufo = |doc|
    match RocJson.get(doc, "ufo") {
        Err(_) => inactive_ufo
        Ok(u) => {
            act = RocJson.get_bool_or(u, "active", Bool.False)
            raw_k = RocJson.get_string_or(u, "kind", "")
            k = if raw_k == "small" { "small" } else { "large" }
            {
                active: act,
                kind: k,
                x: wrap_i64(i64_field(u, "x", 0), arena_w),
                y: wrap_i64(i64_field(u, "y", 0), arena_h),
                vx: clamp_i64(i64_field(u, "vx", 0), -48, 48),
                vy: clamp_i64(i64_field(u, "vy", 0), -48, 48),
                fire_cd: RocNum.min_u64(u64_field(u, "fire_cd", 0), 48),
            }
        }
    }

ast_json : Asteroid -> RocJson
ast_json = |a| RocJson.Array([
    RocJson.Number(a.x.to_str()),
    RocJson.Number(a.y.to_str()),
    RocJson.Number(a.vx.to_str()),
    RocJson.Number(a.vy.to_str()),
    RocJson.Number(a.size.to_str()),
])

shot_json : Shot -> RocJson
shot_json = |s| RocJson.Array([
    RocJson.Number(s.x.to_str()),
    RocJson.Number(s.y.to_str()),
    RocJson.Number(s.vx.to_str()),
    RocJson.Number(s.vy.to_str()),
    RocJson.Number(s.ttl.to_str()),
])

parse_shot : RocJson -> Try(Shot, {})
parse_shot = |item|
    match RocJson.as_array(item) {
        Err(_) => Err({})
        Ok(arr) => {
            ttl = parse_u64(List.get(arr, 4) ?? RocJson.Null, 0)
            if ttl == 0 or ttl > 24 {
                Err({})
            } else {
                x = wrap_i64(parse_i64(List.get(arr, 0) ?? RocJson.Null, 0), arena_w)
                y = wrap_i64(parse_i64(List.get(arr, 1) ?? RocJson.Null, 0), arena_h)
                vx = clamp_i64(parse_i64(List.get(arr, 2) ?? RocJson.Null, 0), -225, 225)
                vy = clamp_i64(parse_i64(List.get(arr, 3) ?? RocJson.Null, 0), -225, 225)
                Ok({ x: x, y: y, vx: vx, vy: vy, ttl: ttl })
            }
        }
    }

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                ver = u64_field(doc, "v", 0)
                if ver != 1 and ver != 2 and ver != 3 {
                    init(0)
                } else {
                    fresh = init(0)
                    raw_phase = RocJson.get_string_or(doc, "phase", "")
                    phase = if raw_phase == "lost" { "lost" } else if raw_phase == "won" { "won" } else { "playing" }
                    asts = List.fold(List.take_first(RocJson.get_array_or(doc, "asteroids", []), 48), [], |acc, item|
                        match parse_ast(item) {
                            Ok(a) => List.append(acc, a)
                            Err(_) => acc
                        })
                    shots = List.fold(List.take_first(RocJson.get_array_or(doc, "shots", []), 4), [], |acc, item|
                        match parse_shot(item) {
                            Ok(s) => List.append(acc, s)
                            Err(_) => acc
                        })
                    ufo_shots = List.fold(List.take_first(RocJson.get_array_or(doc, "ufo_shots", []), 3), [], |acc, item|
                        match parse_shot(item) {
                            Ok(s) => List.append(acc, s)
                            Err(_) => acc
                        })
                    sc = RocNum.min_u64(u64_field(doc, "score", 0), 9999999)
                    tier = clamp_i64(i64_field(doc, "tier", 0), -2, 5)
                    nel_raw = u64_field(doc, "next_extra_life", 10000)
                    # A threshold at/below the score would farm extra ships
                    # on the next tick; legit snapshots always sit above it
                    # (awards run in the same tick that raises the score).
                    nel = if nel_raw <= sc { (sc / 10000 + 1) * 10000 } else { nel_raw }
                    raw_lives = u64_field(doc, "lives", lives_for(tier))
                    raw_wave = u64_field(doc, "wave", 1)
                    raw_invuln = u64_field(doc, "invuln", 0)
                    raw_jumps = u64_field(doc, "jumps", jumps_for(tier))
                    raw_notice = RocJson.get_string_or(doc, "notice", "")
                    raw_rng = u64_field(doc, "rng", fresh.rng)
                    restored = {
                        shots: if phase == "won" { [] } else { shots },
                        cooldown: u64_field(doc, "cooldown", 0) % 7,
                        ufo: if phase == "won" { inactive_ufo } else { parse_ufo(doc) },
                        ufo_shots: if phase == "won" { [] } else { ufo_shots },
                        seed: u64_field(doc, "seed", fresh.seed),
                        rng: if raw_rng == 0 { fresh.rng } else { raw_rng },
                        ship_x: wrap_i64(i64_field(doc, "ship_x", fresh.ship_x), arena_w),
                        ship_y: wrap_i64(i64_field(doc, "ship_y", fresh.ship_y), arena_h),
                        ship_vx: clamp_i64(i64_field(doc, "ship_vx", 0), 0 - max_speed, max_speed),
                        ship_vy: clamp_i64(i64_field(doc, "ship_vy", 0), 0 - max_speed, max_speed),
                        angle: u64_field(doc, "angle", 0) % 16,
                        invuln: if raw_invuln > 180 { 180 } else { raw_invuln },
                        asteroids: if phase == "won" { [] } else { asts },
                        score: sc,
                        next_extra_life: nel,
                        lives: if phase == "lost" { 0 } else if raw_lives > 9 { 9 } else if raw_lives == 0 { 1 } else { raw_lives },
                        wave: if raw_wave == 0 { 1 } else if raw_wave > 9999 { 9999 } else { raw_wave },
                        ticks: RocNum.min_u64(u64_field(doc, "ticks", 0), 10000000),
                        paused: phase == "playing" and RocJson.get_bool_or(doc, "paused", Bool.False),
                        next_tick_assisted: RocJson.get_bool_or(doc, "next_tick_assisted", Bool.False),
                        phase: phase,
                        jumps: RocNum.min_u64(raw_jumps, jumps_for(tier)),
                        notice: if Str.count_utf8_bytes(raw_notice) > 160 { "" } else { raw_notice },
                        tier: tier,
                        debt: RocNum.min_u64(u64_field(doc, "debt", 0), 100000),
                        hints: RocNum.min_u64(u64_field(doc, "hints", 0), max_hints),
                        steps: RocNum.min_u64(u64_field(doc, "steps", 0), max_steps),
                    }
                    if u64_field(doc, "tag", 0) == snapshot_tag(restored) and u64_field(doc, "tag", 0) != 0 {
                        restored
                    } else {
                        # Legacy or hand-crafted snapshot: playable, but
                        # assisted and in debt so it cannot farm records.
                        { ..restored, next_tick_assisted: Bool.True, debt: if restored.debt < 100 { 100 } else { restored.debt } }
                    }
                }
            }
        }
    }

parse_ast : RocJson -> Try(Asteroid, {})
parse_ast = |item|
    match RocJson.as_array(item) {
        Err(_) => Err({})
        Ok(arr) =>
            if List.len(arr) < 5 {
                Err({})
            } else {
                x = wrap_i64(parse_i64(List.get(arr, 0) ?? RocJson.Null, 0), arena_w)
                y = wrap_i64(parse_i64(List.get(arr, 1) ?? RocJson.Null, 0), arena_h)
                vx = clamp_i64(parse_i64(List.get(arr, 2) ?? RocJson.Null, 0), -64, 64)
                vy = clamp_i64(parse_i64(List.get(arr, 3) ?? RocJson.Null, 0), -64, 64)
                sz = parse_u64(List.get(arr, 4) ?? RocJson.Null, 1)
                size = if sz >= 1 and sz <= 3 { sz } else { 1 }
                Ok({ x: x, y: y, vx: vx, vy: vy, size: size })
            }
    }

# --- JSON & text helpers ---------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "asteroids attempted to encode an invalid JSON value"
    }

parse_u64 : RocJson, U64 -> U64
parse_u64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }
        Err(_) => fallback
    }

parse_i64 : RocJson, I64 -> I64
parse_i64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(text) =>
            match I64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }
        Err(_) => fallback
    }

u64_field : RocJson, Str, U64 -> U64
u64_field = |doc, key, fallback| parse_u64(RocJson.get_or_null(doc, key), fallback)

i64_field : RocJson, Str, I64 -> I64
i64_field = |doc, key, fallback| parse_i64(RocJson.get_or_null(doc, key), fallback)

# --- tests -----------------------------------------------------------------

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

target : Asteroid
target = { x: 2600, y: 1000, vx: 0, vy: 0, size: 3 }

range_start : Model
range_start = {
    fresh = init(777)
    { ..fresh, asteroids: [target] }
}

advance : Model, U64 -> Model
advance = |m, n| List.fold(List.repeat(0, n), m, |state, _| tick(state))

expect {
    fired = update(range_start, 1, " ")
    before = advance(fired, 2)
    after = tick(before)
    fired.score == 0 and List.len(fired.shots) == 1 and fire(fired) == fired and
    before.score == 0 and tick(restore(snapshot(before))) == after and
    after.score == 20 and count_size(after.asteroids, 2) == 2 and List.is_empty(after.shots)
}

expect {
    turned = List.fold(List.repeat("d", 4), range_start, |m, key| update(m, 1, key))
    launched = update(turned, 1, "fire")
    missed = advance(launched, 22)
    turned.angle == 4 and missed.score == 0 and List.is_empty(missed.shots) and
    missed.asteroids == range_start.asteroids and restore(snapshot(missed)) == missed
}

expect {
    small = { ..target, x: 2120, size: 1 }
    field_start = { ..range_start, asteroids: [target, small] }
    hit = tick(fire(field_start))
    hit.score == 100 and hit.asteroids == [target] and List.is_empty(hit.shots)
}

expect {
    last_rock = { ..target, x: 20, size: 1 }
    across = { ..range_start, ship_x: 3900, asteroids: [last_rock] }
    result = tick(fire(across))
    result.score == 100 and result.wave == 2 and result.invuln > 0 and
    count_size(result.asteroids, 3) == 3
}

expect {
    crossing = { ..target, x: 2120, y: 930, vy: 145, size: 1 }
    near = { ..target, x: 2120, y: 1056, size: 1 }
    contact(2050, 1000, 145, 0, 10, crossing) <= 1024 and
    contact(2050, 1000, 145, 0, 10, near) > 1024
}

expect {
    across = { ..range_start, ship_x: 3990, ship_y: 10, ship_vx: 40, ship_vy: -40 }
    wrapped = tick(across)
    rock = { ..target, x: 20, y: 10, size: 1 }
    danger = { ..across, asteroids: [rock], invuln: 0 }
    respawn = tick(danger)
    lost = tick({ ..danger, lives: 1 })
    wrapped.ship_x == 30 and wrapped.ship_y == 1970 and
    respawn.lives == 2 and respawn.invuln == 90 and respawn.ship_x == 2000 and
    lost.phase == "lost" and lost.lives == 0 and tick(lost) == lost and
    update(lost, 1, "r").seed == 777 and update(lost, 1, "r").debt == 50
}

expect {
    old = restore("{\"v\":1,\"seed\":1,\"asteroids\":[[100,200,0,0,2]]}")
    old.seed == 1 and old.cooldown == 0 and List.is_empty(old.shots) and count_size(old.asteroids, 2) == 1 and
    old.debt == 100 and old.next_tick_assisted
}

expect restore("<<<malformed>>>").phase == "playing"
expect Str.contains(records(range_start), "\"app_id\":\"asteroids\"")
expect Str.contains(records(range_start), "\"persistence_hint\":\"auto_saved\"")
expect Str.contains(records(range_start), "\"result_kind\":\"score\"")

clock_parity_path : Str, Str -> Model
clock_parity_path = |first_tick, second_tick| {
    thrusting = update(init(777), 1, "w")
    first_frame = update(thrusting, 0, first_tick)
    turned = update(first_frame, 1, "a")
    update(turned, 0, second_tick)
}

expect {
    manual = clock_parity_path("tick", "tick")
    timed = clock_parity_path(tick_ev, "{\"cap\":\"time.tick\",\"now\":99000,\"interval\":5000}")
    manual.ticks == 2 and manual.ship_x > 2000 and manual.angle == 15 and manual.invuln == 118 and
    snapshot(manual) == snapshot(timed) and records(manual) == records(timed)
}

# UFO spawns at ticks == 180 and shooting Large/Small UFO awards 200 / 1000 pts
expect {
    pre_ufo = { ..range_start, ticks: 179 }
    at_ufo = tick(pre_ufo)
    shot_large = tick(fire({ ..range_start, ufo: { active: Bool.True, kind: "large", x: 2150, y: 1000, vx: 0, vy: 0, fire_cd: 30 } }))
    shot_small = tick(fire({ ..range_start, ufo: { active: Bool.True, kind: "small", x: 2150, y: 1000, vx: 0, vy: 0, fire_cd: 30 } }))
    at_ufo.ufo.active and !shot_large.ufo.active and shot_large.score == 200 and
    !shot_small.ufo.active and shot_small.score == 1000
}

# Pause freezes time.tick; next_tick advances & sets next_tick_assisted (disqualifying leaderboard)
expect {
    paused = update(range_start, 1, "pause")
    still_paused = update(paused, 0, tick_ev)
    stepped = update(paused, 1, "next_tick")
    paused.paused and still_paused.ticks == 0 and stepped.ticks == 1 and
    stepped.next_tick_assisted and stepped.debt == 5 and stepped.steps == 1 and
    Str.contains(records(stepped), "\"leaderboard_eligible\":false")
}

# Extra life granted at 10,000 pts
expect {
    near_10k = { ..range_start, score: 9950, ufo: { active: Bool.True, kind: "large", x: 2150, y: 1000, vx: 0, vy: 0, fire_cd: 30 } }
    hit_10k = tick(fire(near_10k))
    hit_10k.score == 10150 and hit_10k.lives == 4 and hit_10k.next_extra_life == 20000
}

# Brake: S / down / brake word all halve drift; footer declares buttons.
expect {
    drifting = { ..range_start, ship_vx: 80, ship_vy: -40 }
    braked = update(drifting, 1, "s")
    braked.ship_vx == 40 and braked.ship_vy == -20 and
    update(drifting, 1, "brake") == braked and
    update(braked, 1, "s").ship_vx == 20 and
    Str.contains(view(range_start), "ROCKS:1")
}

# Endless escalation: clearing the last rock of wave 5 advances into endless
# wave 6 (OVERCLOCK C2), pays the wave bonus, refills jumps, and round-trips.
expect {
    final_rock = { ..target, x: 2120, size: 1 }
    finale = { ..range_start, wave: 5, jumps: 0, asteroids: [final_rock] }
    cleared5 = tick(fire(finale))
    legacy_won = { ..finale, asteroids: [], shots: [], ufo: inactive_ufo, ufo_shots: [], score: 600, phase: "won", paused: Bool.False, notice: "YOU WIN!" }
    wave10_clear = tick(fire({ ..range_start, wave: 10, jumps: 0, asteroids: [final_rock] }))
    cleared5.phase == "playing" and cleared5.wave == 6 and cleared5.score == 600 and
    List.len(cleared5.asteroids) == 7 and cleared5.jumps == 3 and
    Str.contains(cleared5.notice, "Wave 5 cleared") and Str.contains(cleared5.notice, "OVERCLOCK C2") and
    restore(snapshot(cleared5)) == cleared5 and
    wave10_clear.phase == "playing" and wave10_clear.wave == 11 and wave10_clear.score == 1600 and
    List.len(wave10_clear.asteroids) == 12 and Str.contains(wave10_clear.notice, "Milestone!") and
    restore(snapshot(legacy_won)).phase == "won" and
    update(legacy_won, 1, "next").seed == 778 and update(legacy_won, 1, "next").phase == "playing" and
    update(legacy_won, 1, "next").tier == 1 and List.len(update(legacy_won, 1, "next").asteroids) == 3 and
    grade_of(legacy_won) == "C" and Str.contains(records(legacy_won), "\"grade\":\"C\"") and
    update(legacy_won, 1, "restart").seed == 777 and update(legacy_won, 1, "restart").debt == 50
}

# Wave escalation: clearing wave 4 spawns the 6-rock, faster wave 5
# and refills hyperspace jumps.
expect {
    last4 = { ..target, x: 2120, size: 1 }
    cleared4 = tick(fire({ ..range_start, wave: 4, jumps: 0, asteroids: [last4] }))
    wave5 = spawn_wave(5, 123)
    cleared4.wave == 5 and cleared4.phase == "playing" and cleared4.jumps == 3 and
    List.len(cleared4.asteroids) == 6 and List.len(wave5.list) == 6 and
    List.all(wave5.list, |a| a.vx >= 20 or a.vx <= -20) and
    Str.contains(cleared4.notice, "Wave 4 cleared")
}

# LOSE to completion: three ship losses end the run; movement then
# explains itself, [next] starts over, [restart] replays the seed.
expect {
    rock_on_ship = { x: 2000, y: 1000, vx: 0, vy: 0, size: 3 }
    danger = { ..range_start, asteroids: [rock_on_ship], invuln: 0 }
    hit1 = tick(danger)
    hit2 = tick({ ..hit1, asteroids: [rock_on_ship], invuln: 0 })
    hit3 = tick({ ..hit2, asteroids: [rock_on_ship], invuln: 0 })
    hit1.lives == 2 and Str.contains(hit1.notice, "Ship destroyed") and
    hit2.lives == 1 and hit3.phase == "lost" and hit3.lives == 0 and
    Str.contains(hit3.notice, "GAME OVER") and tick(hit3) == hit3 and
    Str.contains(update(hit3, 1, "thrust").notice, "lost wave") and
    update(hit3, 1, "next").seed == 778 and update(hit3, 1, "next").tier == -1 and
    update(hit3, 1, "next").lives == 4 and update(hit3, 1, "restart").debt == 50
}

# Capitalised / bracketed / synonym word commands all drive the ship;
# unknown and malformed commands answer instead of staying silent.
expect {
    List.len(update(range_start, 1, "[FIRE]").shots) == 1 and
    List.len(update(range_start, 1, "Shoot").shots) == 1 and
    update(range_start, 1, "LEFT").angle == 15 and
    update(range_start, 1, "Right").angle == 1 and
    update(range_start, 1, "THRUST").ship_vx > 0 and
    update(range_start, 1, "Jump").jumps == 2 and
    update(range_start, 1, "PAUSE").paused and
    !update(update(range_start, 1, "pause"), 1, "Resume").paused and
    Str.contains(update(range_start, 1, "frobnicate").notice, "ERROR: unknown command") and
    update(range_start, 1, "frobnicate").ticks == 0 and
    Str.contains(update(range_start, 1, "tick abc").notice, "tick N") and
    Str.contains(update(range_start, 1, "tick 0").notice, "tick 0") and
    update(range_start, 1, "tick 999").ticks == 60 and
    Str.contains(update(range_start, 1, "tick 999").notice, "Capped") and
    Str.contains(update(range_start, 1, "next").notice, "[next] unlocks")
}

# Blocked actions explain themselves: gun cooldown, paused flight,
# empty hyperspace charges (no more jump-spam invincibility).
expect {
    fired = update(range_start, 1, "fire")
    refire = update(fired, 1, "fire")
    paused = update(range_start, 1, "pause")
    no_jumps = { ..range_start, jumps: 0 }
    List.len(refire.shots) == 1 and Str.contains(refire.notice, "recharging") and
    Str.contains(update(paused, 1, "fire").notice, "Paused") and
    List.is_empty(update(paused, 1, "fire").shots) and
    Str.contains(update(no_jumps, 1, "hyperspace").notice, "no jumps left") and
    update(no_jumps, 1, "hyperspace").ship_x == 2000 and
    Str.contains(update(range_start, 1, "hyperspace").notice, "2 jumps left")
}

# Declared Buttons rows are state-aware and every label is accepted;
# goal, DANGER, hint and help are all on the screen.
expect {
    playing_view = view(range_start)
    paused_view = view(update(range_start, 1, "pause"))
    danger_view = view({ ..range_start, invuln: 0, asteroids: [{ ..target, x: 2120, size: 1 }] })
    Str.contains(playing_view, "Buttons: [left] [right] [thrust] [brake]") and
    Str.contains(playing_view, "Buttons: [fire] [hyperspace] [restart]") and
    Str.contains(playing_view, "Buttons: [pause] [hint] [help]") and
    Str.contains(playing_view, "GOAL clear wave 5") and
    Str.contains(paused_view, "Buttons: [resume] [next_tick] [restart]") and
    !Str.contains(paused_view, "[fire]") and
    Str.contains(danger_view, "DANGER: rock close!") and
    Str.contains(update(range_start, 1, "hint").notice, "lined up") and
    Str.contains(update(range_start, 1, "help").notice, "GOAL clear wave 5")
}

# UFO leaves after one crossing instead of wrapping forever, and a
# late-wave saucer still spawns on schedule.
expect {
    leaving = { ..range_start, ufo: { active: Bool.True, kind: "large", x: 3990, y: 500, vx: 26, vy: 0, fire_cd: 30 } }
    !tick(leaving).ufo.active and tick({ ..range_start, ticks: 179 }).ufo.active and
    Str.contains(tick({ ..range_start, ticks: 179 }).notice, "DANGER: UFO")
}

# Snapshot: default jumps/notice add no keys (legacy bytes preserved),
# non-default values round-trip, crafted fields are clamped and a
# below-score extra-life threshold cannot farm ships.
expect {
    jumped = update(range_start, 1, "hyperspace")
    crafted = restore("{\"v\":3,\"seed\":9,\"score\":25000,\"next_extra_life\":10000,\"lives\":99,\"wave\":0,\"invuln\":9999,\"jumps\":99,\"asteroids\":[[100,200,0,0,2]]}")
    !Str.contains(snapshot(range_start), "\"jumps\"") and
    !Str.contains(snapshot(range_start), "\"notice\"") and
    restore(snapshot(jumped)) == jumped and
    crafted.lives == 9 and crafted.wave == 1 and crafted.invuln == 180 and
    crafted.jumps == 3 and crafted.next_extra_life == 30000 and
    crafted.debt == 100 and crafted.next_tick_assisted and
    Str.contains(records(crafted), "\"leaderboard_eligible\":false") and
    tick({ ..range_start, score: 999950 }).lives == 9
}

# Junk is ERROR with zero gameplay change; key-stream mashes cannot
# bypass the hyperspace cap or smuggle a restart ("hard" is junk).
expect {
    junked_q = update(range_start, 1, "frobnicate!!")
    hard_q = update(range_start, 1, "hard")
    dry_q = { ..range_start, jumps: 0 }
    hh_q = update(dry_q, 1, "hh")
    Str.starts_with(junked_q.notice, "ERROR:") and junked_q.ticks == 0 and
    junked_q.score == 0 and junked_q.angle == range_start.angle and
    junked_q.asteroids == range_start.asteroids and List.is_empty(junked_q.shots) and
    Str.starts_with(hard_q.notice, "ERROR:") and hard_q.jumps == 3 and hard_q.seed == 777 and
    hh_q.jumps == 0 and hh_q.ship_x == 2000 and Str.contains(hh_q.notice, "no jumps left") and
    Str.starts_with(update(range_start, 1, "").notice, "ERROR:")
}

# Assists are capped and create debt; score gains repay debt first.
expect {
    hinted_q = update(range_start, 1, "hint")
    capped_q = { ..range_start, hints: 6, debt: 150 }
    repaid_q = advance(fire(hinted_q), 3)
    stepcap_q = { ..range_start, steps: 60, paused: Bool.True }
    hinted_q.hints == 1 and hinted_q.debt == 25 and
    Str.starts_with(update(capped_q, 1, "hint").notice, "ERROR:") and
    update(capped_q, 1, "hint").debt == 150 and
    repaid_q.score == 0 and repaid_q.debt == 5 and
    Str.starts_with(update(stepcap_q, 1, "next_tick").notice, "ERROR:") and
    update(stepcap_q, 1, "next_tick").ticks == 0
}

# Debt and assist counters survive restart; untouched restart is free;
# [next] carries debt while tier escalates on a win / eases on a loss.
expect {
    touched_q = { ..range_start, ticks: 40, hints: 2, steps: 3, debt: 35 }
    replayed_q = update(touched_q, 1, "restart")
    won_q = { ..range_start, phase: "won", debt: 30, asteroids: [] }
    lost_q = { ..range_start, phase: "lost", lives: 0, tier: 2, debt: 30 }
    replayed_q.debt == 85 and replayed_q.hints == 2 and replayed_q.steps == 3 and
    update(init(777), 1, "restart") == init(777) and
    update(won_q, 1, "next").tier == 1 and update(won_q, 1, "next").debt == 30 and
    update(lost_q, 1, "next").tier == 1 and update(lost_q, 1, "next").debt == 30
}

# Grade ladder S-F, debt-adjusted; tier shapes the opening field.
expect {
    ace_q = { ..range_start, phase: "won", score: 9000, lives: 3, asteroids: [] }
    indebted_q = { ..ace_q, debt: 4000 }
    hard_q2 = init_tier(777, 2)
    easy_q = init_tier(777, -2)
    grade_of(ace_q) == "S" and grade_of(indebted_q) == "B" and
    grade_of(init(777)) == "F" and grade_of({ ..range_start, wave: 3 }) == "D" and
    List.len(hard_q2.asteroids) == 4 and hard_q2.jumps == 2 and
    List.len(easy_q.asteroids) == 1 and easy_q.lives == 5 and easy_q.jumps == 4 and
    List.len(spawn_wave_tier(5, 2, 123).list) == 8 and
    List.all(spawn_wave_tier(5, 2, 123).list, |a| a.x >= 0 and a.x < 4000)
}

# Tagged snapshots round-trip tier/debt/counters exactly; oversized or
# inconsistent crafted fields are capped/normalised and lose eligibility.
expect {
    tagged_q = { ..range_start, tier: 2, debt: 35, hints: 2, steps: 3, jumps: 2 }
    swarm_q = restore(snapshot({ ..range_start, asteroids: List.repeat(target, 60) }))
    inconsistent_q = restore("{\"v\":3,\"seed\":9,\"phase\":\"lost\",\"lives\":7,\"wave\":99,\"asteroids\":[[100,200,0,0,2]]}")
    restore(snapshot(tagged_q)) == tagged_q and
    Str.contains(snapshot(tagged_q), "\"tier\":2") and Str.contains(snapshot(tagged_q), "\"tag\"") and
    !Str.contains(snapshot(range_start), "\"tier\"") and !Str.contains(snapshot(range_start), "\"debt\"") and
    List.len(swarm_q.asteroids) == 48 and swarm_q.next_tick_assisted and
    inconsistent_q.lives == 0 and inconsistent_q.wave == 99 and inconsistent_q.debt == 100
}

# Buttons swap out dead actions: no jumps -> [tick], hint cap -> [tick].
expect {
    dry_view_q = view({ ..range_start, jumps: 0 })
    capped_view_q = view({ ..range_start, hints: 6 })
    Str.contains(dry_view_q, "Buttons: [fire] [tick] [restart]") and
    !Str.contains(dry_view_q, "[hyperspace]") and
    Str.contains(capped_view_q, "Buttons: [pause] [tick] [help]") and
    Str.contains(view({ ..range_start, debt: 25 }), "debt:25")
}

EndlessState : {
    core : Model,
    endless_mode : Bool,
    endless_wave : U64,
    endless_seed : U64,
}

endless_init : U64 -> EndlessState
endless_init = |seed| {
    core: (init)(seed),
    endless_mode: Bool.False,
    endless_wave: 0,
    endless_seed: seed,
}

endless_update : EndlessState, U64, Str -> EndlessState
endless_update = |st, pid, ev|
    if Cohort.is_endless_cmd(ev) {
        next_w = Cohort.endless_wave_next(Bool.True, st.endless_wave)
        next_s = Cohort.next_seed(st.endless_seed)
        stepped = (update)(st.core, pid, "next")
        escalated = if Str.contains((records)(stepped), "\"won\"") {
            (init)(next_s)
        } else {
            stepped
        }
        { core: escalated, endless_mode: Bool.True, endless_wave: next_w, endless_seed: next_s }
    } else {
        next_core = (update)(st.core, pid, ev)
        if st.endless_mode and Str.contains((records)(next_core), "\"won\"") {
            next_w = Cohort.endless_wave_next(Bool.True, st.endless_wave)
            next_s = Cohort.next_seed(st.endless_seed)
            { core: (init)(next_s), endless_mode: Bool.True, endless_wave: next_w, endless_seed: next_s }
        } else {
            { ..st, core: next_core }
        }
    }

endless_view : EndlessState -> Str
endless_view = |st| {
    rendered = (view)(st.core)
    if st.endless_mode and !Str.starts_with(Str.trim(rendered), "{") {
        "${rendered}\n[endless wave ${U64.to_str(st.endless_wave)} | speed ${U64.to_str(Cohort.endless_speed_pct(st.endless_wave))}%]"
    } else {
        rendered
    }
}

endless_layout : EndlessState, U64, U64 -> Str
endless_layout = |st, w, h| (layout)(st.core, w, h)

endless_records : EndlessState -> Str
endless_records = |st| Cohort.inject_endless_json((records)(st.core), st.endless_mode, st.endless_wave)

endless_wants : EndlessState -> Str
endless_wants = |st| (wants)(st.core)

endless_snapshot : EndlessState -> Str
endless_snapshot = |st| Cohort.inject_endless_snapshot((snapshot)(st.core), st.endless_mode, st.endless_wave, st.endless_seed)

endless_restore : Str -> EndlessState
endless_restore = |raw| {
    core: (restore)(Cohort.strip_endless_suffix(raw)),
    endless_mode: Cohort.parse_endless_flag(raw),
    endless_wave: Cohort.parse_endless_wave(raw),
    endless_seed: Cohort.parse_endless_seed(raw),
}

expect {
    es0 = endless_init(7)
    es1 = endless_update(es0, 1, "endless")
    es2 = endless_update(es1, 1, "endless")
    erestored = endless_restore(endless_snapshot(es2))
    !es0.endless_mode
    and es1.endless_mode
    and es1.endless_wave == 1
    and Str.contains(endless_records(es1), "\"endless_mode\":true")
    and es2.endless_wave == 2
    and erestored.endless_mode
    and erestored.endless_wave == 2
}
