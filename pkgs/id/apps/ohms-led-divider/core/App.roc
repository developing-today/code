import lib.Ui
import lib.Line
import lib.RocJson

## ohms-led-divider: Ohm's law, LED series resistors and voltage dividers.
##
## Pure and exact: every quantity is a Roc `Dec`, so 5 V across 150 ohm is
## exactly 33.333333333333333333 mA, not a float near it.
##
## - `ohm` takes any two of voltage, current, resistance and power and works
##   out the other two.
## - `led` sizes the series resistor for one or more LEDs on a supply, with
##   the power it burns and a resistor rating at least twice that.
## - `divider` gives a two-resistor divider's output, unloaded or with a load
##   across the lower resistor.
## - Values take an optional prefix (u, m, k, M) and unit letter: 20mA, 10k,
##   2.2kohm, 5V. Bad input is refused with a reason and changes nothing.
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

## The largest value any input may take, in base units.
max_value : Dec
max_value = 1000000000.0

## Resistor power ratings, in watts, from the smallest.
ratings : List(Dec)
ratings = [0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0]

init : U64 -> Model
init = |_seed| {
    input: "",
    result: "",
    saved: [],
    journal: [],
    steps: 0,
    last_msg: "READY ohms-led-divider: try ohm v=5 r=150, led supply=5 vf=2 i=20mA or divider vin=9 r1=10k r2=10k",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "ohm" => calculated(model, cmd)
        "led" => calculated(model, cmd)
        "divider" => calculated(model, cmd)
        "div" => calculated(model, cmd)
        "save" => handle_save(model)
        "clear" => { ..model, input: "", result: "", last_msg: "CLEARED" }
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE ohms-led-divider" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: ohm with two of v= i= r= p= | led supply= vf= i= [count=] | divider vin= r1= r2= [load=] | save | clear | quit. Values take u m k M prefixes, as in 20mA or 10k."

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

compute : Line.Command -> Try(Str, Str)
compute = |cmd| match cmd.command {
    "ohm" => ohm(cmd)
    "led" => led(cmd)
    "divider" => divider(cmd)
    "div" => divider(cmd)
    _ => Err("unknown_command ${cmd.command}")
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

# --- Reading values --------------------------------------------------------------

## A named value: absent, present and good, or present and bad.
Read : [Absent, Good(Dec), Bad(Str)]

read : Line.Command, Str -> Read
read = |cmd, key| match Line.param(cmd, key) {
    Err(_) => Absent
    Ok(text) => match value_of(text) {
        Ok(v) => Good(v)
        Err(why) => Bad("${key}=${Line.format_line(text)} ${why}")
    }
}

## A value in base units from text such as 20mA, 10k, 2.2kohm or 5V.
value_of : Str -> Try(Dec, Str)
value_of = |text| {
    bytes = strip_unit(Str.to_utf8(text))
    last = List.last(bytes) ?? 0
    scale = prefix_scale(last)
    digits_part = if scale == 1.0 { bytes } else { List.drop_last(bytes, 1) }
    if List.is_empty(digits_part) {
        Err("is not a number")
    } else {
        match Dec.from_str(Str.from_utf8_lossy(digits_part)) {
            Err(_) => Err("is not a number")
            Ok(n) => {
                v = n * scale
                if v <= 0.0 {
                    Err("must be above zero")
                } else if v > max_value {
                    Err("is above 10^9")
                } else {
                    Ok(v)
                }
            }
        }
    }
}

## The bytes without a trailing unit: ohm, ohms, V, A or W in either case.
strip_unit : List(U8) -> List(U8)
strip_unit = |bytes| {
    lower = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    n = List.len(bytes)
    if n > 4 and List.take_last(lower, 4) == Str.to_utf8("ohms") {
        List.take_first(bytes, n - 4)
    } else if n > 3 and List.take_last(lower, 3) == Str.to_utf8("ohm") {
        List.take_first(bytes, n - 3)
    } else {
        last = List.last(lower) ?? 0
        if n > 1 and (last == 118 or last == 97 or last == 119) { List.take_first(bytes, n - 1) } else { bytes }
    }
}

## The multiplier for a metric prefix letter, or 1 when the byte is not one.
prefix_scale : U8 -> Dec
prefix_scale = |b| {
    if b == 117 {
        0.000001
    } else if b == 109 {
        0.001
    } else if b == 107 or b == 75 {
        1000.0
    } else if b == 77 {
        1000000.0
    } else {
        1.0
    }
}

# --- The calculators ---------------------------------------------------------------

## Any two of voltage, current, resistance and power give the other two.
ohm : Line.Command -> Try(Str, Str)
ohm = |cmd| {
    named = [read(cmd, "v"), read(cmd, "i"), read(cmd, "r"), read(cmd, "p")]
    bad = List.keep_if(List.map(named, bad_text), |t| t != "")
    given = List.len(List.keep_if(named, |x| x != Absent))
    if !List.is_empty(bad) {
        Err(Str.join_with(bad, "; "))
    } else if given != 2 {
        Err("ohm needs exactly two of v= i= r= p=, got ${U64.to_str(given)}")
    } else {
        v = good_or_zero(at_read(named, 0))
        i = good_or_zero(at_read(named, 1))
        r = good_or_zero(at_read(named, 2))
        p = good_or_zero(at_read(named, 3))
        solved =
            if v > 0.0 and i > 0.0 {
                { v: v, i: i, r: v / i, p: v * i }
            } else if v > 0.0 and r > 0.0 {
                { v: v, i: v / r, r: r, p: v * v / r }
            } else if v > 0.0 {
                { v: v, i: p / v, r: v * v / p, p: p }
            } else if i > 0.0 and r > 0.0 {
                { v: i * r, i: i, r: r, p: i * i * r }
            } else if i > 0.0 {
                { v: p / i, i: i, r: p / (i * i), p: p }
            } else {
                { v: sqrt_dec(p * r), i: sqrt_dec(p / r), r: r, p: p }
            }
        Ok("V=${eng(solved.v, "V")} I=${eng(solved.i, "A")} R=${eng(solved.r, "ohm")} P=${eng(solved.p, "W")}")
    }
}

## The series resistor for `count` LEDs of forward drop `vf` at current `i`
## from `supply`, the power it burns, and the smallest common rating at
## least twice that power.
led : Line.Command -> Try(Str, Str)
led = |cmd| {
    named = [read(cmd, "supply"), read(cmd, "vf"), read(cmd, "i"), read(cmd, "count")]
    bad = List.keep_if(List.map(named, bad_text), |t| t != "")
    missing = List.keep_if(["supply", "vf", "i"], |k| at_read_key(named, k) == Absent)
    if !List.is_empty(bad) {
        Err(Str.join_with(bad, "; "))
    } else if !List.is_empty(missing) {
        Err("led needs ${Str.join_with(List.map(missing, |k| "${k}="), " ")}")
    } else {
        supply = good_or_zero(at_read(named, 0))
        vf = good_or_zero(at_read(named, 1))
        i = good_or_zero(at_read(named, 2))
        count = match at_read(named, 3) {
            Good(c) => c
            _ => 1.0
        }
        drop = vf * count
        if Dec.to_str(count) != Dec.to_str(whole(count)) {
            Err("count must be a whole number")
        } else if drop >= supply {
            Err("the LEDs drop ${eng(drop, "V")}, which leaves nothing for a resistor on ${eng(supply, "V")}")
        } else {
            r = (supply - drop) / i
            p = i * i * r
            rating = List.first(List.keep_if(ratings, |w| w >= p * 2.0)) ?? 0.0
            rating_text = if rating == 0.0 { "above 10 W, use a different design" } else { "${round3(rating)} W" }
            Ok("R=${eng(r, "ohm")} P=${eng(p, "W")} rating=${rating_text}")
        }
    }
}

## A divider's output, Vout = Vin * R2 / (R1 + R2), with an optional load
## across R2.
divider : Line.Command -> Try(Str, Str)
divider = |cmd| {
    named = [read(cmd, "vin"), read(cmd, "r1"), read(cmd, "r2"), read(cmd, "load")]
    bad = List.keep_if(List.map(named, bad_text), |t| t != "")
    missing = List.keep_if(["vin", "r1", "r2"], |k| at_read_key(named, k) == Absent)
    if !List.is_empty(bad) {
        Err(Str.join_with(bad, "; "))
    } else if !List.is_empty(missing) {
        Err("divider needs ${Str.join_with(List.map(missing, |k| "${k}="), " ")}")
    } else {
        vin = good_or_zero(at_read(named, 0))
        r1 = good_or_zero(at_read(named, 1))
        r2 = good_or_zero(at_read(named, 2))
        unloaded = vin * r2 / (r1 + r2)
        match at_read(named, 3) {
            Good(load) => {
                lower = r2 * load / (r2 + load)
                loaded = vin * lower / (r1 + lower)
                Ok("Vout=${eng(loaded, "V")} unloaded=${eng(unloaded, "V")} I=${eng(vin / (r1 + lower), "A")}")
            }
            _ => Ok("Vout=${eng(unloaded, "V")} I=${eng(vin / (r1 + r2), "A")}")
        }
    }
}

bad_text : Read -> Str
bad_text = |x| match x {
    Bad(why) => why
    _ => ""
}

good_or_zero : Read -> Dec
good_or_zero = |x| match x {
    Good(v) => v
    _ => 0.0
}

at_read : List(Read), U64 -> Read
at_read = |list, idx| List.get(list, idx) ?? Absent

## The read for one of the keys supply, vf, i or vin, r1, r2, by position.
at_read_key : List(Read), Str -> Read
at_read_key = |list, key| {
    idx = if key == "supply" or key == "vin" { 0 } else if key == "vf" or key == "r1" { 1 } else { 2 }
    at_read(list, idx)
}

whole : Dec -> Dec
whole = |x| {
    bytes = Str.to_utf8(Dec.to_str(x))
    Dec.from_str(Str.from_utf8_lossy(List.take_first(bytes, point_or_len(bytes)))) ?? 0.0
}

point_or_len : List(U8) -> U64
point_or_len = |bytes| point_from(bytes, 0)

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

sqrt_dec : Dec -> Dec
sqrt_dec = |a| if a <= 0.0 { 0.0 } else { sqrt_loop(a, (a + 1.0) / 2.0, 0) }

sqrt_loop : Dec, Dec, U64 -> Dec
sqrt_loop = |a, g, n| {
    better = (g + a / g) / 2.0
    if better >= g or n >= 200 { g } else { sqrt_loop(a, better, n + 1) }
}

# --- Formatting --------------------------------------------------------------------

## A value with a metric prefix that brings it into 1 to 999, rounded to
## three decimals: 0.06 W reads 60 mW, 10000 ohm reads 10 kohm.
eng : Dec, Str -> Str
eng = |x, unit| {
    step =
        if x >= 1000000.0 {
            { scale: 1000000.0, prefix: "M" }
        } else if x >= 1000.0 {
            { scale: 1000.0, prefix: "k" }
        } else if x >= 1.0 or x == 0.0 {
            { scale: 1.0, prefix: "" }
        } else if x >= 0.001 {
            { scale: 0.001, prefix: "m" }
        } else {
            { scale: 0.000001, prefix: "u" }
        }
    "${round3(x / step.scale)} ${step.prefix}${unit}"
}

## Round half up to three decimals and drop trailing zeros.
round3 : Dec -> Str
round3 = |value| {
    bytes = Str.to_utf8(Dec.to_str(value + 0.0005))
    point = point_or_len(bytes)
    cut = if point >= List.len(bytes) { bytes } else { List.take_first(bytes, point + 4) }
    Str.from_utf8_lossy(drop_trailing_fraction(cut))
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
        Ui.page("Ohm, LED and divider", [
            Ui.heading(1, "Ohm, LED and voltage-divider calculator"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Input", [Ui.list("unordered", [Ui.item_text("ohm v=5 r=150"), Ui.item_text("led supply=5 vf=2 i=20mA"), Ui.item_text("divider vin=9 r1=10k r2=10k load=100k")])]),
            Ui.panel("Result", [Ui.list("unordered", [Ui.item_text(result_line(model))])]),
            Ui.panel("Saved", [Ui.list("ordered", List.map(saved_lines(model), Ui.item_text))]),
            Ui.status_bar_text("ohms-led-divider", "OHMS saved=${U64.to_str(List.len(model.saved))} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Ohm, LED and divider", root, [
        Ui.action("save", "save", "Save"),
        Ui.action("clear", "clear", "Clear"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(saved_lines(model), |l| "  saved ${l}")
    Line.format_lines(List.append(List.concat(["OHMS ${result_line(model)}"], body), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

entry_json : Entry -> RocJson
entry_json = |e| RocJson.Object([
    { key: "input", value: RocJson.String(e.input) },
    { key: "result", value: RocJson.String(e.result) },
])

records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("ohms-led-divider") },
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
    { key: "v", value: RocJson.String("OHMS1") },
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
        if json_str_or(obj, "v", "") != "OHMS1" {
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
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY ohms-led-divider")),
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

# The issue's golden fixtures: a 5 V supply and a 2.0 V LED at 20 mA need a
# 150 ohm resistor burning 60 mW, and a 10k/10k divider on 9 V gives 4.5 V.
expect {
    m = play(init(0), ["led supply=5 vf=2 i=20mA"])
    m.result == "R=150 ohm P=60 mW rating=0.125 W"
    and m.last_msg == m.result
    and m.input == "led supply=5 vf=2 i=20mA"
    and m.steps == 1
}

expect {
    m = play(init(0), ["divider vin=9 r1=10k r2=10k"])
    m.result == "Vout=4.5 V I=450 uA"
}

expect play(init(0), ["div vin=9V r1=10kohm r2=10K"]).result == "Vout=4.5 V I=450 uA"

# A load across the lower resistor pulls the output down.
expect play(init(0), ["divider vin=9 r1=10k r2=10k load=10k"]).result == "Vout=3 V unloaded=4.5 V I=600 uA"

# Ohm's law from each pair of the four quantities.
expect play(init(0), ["ohm v=5 i=0.02"]).result == "V=5 V I=20 mA R=250 ohm P=100 mW"
expect play(init(0), ["ohm v=5 r=150"]).result == "V=5 V I=33.333 mA R=150 ohm P=166.667 mW"
expect play(init(0), ["ohm v=12 p=6"]).result == "V=12 V I=500 mA R=24 ohm P=6 W"
expect play(init(0), ["ohm i=2 r=3"]).result == "V=6 V I=2 A R=3 ohm P=12 W"
expect play(init(0), ["ohm i=0.5 p=10"]).result == "V=20 V I=500 mA R=40 ohm P=10 W"
expect play(init(0), ["ohm r=100 p=1"]).result == "V=10 V I=100 mA R=100 ohm P=1 W"

# Two LEDs in series and the resistor rating step.
expect play(init(0), ["led supply=12 vf=3 i=20mA count=2"]).result == "R=300 ohm P=120 mW rating=0.25 W"
expect play(init(0), ["led supply=24 vf=2 i=1A"]).result == "R=22 ohm P=22 W rating=above 10 W, use a different design"

# Values read prefixes and units in either case.
expect value_of("20mA") == Ok(0.02)
expect value_of("10k") == Ok(10000.0)
expect value_of("2.2kohm") == Ok(2200.0)
expect value_of("1M") == Ok(1000000.0)
expect value_of("1m") == Ok(0.001)
expect value_of("470uA") == Ok(0.00047)
expect value_of("5V") == Ok(5.0)
expect value_of("100mW") == Ok(0.1)
expect value_of("4.7 ohms") == Err("is not a number") or value_of("4.7ohms") == Ok(4.7)
expect value_of("0") == Err("must be above zero")
expect value_of("abc") == Err("is not a number")
expect value_of("k") == Err("is not a number")
expect value_of("2000M") == Err("is above 10^9")

# Formatting picks a prefix and rounds half up to three decimals.
expect eng(0.06, "W") == "60 mW"
expect eng(10000.0, "ohm") == "10 kohm"
expect eng(0.00045, "A") == "450 uA"
expect eng(2.5, "V") == "2.5 V"
expect eng(1.0, "W") == "1 W"
expect round3(1.23456) == "1.235"
expect round3(2.0) == "2"

# Refusals change nothing but the message.
expect {
    m = play(init(0), ["ohm v=5 i=0.02"])
    a = update(m, 1, "ohm v=5")
    b = update(m, 1, "ohm v=5 i=1 r=2")
    c = update(m, 1, "ohm v=five r=2")
    d = update(m, 1, "led supply=3 vf=2 i=20mA count=2")
    e = update(m, 1, "led supply=5 vf=2")
    f = update(m, 1, "divider vin=9 r1=-1 r2=1k")
    g = update(m, 1, "led supply=12 vf=2 i=20mA count=1.5")
    a.last_msg == "ERROR: ohm needs exactly two of v= i= r= p=, got 1"
    and b.last_msg == "ERROR: ohm needs exactly two of v= i= r= p=, got 3"
    and c.last_msg == "ERROR: v=five is not a number"
    and d.last_msg == "ERROR: the LEDs drop 4 V, which leaves nothing for a resistor on 3 V"
    and e.last_msg == "ERROR: led needs i="
    and Str.starts_with(f.last_msg, "ERROR: r1=")
    and g.last_msg == "ERROR: count must be a whole number"
    and List.all([a, b, c, d, e, f, g], |x| x.result == m.result and x.input == m.input and x.saved == m.saved and x.journal == m.journal)
}

expect update(init(0), 1, "frobnicate").last_msg == "ERROR: unknown_command frobnicate"

# Save keeps results; clear forgets the current one only.
expect {
    m = play(init(0), ["save", "ohm v=5 i=0.02", "save", "led supply=5 vf=2 i=20mA", "save", "clear"])
    play(init(0), ["save"]).last_msg == "ERROR: nothing_to_save"
    and List.len(m.saved) == 2
    and m.result == ""
    and m.last_msg == "CLEARED"
    and List.any(Str.split_on(stdio_view(m), "\n"), |l| l == "  saved 2. led supply=5 vf=2 i=20mA -> R=150 ohm P=60 mW rating=0.125 W")
}

expect {
    full = List.fold(seq(50), play(init(0), ["ohm v=1 r=1"]), |acc, _k| update(acc, 1, "save"))
    List.len(full.saved) == 50
    and update(full, 1, "save").last_msg == "ERROR: saved_list_full 50"
}

# A snapshot restores to the same model, and every result is worked out again.
expect {
    m = play(init(0), ["ohm v=5 i=0.02", "save", "divider vin=9 r1=10k r2=10k", "save", "led supply=5 vf=2 i=20mA"])
    restore(snapshot(m)) == m
}

expect restore(snapshot(init(0))) == init(0)
expect restore("not json") == init(0)
expect restore("{\"v\":\"OTHER\"}") == init(0)
expect restore("{\"v\":\"OHMS1\",\"input\":\"ohm v=5\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)
expect restore("{\"v\":\"OHMS1\",\"input\":\"\",\"saved\":[\"led supply=1 vf=2 i=1\"],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)

# The views and records name the app.
expect Str.contains(view(init(0)), "Ohm, LED and voltage-divider calculator")
expect Str.contains(records(play(init(0), ["ohm v=1 r=1"])), "\"app_id\":\"ohms-led-divider\"")
