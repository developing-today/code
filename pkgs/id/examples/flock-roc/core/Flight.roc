## Portable steering. No renderer, wall clock or entity-store dependency.
## Compute once per logical tick, regardless of the number of birds.
Rules : { cohesion : U64, alignment : U64, separation : U64, wind_x : I64, wind_y : I64 }

Session : { tick : U64, mode : Str }

Flight := {}.{
    State : Session

    start : U64 -> Session
    start = |_seed| { tick: 0, mode: "migrate" }

    advance : Session, Str -> Session
    advance = |s, command| {
        next_mode = match command {
            "migrate" => "migrate"
            "scatter" => "scatter"
            "regroup" => "regroup"
            "glide" => "glide"
            _ => s.mode
        }
        { tick: if s.tick == 4294967295 { 0 } else { s.tick + 1 }, mode: next_mode }
    }

    render : Session -> Str
    render = |s| format_row(s.tick, s.mode)

    snapshot : Session -> Str
    snapshot = |s| "flight1:${U64.to_str(s.tick)}:${s.mode}"

    restore : Str -> Session
    restore = |text| {
        parts = Str.split_on(text, ":")
        stamp = List.get(parts, 0) ?? ""
        ticks = List.get(parts, 1) ?? ""
        preset = List.get(parts, 2) ?? ""
        if List.len(parts) == 3 and stamp == "flight1" and valid_preset(preset) {
            match U64.from_str(ticks) {
                Ok(t) => if t <= 4294967295 { { tick: t, mode: preset } } else { start(0) }
                Err(_) => start(0)
            }
        } else {
            start(0)
        }
    }

    as_json : Session -> Str
    as_json = |s| "{\"tick\":${U64.to_str(s.tick)},\"mode\":\"${s.mode}\"}"

    Controls : Rules

    policy : U64, Str -> Rules
    policy = steer

    line : U64, Str -> Str
    line = format_row
}

valid_preset : Str -> Bool
valid_preset = |mode| mode == "migrate" or mode == "scatter" or mode == "regroup" or mode == "glide"

## A triangle with a peak of 16 and no floating-point rounding.
pulse : U64, U64 -> U64
pulse = |phase, half_period| {
    distance = if phase <= half_period { phase } else { 2 * half_period - phase }
    distance * 16 / half_period
}

steer : U64, Str -> Rules
steer = |tick, mode| {
    phase = tick % 256
    gathering = pulse(phase % 128, 64)
    heading = pulse((phase + 32) % 128, 64)
    east = pulse(phase, 128).to_i64_wrap() - 8.I64
    north = pulse((phase + 64) % 256, 128).to_i64_wrap() - 8.I64
    match mode {
        "scatter" => { cohesion: 0, alignment: 0, separation: 16, wind_x: east, wind_y: north }
        "regroup" => { cohesion: 16, alignment: 12, separation: 4, wind_x: 0, wind_y: 0 }
        "glide" => { cohesion: 0, alignment: 0, separation: 0, wind_x: 0, wind_y: 0 }
        _ => { cohesion: gathering, alignment: heading, separation: 16 - gathering, wind_x: east, wind_y: north }
    }
}

format_row : U64, Str -> Str
format_row = |tick, mode| {
    r = steer(tick, mode)
    "FLOCK1 ${U64.to_str(tick)} ${U64.to_str(r.cohesion)} ${U64.to_str(r.alignment)} ${U64.to_str(r.separation)} ${I64.to_str(r.wind_x)} ${I64.to_str(r.wind_y)}"
}

expect format_row(0, "migrate") == "FLOCK1 0 0 8 16 -8 0"
expect format_row(64, "migrate") == "FLOCK1 64 16 8 0 0 8"
expect format_row(255, "migrate") == "FLOCK1 255 0 7 16 -8 -1"
expect steer(0, "migrate") == steer(256, "migrate")
expect format_row(1, "glide") == "FLOCK1 1 0 0 0 0 0"
expect format_row(128, "scatter") == "FLOCK1 128 0 0 16 8 0"
expect format_row(64, "regroup") == "FLOCK1 64 16 12 4 0 0"
