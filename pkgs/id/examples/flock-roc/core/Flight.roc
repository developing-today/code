## Portable steering. No renderer, wall clock or entity-store dependency.
## Compute once per logical tick, regardless of the number of birds.
## Mounted by the 14-export wasm32 `web_*` shell (`../../roc-web-wasm/ABI.md`)
## and the 3-callback native stdio shell (`../../roc-stdio/platform.roc`);
## distinct from the 16-export Plaza `plaza_*` ABI (`../../roc-world/ABI.md`).
Rules : { cohesion : U64, alignment : U64, separation : U64, wind_x : I64, wind_y : I64 }

Session : { tick : U64, mode : Str, feedback : Str }

Flight := {}.{
    State : Session

    start : U64 -> Session
    start = |_seed| { tick: 0, mode: "migrate", feedback: "" }

    advance : Session, Str -> Session
    advance = |s, command| {
        next_mode = match command {
            "migrate" => "migrate"
            "scatter" => "scatter"
            "regroup" => "regroup"
            "glide" => "glide"
            _ => s.mode
        }
        if Str.starts_with(command, "observe:") or command == "observe" {
            match observe(command) {
                Ok(sample) => if sample.tick == s.tick {
                    { tick: next_tick(s.tick), mode: s.mode, feedback: command }
                } else {
                    s
                }
                Err(_) => s
            }
        } else {
            { tick: next_tick(s.tick), mode: next_mode, feedback: "" }
        }
    }

    render : Session -> Str
    render = |s| {
        base = steer(s.tick, s.mode)
        if s.feedback == "" {
            row(s.tick, base)
        } else {
            match observe(s.feedback) {
                Ok(sample) => row(s.tick, adapt(base, sample))
                Err(_) => row(s.tick, base)
            }
        }
    }

    snapshot : Session -> Str
    snapshot = |s| {
        if s.feedback == "" {
            "flight1:${U64.to_str(s.tick)}:${s.mode}"
        } else {
            "flight2|${s.mode}|${s.feedback}"
        }
    }

    restore : Str -> Session
    restore = |text| {
        parts = Str.split_on(text, ":")
        stamp = List.get(parts, 0) ?? ""
        ticks = List.get(parts, 1) ?? ""
        preset = List.get(parts, 2) ?? ""
        if Str.starts_with(text, "flight2|") {
            fields = Str.split_on(text, "|")
            mode = List.get(fields, 1) ?? ""
            feedback = List.get(fields, 2) ?? ""
            if List.len(fields) == 3 and valid_preset(mode) {
                match observe(feedback) {
                    Ok(sample) => { tick: next_tick(sample.tick), mode, feedback }
                    Err(_) => start(0)
                }
            } else {
                start(0)
            }
        } else if List.len(parts) == 3 and stamp == "flight1" and valid_preset(preset) {
            match U64.from_str(ticks) {
                Ok(t) => if t <= 4294967295 { { tick: t, mode: preset, feedback: "" } } else { start(0) }
                Err(_) => start(0)
            }
        } else {
            start(0)
        }
    }

    as_json : Session -> Str
    as_json = |s| "{\"tick\":${U64.to_str(s.tick)},\"mode\":\"${s.mode}\",\"feedback\":1}"

    Controls : Rules

    policy : U64, Str -> Rules
    policy = steer

    line : U64, Str -> Str
    line = format_row
}

## An observation stamped t only affects the row at t + 1.
## The host checks epoch before dispatch. Cap sums before multiplying.
Observation : { tick : U64, n : U64, pairs : U64, vx : I64, vy : I64 }

observe : Str -> [Ok(Observation), Err([Invalid])]
observe = |text| {
    parts = Str.split_on(text, ":")
    head = List.get(parts, 0) ?? ""
    tick = U64.from_str(List.get(parts, 1) ?? "") ?? 4294967296
    n = U64.from_str(List.get(parts, 2) ?? "") ?? 1000001
    occupied = U64.from_str(List.get(parts, 3) ?? "") ?? 1000001
    peak = U64.from_str(List.get(parts, 4) ?? "") ?? 1000001
    pairs = U64.from_str(List.get(parts, 5) ?? "") ?? 500000000000
    vx = I64.from_str(List.get(parts, 6) ?? "") ?? 40000001
    vy = I64.from_str(List.get(parts, 7) ?? "") ?? 40000001
    if head != "observe" or List.len(parts) != 8 or tick > 4294967295 or n > 1000000 or occupied > n or peak > n {
        Err(Invalid)
    } else {
        bound = n.to_i64_wrap() * 40
        valid = if peak == 0 or occupied == 0 {
            n == 0 and pairs == 0
        } else {
            occupied + peak <= n + 1 and occupied * peak >= n and pairs >= peak * (peak - 1) / 2 and pairs <= n * (peak - 1) / 2
        }
        if valid and vx >= 0 - bound and vx <= bound and vy >= 0 - bound and vy <= bound {
            Ok({ tick, n, pairs, vx, vy })
        } else {
            Err(Invalid)
        }
    }
}

adjust : I64, I64, I64 -> I64
adjust = |wind, sum, n| {
    if sum >= n and wind > -8 {
        wind - 1
    } else if sum <= 0 - n and wind < 8 {
        wind + 1
    } else {
        wind
    }
}

adapt : Rules, Observation -> Rules
adapt = |base, sample| {
    if sample.n == 0 {
        base
    } else {
        n = sample.n.to_i64_wrap()
        boost = if sample.pairs * 2 >= sample.n { 2.U64 } else { 0.U64 }
        separation = base.separation + boost
        {
            ..base,
            separation: if separation > 16 { 16 } else { separation },
            wind_x: adjust(base.wind_x, sample.vx, n),
            wind_y: adjust(base.wind_y, sample.vy, n),
        }
    }
}

next_tick : U64 -> U64
next_tick = |tick| if tick == 4294967295 { 0 } else { tick + 1 }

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
format_row = |tick, mode| row(tick, steer(tick, mode))

row : U64, Rules -> Str
row = |tick, r| {
    "FLOCK1 ${U64.to_str(tick)} ${U64.to_str(r.cohesion)} ${U64.to_str(r.alignment)} ${U64.to_str(r.separation)} ${I64.to_str(r.wind_x)} ${I64.to_str(r.wind_y)}"
}

expect format_row(0, "migrate") == "FLOCK1 0 0 8 16 -8 0"
expect format_row(64, "migrate") == "FLOCK1 64 16 8 0 0 8"
expect format_row(255, "migrate") == "FLOCK1 255 0 7 16 -8 -1"
expect steer(0, "migrate") == steer(256, "migrate")
expect format_row(1, "glide") == "FLOCK1 1 0 0 0 0 0"
expect format_row(128, "scatter") == "FLOCK1 128 0 0 16 8 0"
expect format_row(64, "regroup") == "FLOCK1 64 16 12 4 0 0"

expect Flight.render(Flight.advance(Flight.restore("flight1:31:migrate"), "observe:31:6:4:3:3:8:-12")) == "FLOCK1 32 8 16 10 -5 5"
expect Flight.advance(Flight.start(0), "observe:1:0:0:0:0:0:0") == Flight.start(0)
expect Flight.render(Flight.advance(Flight.start(0), "observe:0:0:0:0:0:0:0")) == format_row(1, "migrate")
