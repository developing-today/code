import sim.Fixed
import sim.Kinematics

# First slice: a pure, fixed-tick vertical descent model. Wind is derived from
# seed and tick, and all motion uses the checked Q16.16 simulation package.
Model : {
    seed : U64,
    tick : U64,
    body : Kinematics.Body,
    fuel : Fixed.Fixed,
    thrusting : Bool,
    outcome : Str,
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

## Q16.16 constants: one 60 Hz tick, terrestrial gravity, main engine,
## and a small deterministic horizontal gust range.
step_time : Fixed.Fixed
step_time = Fixed.from_raw(1092)

gravity : Fixed.Fixed
gravity = Fixed.from_raw(-642253)

main_engine : Fixed.Fixed
main_engine = Fixed.from_raw(753664)

fuel_burn : I32
fuel_burn = 6554

init : U64 -> Model
init = |seed| {
    seed: seed,
    tick: 0,
    body: {
        position: { x: Fixed.from_raw(0), y: Fixed.from_raw(7864320) },
        velocity: { x: Fixed.from_raw(0), y: Fixed.from_raw(0) },
    },
    fuel: Fixed.from_raw(6553600),
    thrusting: Bool.False,
    outcome: "flying",
}

wind_raw : U64, U64 -> I32
wind_raw = |seed, tick| {
    gust = ((seed % 5) + (tick % 5)) % 5
    if gust == 0 { -16384 }
    else if gust == 1 { -8192 }
    else if gust == 2 { 0 }
    else if gust == 3 { 8192 }
    else { 16384 }
}

advance : Model -> Model
advance = |model|
    if model.outcome != "flying" {
        model
    } else {
        fuel_left = Fixed.to_raw(model.fuel)
        engine_on = model.thrusting and fuel_left > 0
        engine = if engine_on { main_engine } else { Fixed.from_raw(0) }
        acceleration = {
            x: Fixed.from_raw(wind_raw(model.seed, model.tick)),
            y: Fixed.from_raw(Fixed.to_raw(gravity) + Fixed.to_raw(engine)),
        }
        match Kinematics.step(model.body, acceleration, step_time) {
            Err(_) => model
            Ok(body) => {
                fuel = if engine_on {
                    Fixed.from_raw(if fuel_left > fuel_burn { fuel_left - fuel_burn } else { 0 })
                } else {
                    model.fuel
                }
                next = { ..model, body: body, fuel: fuel, tick: model.tick + 1 }
                if Fixed.to_raw(body.position.y) > 0 {
                    next
                } else {
                    impact = { ..body, position: { ..body.position, y: Fixed.from_raw(0) } }
                    x = Fixed.to_raw(impact.position.x)
                    vx = Fixed.to_raw(impact.velocity.x)
                    vy = Fixed.to_raw(impact.velocity.y)
                    soft = x >= -131072 and x <= 131072 and
                        vx >= -131072 and vx <= 131072 and
                        vy >= -131072 and vy <= 0
                    { ..next, body: impact, outcome: if soft { "landed" } else { "crashed" } }
                }
            }
        }
    }

update : Model, U64, Str -> Model
update = |model, _pid, event|
    if event == "reset" {
        init(model.seed)
    } else if model.outcome != "flying" {
        model
    } else if event == "thrust" {
        { ..model, thrusting: Bool.True }
    } else if event == "coast" {
        { ..model, thrusting: Bool.False }
    } else if event == "tick" {
        advance(model)
    } else {
        model
    }

outcome_text : Model -> Str
outcome_text = |model|
    if model.outcome == "landed" { "Soft landing" }
    else if model.outcome == "crashed" { "Hard landing" }
    else { "Flying" }

view : Model -> Str
view = |model| {
    y = Fixed.to_int(model.body.position.y)
    vy = Fixed.to_int(model.body.velocity.y)
    x = Fixed.to_int(model.body.position.x)
    vx = Fixed.to_int(model.body.velocity.x)
    thrust = if model.thrusting { "ON" } else { "OFF" }
    "LUNAR LANDER\nAltitude ${y} m   Vertical speed ${vy} m/s\nDrift ${x} m   Lateral speed ${vx} m/s\nFuel ${Fixed.to_int(model.fuel)}   Main engine ${thrust}\n${outcome_text(model)}\nHold thrust and send fixed ticks to descend softly."
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    "{\"seed\":${model.seed.to_str()},\"ticks\":${model.tick.to_str()},\"outcome\":\"${model.outcome}\",\"fuel_raw\":${Fixed.to_raw(model.fuel).to_str()}}"
}

wants : Model -> Str
wants = |model|
    if model.outcome == "flying" { "{\"v\":1,\"subscribe\":[\"time.tick:16\"],\"requests\":[]}" }
    else { "{}" }

snapshot : Model -> Str
snapshot = |model| {
    Str.join_with([
        "LL1",
        model.seed.to_str(),
        model.tick.to_str(),
        Fixed.to_raw(model.body.position.x).to_str(),
        Fixed.to_raw(model.body.position.y).to_str(),
        Fixed.to_raw(model.body.velocity.x).to_str(),
        Fixed.to_raw(model.body.velocity.y).to_str(),
        Fixed.to_raw(model.fuel).to_str(),
        if model.thrusting { "1" } else { "0" },
        model.outcome,
    ], "|")
}

part : List(Str), U64 -> Str
part = |parts, index| match List.get(parts, index) {
    Ok(value) => value
    Err(_) => ""
}

u64_part : List(Str), U64 -> U64
u64_part = |parts, index| match U64.from_str(part(parts, index)) {
    Ok(value) => value
    Err(_) => 18446744073709551615
}

fixed_part : List(Str), U64 -> Fixed.Fixed
fixed_part = |parts, index| match I64.from_str(part(parts, index)) {
    Ok(value) => match I64.to_i32_try(value) {
        Ok(raw) => Fixed.from_raw(raw)
        Err(_) => Fixed.from_raw(0)
    }
    Err(_) => Fixed.from_raw(0)
}

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 160 {
        init(0)
    } else {
        parts = Str.split_on(text, "|")
        if List.len(parts) != 10 or part(parts, 0) != "LL1" {
            init(0)
        } else {
            candidate = {
                seed: u64_part(parts, 1),
                tick: u64_part(parts, 2),
                body: {
                    position: { x: fixed_part(parts, 3), y: fixed_part(parts, 4) },
                    velocity: { x: fixed_part(parts, 5), y: fixed_part(parts, 6) },
                },
                fuel: fixed_part(parts, 7),
                thrusting: part(parts, 8) == "1",
                outcome: part(parts, 9),
            }
            if valid(candidate) and snapshot(candidate) == text { candidate } else { init(0) }
        }
    }

valid : Model -> Bool
valid = |model| {
    x = Fixed.to_raw(model.body.position.x)
    y = Fixed.to_raw(model.body.position.y)
    vx = Fixed.to_raw(model.body.velocity.x)
    vy = Fixed.to_raw(model.body.velocity.y)
    fuel = Fixed.to_raw(model.fuel)
    flight_bounds = x >= -65536000 and x <= 65536000 and
        y >= 0 and y <= 65536000 and vx >= -6553600 and vx <= 6553600 and
        vy >= -6553600 and vy <= 6553600 and fuel >= 0 and fuel <= 6553600 and
        model.tick <= 1000000
    if !flight_bounds { Bool.False }
    else if model.outcome == "flying" { y > 0 }
    else if model.outcome == "landed" or model.outcome == "crashed" { y == 0 }
    else { Bool.False }
}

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
expect restore(snapshot(middle)) == middle and snapshot(continued) == snapshot(restored)

## Oracle: the fixed-point engine adds upward velocity while fuel is
## available, and the model remains within its declared bounds over seeds.
coasting = advance(init(1))
powered = advance(update(init(1), 1, "thrust"))
expect Fixed.to_raw(powered.body.velocity.y) > Fixed.to_raw(coasting.body.velocity.y)
expect List.all([0, 1, 2, 17, 99], |seed|
    runs = List.map_with_index(List.repeat(Bool.False, 41), |_, n|
        model = play(seed, List.append(["thrust"], List.repeat("tick", n)))
        valid(model) and restore(snapshot(model)) == model and Fixed.to_raw(model.fuel) >= 0
    )
    List.all(runs, |ok| ok)
)

## Seed-derived gusts affect lateral motion without reading host time or entropy.
expect Fixed.to_raw(advance(init(1)).body.velocity.x) != Fixed.to_raw(advance(init(2)).body.velocity.x)
