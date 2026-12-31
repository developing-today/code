import lib.RocText
import lib.Line
import lib.RocJson
import sim.Fixed
import sim.Kinematics
import sim.SimSnapshot
import graph.RunGraph
import primitives.OptionalCap
import primitives.Cohort

## Pure fixed-tick Q16.16 lander with tilt rotation, directional thrust,
## seed-derived gusts, authored terrain heightfields, scored landing pads,
## and multi-stage progression (Refs #25997).
Model : {
    seed : U64,
    tick : U64,
    stage : U64,
    angle : I64,
    body : Kinematics.Body,
    fuel : Fixed.Fixed,
    thrusting : Bool,
    score : U64,
    pad_mult : U64,
    outcome : Str,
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

max_stages : U64
max_stages = 3

## Q16.16 constants: one 60 Hz tick, lunar/terrestrial descent gravity,
## main engine magnitude, and fuel burn rate per powered tick.
step_time : Fixed.Fixed
step_time = Fixed.from_raw(1092)

gravity : Fixed.Fixed
gravity = Fixed.from_raw(-642253)

main_engine : Fixed.Fixed
main_engine = Fixed.from_raw(753664)

fuel_burn : I32
fuel_burn = 6554

init_stage : U64, U64, U64 -> Model
init_stage = |seed, stage, score| {
    st = if stage < 1 { 1 } else if stage > max_stages { max_stages } else { stage }
    start_x : I32
    start_x = if st == 1 { 0 } else if st == 2 { -262144 } else { 262144 }
    start_y : I32
    start_y = if st == 1 { 7864320 } else if st == 2 { 8519680 } else { 9175040 }
    fuel_start : I32
    fuel_start = if st == 1 { 6553600 } else if st == 2 { 5898240 } else { 5242880 }
    {
        seed,
        tick: 0,
        stage: st,
        angle: 0,
        body: {
            position: { x: Fixed.from_raw(start_x), y: Fixed.from_raw(start_y) },
            velocity: { x: Fixed.from_raw(0), y: Fixed.from_raw(0) },
        },
        fuel: Fixed.from_raw(fuel_start),
        thrusting: Bool.False,
        score,
        pad_mult: 0,
        outcome: "flying",
    }
}

init : U64 -> Model
init = |seed| init_stage(seed, 1, 0)

## Authored landing pads per stage (x in integer meters, y = 0 or elevated terrace).
## Returns pad multiplier (0 if not on a pad, 1 = wide pad, 2/3 = precision pad).
Pad : { x_min : I64, x_max : I64, alt_m : I64, mult : U64 }

stage_pads : U64 -> List(Pad)
stage_pads = |stage|
    if stage == 1 {
        [
            { x_min: -3, x_max: 3, alt_m: 0, mult: 1 },
            { x_min: 7, x_max: 9, alt_m: 12, mult: 2 },
        ]
    } else if stage == 2 {
        [
            { x_min: -5, x_max: -1, alt_m: 0, mult: 1 },
            { x_min: 5, x_max: 7, alt_m: 20, mult: 3 },
        ]
    } else {
        [
            { x_min: -2, x_max: 2, alt_m: 0, mult: 2 },
            { x_min: -9, x_max: -7, alt_m: 18, mult: 3 },
        ]
    }

find_pad_at : U64, I64 -> [OnPad(Pad), NoPad]
find_pad_at = |stage, x_m|
    match List.find_first(stage_pads(stage), |p| x_m >= p.x_min and x_m <= p.x_max) {
        Ok(p) => OnPad(p)
        Err(_) => NoPad
    }

## Deterministic terrain heightfield in integer meters for a given stage & x bucket.
terrain_height_m : U64, I64 -> I64
terrain_height_m = |stage, x_m|
    match find_pad_at(stage, x_m) {
        OnPad(p) => p.alt_m
        NoPad => {
            ax = if x_m < 0 { -x_m } else { x_m }
            base = (ax * 3 + stage.to_i64_wrap() * 5) % 24
            if ax > 10 { base + 12 } else { base }
        }
    }

## Directional Q16.16 thrust components for discrete craft tilt (-2..2).
## At angle == 0, thrust is purely vertical and matches the first-slice constant.
thrust_vec_raw : I64 -> { x : I32, y : I32 }
thrust_vec_raw = |angle|
    if angle <= -2 { { x: -491520, y: 565248 } }
    else if angle == -1 { { x: -262144, y: 704512 } }
    else if angle == 1 { { x: 262144, y: 704512 } }
    else if angle >= 2 { { x: 491520, y: 565248 } }
    else { { x: 0, y: Fixed.to_raw(main_engine) } }

wind_raw : U64, U64 -> I32
wind_raw = |seed, tick| {
    gust = ((seed % 5) + (tick % 5)) % 5
    if gust == 0 { -16384 }
    else if gust == 1 { -8192 }
    else if gust == 2 { 0 }
    else if gust == 3 { 8192 }
    else { 16384 }
}

landing_score : U64, I32, I32 -> U64
landing_score = |mult, fuel_left_raw, vy_raw| {
    fuel_pts = if fuel_left_raw > 0 { (fuel_left_raw / 6554).to_u64_wrap() } else { 0 }
    abs_vy = if vy_raw < 0 { -vy_raw } else { vy_raw }
    precision = if abs_vy <= 65536 { 300 } else { 150 }
    (precision + fuel_pts) * mult
}

advance : Model -> Model
advance = |model|
    if model.outcome != "flying" {
        model
    } else {
        fuel_left = Fixed.to_raw(model.fuel)
        engine_on = model.thrusting and fuel_left > 0
        tv = if engine_on { thrust_vec_raw(model.angle) } else { { x: 0, y: 0 } }
        acceleration = {
            x: Fixed.from_raw(wind_raw(model.seed, model.tick) + tv.x),
            y: Fixed.from_raw(Fixed.to_raw(gravity) + tv.y),
        }
        match Kinematics.step(model.body, acceleration, step_time) {
            Err(_) => model
            Ok(body) => {
                fuel = if engine_on {
                    Fixed.from_raw(if fuel_left > fuel_burn { fuel_left - fuel_burn } else { 0 })
                } else {
                    model.fuel
                }
                next_tick = if model.tick < max_tick { model.tick + 1 } else { max_tick }
                walled = wall_clamp(body)
                next = { ..model, body: walled, fuel: fuel, tick: next_tick }
                x_m = Fixed.to_int(walled.position.x)
                ground_raw = match I64.to_i32_try(terrain_height_m(model.stage, x_m) * 65536) {
                    Ok(v) => v
                    Err(_) => 0
                }
                if Fixed.to_raw(body.position.y) > ground_raw {
                    next
                } else {
                    impact = { ..walled, position: { ..walled.position, y: Fixed.from_raw(ground_raw) } }
                    vx = Fixed.to_raw(impact.velocity.x)
                    vy = Fixed.to_raw(impact.velocity.y)
                    upright = model.angle == 0
                    vel_ok = vx >= -131072 and vx <= 131072 and vy >= -131072 and vy <= 0
                    match find_pad_at(model.stage, x_m) {
                        OnPad(pad) if upright and vel_ok => {
                            pts = landing_score(pad.mult, Fixed.to_raw(fuel), vy)
                            next_outcome = if model.stage >= max_stages { "won" } else { "landed" }
                            {
                                ..next,
                                body: impact,
                                score: model.score + pts,
                                pad_mult: pad.mult,
                                outcome: next_outcome,
                            }
                        }
                        _ => { ..next, body: impact, pad_mult: 0, outcome: "crashed" }
                    }
                }
            }
        }
    }

## The canyon is 29 m wide. Hitting a wall stops sideways drift instead
## of letting the craft sail off the strip and out of the game.
wall_clamp : Kinematics.Body -> Kinematics.Body
wall_clamp = |body| {
    x = Fixed.to_raw(body.position.x)
    limit = 14 * 65536
    if x > limit {
        { position: { x: Fixed.from_raw(limit), y: body.position.y }, velocity: { x: Fixed.from_raw(0), y: body.velocity.y } }
    } else if x < -limit {
        { position: { x: Fixed.from_raw(-limit), y: body.position.y }, velocity: { x: Fixed.from_raw(0), y: body.velocity.y } }
    } else {
        body
    }
}

indices : U64 -> List(U64)
indices = |n|
    if n == 0 { [] } else { List.map_with_index(List.repeat(0, n), |_, i| i) }

parse_step_n : Str -> U64
parse_step_n = |s| match U64.from_str(s) {
    Ok(n) if n >= 1 and n <= 500 => n
    _ => 0
}

## One button press / host tick (100 ms) flies six 60 Hz physics ticks.
advance_n : Model, U64 -> Model
advance_n = |model, n| List.fold(indices(n), model, |m, _| advance(m))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    event = Str.trim(raw)
    if event == "reset" {
        init(model.seed)
    } else if model.outcome == "landed" and (event == "next" or event == "x" or event == "warp") {
        init_stage(model.seed, model.stage + 1, model.score)
    } else if model.outcome != "flying" {
        model
    } else if event == "thrust" or event == "w" or event == "\u(1b)[A" {
        advance_n({ ..model, thrusting: Bool.True }, 6)
    } else if event == "coast" or event == "o" or event == "\u(1b)[B" {
        advance_n({ ..model, thrusting: Bool.False }, 6)
    } else if event == "left" or event == "a" or event == "\u(1b)[D" {
        na = if model.angle > -2 { model.angle - 1 } else { -2 }
        advance_n({ ..model, angle: na }, 6)
    } else if event == "right" or event == "d" or event == "\u(1b)[C" {
        na = if model.angle < 2 { model.angle + 1 } else { 2 }
        advance_n({ ..model, angle: na }, 6)
    } else if event == "level" or event == "s" {
        advance_n({ ..model, angle: 0 }, 6)
    } else if event == "tick" or event == "." {
        advance(model)
    } else if is_tick_event(event) {
        advance_n(model, 6)
    } else if Str.starts_with(event, "step ") {
        arg = RocText.text_of(List.drop_first(Str.to_utf8(event), 5))
        n = parse_step_n(Str.trim(arg))
        if n > 0 { List.fold(indices(n), model, |m, _| advance(m)) } else { model }
    } else {
        model
    }
}

is_tick_event : Str -> Bool
is_tick_event = |event| match RocJson.decode(event) {
    Ok(doc) => RocJson.get_string_or(doc, "cap", "") == "time.tick"
    Err(_) => Bool.False
}

persistence_hint : Model -> Str
persistence_hint = |model|
    if model.stage >= 2 or model.outcome == "landed" or model.outcome == "won" {
        "pinned_permanent"
    } else {
        "auto_saved"
    }

outcome_text : Model -> Str
outcome_text = |model|
    if model.outcome == "won" { "Mission complete! All 3 stages landed." }
    else if model.outcome == "landed" { "Soft landing (${model.pad_mult.to_str()}x pad)! Send 'next' for Stage ${(model.stage + 1).to_str()}." }
    else if model.outcome == "crashed" { "Crashed! Land upright (tilt 0) on a pad (_) at <=2 m/s. [Reset] to retry." }
    else { "Flying" }

pad_strip : U64, I64 -> Str
pad_strip = |stage, craft_x| {
    xs = List.map(indices(29), |i| i.to_i64_wrap() - 14)
    Str.join_with(List.map(xs, |x|
        if x == craft_x { "V" }
        else {
            match find_pad_at(stage, x) {
                OnPad(p) => if p.mult >= 2 { "=" } else { "_" }
                NoPad => "^"
            }
        }
    ), "")
}

view : Model -> Str
view = |model| {
    y = Fixed.to_int(model.body.position.y)
    vy = Fixed.to_int(model.body.velocity.y)
    x = Fixed.to_int(model.body.position.x)
    vx = Fixed.to_int(model.body.velocity.x)
    thrust = if model.thrusting { "ON" } else { "OFF" }
    strip = pad_strip(model.stage, x)
    agl = y - terrain_height_m(model.stage, x)
    alarm = if model.outcome != "flying" { "" }
        else if Fixed.to_raw(model.fuel) == 0 { "  NO FUEL!" }
        else if agl <= 15 and vy < -2 { "  PULL UP!" }
        else if agl <= 15 and model.angle != 0 { "  LEVEL OUT!" }
        else if Fixed.to_int(model.fuel) <= 15 { "  LOW FUEL" }
        else { "" }
    "LUNAR LANDER  Stage ${model.stage.to_str()}/${max_stages.to_str()}  SCORE ${model.score.to_str()}\nAltitude ${agl.to_str()} m above ground   Vertical speed ${vy.to_str()} m/s${alarm}\nDrift ${x.to_str()} m   Lateral speed ${vx.to_str()} m/s   Tilt ${model.angle.to_str()}\nFuel ${Fixed.to_int(model.fuel).to_str()}   Main engine ${thrust}\n[${strip}]\n${outcome_text(model)}\nButtons: [< Tilt] [^ Thrust] [v Coast] [> Tilt] [Level] [Next] [Reset] — each press flies. Keys w/a/s/d/o + arrows; text: tick, step N. (~ opens terminal)"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

state_hash : Model -> Str
state_hash = |m| SimSnapshot.hex_u64(SimSnapshot.fnv1a64(Str.to_utf8(snapshot(m))))

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "ll-${m.seed.to_str()}-s${m.stage.to_str()}"
    cohort = "stage-${m.stage.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "lunar-lander",
        build_sha256: "lunar-lander-v2",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{}"
    }
    if m.outcome != "flying" {
        match RunGraph.plan_leaderboard_entry({
            app_id: "lunar-lander",
            run_id,
            player_id: "p1",
            cohort,
            score: m.score,
            metric: "score",
            provenance: "verified",
            next_tick_assisted: Bool.False,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |model| {
    cohort = "stage-${model.stage.to_str()}"
    hint = persistence_hint(model)
    hash = state_hash(model)
    app_outcome = if model.outcome == "flying" { "in_progress" }
        else if model.outcome == "crashed" { "lost" }
        else { "won" }
    summary = "Lunar Lander Stage ${model.stage.to_str()}/${max_stages.to_str()} ${model.outcome}, score ${model.score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"lunar-lander\"",
        "\"result_kind\":\"score\"",
        "\"metric\":\"score\"",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"provenance\":\"verified\"",
        "\"leaderboard_eligible\":true",
        "\"players\":[\"p1\"]",
        "\"score\":${model.score.to_str()}",
        "\"outcome\":${Line.json_quote(app_outcome)}",
        "\"summary\":${Line.json_quote(summary)}}",
    ], ",")
    gp = graph_proposal(model)
    Str.join_with([
        "{\"run_schema\":\"id.run/v1\"",
        "\"app_id\":\"lunar-lander\"",
        "\"seed\":${model.seed.to_str()}",
        "\"ticks\":${model.tick.to_str()}",
        "\"stage\":${model.stage.to_str()}",
        "\"angle\":${model.angle.to_str()}",
        "\"outcome\":${Line.json_quote(model.outcome)}",
        "\"fuel_raw\":${Fixed.to_raw(model.fuel).to_str()}",
        "\"score\":${model.score.to_str()}",
        "\"pad_mult\":${model.pad_mult.to_str()}",
        "\"persistence_hint\":${Line.json_quote(hint)}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

## Real-time flight: the host clock drives the sim while flying, and
## stops the moment the run ends.
wants : Model -> Str
wants = |m| OptionalCap.guard_wants(Bool.True, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| if model.outcome == "flying" { "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}" } else { "{}" }

# --- FNV-1a checksum-verified snapshot (LL2|...|<fnv16>) ---

sign_ll2 : Str -> Str
sign_ll2 = |body| {
    bs = Str.to_utf8(body)
    chk = SimSnapshot.hex_u64(SimSnapshot.fnv1a64(bs))
    "${RocText.text_of(bs)}|${chk}"
}

snapshot : Model -> Str
snapshot = |model| {
    body = Str.join_with([
        "LL2",
        model.seed.to_str(),
        model.tick.to_str(),
        model.stage.to_str(),
        model.angle.to_str(),
        Fixed.to_raw(model.body.position.x).to_str(),
        Fixed.to_raw(model.body.position.y).to_str(),
        Fixed.to_raw(model.body.velocity.x).to_str(),
        Fixed.to_raw(model.body.velocity.y).to_str(),
        Fixed.to_raw(model.fuel).to_str(),
        if model.thrusting { "1" } else { "0" },
        model.score.to_str(),
        model.pad_mult.to_str(),
        model.outcome,
    ], "|")
    sign_ll2(body)
}

split_byte : List(U8), U8 -> List(List(U8))
split_byte = |bytes, sep| {
    st = List.fold(bytes, { cur: [], out: [] }, |acc, b|
        if b == sep { { cur: [], out: List.append(acc.out, acc.cur) } }
        else { { ..acc, cur: List.append(acc.cur, b) } }
    )
    List.append(st.out, st.cur)
}

is_lower_hex : List(U8) -> Bool
is_lower_hex = |bs| List.all(bs, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

u64_b : List(U8) -> U64
u64_b = |bs| match U64.from_str(RocText.text_of(bs)) {
    Ok(value) => value
    Err(_) => 18446744073709551615
}

i64_b : List(U8) -> I64
i64_b = |bs| match I64.from_str(RocText.text_of(bs)) {
    Ok(value) => value
    Err(_) => 99
}

fixed_b : List(U8) -> Fixed.Fixed
fixed_b = |bs| match I64.from_str(RocText.text_of(bs)) {
    Ok(value) => match I64.to_i32_try(value) {
        Ok(raw) => Fixed.from_raw(raw)
        Err(_) => Fixed.from_raw(0)
    }
    Err(_) => Fixed.from_raw(0)
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n > 240 or n < 24 {
        init(0)
    } else {
        sep_idx = n - 17
        chk_b = List.sublist(bytes, { start: n - 16, len: 16 })
        body_b = List.sublist(bytes, { start: 0, len: sep_idx })
        if (List.get(bytes, sep_idx) ?? 0) != 124
            or !is_lower_hex(chk_b)
            or SimSnapshot.hex_u64(SimSnapshot.fnv1a64(body_b)) != RocText.text_of(chk_b)
        {
            init(0)
        } else {
            match split_byte(body_b, 124) {
                [magic_b, seed_b, tick_b, stage_b, angle_b, px_b, py_b, vx_b, vy_b, fuel_b, thr_b, score_b, pad_b, out_b] if magic_b == [76, 76, 50] => {
                    candidate = {
                        seed: u64_b(seed_b),
                        tick: u64_b(tick_b),
                        stage: u64_b(stage_b),
                        angle: i64_b(angle_b),
                        body: {
                            position: { x: fixed_b(px_b), y: fixed_b(py_b) },
                            velocity: { x: fixed_b(vx_b), y: fixed_b(vy_b) },
                        },
                        fuel: fixed_b(fuel_b),
                        thrusting: thr_b == [49],
                        score: u64_b(score_b),
                        pad_mult: u64_b(pad_b),
                        outcome: RocText.text_of(out_b),
                    }
                    if valid(candidate) and snapshot(candidate) == RocText.text_of(bytes) { candidate } else { init(0) }
                }
                _ => init(0)
            }
        }
    }
}

max_tick : U64
max_tick = 1000000

max_stage_score : U64
max_stage_score = 3900

valid : Model -> Bool
valid = |model| {
    x = Fixed.to_raw(model.body.position.x)
    y = Fixed.to_raw(model.body.position.y)
    vx = Fixed.to_raw(model.body.velocity.x)
    vy = Fixed.to_raw(model.body.velocity.y)
    fuel = Fixed.to_raw(model.fuel)
    pre_bounds = model.stage >= 1 and model.stage <= max_stages and
        model.angle >= -2 and model.angle <= 2 and
        model.pad_mult <= 3 and
        x >= -65536000 and x <= 65536000 and
        y <= 65536000 and
        vx >= -6553600 and vx <= 6553600 and
        vy >= -6553600 and vy <= 6553600 and
        fuel >= 0 and fuel <= 6553600 and
        model.tick <= max_tick
    if !pre_bounds {
        Bool.False
    } else {
        x_m = Fixed.to_int(model.body.position.x)
        ground_raw = match I64.to_i32_try(terrain_height_m(model.stage, x_m) * 65536) {
            Ok(v) => v
            Err(_) => 0
        }
        if y < ground_raw {
            Bool.False
        } else if model.outcome == "flying" {
            y > ground_raw and model.pad_mult == 0 and model.score <= (model.stage - 1) * max_stage_score
        } else if model.outcome == "crashed" {
            y == ground_raw and model.pad_mult == 0 and model.score <= (model.stage - 1) * max_stage_score
        } else if model.outcome == "landed" {
            y == ground_raw and model.stage < max_stages and model.tick >= 1 and model.pad_mult >= 1 and model.score > 0 and model.score <= model.stage * max_stage_score
        } else if model.outcome == "won" {
            y == ground_raw and model.stage == max_stages and model.tick >= 1 and model.pad_mult >= 1 and model.score > 0 and model.score <= max_stages * max_stage_score
        } else {
            Bool.False
        }
    }
}

models_eq : Model, Model -> Bool
models_eq = |a, b|
    a.seed == b.seed and
        a.tick == b.tick and
        a.stage == b.stage and
        a.angle == b.angle and
        Fixed.to_raw(a.body.position.x) == Fixed.to_raw(b.body.position.x) and
        Fixed.to_raw(a.body.position.y) == Fixed.to_raw(b.body.position.y) and
        Fixed.to_raw(a.body.velocity.x) == Fixed.to_raw(b.body.velocity.x) and
        Fixed.to_raw(a.body.velocity.y) == Fixed.to_raw(b.body.velocity.y) and
        Fixed.to_raw(a.fuel) == Fixed.to_raw(b.fuel) and
        a.thrusting == b.thrusting and
        a.score == b.score and
        a.pad_mult == b.pad_mult and
        a.outcome == b.outcome

play : U64, List(Str) -> Model
play = |seed, inputs| List.fold(inputs, init(seed), |model, input| update(model, 1, input))

## Oracle: fixed-tick replay is byte-stable for one seed and input trace;
## restoring the midpoint and continuing matches uninterrupted execution.
trace = ["thrust", "tick", "tick", "coast", "tick", "tick", "thrust", "tick"]
expect snapshot(play(41, trace)) == snapshot(play(41, trace))

prefix = ["thrust", "tick", "tick", "coast", "tick"]
suffix = ["thrust", "tick", "tick", "tick", "coast", "tick"]
middle = play(73, prefix)
continued = List.fold(suffix, middle, |model, input| update(model, 1, input))
restored = List.fold(suffix, restore(snapshot(middle)), |model, input| update(model, 1, input))
expect models_eq(restore(snapshot(middle)), middle) and snapshot(continued) == snapshot(restored)

## Oracle: the fixed-point engine adds upward velocity while fuel is
## available, and the model remains within its declared bounds over seeds.
coasting = advance(init(1))
powered = advance(update(init(1), 1, "thrust"))
expect Fixed.to_raw(powered.body.velocity.y) > Fixed.to_raw(coasting.body.velocity.y)
expect List.all([0, 1, 2, 17, 99], |seed| {
    runs = List.map_with_index(List.repeat(Bool.False, 41), |_, n| {
        model = play(seed, List.concat(["thrust"], List.repeat("tick", n)))
        valid(model) and models_eq(restore(snapshot(model)), model) and Fixed.to_raw(model.fuel) >= 0
    })
    List.all(runs, |ok| ok)
})

## Seed-derived gusts affect lateral motion without reading host time or entropy.
expect Fixed.to_raw(advance(init(1)).body.velocity.x) != Fixed.to_raw(advance(init(2)).body.velocity.x)

## The host clock drives flight and stops at the end of the run; a
## time.tick event advances exactly like a manual tick.
expect Str.contains(wants(init(0)), "time.tick:100")
expect update(init(0), 1, "{\"cap\":\"time.tick\"}").tick == 6
expect {
    crashed = play(1, ["step 500"])
    crashed.outcome == "crashed" and wants(crashed) == "{}"
}
## Full-tilt flight hits the canyon wall and stays in the game instead
## of drifting off-strip forever; the run still ends on the ground.
expect {
    flown = play(1, ["right", "right", "thrust", "step 500", "step 500", "step 500"])
    x = Fixed.to_int(flown.body.position.x)
    x <= 14 and x >= -14 and flown.outcome != "flying" and models_eq(restore(snapshot(flown)), flown)
}

## Rotation & directional thrust steer craft horizontally
expect {
    m_left = advance(play(2, ["left", "thrust"]))
    m_right = advance(play(2, ["right", "thrust"]))
    m_level = update(m_left, 1, "level")
    m_left.angle == -1 and m_right.angle == 1 and m_level.angle == 0
    and Fixed.to_raw(m_left.body.velocity.x) < Fixed.to_raw(m_right.body.velocity.x)
}

## Soft landing on Stage 1 pad awards score, upgrades persistence_hint, and enables stage 2
expect {
    low = {
        ..init(2),
        body: {
            position: { x: Fixed.from_raw(0), y: Fixed.from_raw(100) },
            velocity: { x: Fixed.from_raw(0), y: Fixed.from_raw(-10000) },
        },
        thrusting: Bool.False,
    }
    landed = advance(low)
    s2 = update(landed, 1, "next")
    persistence_hint(init(2)) == "auto_saved"
    and landed.outcome == "landed"
    and landed.score > 0
    and landed.pad_mult == 1
    and persistence_hint(landed) == "pinned_permanent"
    and s2.stage == 2
    and s2.score == landed.score
    and persistence_hint(s2) == "pinned_permanent"
}

## Landing on precision 2x pad on Stage 1 yields higher score than 1x pad
expect {
    p1 = landing_score(1, 3276800, -50000)
    p2 = landing_score(2, 3276800, -50000)
    p2 == p1 * 2
}

## Landing tilted or off-pad crashes cleanly
expect {
    tilted = {
        ..init(2),
        angle: 1,
        body: {
            position: { x: Fixed.from_raw(0), y: Fixed.from_raw(100) },
            velocity: { x: Fixed.from_raw(0), y: Fixed.from_raw(-10000) },
        },
    }
    offpad = {
        ..init(2),
        body: {
            position: { x: Fixed.from_raw(393216), y: Fixed.from_raw(100) },
            velocity: { x: Fixed.from_raw(0), y: Fixed.from_raw(-10000) },
        },
    }
    advance(tilted).outcome == "crashed" and advance(offpad).outcome == "crashed"
}

## Tampered / corrupt / legacy snapshots fail closed to init(0)
expect {
    snap = snapshot(play(7, ["thrust", "tick"]))
    models_eq(restore(""), init(0))
    and models_eq(restore("LL1|7|0|0|7864320|0|0|6553600|0|flying"), init(0))
    and models_eq(restore("${snap}x"), init(0))
    and models_eq(restore(sign_ll2("LL2|7|0|9|0|0|7864320|0|0|6553600|0|0|0|flying")), init(0))
    and models_eq(restore("LL2|7|0|1|0|0|7864320|0|0|6553600|0|0|0|flying|0000000000000000"), init(0))
}

## records() emits id.run/v1, persistence_hint, app_result, RunGraph proposal
expect {
    r = records(init(7))
    Str.contains(r, "\"run_schema\":\"id.run/v1\"")
    and Str.contains(r, "\"app_id\":\"lunar-lander\"")
    and Str.contains(r, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(r, "\"result_kind\":\"score\"")
    and Str.contains(r, "id.run/v1:lunar-lander")
}

## Completing Stage 3 sets outcome "won" and emits id.leaderboard/v1 in RunGraph
expect {
    s3_low = {
        ..init_stage(2, 3, 900),
        body: {
            position: { x: Fixed.from_raw(0), y: Fixed.from_raw(100) },
            velocity: { x: Fixed.from_raw(0), y: Fixed.from_raw(-10000) },
        },
    }
    won = advance(s3_low)
    won.outcome == "won" and won.score > 900 and Str.contains(records(won), "id.leaderboard/v1")
}

## Iter 3 regressions: forged valid-FNV-1a LL2 payloads and U64::MAX fail closed; tick saturates at max_tick
expect {
    won_s1 = sign_ll2("LL2|7|0|1|0|0|0|0|0|6553600|0|999999|3|won")
    won_s1_rev1 = sign_ll2("LL2|7|0|1|0|0|0|0|0|3276800|0|999999|1|won")
    crashed_hi = sign_ll2("LL2|7|10|1|0|0|0|0|0|6553600|0|999999|3|crashed")
    flying_pad = sign_ll2("LL2|7|10|1|0|0|100|0|-10000|6553600|0|0|3|flying")
    flying_max = sign_ll2("LL2|2|10|1|0|0|100|0|-10000|6553600|0|18446744073709551615|0|flying")
    won_tick0 = sign_ll2("LL2|7|0|3|0|0|0|0|0|5242880|0|900|2|won")
    landed_s3 = sign_ll2("LL2|7|10|3|0|0|0|0|0|5242880|0|900|2|landed")
    models_eq(restore(won_s1), init(0))
    and models_eq(restore(won_s1_rev1), init(0))
    and models_eq(restore(crashed_hi), init(0))
    and models_eq(restore(flying_pad), init(0))
    and models_eq(restore(flying_max), init(0))
    and models_eq(restore(won_tick0), init(0))
    and models_eq(restore(landed_s3), init(0))
}
expect {
    at_cap = restore(sign_ll2("LL2|7|1000000|1|0|0|7864320|0|0|6553600|0|0|0|flying"))
    after = advance(at_cap)
    at_cap.tick == max_tick and after.tick == max_tick and models_eq(restore(snapshot(after)), after)
}

## Iter 4 regression (F-3): out-of-range stage with off-pad x fails closed before terrain_height_m arithmetic
expect {
    stage_2e18 = sign_ll2("LL2|7|0|2000000000000000000|0|262144|7864320|0|0|6553600|0|0|0|flying")
    stage_2pow63 = sign_ll2("LL2|7|0|9223372036854775808|0|262144|7864320|0|0|6553600|0|0|0|flying")
    stage_add_ovf = sign_ll2("LL2|7|0|1844674407370955161|0|262144|7864320|0|0|6553600|0|0|0|flying")
    models_eq(restore(stage_2e18), init(0))
    and models_eq(restore(stage_2pow63), init(0))
    and models_eq(restore(stage_add_ovf), init(0))
}

## A thrust press flies immediately; holding coast crashes (endgame).
expect {
    burned = update(init(1), 1, "thrust")
    coasted = update(init(1), 1, "coast")
    fallen = List.fold(List.repeat("coast", 60), init(1), |m, c| update(m, 1, c))
    burned.tick == 6 and Fixed.to_raw(burned.body.velocity.y) > Fixed.to_raw(coasted.body.velocity.y)
    and fallen.outcome == "crashed"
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
