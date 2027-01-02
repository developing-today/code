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
    difficulty : Str,
    refused_caps : List(Str),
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
    paused : Bool,
    endless_mode : Bool,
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

max_stages : U64
max_stages = 3

## Q16.16 constants: one 60 Hz tick, lunar/terrestrial descent gravity,
## main engine magnitude, and fuel burn rate per powered tick.
step_time : Fixed.Fixed
step_time = Fixed.from_raw(1092)

gravity : Fixed.Fixed
gravity = Fixed.from_raw(-642253)

stage_gravity_raw : U64, Bool -> I32
stage_gravity_raw = |stage, endless_mode|
    if !endless_mode or stage <= 1 {
        Fixed.to_raw(gravity)
    } else {
        extra = if stage > 10 { 9 } else { stage - 1 }
        Fixed.to_raw(gravity) - (extra.to_i64_wrap() * 16384).to_i32_wrap()
    }

main_engine : Fixed.Fixed
main_engine = Fixed.from_raw(753664)

fuel_burn : I32
fuel_burn = 6554

init_stage_mode : U64, U64, U64, Bool -> Model
init_stage_mode = |seed, stage, score, endless_mode| {
    st = if stage < 1 { 1 } else if !endless_mode and stage > max_stages { max_stages } else if stage > 999 { 999 } else { stage }
    slot = ((st - 1) % 3) + 1
    start_x : I32
    start_x = if slot == 1 { 0 } else if slot == 2 { -262144 } else { 262144 }
    start_y : I32
    start_y = if slot == 1 { 7864320 } else if slot == 2 { 8519680 } else { 9175040 }
    fuel_start : I32
    fuel_start = if slot == 1 { 6553600 } else if slot == 2 { 5898240 } else { 5242880 }
    {
        difficulty: "normal",
        refused_caps: [],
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
        paused: Bool.False,
        endless_mode,
    }
}

init_stage : U64, U64, U64 -> Model
init_stage = |seed, stage, score| init_stage_mode(seed, stage, score, Bool.False)

init : U64 -> Model
init = |seed| init_stage(seed, 1, 0)

## Authored landing pads per stage (x in integer meters, y = 0 or elevated terrace).
## Returns pad multiplier (0 if not on a pad, 1 = wide pad, 2/3 = precision pad).
Pad : { x_min : I64, x_max : I64, alt_m : I64, mult : U64 }

stage_pads : U64 -> List(Pad)
stage_pads = |stage| {
    slot = if stage == 0 { 1 } else { ((stage - 1) % 3) + 1 }
    if slot == 1 {
        [
            { x_min: -3, x_max: 3, alt_m: 0, mult: 1 },
            { x_min: 7, x_max: 9, alt_m: 12, mult: 2 },
        ]
    } else if slot == 2 {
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
    if model.outcome != "flying" or model.paused {
        model
    } else {
        fuel_left = Fixed.to_raw(model.fuel)
        engine_on = model.thrusting and fuel_left > 0
        tv = if engine_on { thrust_vec_raw(model.angle) } else { { x: 0, y: 0 } }
        wind_mult : I32
        wind_mult = if model.endless_mode and model.stage > 1 { 2 } else { 1 }
        acceleration = {
            x: Fixed.from_raw(wind_raw(model.seed, model.tick) * wind_mult + tv.x),
            y: Fixed.from_raw(stage_gravity_raw(model.stage, model.endless_mode) + tv.y),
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
                            next_outcome = if model.stage >= max_stages and !model.endless_mode { "won" } else { "landed" }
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

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            next = { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
            { ..next, difficulty: m0.difficulty, refused_caps: m0.refused_caps }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => {
                next = { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
                { ..next, difficulty: m.difficulty, refused_caps: m.refused_caps }
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    event = Str.trim(raw)
    if event == "reset" {
        { ..init(model.seed), difficulty: model.difficulty, refused_caps: model.refused_caps }
    } else if Cohort.is_endless_cmd(event) {
        if model.outcome == "landed" or model.outcome == "won" {
            { ..init_stage_mode(model.seed, model.stage + 1, model.score, Bool.True), difficulty: model.difficulty, refused_caps: model.refused_caps }
        } else {
            { ..model, endless_mode: Bool.True }
        }
    } else if event == "p" or event == "P" or event == "pause" or event == "Pause" or event == "PAUSE" {
        if model.outcome == "flying" { { ..model, paused: !model.paused } } else { model }
    } else if event == "resume" or event == "Resume" or event == "RESUME" {
        if model.outcome == "flying" { { ..model, paused: Bool.False } } else { model }
    } else if model.outcome == "landed" and (event == "next" or event == "x" or event == "warp") {
        { ..init_stage_mode(model.seed, model.stage + 1, model.score, model.endless_mode), difficulty: model.difficulty, refused_caps: model.refused_caps }
    } else if model.outcome != "flying" or model.paused {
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
    pause_tag = if model.paused { "  [PAUSED]" } else { "" }
    stage_hdr = if model.endless_mode { "Wave ${model.stage.to_str()} [ENDLESS]" } else { "Stage ${model.stage.to_str()}/${max_stages.to_str()}" }
    status_line = if model.paused { "PAUSED — press [p] or resume to continue" } else { outcome_text(model) }
    "LUNAR LANDER  ${stage_hdr}  SCORE ${model.score.to_str()}${pause_tag}\nAltitude ${agl.to_str()} m above ground   Vertical speed ${vy.to_str()} m/s${alarm}\nDrift ${x.to_str()} m   Lateral speed ${vx.to_str()} m/s   Tilt ${model.angle.to_str()}\nFuel ${Fixed.to_int(model.fuel).to_str()}   Main engine ${thrust}\n[${strip}]\n${status_line}\nButtons: [< Tilt] [^ Thrust] [v Coast] [> Tilt] [Level] [Pause] [Next] [Reset] — each press flies. Keys w/a/s/d/o/p + arrows; text: tick, step N. (~ opens terminal)"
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
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.stage)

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
## stops the moment the run ends or pauses.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| if model.outcome == "flying" and !model.paused {
    ms : U64
    ms = if model.difficulty == "easy" { 120 } else if model.difficulty == "hard" { 80 } else if model.difficulty == "insane" { 65 } else { 100 }
    "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
} else { "{}" }

# --- FNV-1a checksum-verified snapshot (LL2|...|<fnv16>) ---

sign_ll2 : Str -> Str
sign_ll2 = |body| {
    bs = Str.to_utf8(body)
    chk = SimSnapshot.hex_u64(SimSnapshot.fnv1a64(bs))
    "${RocText.text_of(bs)}|${chk}"
}

base_snapshot : Model -> Str
base_snapshot = |model| {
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

snapshot : Model -> Str
snapshot = |model| {
    s0 = base_snapshot(model)
    s1 = if model.difficulty != "normal" { "${s0}|diff:${model.difficulty}" } else { s0 }
    s2 = if model.endless_mode { "${s1}|endless" } else { s1 }
    if model.paused { "${s2}|paused" } else { s2 }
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
    was_paused = Str.ends_with(text, "|paused")
    no_pause = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    was_endless = Str.ends_with(no_pause, "|endless")
    no_endless = if was_endless { Str.drop_suffix(no_pause, "|endless") } else { no_pause }
    diff_split = Str.split_on(no_endless, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    core = List.get(diff_split, 0) ?? no_endless
    bytes = Str.to_utf8(core)
    n = List.len(bytes)
    if !diff_ok or n > 240 or n < 24 {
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
                    out_str = RocText.text_of(out_b)
                    candidate = {
                        difficulty: difficulty,
                        refused_caps: [],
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
                        outcome: out_str,
                        paused: was_paused and out_str == "flying",
                        endless_mode: was_endless,
                    }
                    if valid(candidate) and base_snapshot(candidate) == RocText.text_of(bytes) { candidate } else { init(0) }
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
    stage_cap = if model.endless_mode { 999 } else { max_stages }
    pre_bounds = model.stage >= 1 and model.stage <= stage_cap and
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

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    m0 = init(1)
    paused = update(m0, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":100,\"now\":100}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":100,\"now\":200}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.tick == paused.tick
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.tick > resumed.tick
}

# Genuine in-loop endless escalation: landing on stage 3+ stays playable and advances to wave 4 preserving score with stronger gravity.
expect {
    em = update(init(7), 1, "endless")
    s3_landed = { ..init_stage_mode(7, 3, 950, Bool.True), outcome: "landed", pad_mult: 2 }
    wave4 = update(s3_landed, 1, "next")
    restored_w4 = restore(snapshot(wave4))
    em.endless_mode
    and wave4.endless_mode
    and wave4.stage == 4
    and wave4.score == 950
    and wave4.outcome == "flying"
    and stage_gravity_raw(4, Bool.True) < stage_gravity_raw(1, Bool.True)
    and restored_w4.endless_mode
    and restored_w4.stage == 4
    and restored_w4.score == 950
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:100 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = init(1)
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Regression (P4-I2): difficulty persists across snapshot/restore and scales tick cadence.
expect {
    m_hard = update(init(7), 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_hard.difficulty == "hard"
        and !Str.contains(snapshot(init(7)), "|diff:")
        and Str.contains(wants(m_hard), "time.tick:80")
}

# Regression (P4-I3): reset, next, and post-landing endless preserve difficulty and refused_caps.
expect {
    m0 = update(update(init(7), 1, "difficulty hard"), 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_reset = update(m0, 1, "reset")
    landed = { ..m0, outcome: "landed", score: 500 }
    m_next = update(landed, 1, "next")
    m_endless = update(landed, 1, "endless")
    m_reset.difficulty == "hard"
        and OptionalCap.is_refused(m_reset.refused_caps, "time.tick")
        and m_next.difficulty == "hard"
        and OptionalCap.is_refused(m_next.refused_caps, "time.tick")
        and m_endless.difficulty == "hard"
        and OptionalCap.is_refused(m_endless.refused_caps, "time.tick")
        and m_endless.endless_mode
}

