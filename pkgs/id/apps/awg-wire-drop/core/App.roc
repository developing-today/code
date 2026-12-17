import lib.Ui
import lib.Line
import lib.RocJson

## awg-wire-drop: wire gauge lookup, voltage drop over a run, and the
## thinnest gauge that keeps a drop under a limit.
##
## Pure and exact: every figure is a Roc `Dec`. Resistance comes from the
## conductor's cross-section and the metal's resistivity at 20 C, copper
## 0.017241 and aluminium 0.028264 ohm mm2 per metre.
##
## - `wire awg=12` or `wire mm2=2.5` gives the size, resistance per km and,
##   for AWG 14 to 4/0, the NEC 310.16 ampacity at 60, 75 and 90 C.
## - `drop awg=12 i=10 len=15m` gives the drop along one conductor of that
##   length and around the round trip of a two-wire circuit; `v=12` adds
##   each as a percentage of the supply.
## - `pick i=10 len=15m v=12 max=3` gives the thinnest AWG whose round-trip
##   drop stays at or under `max` percent, 3 by default.
## - `metal=al` switches to aluminium; copper is the default. A length takes
##   m or ft, and a bare number is metres. Bad input is refused with a reason
##   and changes nothing.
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

## Resistivity at 20 C in ohm mm2 per metre: annealed copper (100% IACS)
## and EC-grade aluminium (61% IACS).
copper_rho : Dec
copper_rho = 0.017241

aluminium_rho : Dec
aluminium_rho = 0.028264

Gauge : { gauge : Str, dia : Dec, area : Dec }

## AWG sizes from 30 up to 4/0, thinnest first: diameter and cross-section
## in mm from d = 0.127 mm * 92 ^ ((36 - n) / 39), to four decimals.
gauges : List(Gauge)
gauges = [
    { gauge: "30", dia: 0.2546, area: 0.0509 },
    { gauge: "29", dia: 0.2859, area: 0.0642 },
    { gauge: "28", dia: 0.3211, area: 0.0810 },
    { gauge: "27", dia: 0.3606, area: 0.1021 },
    { gauge: "26", dia: 0.4049, area: 0.1288 },
    { gauge: "25", dia: 0.4547, area: 0.1624 },
    { gauge: "24", dia: 0.5106, area: 0.2047 },
    { gauge: "23", dia: 0.5733, area: 0.2582 },
    { gauge: "22", dia: 0.6438, area: 0.3255 },
    { gauge: "21", dia: 0.7229, area: 0.4105 },
    { gauge: "20", dia: 0.8118, area: 0.5176 },
    { gauge: "19", dia: 0.9116, area: 0.6527 },
    { gauge: "18", dia: 1.0237, area: 0.8230 },
    { gauge: "17", dia: 1.1495, area: 1.0378 },
    { gauge: "16", dia: 1.2908, area: 1.3087 },
    { gauge: "15", dia: 1.4495, area: 1.6502 },
    { gauge: "14", dia: 1.6277, area: 2.0809 },
    { gauge: "13", dia: 1.8278, area: 2.6240 },
    { gauge: "12", dia: 2.0525, area: 3.3088 },
    { gauge: "11", dia: 2.3048, area: 4.1723 },
    { gauge: "10", dia: 2.5882, area: 5.2612 },
    { gauge: "9", dia: 2.9064, area: 6.6342 },
    { gauge: "8", dia: 3.2636, area: 8.3656 },
    { gauge: "7", dia: 3.6649, area: 10.5488 },
    { gauge: "6", dia: 4.1154, area: 13.3018 },
    { gauge: "5", dia: 4.6213, area: 16.7732 },
    { gauge: "4", dia: 5.1894, area: 21.1506 },
    { gauge: "3", dia: 5.8273, area: 26.6705 },
    { gauge: "2", dia: 6.5437, area: 33.6308 },
    { gauge: "1", dia: 7.3481, area: 42.4077 },
    { gauge: "1/0", dia: 8.2515, area: 53.4751 },
    { gauge: "2/0", dia: 9.2658, area: 67.4309 },
    { gauge: "3/0", dia: 10.4049, area: 85.0288 },
    { gauge: "4/0", dia: 11.6840, area: 107.2193 },]

Rating : { gauge : Str, c60 : Dec, c75 : Dec, c90 : Dec, ocpd : Dec }

## NEC Table 310.16 ampacities, in amps, for not more than three
## current-carrying conductors at 30 C ambient, and the 240.4(D) limit on
## the overcurrent device for small conductors (0 where none applies).
copper_ratings : List(Rating)
copper_ratings = [
    { gauge: "14", c60: 15.0, c75: 20.0, c90: 25.0, ocpd: 15.0 },
    { gauge: "12", c60: 20.0, c75: 25.0, c90: 30.0, ocpd: 20.0 },
    { gauge: "10", c60: 30.0, c75: 35.0, c90: 40.0, ocpd: 30.0 },
    { gauge: "8", c60: 40.0, c75: 50.0, c90: 55.0, ocpd: 0.0 },
    { gauge: "6", c60: 55.0, c75: 65.0, c90: 75.0, ocpd: 0.0 },
    { gauge: "4", c60: 70.0, c75: 85.0, c90: 95.0, ocpd: 0.0 },
    { gauge: "3", c60: 85.0, c75: 100.0, c90: 115.0, ocpd: 0.0 },
    { gauge: "2", c60: 95.0, c75: 115.0, c90: 130.0, ocpd: 0.0 },
    { gauge: "1", c60: 110.0, c75: 130.0, c90: 145.0, ocpd: 0.0 },
    { gauge: "1/0", c60: 125.0, c75: 150.0, c90: 170.0, ocpd: 0.0 },
    { gauge: "2/0", c60: 145.0, c75: 175.0, c90: 195.0, ocpd: 0.0 },
    { gauge: "3/0", c60: 165.0, c75: 200.0, c90: 225.0, ocpd: 0.0 },
    { gauge: "4/0", c60: 195.0, c75: 230.0, c90: 260.0, ocpd: 0.0 },
]

aluminium_ratings : List(Rating)
aluminium_ratings = [
    { gauge: "12", c60: 15.0, c75: 20.0, c90: 25.0, ocpd: 15.0 },
    { gauge: "10", c60: 25.0, c75: 30.0, c90: 35.0, ocpd: 25.0 },
    { gauge: "8", c60: 35.0, c75: 40.0, c90: 45.0, ocpd: 0.0 },
    { gauge: "6", c60: 40.0, c75: 50.0, c90: 55.0, ocpd: 0.0 },
    { gauge: "4", c60: 55.0, c75: 65.0, c90: 75.0, ocpd: 0.0 },
    { gauge: "3", c60: 65.0, c75: 75.0, c90: 85.0, ocpd: 0.0 },
    { gauge: "2", c60: 75.0, c75: 90.0, c90: 100.0, ocpd: 0.0 },
    { gauge: "1", c60: 85.0, c75: 100.0, c90: 115.0, ocpd: 0.0 },
    { gauge: "1/0", c60: 100.0, c75: 120.0, c90: 135.0, ocpd: 0.0 },
    { gauge: "2/0", c60: 115.0, c75: 135.0, c90: 150.0, ocpd: 0.0 },
    { gauge: "3/0", c60: 130.0, c75: 155.0, c90: 175.0, ocpd: 0.0 },
    { gauge: "4/0", c60: 150.0, c75: 180.0, c90: 205.0, ocpd: 0.0 },
]

init : U64 -> Model
init = |_seed| {
    input: "",
    result: "",
    saved: [],
    journal: [],
    steps: 0,
    last_msg: "READY awg-wire-drop: try wire awg=12, drop awg=12 i=10 len=15m v=12 or pick i=10 len=15m v=12",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "wire" => calculated(model, cmd)
        "drop" => calculated(model, cmd)
        "pick" => calculated(model, cmd)
        "save" => handle_save(model)
        "clear" => { ..model, input: "", result: "", last_msg: "CLEARED" }
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE awg-wire-drop" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: wire awg=|mm2= [metal=] | drop awg=|mm2= i= len= [v=] [metal=] | pick i= len= v= [max=] [metal=] | save | clear | quit. Lengths take m or ft, a bare number is metres; metal is cu or al."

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
compute = |cmd| match metal(cmd) {
    Err(why) => Err(why)
    Ok(rho) =>
        if cmd.command == "wire" {
            wire_text(cmd, rho)
        } else if cmd.command == "drop" {
            drop_text(cmd, rho)
        } else {
            pick_text(cmd, rho)
        }
}

## The resistivity of `metal=`, copper by default.
metal : Line.Command -> Try(Dec, Str)
metal = |cmd| match Line.param(cmd, "metal") {
    Err(_) => Ok(copper_rho)
    Ok(text) => match lowered(text) {
        "cu" => Ok(copper_rho)
        "copper" => Ok(copper_rho)
        "al" => Ok(aluminium_rho)
        "aluminium" => Ok(aluminium_rho)
        "aluminum" => Ok(aluminium_rho)
        _ => Err("metal=${Line.format_line(text)} must be cu or al")
    }
}

lowered : Str -> Str
lowered = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

Size : { label : Str, gauge : Str, area : Dec, dia : Str }

## The conductor from `awg=` or `mm2=`, one and only one of them.
size : Line.Command -> Try(Size, Str)
size = |cmd| match Line.param(cmd, "awg") {
    Ok(text) =>
        if has(cmd, "mm2") {
            Err("give awg= or mm2=, not both")
        } else {
            match find_gauge(gauge_name(text)) {
                Ok(g) => Ok({ label: "awg=${g.gauge}", gauge: g.gauge, area: g.area, dia: round3(g.dia) })
                Err(_) => Err("awg=${Line.format_line(text)} is not a gauge from 30 to 4/0")
            }
        }
    Err(_) => match Line.param(cmd, "mm2") {
        Err(_) => Err("${cmd.command} needs awg= or mm2=")
        Ok(text) => match Dec.from_str(text) {
            Err(_) => Err("mm2=${Line.format_line(text)} is not a number")
            Ok(area) =>
                if area <= 0.0 or area > 1000.0 {
                    Err("mm2=${Line.format_line(text)} must be above 0 and at most 1000")
                } else {
                    Ok({ label: "mm2=${round3(area)}", gauge: "", area: area, dia: "" })
                }
        }
    }
}

## A gauge written as 0, 00, 000 or 0000 is the same as 1/0 to 4/0.
gauge_name : Str -> Str
gauge_name = |text| match text {
    "0" => "1/0"
    "00" => "2/0"
    "000" => "3/0"
    "0000" => "4/0"
    _ => text
}

find_gauge : Str -> Try(Gauge, [NotFound])
find_gauge = |name| gauge_from(name, 0)

gauge_from : Str, U64 -> Try(Gauge, [NotFound])
gauge_from = |name, idx| match List.get(gauges, idx) {
    Err(_) => Err(NotFound)
    Ok(g) => if g.gauge == name { Ok(g) } else { gauge_from(name, idx + 1) }
}

find_rating : List(Rating), Str -> Try(Rating, [NotFound])
find_rating = |ratings, name| rating_from(ratings, name, 0)

rating_from : List(Rating), Str, U64 -> Try(Rating, [NotFound])
rating_from = |ratings, name, idx| match List.get(ratings, idx) {
    Err(_) => Err(NotFound)
    Ok(r) => if r.gauge == name { Ok(r) } else { rating_from(ratings, name, idx + 1) }
}

## Ohms per kilometre of one conductor.
ohms_per_km : Dec, Dec -> Dec
ohms_per_km = |rho, area| rho * 1000.0 / area

has : Line.Command, Str -> Bool
has = |cmd, key| match Line.param(cmd, key) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

ratings_for : Dec -> List(Rating)
ratings_for = |rho| if rho == copper_rho { copper_ratings } else { aluminium_ratings }

## The table ampacity of a gauge, or why there is none.
ampacity : Dec, Str -> Str
ampacity = |rho, name| match find_rating(ratings_for(rho), name) {
    Err(_) => if name == "" { "ampacity=not tabled for metric sizes" } else { "ampacity=not tabled for awg=${name}" }
    Ok(r) => {
        limit = if r.ocpd == 0.0 { "" } else { " ocpd<=${round3(r.ocpd)} A" }
        "ampacity=${round3(r.c60)}/${round3(r.c75)}/${round3(r.c90)} A at 60/75/90C${limit}"
    }
}

wire_text : Line.Command, Dec -> Try(Str, Str)
wire_text = |cmd, rho| match size(cmd) {
    Err(why) => Err(why)
    Ok(s) => {
        area_text = round3(s.area)
        per_km = round3(ohms_per_km(rho, s.area))
        shape = if s.dia == "" { "area=${area_text} mm2" } else { "area=${area_text} mm2 dia=${s.dia} mm" }
        rated = ampacity(rho, s.gauge)
        Ok("${shape} R=${per_km} ohm/km ${rated}")
    }
}

drop_text : Line.Command, Dec -> Try(Str, Str)
drop_text = |cmd, rho| match size(cmd) {
    Err(why) => Err(why)
    Ok(s) => match required(cmd, "i", amp_units, 10000.0, "10000 A") {
        Err(why) => Err(why)
        Ok(amps) => match required(cmd, "len", length_units, 100000.0, "100000 m") {
            Err(why) => Err(why)
            Ok(metres) => {
                one = rho * metres / s.area * amps
                both = one * 2.0
                one_text = round3(one)
                both_text = round3(both)
                if has(cmd, "v") {
                    match required(cmd, "v", volt_units, 100000.0, "100000 V") {
                        Err(why) => Err(why)
                        Ok(volts) => {
                            one_share = round3(one / volts * 100.0)
                            both_share = round3(both / volts * 100.0)
                            Ok("one-way=${one_text} V (${one_share}%) round-trip=${both_text} V (${both_share}%)")
                        }
                    }
                } else {
                    Ok("one-way=${one_text} V round-trip=${both_text} V")
                }
            }
        }
    }
}

pick_text : Line.Command, Dec -> Try(Str, Str)
pick_text = |cmd, rho| {
    if has(cmd, "awg") or has(cmd, "mm2") {
        Err("pick finds the gauge itself and takes no awg= or mm2=")
    } else {
        match required(cmd, "i", amp_units, 10000.0, "10000 A") {
            Err(why) => Err(why)
            Ok(amps) => match required(cmd, "len", length_units, 100000.0, "100000 m") {
                Err(why) => Err(why)
                Ok(metres) => match required(cmd, "v", volt_units, 100000.0, "100000 V") {
                    Err(why) => Err(why)
                    Ok(volts) => match drop_limit(cmd) {
                        Err(why) => Err(why)
                        Ok(pct) => {
                            allowed = volts * pct / 100.0
                            match thinnest(rho, amps, metres, allowed, 0) {
                                Err(_) => Err("no gauge up to 4/0 keeps the round trip within ${round3(pct)}%")
                                Ok(g) => {
                                    both = rho * metres / g.area * amps * 2.0
                                    both_text = round3(both)
                                    share = round3(both / volts * 100.0)
                                    rated = ampacity(rho, g.gauge)
                                    Ok("awg=${g.gauge} round-trip=${both_text} V (${share}%) ${rated}")
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

## The drop limit in percent from `max=`, or 3.
drop_limit : Line.Command -> Try(Dec, Str)
drop_limit = |cmd| if has(cmd, "max") { required(cmd, "max", percent_units, 100.0, "100%") } else { Ok(3.0) }

## The thinnest gauge, from `idx` on, whose round trip stays within
## `allowed` volts and whose current stays within the 75 C rating of that
## gauge, or of the nearest thicker gauge in the table.
thinnest : Dec, Dec, Dec, Dec, U64 -> Try(Gauge, [NotFound])
thinnest = |rho, amps, metres, allowed, idx| match List.get(gauges, idx) {
    Err(_) => Err(NotFound)
    Ok(g) => {
        within = rho * metres / g.area * amps * 2.0 <= allowed
        if within and amps <= cap_from(ratings_for(rho), idx) {
            Ok(g)
        } else {
            thinnest(rho, amps, metres, allowed, idx + 1)
        }
    }
}

## The 75 C rating of the gauge at `idx`, or of the nearest thicker gauge
## that the table rates.
cap_from : List(Rating), U64 -> Dec
cap_from = |ratings, idx| match List.get(gauges, idx) {
    Err(_) => 0.0
    Ok(g) => match find_rating(ratings, g.gauge) {
        Ok(r) => r.c75
        Err(_) => cap_from(ratings, idx + 1)
    }
}

# --- Reading numbers with units -----------------------------------------------------

Unit : { suffix : Str, scale : Dec }

amp_units : List(Unit)
amp_units = [{ suffix: "ma", scale: 0.001 }, { suffix: "a", scale: 1.0 }, { suffix: "", scale: 1.0 }]

length_units : List(Unit)
length_units = [{ suffix: "ft", scale: 0.3048 }, { suffix: "m", scale: 1.0 }, { suffix: "", scale: 1.0 }]

volt_units : List(Unit)
volt_units = [{ suffix: "v", scale: 1.0 }, { suffix: "", scale: 1.0 }]

percent_units : List(Unit)
percent_units = [{ suffix: "%", scale: 1.0 }, { suffix: "", scale: 1.0 }]

## A value from `key=`, above 0 and at most `high`, or why not.
required : Line.Command, Str, List(Unit), Dec, Str -> Try(Dec, Str)
required = |cmd, key, units, high, high_text| match Line.param(cmd, key) {
    Err(_) => Err("${cmd.command} needs ${key}=")
    Ok(text) => {
        bytes = Str.to_utf8(text)
        unit = first_unit(units, Str.to_utf8(lowered(text)), 0)
        shown = Line.format_line(text)
        match Dec.from_str(Str.from_utf8_lossy(List.take_first(bytes, List.len(bytes) - unit.cut))) {
            Err(_) => Err("${key}=${shown} is not a number")
            Ok(value) => {
                scaled = value * unit.scale
                if scaled <= 0.0 or scaled > high {
                    Err("${key}=${shown} must be above 0 and at most ${high_text}")
                } else {
                    Ok(scaled)
                }
            }
        }
    }
}

## The first unit whose suffix ends the text, longest first in the list.
first_unit : List(Unit), List(U8), U64 -> { cut : U64, scale : Dec }
first_unit = |units, lower, idx| match List.get(units, idx) {
    Err(_) => { cut: 0, scale: 1.0 }
    Ok(u) => {
        tail = Str.to_utf8(u.suffix)
        k = List.len(tail)
        if List.len(lower) > k and List.take_last(lower, k) == tail {
            { cut: k, scale: u.scale }
        } else {
            first_unit(units, lower, idx + 1)
        }
    }
}

# --- Formatting --------------------------------------------------------------------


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
        Ui.page("Wire gauge and voltage drop", [
            Ui.heading(1, "Wire gauge ampacity and voltage-drop calculator"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Input", [Ui.list("unordered", [Ui.item_text("wire awg=12"), Ui.item_text("drop awg=12 i=10 len=15m v=12"), Ui.item_text("pick i=10 len=15m v=12 max=3"), Ui.item_text("wire mm2=2.5 metal=al")])]),
            Ui.panel("Result", [Ui.list("unordered", [Ui.item_text(result_line(model))])]),
            Ui.panel("Saved", [Ui.list("ordered", List.map(saved_lines(model), Ui.item_text))]),
            Ui.status_bar_text("awg-wire-drop", "WIRE saved=${U64.to_str(List.len(model.saved))} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Wire gauge and voltage drop", root, [
        Ui.action("save", "save", "Save"),
        Ui.action("clear", "clear", "Clear"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(saved_lines(model), |l| "  saved ${l}")
    Line.format_lines(List.append(List.concat(["WIRE ${result_line(model)}"], body), model.last_msg))
}
# --- Records, snapshot, restore -------------------------------------------------
# --- Records, snapshot, restore -------------------------------------------------

entry_json : Entry -> RocJson
entry_json = |e| RocJson.Object([
    { key: "input", value: RocJson.String(e.input) },
    { key: "result", value: RocJson.String(e.result) },
])

records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("awg-wire-drop") },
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
    { key: "v", value: RocJson.String("AWG1") },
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
        if json_str_or(obj, "v", "") != "AWG1" {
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
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY awg-wire-drop")),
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

# The issue's golden fixture: 12 AWG copper at 10 A over 15 m one way drops
# about 0.78 V, about 6.5% of 12 V. By hand: 0.017241 * 15 / 3.3088 * 10.
expect {
    m = play(init(0), ["drop awg=12 i=10 len=15m v=12"])
    m.result == "one-way=0.782 V (6.513%) round-trip=1.563 V (13.027%)"
    and m.last_msg == m.result
    and m.input == "drop awg=12 i=10 len=15m v=12"
    and m.steps == 1
}

# Without a supply there are no percentages; units are optional.
expect play(init(0), ["drop awg=12 i=10 len=15"]).result == "one-way=0.782 V round-trip=1.563 V"
expect play(init(0), ["drop awg=12 i=10A len=15M"]).result == "one-way=0.782 V round-trip=1.563 V"
expect play(init(0), ["drop awg=12 i=500mA len=15m"]).result == "one-way=0.039 V round-trip=0.078 V"
expect play(init(0), ["drop awg=12 i=10 len=15ft v=12V"]).result == "one-way=0.238 V (1.985%) round-trip=0.476 V (3.971%)"
expect play(init(0), ["drop awg=10 i=20 len=30 v=120 metal=al"]).result == "one-way=3.223 V (2.686%) round-trip=6.447 V (5.372%)"
expect play(init(0), ["drop mm2=2.5 i=10 len=15 v=12"]).result == "one-way=1.034 V (8.621%) round-trip=2.069 V (17.241%)"

# A gauge lookup gives size, resistance and the NEC 310.16 ampacity.
expect play(init(0), ["wire awg=12"]).result == "area=3.309 mm2 dia=2.053 mm R=5.211 ohm/km ampacity=20/25/30 A at 60/75/90C ocpd<=20 A"
expect play(init(0), ["wire awg=14"]).result == "area=2.081 mm2 dia=1.628 mm R=8.285 ohm/km ampacity=15/20/25 A at 60/75/90C ocpd<=15 A"
expect play(init(0), ["wire awg=8"]).result == "area=8.366 mm2 dia=3.264 mm R=2.061 ohm/km ampacity=40/50/55 A at 60/75/90C"
expect play(init(0), ["wire awg=4/0"]).result == "area=107.219 mm2 dia=11.684 mm R=0.161 ohm/km ampacity=195/230/260 A at 60/75/90C"
expect play(init(0), ["wire awg=0000"]).result == play(init(0), ["wire awg=4/0"]).result
expect play(init(0), ["wire awg=30"]).result == "area=0.051 mm2 dia=0.255 mm R=338.723 ohm/km ampacity=not tabled for awg=30"
expect play(init(0), ["wire awg=12 metal=al"]).result == "area=3.309 mm2 dia=2.053 mm R=8.542 ohm/km ampacity=15/20/25 A at 60/75/90C ocpd<=15 A"
expect play(init(0), ["wire awg=14 metal=Aluminum"]).result == "area=2.081 mm2 dia=1.628 mm R=13.583 ohm/km ampacity=not tabled for awg=14"
expect play(init(0), ["wire mm2=2.5"]).result == "area=2.5 mm2 R=6.896 ohm/km ampacity=not tabled for metric sizes"
expect play(init(0), ["wire mm2=2.5 metal=al"]).result == "area=2.5 mm2 R=11.306 ohm/km ampacity=not tabled for metric sizes"

# Pick finds the thinnest gauge within the drop limit and the 75 C rating.
expect play(init(0), ["pick i=10 len=15m v=12"]).result == "awg=5 round-trip=0.308 V (2.57%) ampacity=not tabled for awg=5"
expect play(init(0), ["pick i=10 len=15m v=12 max=5%"]).result == "awg=7 round-trip=0.49 V (4.086%) ampacity=not tabled for awg=7"
expect play(init(0), ["pick i=100 len=1 v=12"]).result == "awg=3 round-trip=0.129 V (1.077%) ampacity=85/100/115 A at 60/75/90C"
expect play(init(0), ["pick i=20 len=30 v=120 max=3 metal=al"]).result == "awg=7 round-trip=3.215 V (2.679%) ampacity=not tabled for awg=7"
expect play(init(0), ["pick i=200 len=100 v=12"]).last_msg == "ERROR: no gauge up to 4/0 keeps the round trip within 3%"

# Bad input is refused with a reason and changes nothing.
expect {
    m0 = play(init(0), ["drop awg=12 i=10 len=15m v=12"])
    m1 = play(m0, ["drop awg=13.5 i=10 len=15"])
    m1.result == m0.result and m1.last_msg == "ERROR: awg=13.5 is not a gauge from 30 to 4/0" and m1.steps == 2
}
expect play(init(0), ["drop awg=12 i=ten len=15"]).last_msg == "ERROR: i=ten is not a number"
expect play(init(0), ["drop awg=12 len=15"]).last_msg == "ERROR: drop needs i="
expect play(init(0), ["drop awg=12 i=10"]).last_msg == "ERROR: drop needs len="
expect play(init(0), ["drop i=10 len=15"]).last_msg == "ERROR: drop needs awg= or mm2="
expect play(init(0), ["drop awg=12 mm2=2.5 i=10 len=15"]).last_msg == "ERROR: give awg= or mm2=, not both"
expect play(init(0), ["drop awg=12 i=0 len=15"]).last_msg == "ERROR: i=0 must be above 0 and at most 10000 A"
expect play(init(0), ["drop awg=12 i=-2 len=15"]).last_msg == "ERROR: i=-2 must be above 0 and at most 10000 A"
expect play(init(0), ["drop awg=12 i=10 len=15mm"]).last_msg == "ERROR: len=15mm is not a number"
expect play(init(0), ["drop awg=12 i=10 len=15 v=0"]).last_msg == "ERROR: v=0 must be above 0 and at most 100000 V"
expect play(init(0), ["wire awg=12 metal=gold"]).last_msg == "ERROR: metal=gold must be cu or al"
expect play(init(0), ["wire mm2=0"]).last_msg == "ERROR: mm2=0 must be above 0 and at most 1000"
expect play(init(0), ["wire mm2=big"]).last_msg == "ERROR: mm2=big is not a number"
expect play(init(0), ["pick awg=12 i=10 len=15 v=12"]).last_msg == "ERROR: pick finds the gauge itself and takes no awg= or mm2="
expect play(init(0), ["pick i=10 len=15"]).last_msg == "ERROR: pick needs v="
expect play(init(0), ["pick i=10 len=15 v=12 max=150"]).last_msg == "ERROR: max=150 must be above 0 and at most 100%"
expect play(init(0), ["fly"]).last_msg == "ERROR: unknown_command fly"
expect play(init(0), [""]).steps == 0

# Save keeps results, clear empties the current one, and save needs one.
expect {
    m = play(init(0), ["wire awg=12", "save", "drop awg=12 i=10 len=15m v=12", "save"])
    List.len(m.saved) == 2
    and m.last_msg == "SAVED 2: drop awg=12 i=10 len=15m v=12"
    and saved_lines(m) == ["1. wire awg=12 -> area=3.309 mm2 dia=2.053 mm R=5.211 ohm/km ampacity=20/25/30 A at 60/75/90C ocpd<=20 A", "2. drop awg=12 i=10 len=15m v=12 -> one-way=0.782 V (6.513%) round-trip=1.563 V (13.027%)"]
}
expect play(init(0), ["save"]).last_msg == "ERROR: nothing_to_save"
expect {
    m = play(init(0), ["wire awg=12", "clear"])
    m.result == "" and m.input == "" and m.last_msg == "CLEARED"
}
expect {
    full = List.fold(seq(50), play(init(0), ["wire awg=12"]), |acc, _i| update(acc, 1, "save"))
    List.len(full.saved) == 50 and play(full, ["save"]).last_msg == "ERROR: saved_list_full 50"
}

# Snapshot and restore round-trip, working every result out again.
expect {
    m = play(init(0), ["wire awg=12", "save", "pick i=10 len=15m v=12"])
    r = restore(snapshot(m))
    r.input == m.input and r.result == m.result and r.saved == m.saved and r.steps == m.steps and r.last_msg == m.last_msg and view(r) == view(m)
}
expect restore("not json").steps == 0
expect restore("{\"v\":\"OTHER\"}").result == ""
expect restore("{\"v\":\"AWG1\",\"input\":\"wire awg=99\",\"saved\":[],\"journal\":[],\"steps\":3,\"last_msg\":\"x\"}").steps == 0
expect restore("{\"v\":\"AWG1\",\"input\":\"\",\"saved\":[\"wire awg=99\"],\"journal\":[],\"steps\":3,\"last_msg\":\"x\"}").steps == 0

# The stdio view lists the result and saved entries, then the message.
expect {
    m = play(init(0), ["wire awg=12", "save"])
    Str.starts_with(stdio_view(m), "WIRE wire awg=12 -> area=3.309 mm2")
    and Str.contains(stdio_view(m), "  saved 1. wire awg=12 ->")
}
expect Str.contains(view(init(0)), "Wire gauge and voltage drop")
expect Str.contains(records(play(init(0), ["wire awg=12"])), "\"app_id\":\"awg-wire-drop\"")
