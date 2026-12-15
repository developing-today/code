import kit.Commands
import kit.Panel

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 4000) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 4000 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Work out a race pace with pace followed by a finish time and distance in kilometres. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

Model : { secs : U64, km : U64, message : Str, ok : Bool }

title = "Race Pace & Split Calculator"
app_id = "race-pace-splits"
help = "Enter pace 50:00 10 for the per-kilometre splits of a 50:00 10 km race, or predict 50:00 10 20 for an even-pace 20 km prediction from a 10 km time."

init : U64 -> Model
init = |_seed| { secs: 0, km: 0, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["pace", "50:00", "10"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) == "pace" and List.len(words) == 3 {
        match parse_time(arg(words, 1)) {
            Ok(secs) =>
                match parse_km(arg(words, 2)) {
                    Ok(km) => { secs: secs, km: km, ok: Bool.True, message: "Splits below." }
                    Err(_) => { ..model, ok: Bool.False, message: "Enter a whole distance in kilometres from 1 to 200 after the finish time." }
                }

            Err(_) => { ..model, ok: Bool.False, message: "Enter a finish time as minutes:seconds (50:00) or hours:minutes:seconds (1:30:00)." }
        }
    } else if arg(words, 0) == "predict" and List.len(words) == 4 {
        match parse_time(arg(words, 1)) {
            Ok(secs) =>
                match parse_km(arg(words, 2)) {
                    Ok(from_km) =>
                        match parse_km(arg(words, 3)) {
                            Ok(to_km) => { secs: secs * to_km / from_km, km: to_km, ok: Bool.True, message: "Even-pace prediction below." }
                            Err(_) => { ..model, ok: Bool.False, message: "Enter a whole target distance in kilometres from 1 to 200." }
                        }

                    Err(_) => { ..model, ok: Bool.False, message: "Enter a whole source distance in kilometres from 1 to 200." }
                }

            Err(_) => { ..model, ok: Bool.False, message: "Enter a finish time as minutes:seconds (50:00) or hours:minutes:seconds (1:30:00)." }
        }
    } else {
        { ..model, ok: Bool.False, message: "Try pace followed by a finish time and kilometres, or predict followed by a time and two distances." }
    }
}

## Parse a whole number from ASCII digits only (no sign, no decimals);
## an empty or non-digit string is an error, never a silent zero.
parse_km : Str -> Result(U64, [Invalid])
parse_km = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64_wrap())
        if value >= 1 and value <= 200 { Ok(value) } else { Err(Invalid) }
    }
}

## Parse one time field: ASCII digits only, zero allowed.
parse_field : Str -> Result(U64, [Invalid])
parse_field = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64_wrap())
        if value <= 9999 { Ok(value) } else { Err(Invalid) }
    }
}

## Parse "mm:ss" or "h:mm:ss" into total seconds; every field must be
## ASCII digits, minutes and seconds fields must be under 60 when a
## larger field precedes them, and the total must be positive.
parse_time : Str -> Result(U64, [Invalid])
parse_time = |text| {
    parts = Str.split_on(text, ":")
    if List.len(parts) == 2 or List.len(parts) == 3 {
        fields = List.map(parts, |part| parse_field(part))
        if List.any(fields, |field| match field { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            Err(Invalid)
        } else {
            values = List.map(fields, |field| match field { Ok(v) => v, Err(_) => 0 })
            total = List.fold(values, 0, |acc, v| acc * 60 + v)
            tail_ok = List.all(List.drop_first(values, 1), |v| v < 60)
            if total > 0 and tail_ok and total <= 359999 { Ok(total) } else { Err(Invalid) }
        }
    } else {
        Err(Invalid)
    }
}

## Format total seconds as "m:ss" under an hour, else "h:mm:ss".
fmt : U64 -> Str
fmt = |secs| {
    h = secs / 3600
    m = (secs % 3600) / 60
    s = secs % 60
    if h > 0 {
        "${h.to_str()}:${pad2(m)}:${pad2(s)}"
    } else {
        "${m.to_str()}:${pad2(s)}"
    }
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

## Even splits: each kilometre takes secs/km seconds, with the first
## (secs % km) splits one second longer, so the cumulative split times
## sum exactly to the finish time.
lines : Model -> List(Str)
lines = |model| {
    if model.km == 0 {
        []
    } else {
        base = model.secs / model.km
        rem = model.secs % model.km
        pace_line = if rem == 0 {
            "Target pace: ${fmt(base)} per km"
        } else {
            "Target pace: ${fmt(base)}-${fmt(base + 1)} per km"
        }
        header = [
            "Finish: ${fmt(model.secs)} for ${model.km.to_str()} km",
            pace_line,
        ]
        splits = split_lines(model.km, base, rem, 1, 0, [])
        List.concat(List.concat(header, splits), ["Total: ${fmt(model.secs)}"])
    }
}

split_lines : U64, U64, U64, U64, U64, List(Str) -> List(Str)
split_lines = |km, base, rem, k, cum, acc| {
    if k > km {
        acc
    } else {
        step = if k <= rem { base + 1 } else { base }
        next_cum = cum + step
        split_lines(km, base, rem, k + 1, next_cum, List.append(acc, "Km ${k.to_str()}: ${fmt(next_cum)}"))
    }
}

snapshot : Model -> Str
snapshot = |model| if model.km == 0 { "" } else { "pace ${fmt(model.secs)} ${model.km.to_str()}" }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "pace ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the filed worked example (a 50:00 10K needs 5:00/km even
## splits, all ten kilometre splits listed, summing to 50:00), an
## even-pace prediction (50:00 for 10 km predicts 1:40:00 for 20 km at
## the same 5:00/km), remainder distribution (10 seconds over 3 km is
## 4, 3, 3), typed errors, and the snapshot round-trip.
expect lines(example(init(0))) == ["Finish: 50:00 for 10 km", "Target pace: 5:00 per km", "Km 1: 5:00", "Km 2: 10:00", "Km 3: 15:00", "Km 4: 20:00", "Km 5: 25:00", "Km 6: 30:00", "Km 7: 35:00", "Km 8: 40:00", "Km 9: 45:00", "Km 10: 50:00", "Total: 50:00"]
expect lines(update(init(0), 1, "predict 50:00 10 20")) == ["Finish: 1:40:00 for 20 km", "Target pace: 5:00 per km", "Km 1: 5:00", "Km 2: 10:00", "Km 3: 15:00", "Km 4: 20:00", "Km 5: 25:00", "Km 6: 30:00", "Km 7: 35:00", "Km 8: 40:00", "Km 9: 45:00", "Km 10: 50:00", "Km 11: 55:00", "Km 12: 1:00:00", "Km 13: 1:05:00", "Km 14: 1:10:00", "Km 15: 1:15:00", "Km 16: 1:20:00", "Km 17: 1:25:00", "Km 18: 1:30:00", "Km 19: 1:35:00", "Km 20: 1:40:00", "Total: 1:40:00"]
expect lines(update(init(0), 1, "pace 0:10 3")) == ["Finish: 0:10 for 3 km", "Target pace: 0:03-0:04 per km", "Km 1: 0:04", "Km 2: 0:07", "Km 3: 0:10", "Total: 0:10"]
expect !update(init(0), 1, "pace").ok
expect !update(init(0), 1, "pace ten 10").ok
expect !update(init(0), 1, "pace 50:00 0").ok
expect !update(init(0), 1, "pace 50:99 10").ok
expect !update(init(0), 1, "stroll 50:00 10").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Km 10: 50:00")
expect Str.contains(view(example(init(0))), "Race Pace & Split Calculator")
