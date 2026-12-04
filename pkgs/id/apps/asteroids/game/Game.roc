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
max_speed = 240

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
        vx: 25 + (r1 % 35).to_i64_wrap(),
        vy: 15 + (r2 % 20).to_i64_wrap(),
        size: 3,
    }
    a2 = {
        x: 800 + (r3 % 2400).to_i64_wrap(),
        y: 1550 + (r4 % 250).to_i64_wrap(),
        vx: -25 - (r3 % 35).to_i64_wrap(),
        vy: -15 - (r4 % 20).to_i64_wrap(),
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
        invuln: 30,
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
        dx = cos16(model.angle) / 2
        dy = sin16(model.angle) / 2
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
        { ..model, rng: r2, ship_x: nx, ship_y: ny, ship_vx: 0, ship_vy: 0, invuln: 5 }
    }

## Fire laser pulse: splits the largest available asteroid (large -> 2 medium,
## medium -> 2 small, small -> destroyed) using deterministic PRNG offsets.
fire : Model -> Model
fire = |model|
    if model.phase != "playing" or List.is_empty(model.asteroids) {
        model
    } else {
        target_idx = best_target_index(model.asteroids)
        match List.get(model.asteroids, target_idx) {
            Err(_) => model
            Ok(hit) => {
                others = remove_at(model.asteroids, target_idx)
                r1 = xorshift(model.rng)
                r2 = xorshift(r1)
                kx = 15 + (r1 % 30).to_i64_wrap()
                ky = 15 + (r2 % 30).to_i64_wrap()
                points =
                    if hit.size == 3 {
                        20
                    } else if hit.size == 2 {
                        50
                    } else {
                        100
                    }
                spawned =
                    if hit.size > 1 {
                        child_size = hit.size - 1
                        c1 = {
                            x: wrap_i64(hit.x + 80, arena_w),
                            y: wrap_i64(hit.y + 60, arena_h),
                            vx: clamp_i64(hit.vx + kx, -140, 140),
                            vy: clamp_i64(hit.vy - ky, -140, 140),
                            size: child_size,
                        }
                        c2 = {
                            x: wrap_i64(hit.x - 80, arena_w),
                            y: wrap_i64(hit.y - 60, arena_h),
                            vx: clamp_i64(hit.vx - kx, -140, 140),
                            vy: clamp_i64(hit.vy + ky, -140, 140),
                            size: child_size,
                        }
                        List.concat(others, [c1, c2])
                    } else {
                        others
                    }
                if List.is_empty(spawned) {
                    next_wave = model.wave + 1
                    r3 = xorshift(r2)
                    fresh_ast = spawn_wave(next_wave, r3)
                    { ..model, rng: fresh_ast.rng, asteroids: fresh_ast.list, score: model.score + points, wave: next_wave }
                } else {
                    { ..model, rng: r2, asteroids: spawned, score: model.score + points }
                }
            }
        }
    }

best_target_index : List(Asteroid) -> U64
best_target_index = |asts| {
    best = List.fold_with_index(asts, { idx: 0, size: 0 }, |acc, ast, i|
        if ast.size > acc.size { { idx: i, size: ast.size } } else { acc })
    best.idx
}

remove_at : List(Asteroid), U64 -> List(Asteroid)
remove_at = |asts, drop_idx|
    List.fold_with_index(asts, [], |acc, ast, i|
        if i == drop_idx { acc } else { List.append(acc, ast) })

spawn_wave : U64, U64 -> { list : List(Asteroid), rng : U64 }
spawn_wave = |wave, rng_in| {
    count = if wave + 1 > 6 { 6 } else { wave + 1 }
    List.fold(List.repeat(0, count), { list: [], rng: rng_in }, |acc, _| {
        r1 = xorshift(acc.rng)
        r2 = xorshift(r1)
        a = {
            x: (r1 % arena_w.to_u64_wrap()).to_i64_wrap(),
            y: 200 + (r2 % 300).to_i64_wrap(),
            vx: 20 + (r1 % 40).to_i64_wrap(),
            vy: 15 + (r2 % 30).to_i64_wrap(),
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
        nx = wrap_i64(model.ship_x + model.ship_vx, arena_w)
        ny = wrap_i64(model.ship_y + model.ship_vy, arena_h)
        nvx = (model.ship_vx * 98) / 100
        nvy = (model.ship_vy * 98) / 100
        moved_asts = List.map(model.asteroids, |a| {
            x: wrap_i64(a.x + a.vx, arena_w),
            y: wrap_i64(a.y + a.vy, arena_h),
            vx: a.vx,
            vy: a.vy,
            size: a.size,
        })
        next_invuln = if model.invuln > 0 { model.invuln - 1 } else { 0 }
        collided =
            if next_invuln > 0 {
                Bool.False
            } else {
                List.any(moved_asts, |a| {
                    rad = (a.size.to_i64_wrap()) * 45
                    abs_i64(nx - a.x) < rad and abs_i64(ny - a.y) < rad
                })
            }
        if collided {
            rem_lives = if model.lives > 0 { model.lives - 1 } else { 0 }
            if rem_lives == 0 {
                {
                    ..model,
                    ship_x: nx,
                    ship_y: ny,
                    ship_vx: 0,
                    ship_vy: 0,
                    invuln: 0,
                    asteroids: moved_asts,
                    lives: 0,
                    ticks: model.ticks + 1,
                    phase: "lost",
                }
            } else {
                {
                    ..model,
                    ship_x: 2000,
                    ship_y: 1000,
                    ship_vx: 0,
                    ship_vy: 0,
                    invuln: 20,
                    asteroids: moved_asts,
                    lives: rem_lives,
                    ticks: model.ticks + 1,
                }
            }
        } else {
            {
                ..model,
                ship_x: nx,
                ship_y: ny,
                ship_vx: nvx,
                ship_vy: nvy,
                invuln: next_invuln,
                asteroids: moved_asts,
                ticks: model.ticks + 1,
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

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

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
    sx = (model.ship_x / 100).to_u64_wrap()
    sy = 1 + (model.ship_y / 100).to_u64_wrap()
    ship_ch = ship_glyph(model.angle)
    s2 = Screen.put_text(s1, sx, sy, ship_ch, { fg: 51, bg: 0, bold: Bool.True })
    foot = "A/D rot W thrust SPACE fire H jump T=${model.ticks.to_str()}"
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
wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "ship_x", value: RocJson.Number(model.ship_x.to_str()) },
        { key: "ship_y", value: RocJson.Number(model.ship_y.to_str()) },
        { key: "ship_vx", value: RocJson.Number(model.ship_vx.to_str()) },
        { key: "ship_vy", value: RocJson.Number(model.ship_vy.to_str()) },
        { key: "angle", value: RocJson.Number(model.angle.to_str()) },
        { key: "invuln", value: RocJson.Number(model.invuln.to_str()) },
        { key: "asteroids", value: RocJson.Array(List.map(model.asteroids, ast_json)) },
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

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if u64_field(doc, "v", 0) != 1 {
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
                {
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

a_split = List.fold(
    List.repeat(tick_ev, 25),
    update(update(update(update(update(init(777), 1, "w"), 1, "w"), 1, " "), 1, " "), 1, " "),
    |m, ev| update(m, 0, ev),
)

expect a_split.score > 0
expect count_size(a_split.asteroids, 2) > 0 and count_size(a_split.asteroids, 1) > 0
expect a_split.ship_x >= 0 and a_split.ship_x < arena_w
expect a_split.ship_y >= 0 and a_split.ship_y < arena_h
expect a_split.ticks == 25
expect restore(snapshot(a_split)) == a_split
expect restore("<<<malformed>>>").phase == "playing"
expect Str.contains(records(a_split), "\"app_id\":\"asteroids\"")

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
    manual.ticks == 2 and manual.ship_x > 2000 and manual.angle == 15 and manual.invuln == 28 and
    snapshot(manual) == snapshot(timed) and records(manual) == records(timed)
}
