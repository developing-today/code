import lib.Key
import lib.RocJson
import lib.Screen

# Asteroids: deterministic fixed-point integer physics arcade game.
#
# All coordinates, velocities, headings, and PRNG draws are pure 64-bit integers
# (zero floats), ensuring byte-identical deterministic replay across fresh
# instances and mid-run snapshot/restore checkpoints.
#
# Arena: 4000 x 2000 fixed-point units (mapped to 40 x 20 cells in Screen view).
# Controls: W/Up = thrust, A/Left & D/Right = rotate, Space = fire laser,
# H = hyperspace jump, R = restart.

Asteroid : {
    x : I64,
    y : I64,
    vx : I64,
    vy : I64,
    size : U64, # 3 = large, 2 = medium, 1 = small
}

Shot : { x : I64, y : I64, vx : I64, vy : I64, ttl : U64 }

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
    score : U64,
    lives : U64,
    wave : U64,
    ticks : U64,
    phase : Str,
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

arena_w : I64
arena_w = 4000

arena_h : I64
arena_h = 2000

max_speed : I64
max_speed = 80

init : U64 -> Model
init = |seed| {
    r0 = if seed == 0 { 2685821657736338717 } else { seed }
    r1 = xorshift(r0)
    r2 = xorshift(r1)
    r3 = xorshift(r2)
    r4 = xorshift(r3)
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
    {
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
        asteroids: [a1, a2],
        score: 0,
        lives: 3,
        wave: 1,
        ticks: 0,
        phase: "playing",
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, ev|
    match RocJson.decode(ev) {
        Ok(event) =>
            if string_field(event, "cap") == "time.tick" {
                tick(model)
            } else {
                handle_input(model, ev)
            }

        Err(_) => handle_input(model, ev)
    }

handle_input : Model, Str -> Model
handle_input = |model, ev|
    if ev == " " {
        fire(model)
    } else {
        trimmed = trim_ascii(ev)
        if trimmed == "thrust" {
            thrust(model)
        } else if trimmed == "fire" {
            fire(model)
        } else if trimmed == "tick" {
            tick(model)
        } else if trimmed == "left" {
            rotate_left(model)
        } else if trimmed == "right" {
            rotate_right(model)
        } else if trimmed == "hyperspace" {
            hyperspace(model)
        } else if trimmed == "restart" or trimmed == "reset" {
            init(model.seed)
        } else {
            List.fold(Key.parse(trimmed), model, apply_key)
        }
    }

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.phase != "playing" {
        match key {
            Enter | Char("r") | Char("R") => init(model.seed)
            _ => model
        }
    } else {
        match key {
            Up | Char("w") | Char("W") => thrust(model)
            Left | Char("a") | Char("A") => rotate_left(model)
            Right | Char("d") | Char("D") => rotate_right(model)
            Char(" ") => fire(model)
            Char("h") | Char("H") => hyperspace(model)
            Char("r") | Char("R") => init(model.seed)
            _ => model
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

hyperspace : Model -> Model
hyperspace = |model|
    if model.phase != "playing" {
        model
    } else {
        r1 = xorshift(model.rng)
        r2 = xorshift(r1)
        nx = (r1 % arena_w.to_u64_wrap()).to_i64_wrap()
        ny = (r2 % arena_h.to_u64_wrap()).to_i64_wrap()
        { ..model, rng: r2, ship_x: nx, ship_y: ny, ship_vx: 0, ship_vy: 0, invuln: 24 }
    }

# Shots travel in the current heading and inherit the ship's momentum.
# They can miss, cross a seam or hit a moving rock between two frames.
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

# The nearest periodic image suffices because even the fastest pair
# travels less than half the height of the arena in one step.
delta : I64, I64 -> I64
delta = |v, lim| wrap_i64(v + lim / 2, lim) - lim / 2

# Integer square root for the entry time of an intersected circle.
# (radius * relative speed) is always less than 131072.
root : I64 -> I64
root = |value| {
    bounds = List.fold(List.repeat(0, 17), { lo: 0, hi: 131072 }, |range, _| {
        mid = (range.lo + range.hi) / 2
        if mid * mid > value { { ..range, hi: mid } } else { { ..range, lo: mid } }
    })
    bounds.lo
}

# Parametric entry time in 1/1024 of a tick, 1025 denotes a miss.
# Solve |relative_position - relative_velocity * t|² = radius².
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

move_rock : Asteroid -> Asteroid
move_rock = |a| { ..a, x: wrap_i64(a.x + a.vx, arena_w), y: wrap_i64(a.y + a.vy, arena_h) }

Volley : {
    rocks : List(Asteroid),
    children : List(Asteroid),
    shots : List(Shot),
    rng : U64,
    score : U64,
}

advance_shot : Volley, Shot -> Volley
advance_shot = |v, shot| {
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
                    r1 = xorshift(v.rng)
                    r2 = xorshift(r1)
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

remove_at : List(Asteroid), U64 -> List(Asteroid)
remove_at = |asts, drop_idx|
    List.fold_with_index(asts, [], |acc, ast, i|
        if i == drop_idx { acc } else { List.append(acc, ast) })

spawn_wave : U64, U64 -> { list : List(Asteroid), rng : U64 }
spawn_wave = |wave, rng_in| {
    count = if wave >= 5 { 6 } else { wave + 1 }
    List.fold_with_index(List.repeat(0, count), { list: [], rng: rng_in }, |acc, _, i| {
        r1 = xorshift(acc.rng)
        r2 = xorshift(r1)
        side : I64
        side = if i % 2 == 0 { 1 } else { -1 }
        a = {
            x: (i.to_i64_wrap() * 650 + (r1 % 400).to_i64_wrap()),
            y: 1000 - side * (600 + (r2 % 300).to_i64_wrap()),
            vx: side * (8 + (r1 % 14).to_i64_wrap()),
            vy: side * (6 + (r2 % 10).to_i64_wrap()),
            size: 3,
        }
        { list: List.append(acc.list, a), rng: r2 }
    })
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
            rng: model.rng,
            score: model.score,
        }, advance_shot)
        # New fragments cannot absorb a second shot or hit the ship until
        # the next step. The current volley has priority over ramming.
        moved = List.concat(List.map(volley.rocks, move_rock), volley.children)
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
            score: volley.score,
            rng: volley.rng,
            ticks: model.ticks + 1,
        }
        if List.is_empty(moved) {
            wave = model.wave + 1
            field_spawn = spawn_wave(wave, volley.rng)
            { ..next, wave: wave, asteroids: field_spawn.list, rng: field_spawn.rng, shots: [], invuln: 60 }
        } else if model.invuln == 0 and List.any(volley.rocks, |rock|
            contact(model.ship_x, model.ship_y, model.ship_vx, model.ship_vy, 45, rock) <= 1024) {
            if model.lives <= 1 {
                { ..next, lives: 0, ship_vx: 0, ship_vy: 0, phase: "lost", shots: [] }
            } else {
                {
                    ..next,
                    ship_x: 2000,
                    ship_y: 1000,
                    ship_vx: 0,
                    ship_vy: 0,
                    invuln: 90,
                    lives: model.lives - 1,
                    shots: [],
                    cooldown: 0,
                }
            }
        } else {
            next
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

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# --- rendering -------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    hud = "ASTEROIDS SCORE ${model.score.to_str()} LIVES ${model.lives.to_str()} W${model.wave.to_str()}"
    s0 = Screen.put_text(Screen.new(40, 22), 0, 0, hud, { fg: 226, bg: 0, bold: Bool.True })
    s1 = List.fold(model.asteroids, s0, |scr, a| {
        cx = (a.x / 100).to_u64_wrap()
        cy = 1 + (a.y / 100).to_u64_wrap()
        glyph = if a.size == 3 { "O" } else if a.size == 2 { "o" } else { "." }
        col = if a.size == 3 { 208 } else if a.size == 2 { 220 } else { 250 }
        Screen.put_text(scr, cx, cy, glyph, { fg: col, bg: 0, bold: a.size == 3 })
    })
    trails = List.fold(model.shots, s1, |scr, shot|
        Screen.put_text(scr, (shot.x / 100).to_u64_wrap(), 1 + (shot.y / 100).to_u64_wrap(), "*", { fg: 227, bg: 0, bold: Bool.True }))
    sx = (model.ship_x / 100).to_u64_wrap()
    sy = 1 + (model.ship_y / 100).to_u64_wrap()
    ship_ch = ship_glyph(model.angle)
    s2 = Screen.put_text(trails, sx, sy, ship_ch, { fg: 51, bg: 0, bold: Bool.True })
    foot = if model.phase == "lost" { "GAME OVER   R to restart" } else { "A/D turn W thrust SPACE fire H jump" }
    Screen.render_json(Screen.put_text(s2, 0, 21, foot, plain))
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

records : Model -> Str
records = |model| {
    first_ast = match List.first(model.asteroids) {
        Ok(a) => a
        Err(_) => { x: 0, y: 0, vx: 0, vy: 0, size: 0 }
    }
    outcome = if model.phase == "lost" { "game_over" } else { "in_progress" }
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
            { key: "lives", value: RocJson.Number(model.lives.to_str()) },
            { key: "wave", value: RocJson.Number(model.wave.to_str()) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "phase", value: RocJson.String(model.phase) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("asteroids") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("pilot")]) },
                    { key: "score", value: RocJson.Number(model.score.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String("Asteroids wave ${model.wave.to_str()} score ${model.score.to_str()} (${model.phase})") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:33\"],\"requests\":[]}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("2") },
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
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
    ]),
)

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
            if ttl == 0 or ttl > 22 {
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
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if u64_field(doc, "v", 0) != 1 and u64_field(doc, "v", 0) != 2 {
                init(0)
            } else {
                fresh = init(0)
                raw_phase = string_field(doc, "phase")
                phase = if raw_phase == "lost" { "lost" } else { "playing" }
                asts = List.fold(array_field(doc, "asteroids"), [], |acc, item|
                    match parse_ast(item) {
                        Ok(a) => List.append(acc, a)
                        Err(_) => acc
                    })
                shots = List.fold(List.take_first(array_field(doc, "shots"), 4), [], |acc, item|
                    match parse_shot(item) {
                        Ok(s) => List.append(acc, s)
                        Err(_) => acc
                    })
                {
                    shots: shots,
                    cooldown: u64_field(doc, "cooldown", 0) % 7,
                    seed: u64_field(doc, "seed", fresh.seed),
                    rng: u64_field(doc, "rng", fresh.rng),
                    ship_x: wrap_i64(i64_field(doc, "ship_x", fresh.ship_x), arena_w),
                    ship_y: wrap_i64(i64_field(doc, "ship_y", fresh.ship_y), arena_h),
                    ship_vx: clamp_i64(i64_field(doc, "ship_vx", 0), 0 - max_speed, max_speed),
                    ship_vy: clamp_i64(i64_field(doc, "ship_vy", 0), 0 - max_speed, max_speed),
                    angle: u64_field(doc, "angle", 0) % 16,
                    invuln: u64_field(doc, "invuln", 0),
                    asteroids: asts,
                    score: u64_field(doc, "score", 0),
                    lives: u64_field(doc, "lives", 3),
                    wave: u64_field(doc, "wave", 1),
                    ticks: u64_field(doc, "ticks", 0),
                    phase: phase,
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
                vx = clamp_i64(parse_i64(List.get(arr, 2) ?? RocJson.Null, 0), -200, 200)
                vy = clamp_i64(parse_i64(List.get(arr, 3) ?? RocJson.Null, 0), -200, 200)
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

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

array_field = |value, key|
    match RocJson.as_array(field(value, key)) {
        Ok(items) => items
        Err(_) => []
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
u64_field = |doc, key, fallback| parse_u64(field(doc, key), fallback)

i64_field : RocJson, Str, I64 -> I64
i64_field = |doc, key, fallback| parse_i64(field(doc, key), fallback)

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    match Str.from_utf8(trimmed) {
        Ok(s) => s
        Err(_) => ""
    }
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

# --- tests -----------------------------------------------------------------

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

# Geometry oracle: a shot from (2050,1000) advances 145 units per
# tick. A rock centred at (2600,1000) first enters range on tick 3.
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

# A perpendicular shot crosses a seam and expires without a hit.
expect {
    turned = List.fold(List.repeat("d", 4), range_start, |m, key| update(m, 1, key))
    launched = update(turned, 1, "fire")
    missed = advance(launched, 22)
    turned.angle == 4 and missed.score == 0 and List.is_empty(missed.shots) and
    missed.asteroids == range_start.asteroids and restore(snapshot(missed)) == missed
}

# A small rock between the endpoints (2050,2195) is hit before
# the more distant large rock. Only one target may absorb the shot.
expect {
    small = { ..target, x: 2120, size: 1 }
    field_start = { ..range_start, asteroids: [target, small] }
    hit = tick(fire(field_start))
    hit.score == 100 and hit.asteroids == [target] and List.is_empty(hit.shots)
}

# The same path works over the right seam. The last hit advances
# the wave and grants enough shield time to move.
expect {
    last_rock = { ..target, x: 20, size: 1 }
    across = { ..range_start, ship_x: 3900, asteroids: [last_rock] }
    result = tick(fire(across))
    result.score == 100 and result.wave == 2 and result.invuln > 0 and
    count_size(result.asteroids, 3) == 3
}

# Relative motion catches a crossing target even when neither
# endpoint falls inside its radius. A diagonal near miss stays clear.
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
    update(lost, 1, "r") == init(777)
}

expect {
    old = restore("{\"v\":1,\"seed\":1,\"asteroids\":[[100,200,0,0,2]]}")
    old.seed == 1 and old.cooldown == 0 and List.is_empty(old.shots) and count_size(old.asteroids, 2) == 1
}

expect restore("<<<malformed>>>").phase == "playing"
expect Str.contains(records(range_start), "\"app_id\":\"asteroids\"")

# A host timer and the no-timer manual fallback advance the same logical
# simulation. Arbitrary host timestamps must not become model inputs.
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
