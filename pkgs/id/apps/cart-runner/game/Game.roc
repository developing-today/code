import lib.RocJson
import lib.Screen

# Deterministic, fixed-tick core for a small fantasy-console runner.
# The model uses integer cells and a seeded PRNG; host time is only a tick signal.

Model : {
    seed : U64,
    rng : U64,
    ticks : U64,
    player_y : I64,
    velocity_y : I64,
    slide_ticks : U64,
    obstacle_x : I64,
    obstacle_height : U64,
    score : U64,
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

screen_width : U64
screen_width = 20

screen_height : U64
screen_height = 20

player_x : U64
player_x = 3

init : U64 -> Model
init = |seed| {
    initial_rng = xorshift(if seed == 0 { 88172645463325252 } else { seed })
    next_rng = xorshift(initial_rng)
    {
        seed: seed,
        rng: next_rng,
        ticks: 0,
        player_y: 0,
        velocity_y: 0,
        slide_ticks: 0,
        obstacle_x: 14 + (initial_rng % 5).to_i64_wrap(),
        obstacle_height: 1 + (next_rng % 2),
        score: 0,
        phase: "playing",
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, event|
    match RocJson.decode(event) {
        Ok(decoded) =>
            if string_field(decoded, "cap") == "time.tick" { tick(model) }
            else { input(model, event) }
        Err(_) => input(model, event)
    }

input : Model, Str -> Model
input = |model, event|
    if event == "tick" { tick(model) }
    else if event == "jump" and model.phase == "playing" and model.player_y == 0 and model.slide_ticks == 0 {
        { ..model, velocity_y: 3 }
    } else if event == "slide" and model.phase == "playing" and model.player_y == 0 {
        { ..model, slide_ticks: 4 }
    } else if event == "reset" or event == "restart" {
        init(model.seed)
    } else {
        model
    }

tick : Model -> Model
tick = |model|
    if model.phase != "playing" {
        model
    } else {
        next_y = model.player_y + model.velocity_y
        next_velocity = model.velocity_y - 1
        landed = next_y <= 0
        player_y = if landed { 0 } else { next_y }
        velocity_y = if landed { 0 } else { next_velocity }
        slide_ticks = if model.slide_ticks == 0 { 0 } else { model.slide_ticks - 1 }
        obstacle_x = model.obstacle_x - 1
        score = model.score + 1
        ticks = model.ticks + 1
        collision = obstacle_x == player_x.to_i64_wrap() and
            (if model.obstacle_height == 1 { player_y == 0 } else { model.slide_ticks == 0 })
        if collision {
            { ..model, ticks: ticks, score: score, player_y: player_y, velocity_y: velocity_y,
                slide_ticks: slide_ticks, obstacle_x: obstacle_x, phase: "lost" }
        } else if obstacle_x < 0 {
            next_rng = xorshift(model.rng)
            next_obstacle = 14 + (next_rng % 5).to_i64_wrap()
            { ..model, ticks: ticks, score: score, player_y: player_y, velocity_y: velocity_y,
                slide_ticks: slide_ticks, obstacle_x: next_obstacle,
                obstacle_height: 1 + (next_rng % 2), rng: next_rng }
        } else {
            { ..model, ticks: ticks, score: score, player_y: player_y, velocity_y: velocity_y,
                slide_ticks: slide_ticks, obstacle_x: obstacle_x }
        }
    }

view : Model -> Str
view = |model| {
    normal = { fg: 1, bg: 0, bold: Bool.False }
    accent = { fg: 2, bg: 0, bold: Bool.True }
    danger = { fg: 3, bg: 0, bold: Bool.True }
    blank = Screen.new(screen_width, screen_height)
    hud = Screen.put_text(blank, 0, 0, "CART RUN  ${model.score.to_str()}", accent)
    ground = Screen.rule(hud, 0, 18, screen_width, "=", normal)
    avatar_y = if model.player_y >= 0 { 17 - model.player_y.to_u64() } else { 17 }
    player = Screen.put_text(ground, player_x, avatar_y, if model.slide_ticks > 0 { "_" } else { "@" }, accent)
    obstacle_color = if model.obstacle_height == 1 { danger } else { normal }
    obstacle_y = if model.obstacle_height == 1 { 17 } else { 16 }
    obstacle = if model.obstacle_x >= 0 and model.obstacle_x < screen_width.to_i64_wrap() {
        Screen.put_text(player, model.obstacle_x.to_u64(), obstacle_y, "#", obstacle_color)
    } else { player }
    status = if model.phase == "lost" { "Run over · jump/slide · reset" } else { "J jump  S slide  R reset" }
    Screen.render_json(Screen.put_text(obstacle, 0, 19, status, normal))
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model|
    "{\"score\":${model.score.to_str()},\"app_result\":{\"app_id\":\"cart-runner\",\"result_kind\":\"score\",\"players\":[\"runner\"],\"score\":${model.score.to_str()},\"outcome\":\"${if model.phase == "lost" { "lost" } else { "in_progress" }}\",\"summary\":\"${model.score.to_str()} ticks survived\"}}"

wants : Model -> Str
wants = |model|
    if model.phase == "playing" { "{\"v\":1,\"subscribe\":[\"time.tick:17\"],\"requests\":[]}" }
    else { "{}" }

snapshot : Model -> Str
snapshot = |model|
    "{\"v\":1,\"seed\":${model.seed.to_str()},\"rng\":${model.rng.to_str()},\"ticks\":${model.ticks.to_str()},\"player_y\":${model.player_y.to_str()},\"velocity_y\":${model.velocity_y.to_str()},\"slide_ticks\":${model.slide_ticks.to_str()},\"obstacle_x\":${model.obstacle_x.to_str()},\"obstacle_height\":${model.obstacle_height.to_str()},\"score\":${model.score.to_str()},\"phase\":\"${model.phase}\"}"

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Ok(doc) => if u64_field(doc, "v", 0) == 1 {
            {
                seed: u64_field(doc, "seed", 0),
                rng: u64_field(doc, "rng", 1),
                ticks: u64_field(doc, "ticks", 0),
                player_y: i64_field(doc, "player_y", 0),
                velocity_y: i64_field(doc, "velocity_y", 0),
                slide_ticks: u64_field(doc, "slide_ticks", 0),
                obstacle_x: i64_field(doc, "obstacle_x", 14),
                obstacle_height: u64_field(doc, "obstacle_height", 1),
                score: u64_field(doc, "score", 0),
                phase: string_field(doc, "phase"),
            }
        } else { init(0) }
        Err(_) => init(0)
    }

xorshift : U64 -> U64
xorshift = |state| {
    a = U64.bitwise_xor(state, U64.shl_wrap(state, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

field : RocJson, Str -> RocJson
field = |doc, name|
    match RocJson.get(doc, name) { Ok(value) => value Err(_) => RocJson.Null }

string_field : RocJson, Str -> Str
string_field = |doc, name|
    match RocJson.as_string(field(doc, name)) { Ok(value) => value Err(_) => "" }

u64_field : RocJson, Str, U64 -> U64
u64_field = |doc, name, fallback|
    match RocJson.as_number(field(doc, name)) {
        Ok(value) => match U64.from_str(value) { Ok(number) => number Err(_) => fallback }
        Err(_) => fallback
    }

i64_field : RocJson, Str, I64 -> I64
i64_field = |doc, name, fallback|
    match RocJson.as_number(field(doc, name)) {
        Ok(value) => match I64.from_str(value) { Ok(number) => number Err(_) => fallback }
        Err(_) => fallback
    }

# Replay oracle: equal seed and input sequence produce equal versioned snapshots.
script : List(Str)
script = ["tick", "tick", "jump", "tick", "tick", "tick", "tick", "slide", "tick", "tick"]

replay : U64 -> Model
replay = |seed| List.fold(script, init(seed), |model, event| input(model, event))

expect {
    first = List.fold(script, init(42), |model, event| input(model, event))
    second = List.fold(script, init(42), |model, event| input(model, event))
    first.ticks == 10 and first.score == 10 and snapshot(first) == snapshot(second)
}

# Checkpoint oracle: continuing from a decoded tick-N snapshot yields the same state.
expect {
    first = List.take_first(script, 5)
    rest = List.drop_first(script, 5)
    at_checkpoint = List.fold(first, init(77), |model, event| input(model, event))
    direct = List.fold(rest, at_checkpoint, |model, event| input(model, event))
    resumed = List.fold(rest, restore(snapshot(at_checkpoint)), |model, event| input(model, event))
    snapshot(direct) == snapshot(resumed)
}

# Collision oracle: a low obstacle is fatal on the ground and jump clears it.
expect {
    low = { ..init(5), obstacle_x: 4, obstacle_height: 1 }
    crash = tick(low)
    jumper = tick(input(low, "jump"))
    crash.phase == "lost" and jumper.phase == "playing" and jumper.score == 1
}

# Seed oracle: the first obstacle is derived from the seed and persisted in state.
expect {
    first = init(41)
    second = init(99)
    first.rng != second.rng or first.obstacle_x != second.obstacle_x or first.obstacle_height != second.obstacle_height
}

expect {
    result = records(replay(42))
    valid_json = match RocJson.decode(result) { Ok(_) => Bool.True Err(_) => Bool.False }
    Str.contains(result, "\"app_id\":\"cart-runner\"") and valid_json
}

expect restore("invalid snapshot").phase == "playing"
