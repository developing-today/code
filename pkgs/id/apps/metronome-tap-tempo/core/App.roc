import kit.Commands
import kit.Panel
import shared.Portions
import lib.RocList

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

## A steady-beat metronome. `bpm` is beats per minute in hundredths, so
## 12000 is 120 BPM; a beat is one unit of the time signature. `accents`
## lists accented beats of the bar, 1-based and ascending. `taps` holds the
## current tap run's times in milliseconds, at most `max_taps`. `show` is how
## many beats from the start the panel lists, 0 for none.
Model : {
    bpm : U64,
    beats : U64,
    unit : U64,
    accents : List(U64),
    taps : List(U64),
    show : U64,
    message : Str,
    ok : Bool,
}

title = "Metronome & Tap Tempo"
app_id = "metronome-tap-tempo"
help = "Try tap 0, tap 500, or taps 0 500 1000 1500; bpm 90; sig 3/4; accent 1 3; beats 6."

min_bpm : U64
min_bpm = 2000

max_bpm : U64
max_bpm = 30000

## The fastest and slowest tap intervals the tempo range allows.
min_gap : U64
min_gap = 200

max_gap : U64
max_gap = 3000

## Nine taps give eight intervals to average.
max_taps : U64
max_taps = 9

max_beats : U64
max_beats = 16

max_show : U64
max_show = 64

## Taps are milliseconds since any start, below about 31 years.
max_tap_time : U64
max_tap_time = 999999999999

## One minute in hundredths of a millisecond, times the BPM scale of 100.
minute_scaled : U64
minute_scaled = 600000000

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
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "BPM counts beats of the time signature's unit. ${help}", { reset: init, example, apply })

init : U64 -> Model
init = |_seed| { bpm: 12000, beats: 4, unit: 4, accents: [1], taps: [], show: 0, message: help, ok: Bool.True }

## The worked example: four taps half a second apart, then four beats.
example : Model -> Model
example = |_model| apply(apply(init(0), ["taps", "0", "500", "1000", "1500"]), ["beats", "4"])

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message: message }

## Accepted commands leave a message that depends only on the state, so a
## restored snapshot reads exactly like the session that made it.
settle : Model -> Model
settle = |model| {
    message = if List.len(model.taps) >= 2 {
        "Tapped tempo: ${bpm_text(model.bpm)} BPM."
    } else if List.len(model.taps) == 1 {
        "Tap again to measure the tempo."
    } else {
        help
    }
    { ..model, ok: Bool.True, message: message }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    count = List.len(words)
    if command == "bpm" and count == 2 {
        value = Portions.amount(arg(words, 1), 2)
        if value == Portions.invalid or value < min_bpm or value > max_bpm {
            refuse(model, "Enter a tempo from 20 to 300 BPM, with at most two decimals.")
        } else {
            settle({ ..model, bpm: value, taps: [] })
        }
    } else if command == "sig" and count == 2 {
        match parse_sig(arg(words, 1)) {
            Ok(sig) => settle({ ..model, beats: sig.beats, unit: sig.unit, accents: [1] })
            Err(_) => refuse(model, "Write a time signature like 4/4, 3/4 or 6/8: 1 to 16 beats of a 1, 2, 4, 8, 16 or 32 note.")
        }
    } else if command == "accent" and count >= 2 {
        accent(model, List.drop_first(words, 1))
    } else if command == "tap" and count == 2 and arg(words, 1) == "clear" {
        settle({ ..model, taps: [] })
    } else if command == "tap" and count == 2 {
        taps(model, [arg(words, 1)])
    } else if command == "taps" and count >= 2 and count <= 10 {
        taps(model, List.drop_first(words, 1))
    } else if command == "beats" and count == 2 {
        shown = whole(arg(words, 1), 2) ?? (max_show + 1)
        if shown <= max_show {
            settle({ ..model, show: shown })
        } else {
            refuse(model, "List from 0 to 64 beats.")
        }
    } else {
        refuse(model, help)
    }
}

## Whole numbers of at most `width` digits, with no sign or leading zero.
whole : Str, U64 -> Try(U64, [Bad])
whole = |text, width| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    first = List.first(bytes) ?? 0
    if size == 0 or size > width or (size > 1 and first == 48) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Bad)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + b.to_u64() - 48))
    }
}

parse_sig : Str -> Try({ beats : U64, unit : U64 }, [Bad])
parse_sig = |text| {
    parts = Str.split_on(text, "/")
    if List.len(parts) != 2 {
        Err(Bad)
    } else {
        b = whole(List.first(parts) ?? "", 2) ?? 0
        u = whole(List.get(parts, 1) ?? "", 2) ?? 0
        if b >= 1 and b <= max_beats and List.any([1, 2, 4, 8, 16, 32], |x| x == u) {
            Ok({ beats: b, unit: u })
        } else {
            Err(Bad)
        }
    }
}

accent : Model, List(Str) -> Model
accent = |model, args| {
    if args == ["none"] {
        settle({ ..model, accents: [] })
    } else {
        parsed = List.map(args, |a| whole(a, 2))
        good = List.all(parsed, |r| {
            match r {
                Ok(n) => n >= 1 and n <= model.beats
                Err(_) => Bool.False
            }
        })
        if !good {
            refuse(model, "Name accented beats from 1 to ${model.beats.to_str()}, or accent none.")
        } else {
            wanted = List.map(parsed, |r| r ?? 0)
            chosen = List.keep_if(RocList.range(1, model.beats + 1), |n| List.any(wanted, |w| w == n))
            settle({ ..model, accents: chosen })
        }
    }
}

## Taps must come in order. A gap shorter than 200 ms is faster than the
## tempo range and is refused; a gap longer than 3 s starts a new run.
## Every tap in one command is checked before any is kept.
taps : Model, List(Str) -> Model
taps = |model, args| {
    parsed = List.map(args, |a| whole(a, 12))
    if !List.all(parsed, |r| (r ?? max_tap_time + 1) <= max_tap_time) {
        refuse(model, "Enter tap times as whole milliseconds, like tap 1500.")
    } else {
        times = List.map(parsed, |r| r ?? 0)
        step = List.fold(times, Ok(model.taps), |acc, t| {
            match acc {
                Ok(run) => add_tap(run, t)
                Err(e) => Err(e)
            }
        })
        match step {
            Ok(run) => {
                tempo = if List.len(run) >= 2 { tap_bpm(run) } else { model.bpm }
                settle({ ..model, taps: run, bpm: tempo })
            }
            Err(Early) => refuse(model, "Each tap must come after the previous one.")
            Err(Fast) => refuse(model, "Taps closer than 200 ms are faster than 300 BPM.")
        }
    }
}

add_tap : List(U64), U64 -> Try(List(U64), [Early, Fast])
add_tap = |run, t| {
    last = last_of(run)
    if List.is_empty(run) {
        Ok([t])
    } else if t <= last {
        Err(Early)
    } else if t - last < min_gap {
        Err(Fast)
    } else if t - last > max_gap {
        Ok([t])
    } else {
        kept = if List.len(run) >= max_taps { List.drop_first(run, 1) } else { run }
        Ok(List.append(kept, t))
    }
}

last_of : List(U64) -> U64
last_of = |values| if List.is_empty(values) { 0 } else { List.get(values, List.len(values) - 1) ?? 0 }

## The average of the run's intervals, as BPM in hundredths, rounded half up.
tap_bpm : List(U64) -> U64
tap_bpm = |run| {
    n = List.len(run) - 1
    span = last_of(run) - (List.first(run) ?? 0)
    (6000000 * n + span / 2) / span
}

## Beat k starts at k minutes divided by the tempo, rounded half up to a
## hundredth of a millisecond. Each start is computed from zero, so the
## listed times never drift.
start_of : U64, U64 -> U64
start_of = |bpm, k| (2 * k * minute_scaled + bpm) / (2 * bpm)

lines : Model -> List(Str)
lines = |model| {
    beat = start_of(model.bpm, 1)
    bar = start_of(model.bpm, model.beats)
    pattern = Str.join_with(List.map(RocList.range(1, model.beats + 1), |n| if is_accent(model, n) { ">" } else { "." }), " ")
    base = [
        "Tempo: ${bpm_text(model.bpm)} BPM",
        "Time signature: ${model.beats.to_str()}/${model.unit.to_str()}",
        "Beat: ${ms_text(beat)} ms, bar: ${ms_text(bar)} ms",
        "Accents: ${pattern}",
    ]
    tapped = List.len(model.taps)
    with_taps = if tapped >= 2 {
        span = last_of(model.taps) - (List.first(model.taps) ?? 0)
        gaps = tapped - 1
        average = (span * 100 + gaps / 2) / gaps
        List.append(base, "Taps: ${tapped.to_str()}, average interval ${ms_text(average)} ms")
    } else if tapped == 1 {
        List.append(base, "Taps: 1")
    } else {
        base
    }
    List.concat(with_taps, List.map(RocList.range(0, model.show), |k| beat_line(model, k)))
}

beat_line : Model, U64 -> Str
beat_line = |model, k| {
    bar = k / model.beats + 1
    n = k % model.beats + 1
    mark = if is_accent(model, n) { " (accent)" } else { "" }
    "Bar ${bar.to_str()} beat ${n.to_str()} at ${ms_text(start_of(model.bpm, k))} ms${mark}"
}

is_accent : Model, U64 -> Bool
is_accent = |model, n| List.any(model.accents, |a| a == n)

## Hundredths as a decimal with the trailing zeros of the fraction dropped.
hundredths : U64 -> Str
hundredths = |value| {
    whole_part = value / 100
    cents = value % 100
    if cents == 0 {
        whole_part.to_str()
    } else if cents % 10 == 0 {
        "${whole_part.to_str()}.${(cents / 10).to_str()}"
    } else if cents < 10 {
        "${whole_part.to_str()}.0${cents.to_str()}"
    } else {
        "${whole_part.to_str()}.${cents.to_str()}"
    }
}

bpm_text : U64 -> Str
bpm_text = |bpm| hundredths(bpm)

ms_text : U64 -> Str
ms_text = |value| hundredths(value)

csv : List(U64) -> Str
csv = |values| if List.is_empty(values) { "-" } else { Str.join_with(List.map(values, |v| v.to_str()), ",") }

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

## `metronome <bpm> <beats>/<unit> <accents> <taps> <show>`, where empty
## lists are written as a dash.
snapshot_body : Model -> Str
snapshot_body = |m| "metronome ${hundredths(m.bpm)} ${m.beats.to_str()}/${m.unit.to_str()} ${csv(m.accents)} ${csv(m.taps)} ${m.show.to_str()}"

## Restore replays the snapshot through the same commands a person types,
## so it accepts exactly what those commands accept.
restore_body : Str -> Model
restore_body = |text| {
    parts = Str.split_on(text, " ")
    if List.len(parts) != 6 or (List.first(parts) ?? "") != "metronome" {
        init(0)
    } else {
        field = |i| List.get(parts, i) ?? ""
        items = |s| if s == "-" { [] } else { Str.split_on(s, ",") }
        s1 = apply(init(0), ["sig", field(2)])
        s2 = if s1.ok { apply(s1, ["bpm", field(1)]) } else { s1 }
        accents = items(field(3))
        s3 = if !s2.ok {
            s2
        } else if List.is_empty(accents) {
            apply(s2, ["accent", "none"])
        } else {
            apply(s2, List.concat(["accent"], accents))
        }
        tap_list = items(field(4))
        s4 = if !s3.ok or List.is_empty(tap_list) { s3 } else { apply(s3, List.concat(["taps"], tap_list)) }
        s5 = if s4.ok { apply(s4, ["beats", field(5)]) } else { s4 }
        if s5.ok and snapshot_body(s5) == text { s5 } else { init(0) }
    }
}

## Oracles: the issue's worked example by hand (four taps 500 ms apart is
## 120 BPM; 3/4 at 90 BPM accents every third beat, 666.67 ms apart).
expect example(init(0)).bpm == 12000
expect lines(example(init(0))) == [
    "Tempo: 120 BPM",
    "Time signature: 4/4",
    "Beat: 500 ms, bar: 2000 ms",
    "Accents: > . . .",
    "Taps: 4, average interval 500 ms",
    "Bar 1 beat 1 at 0 ms (accent)",
    "Bar 1 beat 2 at 500 ms",
    "Bar 1 beat 3 at 1000 ms",
    "Bar 1 beat 4 at 1500 ms",
]
expect {
    waltz = List.fold(["bpm 90", "sig 3/4", "beats 7"], init(0), |m, line| update(m, 1, line))
    lines(waltz) == [
        "Tempo: 90 BPM",
        "Time signature: 3/4",
        "Beat: 666.67 ms, bar: 2000 ms",
        "Accents: > . .",
        "Bar 1 beat 1 at 0 ms (accent)",
        "Bar 1 beat 2 at 666.67 ms",
        "Bar 1 beat 3 at 1333.33 ms",
        "Bar 2 beat 1 at 2000 ms (accent)",
        "Bar 2 beat 2 at 2666.67 ms",
        "Bar 2 beat 3 at 3333.33 ms",
        "Bar 3 beat 1 at 4000 ms (accent)",
    ]
}
## Uneven taps average their intervals: 0, 400, 1000 is two gaps of 500 ms
## on average, 120 BPM; 0, 700, 1400 is 85.71 BPM.
expect update(init(0), 1, "taps 0 400 1000").bpm == 12000
expect update(init(0), 1, "taps 0 700 1400").bpm == 8571
## A gap over 3 s starts a new run; the run keeps the latest nine taps.
expect update(init(0), 1, "taps 0 500 5000").taps == [5000]
expect List.len(update(update(init(0), 1, "taps 0 300 600 900 1200 1500 1800 2100 2400"), 1, "tap 2700").taps) == 9
## Typed errors leave the state as it was.
expect {
    m = update(init(0), 1, "taps 0 500")
    bad = update(m, 1, "tap 100")
    !bad.ok and bad.taps == [0, 500] and bad.bpm == m.bpm
}
expect !update(init(0), 1, "taps 0 150").ok
expect !update(init(0), 1, "bpm 19.99").ok
expect update(init(0), 1, "bpm 300").bpm == 30000
expect !update(init(0), 1, "bpm 300.01").ok
expect !update(init(0), 1, "sig 3/5").ok
expect !update(init(0), 1, "sig 17/4").ok
expect !update(init(0), 1, "accent 5").ok
expect update(init(0), 1, "accent 3 1 3").accents == [1, 3]
expect !update(init(0), 1, "beats 65").ok
expect !update(init(0), 1, "tap -5").ok
expect !update(init(0), 1, "").ok
expect lines(update(init(0), 1, "bpm 92.5")) == ["Tempo: 92.5 BPM", "Time signature: 4/4", "Beat: 648.65 ms, bar: 2594.59 ms", "Accents: > . . ."]
## Snapshot and restore round-trip exactly; anything else restores fresh.
expect {
    m = List.fold(["taps 0 480 1000", "sig 6/8", "accent 1 4", "beats 3"], init(0), |s, line| update(s, 1, line))
    restore_body(snapshot_body(m)) == m
}
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("metronome 120 4/4 1 - 0x") == init(0)
expect restore_body("metronome 400 4/4 1 - 0") == init(0)
expect Str.contains(view(example(init(0))), "Metronome")
