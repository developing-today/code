import lib.Ui
import lib.Line
import lib.RocJson

## dipole-antenna: element lengths for half-wave dipoles, quarter-wave
## verticals and folded dipoles.
##
## Pure and exact: every length is a Roc `Dec` worked out from the speed of
## light, 299792458 m/s, so a 146 MHz half wave is exactly 1.026686500 m.
##
## - `dipole` gives a half-wave dipole's total length and each leg.
## - `vertical` gives a quarter-wave vertical's element.
## - `folded` gives a folded dipole's length, the same half wave as a dipole.
## - `wave` gives the free-space wavelength.
## - A velocity factor `vf=` from above 0 to 1 shortens every element for
##   the wire's end effect. It defaults to 0.95, the usual figure for wire.
## - A frequency takes a unit, Hz, kHz, MHz or GHz in either case, and a bare
##   number is MHz. Bad input is refused with a reason and changes nothing.
## - `save` keeps the last result in a list of saved entries.

Entry : { input : Str, result : Str }

Model : {
    input : Str,
    result : Str,
    saved : List(Entry),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
}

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

max_saved : U64
max_saved = 50

max_journal : U64
max_journal = 200

## The speed of light in metres per second, exact by definition.
light : Dec
light = 299792458.0

## The default velocity factor for bare wire, which stands in for the end
## effect that makes a real dipole shorter than a free-space half wave.
default_vf : Dec
default_vf = 0.95

## The lowest and highest frequencies taken, in hertz: 1 kHz to 300 GHz.
min_hz : Dec
min_hz = 1000.0

max_hz : Dec
max_hz = 300000000000.0

init : U64 -> Model
init = |_seed| {
    input: "",
    result: "",
    saved: [],
    journal: [],
    steps: 0,
    last_msg: "READY dipole-antenna: try dipole f=146MHz, vertical f=446MHz or folded f=14.2MHz vf=0.97",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "dipole" => calculated(model, cmd)
        "vertical" => calculated(model, cmd)
        "folded" => calculated(model, cmd)
        "wave" => calculated(model, cmd)
        "save" => handle_save(model)
        "clear" => { ..model, input: "", result: "", last_msg: "CLEARED" }
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE dipole-antenna" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: dipole f= [vf=] | vertical f= [vf=] | folded f= [vf=] | wave f= | save | clear | quit. Frequencies take Hz, kHz, MHz or GHz, and a bare number is MHz. vf defaults to 0.95."

## Run a calculation and show it, or refuse it and change nothing.
calculated : Model, Line.Command -> Model
calculated = |model, cmd| {
    input = canonical(cmd)
    match compute(cmd) {
        Ok(text) => {
            logged = log({ ..model, input: input, result: text }, "${input} -> ${text}")
            { ..logged, last_msg: text }
        }
        Err(why) => { ..model, last_msg: "ERROR: ${why}" }
    }
}

## The command as typed, with its words lowercased and spaced evenly.
canonical : Line.Command -> Str
canonical = |cmd| {
    params = List.map(cmd.params, |p| "${p.key}=${p.value}")
    Line.format_line(Str.join_with(List.concat(List.prepend(cmd.args, cmd.command), params), " "))
}

handle_save : Model -> Model
handle_save = |model| {
    if model.result == "" {
        { ..model, last_msg: "ERROR: nothing_to_save" }
    } else if List.len(model.saved) >= max_saved {
        { ..model, last_msg: "ERROR: saved_list_full 50" }
    } else {
        kept = { ..model, saved: List.append(model.saved, { input: model.input, result: model.result }) }
        logged = log(kept, "saved ${model.input}")
        { ..logged, last_msg: "SAVED ${U64.to_str(List.len(kept.saved))}: ${model.input}" }
    }
}

# --- The calculators -------------------------------------------------------------

compute : Line.Command -> Try(Str, Str)
compute = |cmd| match frequency(cmd) {
    Err(why) => Err(why)
    Ok(hz) => {
        wavelength = light / hz
        if cmd.command == "wave" {
            match Line.param(cmd, "vf") {
                Ok(_) => Err("wave is the free-space wavelength and takes no vf=")
                Err(_) => Ok("wavelength=${length(wavelength)}")
            }
        } else {
            match velocity(cmd) {
                Err(why) => Err(why)
                Ok(vf) => {
                    half = wavelength / 2.0 * vf
                    if cmd.command == "dipole" {
                        Ok("total=${length(half)} leg=${length(half / 2.0)}")
                    } else if cmd.command == "vertical" {
                        Ok("element=${length(half / 2.0)}")
                    } else {
                        Ok("total=${length(half)}")
                    }
                }
            }
        }
    }
}

## The frequency in hertz from `f=`.
frequency : Line.Command -> Try(Dec, Str)
frequency = |cmd| match Line.param(cmd, "f") {
    Err(_) => Err("${cmd.command} needs f=")
    Ok(text) => match hertz(text) {
        Ok(hz) => Ok(hz)
        Err(why) => Err("f=${Line.format_line(text)} ${why}")
    }
}

## A frequency in hertz from text such as 146MHz, 7.1, 446000kHz or 2.4GHz.
hertz : Str -> Try(Dec, Str)
hertz = |text| {
    bytes = Str.to_utf8(text)
    lower = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    n = List.len(bytes)
    split =
        if n > 3 and List.take_last(lower, 3) == Str.to_utf8("khz") {
            { digits_part: List.take_first(bytes, n - 3), scale: 1000.0 }
        } else if n > 3 and List.take_last(lower, 3) == Str.to_utf8("mhz") {
            { digits_part: List.take_first(bytes, n - 3), scale: 1000000.0 }
        } else if n > 3 and List.take_last(lower, 3) == Str.to_utf8("ghz") {
            { digits_part: List.take_first(bytes, n - 3), scale: 1000000000.0 }
        } else if n > 2 and List.take_last(lower, 2) == Str.to_utf8("hz") {
            { digits_part: List.take_first(bytes, n - 2), scale: 1.0 }
        } else {
            { digits_part: bytes, scale: 1000000.0 }
        }
    if List.is_empty(split.digits_part) {
        Err("is not a number")
    } else {
        match Dec.from_str(Str.from_utf8_lossy(split.digits_part)) {
            Err(_) => Err("is not a number")
            Ok(value) => {
                hz = value * split.scale
                if hz < min_hz {
                    Err("is below 1 kHz")
                } else if hz > max_hz {
                    Err("is above 300 GHz")
                } else {
                    Ok(hz)
                }
            }
        }
    }
}

## The velocity factor from `vf=`, above 0 and at most 1, or 0.95.
velocity : Line.Command -> Try(Dec, Str)
velocity = |cmd| match Line.param(cmd, "vf") {
    Err(_) => Ok(default_vf)
    Ok(text) => match Dec.from_str(text) {
        Err(_) => Err("vf=${Line.format_line(text)} is not a number")
        Ok(vf) =>
            if vf <= 0.0 or vf > 1.0 {
                Err("vf=${Line.format_line(text)} must be above 0 and at most 1")
            } else {
                Ok(vf)
            }
    }
}

# --- Formatting --------------------------------------------------------------------

## A length in metres shown in m, cm or mm, rounded half up to three
## decimals: 0.975352175 m reads 97.535 cm.
length : Dec -> Str
length = |metres| {
    if metres >= 1.0 {
        "${round3(metres)} m"
    } else if metres >= 0.01 {
        "${round3(metres * 100.0)} cm"
    } else {
        "${round3(metres * 1000.0)} mm"
    }
}

## Round half up to three decimals and drop trailing zeros.
round3 : Dec -> Str
round3 = |value| {
    bytes = Str.to_utf8(Dec.to_str(value + 0.0005))
    point = point_from(bytes, 0)
    cut = if point >= List.len(bytes) { bytes } else { List.take_first(bytes, point + 4) }
    Str.from_utf8_lossy(drop_trailing_fraction(cut))
}

## The index of the first decimal point at or after `idx`, or the length.
point_from : List(U8), U64 -> U64
point_from = |bytes, idx| {
    if idx >= List.len(bytes) {
        idx
    } else if (List.get(bytes, idx) ?? 0) == 46 {
        idx
    } else {
        point_from(bytes, idx + 1)
    }
}

drop_trailing_fraction : List(U8) -> List(U8)
drop_trailing_fraction = |bytes| {
    if !List.any(bytes, |b| b == 46) {
        bytes
    } else {
        match List.last(bytes) {
            Ok(b) => if b == 48 { drop_trailing_fraction(List.drop_last(bytes, 1)) } else if b == 46 { List.drop_last(bytes, 1) } else { bytes }
            Err(_) => bytes
        }
    }
}

# --- Views ---------------------------------------------------------------------

saved_lines : Model -> List(Str)
saved_lines = |model| List.map_with_index(model.saved, |e, i| "${U64.to_str(i + 1)}. ${e.input} -> ${e.result}")

result_line : Model -> Str
result_line = |model| if model.result == "" { "(no result yet)" } else { "${model.input} -> ${model.result}" }

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Dipole and antenna lengths", [
            Ui.heading(1, "Dipole and antenna length calculator"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Input", [Ui.list("unordered", [Ui.item_text("dipole f=146MHz"), Ui.item_text("vertical f=446MHz vf=0.97"), Ui.item_text("folded f=14.2MHz"), Ui.item_text("wave f=7.1MHz")])]),
            Ui.panel("Result", [Ui.list("unordered", [Ui.item_text(result_line(model))])]),
            Ui.panel("Saved", [Ui.list("ordered", List.map(saved_lines(model), Ui.item_text))]),
            Ui.status_bar_text("dipole-antenna", "DIPOLE saved=${U64.to_str(List.len(model.saved))} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Dipole and antenna lengths", root, [
        Ui.action("save", "save", "Save"),
        Ui.action("clear", "clear", "Clear"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(saved_lines(model), |l| "  saved ${l}")
    Line.format_lines(List.append(List.concat(["DIPOLE ${result_line(model)}"], body), model.last_msg))
}
# --- Records, snapshot, restore -------------------------------------------------

entry_json : Entry -> RocJson
entry_json = |e| RocJson.Object([
    { key: "input", value: RocJson.String(e.input) },
    { key: "result", value: RocJson.String(e.result) },
])

records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("dipole-antenna") },
    { key: "input", value: RocJson.String(model.input) },
    { key: "result", value: RocJson.String(model.result) },
    { key: "saved", value: RocJson.Array(List.map(model.saved, entry_json)) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("DIPOLE1") },
    { key: "input", value: RocJson.String(model.input) },
    { key: "saved", value: RocJson.Array(List.map(model.saved, |e| RocJson.String(e.input))) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## The result of a stored input, worked out again, or Err.
recomputed : Str -> Try(Str, Str)
recomputed = |input| compute(Line.parse_line(input))

## A restore works every result out again from its input, so no result is
## read from a save. It refuses an input that no longer computes, or too many
## saved entries, and starts empty instead.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "DIPOLE1" {
            init(0)
        } else {
            input = Line.format_line(json_str_or(obj, "input", ""))
            inputs = List.map(json_array(obj, "saved"), |v| Line.format_line(json_as_str(v)))
            current = if input == "" { Ok("") } else { recomputed(input) }
            saved = List.map(inputs, |s| { input: s, result: recomputed(s) ?? "" })
            if List.len(inputs) > max_saved or List.any(saved, |e| e.result == "") {
                init(0)
            } else {
                match current {
                    Err(_) => init(0)
                    Ok(result) => {
                        input: input,
                        result: result,
                        saved: saved,
                        journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY dipole-antenna")),
                    }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.
put_at : List(a), U64, a -> List(a)
put_at = |list, idx, item| List.map_with_index(list, |x, i| if i == idx { item } else { x })

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""
digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => json_as_str_or(v, fallback)
    Err(_) => fallback
}

json_as_str : RocJson -> Str
json_as_str = |v| json_as_str_or(v, "")

json_as_str_or : RocJson, Str -> Str
json_as_str_or = |v, fallback| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => fallback
}

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => parse_u64_or(s, 99)
    Err(_) => 99
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}



# --- Tests ---------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |model, lines| List.fold(lines, model, |acc, line| update(acc, 1, line))

# The issue's golden fixture: a 146 MHz dipole at VF 0.95 is about 97.5 cm in
# all, about 48.7 cm a leg. Exactly: 299792458 / 146e6 / 2 * 0.95 m.
expect {
    m = play(init(0), ["dipole f=146MHz vf=0.95"])
    m.result == "total=97.535 cm leg=48.768 cm"
    and m.last_msg == m.result
    and m.input == "dipole f=146MHz vf=0.95"
    and m.steps == 1
}

# The default velocity factor is 0.95, and a bare number is megahertz.
expect play(init(0), ["dipole f=146"]).result == "total=97.535 cm leg=48.768 cm"
expect play(init(0), ["dipole f=146000000Hz"]).result == "total=97.535 cm leg=48.768 cm"
expect play(init(0), ["dipole f=146000kHz"]).result == "total=97.535 cm leg=48.768 cm"
expect play(init(0), ["DIPOLE F=0.146GHZ"]).result == "total=97.535 cm leg=48.768 cm"

# Long and short waves pick metres or millimetres.
expect play(init(0), ["dipole f=7.1MHz"]).result == "total=20.057 m leg=10.028 m"
expect play(init(0), ["dipole f=2.4GHz"]).result == "total=5.933 cm leg=2.967 cm"
expect play(init(0), ["wave f=7.1MHz"]).result == "wavelength=42.224 m"
expect play(init(0), ["wave f=300GHz"]).result == "wavelength=0.999 mm"
expect play(init(0), ["wave f=1kHz"]).result == "wavelength=299792.458 m"

# A quarter-wave vertical is half a dipole; a folded dipole is a full one.
expect play(init(0), ["vertical f=446MHz"]).result == "element=15.964 cm"
expect play(init(0), ["vertical f=446MHz vf=0.97"]).result == "element=16.3 cm"
expect play(init(0), ["folded f=14.2MHz vf=0.97"]).result == "total=10.239 m"
expect play(init(0), ["folded f=146MHz"]).result == "total=97.535 cm"
expect play(init(0), ["dipole f=146MHz vf=1"]).result == "total=1.027 m leg=51.334 cm"

# Frequencies read units in either case; out of range or not numbers refuse.
expect hertz("146MHz") == Ok(146000000.0)
expect hertz("7.1") == Ok(7100000.0)
expect hertz("2.4ghz") == Ok(2400000000.0)
expect hertz("1kHz") == Ok(1000.0)
expect hertz("999Hz") == Err("is below 1 kHz")
expect hertz("0") == Err("is below 1 kHz")
expect hertz("301GHz") == Err("is above 300 GHz")
expect hertz("MHz") == Err("is not a number")
expect hertz("abc") == Err("is not a number")

expect length(1.0) == "1 m"
expect length(0.5) == "50 cm"
expect length(0.01) == "1 cm"
expect length(0.0099) == "9.9 mm"
expect round3(1.23456) == "1.235"
expect round3(2.0) == "2"

# Refusals change nothing but the message.
expect {
    m = play(init(0), ["dipole f=146MHz"])
    a = update(m, 1, "dipole")
    b = update(m, 1, "dipole f=fast")
    c = update(m, 1, "dipole f=146MHz vf=1.2")
    d = update(m, 1, "vertical f=146MHz vf=0")
    e = update(m, 1, "folded f=146MHz vf=x")
    f = update(m, 1, "wave f=146MHz vf=0.9")
    g = update(m, 1, "dipole f=500Hz")
    a.last_msg == "ERROR: dipole needs f="
    and b.last_msg == "ERROR: f=fast is not a number"
    and c.last_msg == "ERROR: vf=1.2 must be above 0 and at most 1"
    and d.last_msg == "ERROR: vf=0 must be above 0 and at most 1"
    and e.last_msg == "ERROR: vf=x is not a number"
    and f.last_msg == "ERROR: wave is the free-space wavelength and takes no vf="
    and g.last_msg == "ERROR: f=500Hz is below 1 kHz"
    and List.all([a, b, c, d, e, f, g], |x| x.result == m.result and x.input == m.input and x.saved == m.saved and x.journal == m.journal)
}

expect update(init(0), 1, "yagi f=146").last_msg == "ERROR: unknown_command yagi"

# Save keeps results; clear forgets the current one only.
expect {
    m = play(init(0), ["save", "dipole f=146MHz", "save", "vertical f=446MHz", "save", "clear"])
    play(init(0), ["save"]).last_msg == "ERROR: nothing_to_save"
    and List.len(m.saved) == 2
    and m.result == ""
    and m.last_msg == "CLEARED"
    and List.any(Str.split_on(stdio_view(m), "\n"), |l| l == "  saved 2. vertical f=446MHz -> element=15.964 cm")
}

expect {
    full = List.fold(seq(50), play(init(0), ["wave f=10"]), |acc, _k| update(acc, 1, "save"))
    List.len(full.saved) == 50
    and update(full, 1, "save").last_msg == "ERROR: saved_list_full 50"
}

# A snapshot restores to the same model, and every result is worked out again.
expect {
    m = play(init(0), ["dipole f=146MHz", "save", "vertical f=446MHz vf=0.97", "save", "folded f=14.2MHz"])
    restore(snapshot(m)) == m
}

expect restore(snapshot(init(0))) == init(0)
expect restore("not json") == init(0)
expect restore("{\"v\":\"OTHER\"}") == init(0)
expect restore("{\"v\":\"DIPOLE1\",\"input\":\"dipole\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)
expect restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[\"dipole f=1Hz\"],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)

# The views and records name the app.
expect Str.contains(view(init(0)), "Dipole and antenna length calculator")
expect Str.contains(records(play(init(0), ["wave f=10"])), "\"app_id\":\"dipole-antenna\"")
