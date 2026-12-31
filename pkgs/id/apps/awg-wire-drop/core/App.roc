import kit.Commands
import kit.Panel
import lib.Ui
import lib.RocJson
import primitives.OptionalCap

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


## Area in hundredths of mm²; resistance in nΩ per metre at 20°C; NEC 310.16
## ampacities at 60, 75 and 90°C, with 0 where the table has no entry.
Size : { label : Str, area : U64, copper : U64, aluminium : U64, copper_amps : List(U64), aluminium_amps : List(U64) }

## Thinnest first. Resistance follows the AWG diameter formula and
## 100% IACS copper (58 MS/m); aluminium is 61% IACS.
awg : List(Size)
awg = [
    { label: "18 AWG", area: 82, copper: 20948236, aluminium: 34341370, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "16 AWG", area: 131, copper: 13174475, aluminium: 21597500, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "14 AWG", area: 208, copper: 8285509, aluminium: 13582801, copper_amps: [15, 20, 25], aluminium_amps: [0, 0, 0] },
    { label: "12 AWG", area: 331, copper: 5210808, aluminium: 8542308, copper_amps: [20, 25, 30], aluminium_amps: [15, 20, 25] },
    { label: "10 AWG", area: 526, copper: 3277109, aluminium: 5372310, copper_amps: [30, 35, 40], aluminium_amps: [25, 30, 35] },
    { label: "8 AWG", area: 837, copper: 2060994, aluminium: 3378679, copper_amps: [40, 50, 55], aluminium_amps: [35, 40, 45] },
    { label: "6 AWG", area: 1330, copper: 1296172, aluminium: 2124872, copper_amps: [55, 65, 75], aluminium_amps: [40, 50, 55] },
    { label: "4 AWG", area: 2115, copper: 815171, aluminium: 1336345, copper_amps: [70, 85, 95], aluminium_amps: [55, 65, 75] },
    { label: "3 AWG", area: 2667, copper: 646460, aluminium: 1059770, copper_amps: [85, 100, 115], aluminium_amps: [65, 75, 85] },
    { label: "2 AWG", area: 3363, copper: 512666, aluminium: 840436, copper_amps: [95, 115, 130], aluminium_amps: [75, 90, 100] },
    { label: "1 AWG", area: 4241, copper: 406562, aluminium: 666496, copper_amps: [110, 130, 145], aluminium_amps: [85, 100, 115] },
    { label: "1/0 AWG", area: 5348, copper: 322419, aluminium: 528555, copper_amps: [125, 150, 170], aluminium_amps: [100, 120, 135] },
    { label: "2/0 AWG", area: 6743, copper: 255690, aluminium: 419163, copper_amps: [145, 175, 195], aluminium_amps: [115, 135, 150] },
    { label: "3/0 AWG", area: 8503, copper: 202771, aluminium: 332412, copper_amps: [165, 200, 225], aluminium_amps: [130, 155, 175] },
    { label: "4/0 AWG", area: 10722, copper: 160805, aluminium: 263614, copper_amps: [195, 230, 260], aluminium_amps: [150, 180, 205] },
]

metric : List(Size)
metric = [
    { label: "0.75 mm²", area: 75, copper: 22988506, aluminium: 37686075, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "1 mm²", area: 100, copper: 17241379, aluminium: 28264556, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "1.5 mm²", area: 150, copper: 11494253, aluminium: 18843037, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "2.5 mm²", area: 250, copper: 6896552, aluminium: 11305822, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "4 mm²", area: 400, copper: 4310345, aluminium: 7066139, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "6 mm²", area: 600, copper: 2873563, aluminium: 4710759, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "10 mm²", area: 1000, copper: 1724138, aluminium: 2826456, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "16 mm²", area: 1600, copper: 1077586, aluminium: 1766535, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "25 mm²", area: 2500, copper: 689655, aluminium: 1130582, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "35 mm²", area: 3500, copper: 492611, aluminium: 807559, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "50 mm²", area: 5000, copper: 344828, aluminium: 565291, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "70 mm²", area: 7000, copper: 246305, aluminium: 403779, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "95 mm²", area: 9500, copper: 181488, aluminium: 297522, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
    { label: "120 mm²", area: 12000, copper: 143678, aluminium: 235538, copper_amps: [0, 0, 0], aluminium_amps: [0, 0, 0] },
]

## Lengths in mm, current in mA, voltage in mV, limit in tenths of a percent.
Model : { size : [NoSize, Picked(Size)], metal : [Copper, Aluminium], run : U64, current : U64, volts : U64, most : U64, message : Str, ok : Bool, game_level : U64, game_score : U64, game_lives : U64, game_tries : U64, game_status : U64, game_hints : U64, game_streak : U64, game_pick : U64, game_variant : U64, game_debt : U64, game_tier : U64, game_prev_pick : U64 }

title = "Wire Gauge Ampacity & Voltage-Drop Calculator"
app_id = "awg-wire-drop"
help = "Enter wire <gauge> like wire 12 or wire 4/0 for AWG, or wire 2.5mm2 for metric, then run <metres> (or run 50ft) one way, current <amps> and volts <supply>. Also metal copper|aluminium and max <percent> for the drop to size for. Resistance is at 20°C. Challenge: play starts 8 rounds; guess <n> or a bare number answers, + / - and up / down move the pick, undo swaps the pick back (never refunds a try, life or hint debt), hint costs 15 debt deducted from awards, next restarts after a win (harder tier) or loss (eased tier), quit leaves. The Buttons row in the view lists exactly the commands live right now; typing a label verbatim, in any case or [brackets], does the same thing."
arcade_idle = "Challenge: type play for 8 rounds, guess the exact answer, hint costs 15 debt, next restarts (win escalates, loss eases)."

## State-aware verbatim deck: every label is exactly a typed command that
## works in this state, on buttons, text box and terminal alike.
buttons_line : Model -> Str
buttons_line = |model| if model.game_status == 1 {
    "Buttons: [+] [-] [up] [down] [guess] [hint] [undo] [score] [quit]"
} else if model.game_status == 2 or model.game_status == 3 {
    "Buttons: [next] [score] [reset]"
} else {
    "Buttons: [play] [score] [example] [help]"
}

limit : U64
limit = 512

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    chosen = match model.size {
        NoSize => "12 AWG"
        Picked(size) => size.label
    }
    # Put the active choice first for renderers which default to option zero.
    sizes = List.concat(awg, metric)
    others = List.keep_if(sizes, |s| s.label != chosen)
    options = List.prepend(List.map(others, |s| { value: s.label, label: s.label }), { value: chosen, label: chosen })
    metal = metal_name(model.metal)
    other = if model.metal == Copper { "aluminium" } else { "copper" }
    calculator = Ui.form("calculate", [
        Ui.choice_field("Wire size", "wire", options, chosen),
        Ui.choice_field("Metal", "metal", [{ value: metal, label: metal }, { value: other, label: other }], metal),
        Ui.field("text", "One-way run (m or append ft)", "run", if model.run == 0 { "15" } else { thousandths(model.run) }),
        Ui.field("text", "Current (A)", "current", if model.current == 0 { "10" } else { thousandths(model.current) }),
        Ui.field("text", "Supply (V)", "volts", thousandths(model.volts)),
        Ui.field("text", "Maximum drop (%)", "max", tenths_text(model.most)),
        Ui.button("calculate", "Calculate"),
    ])
    results = List.map(lines(model), |line| Ui.text(line))
    rows = if model.ok {
        List.append(results, Ui.text(model.message))
    } else if List.is_empty(results) {
        [Ui.alert("error", model.message)]
    } else {
        List.concat([Ui.alert("error", model.message), Ui.heading(2, "Previous result")], results)
    }
    # Mid-round the form is hidden too: a preset calculator must not sit
    # next to the round as an oracle. Setup is kept, results return after.
    body = if model.game_status == 1 { rows } else { List.prepend(rows, calculator) }
    actions = if model.game_status == 1 {
        [Ui.action("plus", "+", "+"), Ui.action("minus", "-", "-"), Ui.action("up", "up", "up"), Ui.action("down", "down", "down"), Ui.action("guess", "guess", "guess"), Ui.action("hint", "hint", "hint"), Ui.action("undo", "undo", "undo"), Ui.action("score", "score", "score"), Ui.action("quit", "quit", "quit")]
    } else if model.game_status == 2 or model.game_status == 3 {
        [Ui.action("next", "next", "next"), Ui.action("score", "score", "score"), Ui.action("reset", "reset", "reset")]
    } else {
        [Ui.action("play", "play", "play"), Ui.action("score", "score", "score"), Ui.action("example", "example", "example"), Ui.action("help", "help", "help")]
    }
    Ui.render_json(Ui.doc(title, Ui.document([Ui.page(title, body)]), actions))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |seed| { size: NoSize, metal: Copper, run: 0, current: 0, volts: 12000, most: 30, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: seed % 3, game_debt: 0, game_tier: 1, game_prev_pick: 1 }

update : Model, U64, Str -> Model
update = |model, _pid, raw| if Str.starts_with(raw, "{") and Str.count_utf8_bytes(raw) <= limit {
    match RocJson.decode(raw) {
        Ok(doc) => calculate(model, doc)
        Err(_) => Commands.fail(model, "ERROR: invalid calculation request; nothing changed.")
    }
} else {
    update_line(model, raw)
}

value_of : RocJson, Str -> Str
value_of = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(text) => text
        Err(_) => ""
    }
    Err(_) => ""
}

calculate : Model, RocJson -> Model
calculate = |model, doc| if model.game_status == 1 {
    Commands.fail(model, "NOTICE: ${paused_text(model)}")
} else {
    values = match RocJson.get(doc, "values") {
        Ok(fields) => fields
        Err(_) => RocJson.Null
    }
    label = value_of(values, "wire")
    if value_of(doc, "form_id") != "calculate" or value_of(doc, "action_id") != "calculate" or value_of(doc, "kind") != "submit" {
        Commands.fail(model, "ERROR: invalid calculation request; nothing changed.")
    } else {
        match List.find_first(List.concat(awg, metric), |s| s.label == label) {
            Err(_) => Commands.fail(model, "ERROR: choose a wire size; nothing changed.")
            Ok(size) => {
                # Reuse the command validators. Commit only if all fields pass.
                start = { ..model, size: Picked(size), ok: Bool.True }
                candidate = List.fold(["metal", "run", "current", "volts", "max"], start, |state, key| {
                    if state.ok { apply(state, [key, Str.trim(value_of(values, key))]) } else { state }
                })
                if candidate.ok { candidate } else { Commands.fail(model, candidate.message) }
            }
        }
    }
}

update_line : Model, Str -> Model
update_line = |model, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "ERROR: use at most 512 bytes; nothing consumed. Enter help for an example.")
    Multiline => Commands.fail(model, "ERROR: enter one command at a time; nothing consumed.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => reset_model(model)
    Example => example_model(model)
    Submit(words) => apply(model, words)
}

## Reset clears only the campaign; the calculator setup the player typed
## (size, metal, run, current, volts, max), the seed variant, the tier and
## any unpaid hint debt survive it - resetting never forgives debt.
reset_model : Model -> Model
reset_model = |model| { ..model, game_level: 0, game_score: 0, game_lives: lives_for(model.game_tier), game_tries: tries_for(model.game_tier), game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_prev_pick: 1, ok: Bool.True, message: "Challenge reset; calculator setup kept${debt_note(model)}. Type play for a new campaign, or keep calculating." }

example_model : Model -> Model
example_model = |model| if model.game_status == 1 { Commands.fail(model, "NOTICE: ${paused_text(model)}") } else { List.fold([["wire", "12"], ["run", "15"], ["current", "10"], ["volts", "12"]], { ..init(0), game_variant: model.game_variant, game_debt: model.game_debt, game_tier: model.game_tier, game_lives: lives_for(model.game_tier), game_tries: tries_for(model.game_tier) }, apply) }

debt_note : Model -> Str
debt_note = |model| if model.game_debt > 0 { "; hint debt ${model.game_debt.to_str()} still owed" } else { "" }

## Commands are case-insensitive on every surface (buttons, text box and
## terminal all land here): PLAY, Guess 20, WIRE 12AWG and RUN 50FT work.
## Bracketed button labels typed back ([play], [guess] 20), guess=20 /
## guess:20 and aliases canonicalise to the same
## command; a refusal consumes no try, life, score or debt.
lower_word : Str -> Str
lower_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

clean_word : Str -> Str
clean_word = |word| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(lower_word(word)), |b| b != 91 and b != 93 and b != 40 and b != 41 and b != 123 and b != 125))

alias_word : Str -> Str
alias_word = |word| match word {
    "begin" => "play"
    "plus" => "+"
    "minus" => "-"
    "submit" => "guess"
    "commit" => "guess"
    "h" => "hint"
    _ => word
}

canonical : List(Str) -> List(Str)
canonical = |raw_words| {
    words = List.map(raw_words, |w| alias_word(clean_word(w)))
    match words {
        [first] if Str.contains(first, "=") => Str.split_on(first, "=")
        [first] if Str.contains(first, ":") => Str.split_on(first, ":")
        _ => words
    }
}

apply : Model, List(Str) -> Model
apply = |model, raw_words| apply_words(model, canonical(raw_words))

apply_words : Model, List(Str) -> Model
apply_words = |model, words| if model.game_status == 1 and List.contains(["wire", "metal", "run", "current", "volts", "max"], List.get(words, 0) ?? "") {
    Commands.fail(model, "NOTICE: ${paused_text(model)}")
} else match words {
    ["play"] => challenge_route(model, words)
    ["start"] => challenge_route(model, words)
    ["next"] => challenge_route(model, words)
    ["again"] => challenge_route(model, words)
    ["hint"] => challenge_route(model, words)
    ["clue"] => challenge_route(model, words)
    ["score"] => challenge_route(model, words)
    ["quit"] => challenge_route(model, words)
    ["stop"] => challenge_route(model, words)
    ["+"] => challenge_route(model, words)
    ["-"] => challenge_route(model, words)
    ["up"] => challenge_route(model, words)
    ["down"] => challenge_route(model, words)
    ["more"] => challenge_route(model, words)
    ["less"] => challenge_route(model, words)
    ["undo"] => challenge_route(model, words)
    ["enter"] => challenge_route(model, words)
    ["go"] => challenge_route(model, words)
    ["guess"] => challenge_route(model, words)
    ["guess", _] => challenge_route(model, words)
    ["answer"] => challenge_route(model, words)
    ["answer", _] => challenge_route(model, words)
    ["wire", text] => pick(model, text)
    ["wire", text, metal_text] => match metal_of(metal_text) {
        Ok(metal) => {
            proposed = pick({ ..model, metal }, text)
            if proposed.ok { proposed } else { Commands.fail(model, proposed.message) }
        }
        Err(e) => Commands.fail(model, "ERROR: ${e}")
    }
    ["metal", metal_text] => match metal_of(metal_text) {
        Ok(metal) => Commands.succeed({ ..model, metal }, "Using ${metal_name(metal)}.")
        Err(e) => Commands.fail(model, "ERROR: ${e}")
    }
    ["run", text] => match length_of(text) {
        Ok(mm) => Commands.succeed({ ..model, run: mm }, "The run is ${thousandths(mm)} m one way.")
        Err(e) => Commands.fail(model, "ERROR: ${e}")
    }
    ["current", text] => match scaled(strip_unit(text, ["A", "a"]), 3) {
        Ok(ma) if ma >= 1 and ma <= 200000 => Commands.succeed({ ..model, current: ma }, "Current ${thousandths(ma)} A.")
        _ => Commands.fail(model, "ERROR: Give the current in amps from 0.001 to 200, like current 10.")
    }
    ["volts", text] => match scaled(strip_unit(text, ["V", "v"]), 3) {
        Ok(mv) if mv >= 1000 and mv <= 1000000 => Commands.succeed({ ..model, volts: mv }, "Supply ${thousandths(mv)} V.")
        _ => Commands.fail(model, "ERROR: Give the supply in volts from 1 to 1000, like volts 12.")
    }
    ["max", text] => match scaled(strip_unit(text, ["%"]), 1) {
        Ok(tenths) if tenths >= 1 and tenths <= 500 => Commands.succeed({ ..model, most: tenths }, "Sizing for a drop of at most ${tenths_text(tenths)}% out and back.")
        _ => Commands.fail(model, "ERROR: Give max a percentage from 0.1 to 50 with one decimal, like max 3.")
    }
    ["help"] => { ..model, ok: Bool.True, message: help }
    ["reset"] => reset_model(model)
    ["example"] => example_model(model)
    ["restart"] => challenge_route(model, ["next"])
    ["retry"] => challenge_route(model, ["next"])
    _ => challenge_fallback(model, words)
}

metal_of : Str -> Try([Copper, Aluminium], Str)
metal_of = |text| match text {
    "copper" => Ok(Copper)
    "cu" => Ok(Copper)
    "aluminium" => Ok(Aluminium)
    "aluminum" => Ok(Aluminium)
    "al" => Ok(Aluminium)
    _ => Err("Choose copper or aluminium.")
}

metal_name : [Copper, Aluminium] -> Str
metal_name = |metal| match metal {
    Copper => "copper"
    Aluminium => "aluminium"
}

pick : Model, Str -> Model
pick = |model, text| match size_of(text) {
    Ok(size) => Commands.succeed({ ..model, size: Picked(size) }, "${size.label} ${metal_name(model.metal)}.")
    Err(_) => Commands.fail(model, "ERROR: ${quoted(text)} is not a size here. Use AWG 18 to 4/0, like 12 or 1/0, or mm² 0.75 to 120, like 2.5mm2.")
}

## 12, 12awg, 4/0, 0000, 2.5mm2 or 2.5mm².
size_of : Str -> Try(Size, [Unknown])
size_of = |text| {
    bare = Str.from_utf8_lossy(List.keep_if(Str.to_utf8(text), |b| b < 128))
    metric_text = if Str.ends_with(bare, "mm2") { Ok(Str.from_utf8_lossy(List.drop_last(Str.to_utf8(bare), 3))) } else if Str.ends_with(bare, "mm") { Ok(Str.from_utf8_lossy(List.drop_last(Str.to_utf8(bare), 2))) } else { Err(None) }
    match metric_text {
        Ok(number) => found(List.find_first(metric, |s| s.label == "${number} mm²"))
        Err(_) => {
            gauge = if Str.ends_with(bare, "awg") { Str.from_utf8_lossy(List.drop_last(Str.to_utf8(bare), 3)) } else { bare }
            named = match gauge {
                "0" => "1/0"
                "00" => "2/0"
                "000" => "3/0"
                "0000" => "4/0"
                _ => gauge
            }
            found(List.find_first(awg, |s| s.label == "${named} AWG"))
        }
    }
}

found : Try(Size, [NotFound]) -> Try(Size, [Unknown])
found = |result| match result {
    Ok(size) => Ok(size)
    Err(_) => Err(Unknown)
}

# --- Parsing ---

strip_unit : Str, List(Str) -> Str
strip_unit = |text, units| match List.find_first(units, |unit| Str.ends_with(text, unit)) {
    Ok(unit) => Str.from_utf8_lossy(List.drop_last(Str.to_utf8(text), Str.count_utf8_bytes(unit)))
    Err(_) => text
}

digits_of : List(U8) -> Try(U64, [Invalid])
digits_of = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 9 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

power : U64 -> U64
power = |n| if n == 0 { 1 } else { 10 * power(n - 1) }

scaled : Str, U64 -> Try(U64, [Invalid])
scaled = |text, places| match Str.split_on(text, ".") {
    [whole] => match digits_of(Str.to_utf8(whole)) {
        Ok(n) => Ok(n * power(places))
        Err(e) => Err(e)
    }
    [whole, part] => {
        fraction = Str.to_utf8(part)
        if List.len(fraction) > places or List.is_empty(fraction) {
            Err(Invalid)
        } else {
            match (digits_of(Str.to_utf8(whole)), digits_of(fraction)) {
                (Ok(w), Ok(f)) => Ok(w * power(places) + f * power(places - List.len(fraction)))
                _ => Err(Invalid)
            }
        }
    }
    _ => Err(Invalid)
}

## Metres, or feet with ft, to millimetres; 1 ft is exactly 304.8 mm.
length_of : Str -> Try(U64, Str)
length_of = |text| {
    feet = Str.ends_with(text, "ft")
    number = strip_unit(text, ["ft", "m"])
    problem = "Give the one-way run from 0.1 to 300 m with up to three decimals, like run 15 or run 50ft."
    match scaled(number, 3) {
        Ok(value) => {
            mm = if feet { rounded(value * 3048, 10000) } else { value }
            if mm >= 100 and mm <= 300000 { Ok(mm) } else { Err(problem) }
        }
        Err(_) => Err(problem)
    }
}

quoted : Str -> Str
quoted = |text| "'${text}'"

# --- Formatting ---

rounded : U64, U64 -> U64
rounded = |n, by| (n * 2 + by) // (2 * by)

## Thousandths with trailing zeros dropped: 15000 is 15 and 1500 is 1.5.
thousandths : U64 -> Str
thousandths = |n| {
    part = n % 1000
    whole = (n // 1000).to_str()
    if part == 0 {
        whole
    } else if part % 100 == 0 {
        "${whole}.${(part // 100).to_str()}"
    } else if part % 10 == 0 {
        pad = if part < 100 { "0" } else { "" }
        "${whole}.${pad}${(part // 10).to_str()}"
    } else {
        pad = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
        "${whole}.${pad}${part.to_str()}"
    }
}

## Exactly three decimals.
three : U64 -> Str
three = |n| {
    part = n % 1000
    pad = if part < 10 { "00" } else if part < 100 { "0" } else { "" }
    "${(n // 1000).to_str()}.${pad}${part.to_str()}"
}

## Exactly two decimals.
two : U64 -> Str
two = |n| {
    part = n % 100
    pad = if part < 10 { "0" } else { "" }
    "${(n // 100).to_str()}.${pad}${part.to_str()}"
}

## Exactly one decimal.
tenths_text : U64 -> Str
tenths_text = |n| "${(n // 10).to_str()}.${(n % 10).to_str()}"

# --- Results ---

resistance : Model, Size -> U64
resistance = |model, size| match model.metal {
    Copper => size.copper
    Aluminium => size.aluminium
}

ratings : Model, Size -> List(U64)
ratings = |model, size| match model.metal {
    Copper => size.copper_amps
    Aluminium => size.aluminium_amps
}

## The largest breaker NEC 240.4(D) allows on the smallest conductors.
breaker : Model, Size -> Try(U64, [None])
breaker = |model, size| match (model.metal, size.label) {
    (Copper, "14 AWG") => Ok(15)
    (Copper, "12 AWG") => Ok(20)
    (Copper, "10 AWG") => Ok(30)
    (Aluminium, "12 AWG") => Ok(15)
    (Aluminium, "10 AWG") => Ok(25)
    _ => Err(None)
}

rating_lines : Model, Size -> List(Str)
rating_lines = |model, size| match ratings(model, size) {
    [low, middle, high] if low > 0 => {
        table = "Ampacity (NEC 310.16, 30°C ambient, up to 3 conductors): ${low.to_str()} A at 60°C, ${middle.to_str()} A at 75°C, ${high.to_str()} A at 90°C"
        protect = match breaker(model, size) {
            Ok(amps) => ["Overcurrent protection at most ${amps.to_str()} A (NEC 240.4(D))"]
            Err(_) => []
        }
        amps_text = thousandths(model.current)
        check = if model.current == 0 {
            []
        } else if model.current <= low * 1000 {
            ["${amps_text} A is within the 60°C rating."]
        } else if model.current <= middle * 1000 {
            ["${amps_text} A needs 75°C insulation and terminals."]
        } else if model.current <= high * 1000 {
            ["${amps_text} A needs 90°C insulation; most terminals are rated 75°C, so size up."]
        } else {
            ["${amps_text} A is more than this wire is rated for."]
        }
        List.concat(List.prepend(protect, table), check)
    }
    _ => ["NEC 310.16 gives no ampacity for ${size.label} ${metal_name(model.metal)}."]
}

## Volts × 10¹⁵ dropped by one conductor of the run.
drop_of : Model, Size -> U64
drop_of = |model, size| resistance(model, size) * model.current * model.run

drop_line : Model, Str, U64 -> Str
drop_line = |model, lead, product| "${lead} ${three(rounded(product, 1000000000000))} V (${tenths_text(rounded(product, 1000000000 * model.volts))}% of ${thousandths(model.volts)} V)"

## The thinnest size of the same kind whose drop out and back stays in the limit.
advice : Model, Size -> Str
advice = |model, size| {
    family = if Str.ends_with(size.label, "AWG") { awg } else { metric }
    allowed = model.volts * model.most * 1000000000
    match List.find_first(family, |s| 2 * resistance(model, s) * model.current * model.run <= allowed) {
        Ok(fit) => "For at most ${tenths_text(model.most)}% out and back, use ${fit.label} or thicker."
        Err(_) => "No size here keeps the drop out and back within ${tenths_text(model.most)}%; shorten the run or raise the voltage."
    }
}

lines : Model -> List(Str)
lines = |model| if model.game_status == 1 {
    # Results hidden mid-round: a preset calculator is not an oracle.
    List.concat(["Calculator paused during the round (setup kept, results hidden)."], challenge_lines(model))
} else {
    List.concat(calculator_lines(model), challenge_lines(model))
}

calculator_lines : Model -> List(Str)
calculator_lines = |model| match model.size {
    NoSize => []
    Picked(size) => {
        ohms = resistance(model, size)
        head = "${size.label} ${metal_name(model.metal)}: ${two(size.area)} mm², ${three(rounded(ohms, 1000))} mΩ/m at 20°C"
        product = drop_of(model, size)
        drops = if model.run == 0 or model.current == 0 {
            ["Enter run and current for the voltage drop."]
        } else {
            [
                drop_line(model, "Over ${thousandths(model.run)} m at ${thousandths(model.current)} A, one conductor drops", product),
                drop_line(model, "Out and back (${thousandths(2 * model.run)} m of wire), the circuit drops", 2 * product),
                advice(model, size),
            ]
        }
        List.concat(List.prepend(rating_lines(model, size), head), drops)
    }
}

# --- Challenge mode ---
## Eight escalating rounds over this calculator's own tables and formulas.
## Guess the exact whole-number answer: three tries a round, three lives a
## campaign, hints shave the award, streaks raise it. Status: 0 idle,
## 1 playing, 2 won, 3 lost. The calculator pauses while a round is live.
## Three seed variants (init seed % 3; variant 0 is the original set, so
## legacy snapshots and seed 0 play exactly as before). Restarting after a
## win/loss, or quitting, advances the variant, so a memorised answer set
## does not simply replay. Hints give the method and inputs, never the
## rounded result itself.
challenge_prompt : U64, U64 -> Str
challenge_prompt = |variant, level| if variant == 1 {
    if level == 1 { "10 AWG copper: NEC 310.16 ampacity at 60°C, in whole amps?" } else if level == 2 { "12 AWG aluminium: resistance at 20°C in whole mΩ/m, rounded?" } else if level == 3 { "14 AWG copper, 5 A over 10 m one way: one conductor drops how many whole mV, rounded?" } else if level == 4 { "That run out and back on a 24 V supply: drop in tenths of a percent, rounded (35 means 3.5%)?" } else if level == 5 { "8 AWG copper, 30 A, 20 m one way: out-and-back drop in whole mV, rounded?" } else if level == 6 { "10 AWG aluminium, 20 A, 15 m one way: out-and-back drop in whole mV, rounded?" } else if level == 7 { "2 AWG copper, 80 A, 40 m one way: out-and-back drop in whole mV, rounded?" } else if level == 8 { "4 AWG aluminium, 50 A, 30 m one way: out-and-back drop in whole mV, rounded?" } else { "No round." }
} else if variant == 2 {
    if level == 1 { "8 AWG aluminium: NEC 310.16 ampacity at 60°C, in whole amps?" } else if level == 2 { "10 AWG copper: resistance at 20°C in whole mΩ/m, rounded?" } else if level == 3 { "10 AWG aluminium, 10 A over 20 m one way: one conductor drops how many whole mV, rounded?" } else if level == 4 { "That run out and back on a 48 V supply: drop in tenths of a percent, rounded (45 means 4.5%)?" } else if level == 5 { "6 AWG copper, 40 A, 30 m one way: out-and-back drop in whole mV, rounded?" } else if level == 6 { "8 AWG aluminium, 25 A, 20 m one way: out-and-back drop in whole mV, rounded?" } else if level == 7 { "1/0 AWG copper, 100 A, 50 m one way: out-and-back drop in whole mV, rounded?" } else if level == 8 { "2 AWG aluminium, 60 A, 25 m one way: out-and-back drop in whole mV, rounded?" } else { "No round." }
} else {
    if level == 1 { "12 AWG copper: NEC 310.16 ampacity at 60°C, in whole amps?" } else if level == 2 { "14 AWG copper: resistance at 20°C in whole mΩ/m, rounded?" } else if level == 3 { "12 AWG copper, 10 A over 15 m one way: one conductor drops how many whole mV, rounded?" } else if level == 4 { "That run out and back on a 12 V supply: drop in tenths of a percent, rounded (130 means 13.0%)?" } else if level == 5 { "10 AWG copper, 20 A, 25 m one way: out-and-back drop in whole mV, rounded?" } else if level == 6 { "12 AWG aluminium, 15 A, 20 m one way: out-and-back drop in whole mV, rounded?" } else if level == 7 { "4 AWG copper, 60 A, 50 m one way: out-and-back drop in whole mV, rounded?" } else if level == 8 { "8 AWG aluminium, 30 A, 35 m one way: out-and-back drop in whole mV, rounded?" } else { "No round." }
}

challenge_answer : U64, U64 -> U64
challenge_answer = |variant, level| if variant == 1 {
    if level == 1 { 30 } else if level == 2 { 9 } else if level == 3 { 414 } else if level == 4 { 35 } else if level == 5 { 2473 } else if level == 6 { 3223 } else if level == 7 { 3281 } else if level == 8 { 4009 } else { 0 }
} else if variant == 2 {
    if level == 1 { 35 } else if level == 2 { 3 } else if level == 3 { 1074 } else if level == 4 { 45 } else if level == 5 { 3111 } else if level == 6 { 3379 } else if level == 7 { 3224 } else if level == 8 { 2521 } else { 0 }
} else {
    if level == 1 { 20 } else if level == 2 { 8 } else if level == 3 { 782 } else if level == 4 { 130 } else if level == 5 { 3277 } else if level == 6 { 5125 } else if level == 7 { 4891 } else if level == 8 { 7095 } else { 0 }
}

challenge_hint : U64, U64 -> Str
challenge_hint = |variant, level| if variant == 1 {
    if level == 1 { "First NEC 310.16 column for 10 AWG copper." } else if level == 2 { "Aluminium resistance is copper divided by 0.61; 12 AWG copper is 5.211 mΩ/m." } else if level == 3 { "8.286 mΩ/m x 5 A x 10 m, in mV." } else if level == 4 { "Double the one-way drop, divide by 24 V, then express it in tenths of a percent." } else if level == 5 { "2.061 mΩ/m x 30 A x 40 m of wire." } else if level == 6 { "Aluminium is 5.372 mΩ/m here; x 20 A x 30 m of wire." } else if level == 7 { "0.513 mΩ/m x 80 A x 80 m of wire." } else if level == 8 { "Aluminium is 1.336 mΩ/m here; x 50 A x 60 m of wire." } else { "No hint." }
} else if variant == 2 {
    if level == 1 { "First NEC 310.16 column for 8 AWG aluminium." } else if level == 2 { "10 AWG copper area is 5.26 mm²; resistance falls as area rises from 12 AWG at 5.211 mΩ/m." } else if level == 3 { "Aluminium is 5.372 mΩ/m here; x 10 A x 20 m, in mV." } else if level == 4 { "Double the one-way drop, divide by 48 V, then express it in tenths of a percent." } else if level == 5 { "1.296 mΩ/m x 40 A x 60 m of wire." } else if level == 6 { "Aluminium is 3.379 mΩ/m here; x 25 A x 40 m of wire." } else if level == 7 { "0.322 mΩ/m x 100 A x 100 m of wire." } else if level == 8 { "Aluminium is 0.840 mΩ/m here; x 60 A x 50 m of wire." } else { "No hint." }
} else {
    if level == 1 { "First NEC 310.16 column for 12 AWG copper." } else if level == 2 { "14 AWG copper area is 2.08 mm²; resistance rises as area falls from 12 AWG at 5.211 mΩ/m." } else if level == 3 { "5.211 mΩ/m x 10 A x 15 m, in mV." } else if level == 4 { "Double the one-way drop, divide by 12 V, then express it in tenths of a percent." } else if level == 5 { "3.277 mΩ/m x 20 A x 50 m of wire." } else if level == 6 { "Aluminium is 8.542 mΩ/m here; x 15 A x 40 m of wire." } else if level == 7 { "0.815 mΩ/m x 60 A x 100 m of wire." } else if level == 8 { "Aluminium is 3.379 mΩ/m here; x 30 A x 70 m of wire." } else { "No hint." }
}

paused_text : Model -> Str
paused_text = |model| "the calculator is paused during round ${model.game_level.to_str()}/8 - guess, hint, or quit first; nothing consumed."

## Tier: 0 eased (4 lives, 4 tries, grade capped at B), 1 normal
## (3/3, the legacy game), 2 (3 lives, 2 tries), 3 (2/2), 4 (2 lives,
## 1 try). Winning escalates a tier, losing eases one; quit/reset keep
## the tier. Higher tiers pay +10 per tier above normal per round, the
## eased tier pays 15 less, so no tier beats the 2020 perfect score.
lives_for : U64 -> U64
lives_for = |tier| if tier == 0 { 4 } else if tier >= 3 { 2 } else { 3 }

tries_for : U64 -> U64
tries_for = |tier| if tier == 0 { 4 } else if tier >= 4 { 1 } else if tier >= 2 { 2 } else { 3 }

tier_note : U64 -> Str
tier_note = |tier| if tier == 0 { "eased tier (4 lives, 4 tries, grade capped at B)" } else { "tier ${tier.to_str()} (${lives_for(tier).to_str()} lives, ${tries_for(tier).to_str()} tries a round)" }

## Perfect normal play scores 2020; grades reward first-try streaks and
## no hints. An eased-tier win caps at B however clean it was.
challenge_grade : Model -> Str
challenge_grade = |model| if model.game_status == 2 {
    if model.game_score >= 1700 and model.game_tier >= 1 { "S" } else if model.game_score >= 1300 and model.game_tier >= 1 { "A" } else if model.game_score >= 900 { "B" } else { "C" }
} else if model.game_level >= 7 {
    "D"
} else {
    "F"
}

challenge_score_text : Model -> Str
challenge_score_text = |model| if model.game_status == 1 {
    "Score: ${model.game_score.to_str()}  Round: ${model.game_level.to_str()}/8  Lives: ${model.game_lives.to_str()}  Tries: ${model.game_tries.to_str()}  Streak: ${model.game_streak.to_str()}  Pick: ${model.game_pick.to_str()}  Tier: ${model.game_tier.to_str()}  Debt: ${model.game_debt.to_str()}"
} else if model.game_status == 2 {
    "YOU WIN! Final score: ${model.game_score.to_str()}  Grade: ${challenge_grade(model)}  Lives left: ${model.game_lives.to_str()}${debt_note(model)}. Type next to play again a tier harder."
} else if model.game_status == 3 {
    "GAME OVER at round ${model.game_level.to_str()}/8. Final score: ${model.game_score.to_str()}  Grade: ${challenge_grade(model)}${debt_note(model)}. Type next to retry a tier easier."
} else {
    "No game running. Type play to start the 8-round challenge (${tier_note(model.game_tier)}${debt_note(model)})."
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| if model.game_status == 0 {
    [buttons_line(model), arcade_idle]
} else if model.game_status == 1 {
    danger = if model.game_lives == 1 or model.game_tries == 1 { ["DANGER: last ${if model.game_lives == 1 { "life" } else { "try" }} - a wrong guess costs ${if model.game_tries == 1 { "a life" } else { "a try" }}!"] } else { [] }
    List.concat([buttons_line(model), "GOAL round ${model.game_level.to_str()}/8: ${challenge_prompt(model.game_variant, model.game_level)}", challenge_score_text(model), "Guess with guess <n> or a bare number; + / - moves the pick by 1, up / down by 10, guess commits it, undo swaps the pick back."], danger)
} else {
    [buttons_line(model), challenge_score_text(model)]
}

challenge_start : Model -> Model
challenge_start = |model| {
    variant = if model.game_status == 2 or model.game_status == 3 { (model.game_variant + 1) % 3 } else { model.game_variant }
    tier = if model.game_status == 2 { if model.game_tier >= 4 { 4 } else { model.game_tier + 1 } } else if model.game_status == 3 { if model.game_tier == 0 { 0 } else { model.game_tier - 1 } } else { model.game_tier }
    started = { ..model, game_variant: variant, game_tier: tier, game_level: 1, game_score: 0, game_lives: lives_for(tier), game_tries: tries_for(tier), game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, game_prev_pick: 1, ok: Bool.True }
    { ..started, message: "Round 1/8 (${tier_note(tier)}${debt_note(started)}): ${challenge_prompt(variant, 1)} Guess the exact whole number." }
}

challenge_quit : Model -> Model
challenge_quit = |model| if model.game_status == 0 {
    Commands.fail(model, "NOTICE: no game running; nothing consumed. Type play to start the 8-round challenge.")
} else {
    { ..model, game_variant: (model.game_variant + 1) % 3, game_level: 0, game_score: 0, game_lives: lives_for(model.game_tier), game_tries: tries_for(model.game_tier), game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_prev_pick: 1, ok: Bool.True, message: "Left the challenge at round ${model.game_level.to_str()}/8 with score ${model.game_score.to_str()}${debt_note(model)}. Type play to start again, or use the calculator." }
}

## One hint per round, 15 debt, deducted from the next awards (a round
## still pays at least 10; leftover debt carries). Debt survives undo,
## reset, quit and restart, and is capped at 120 so it cannot farm.
challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |model| if model.game_status != 1 {
    Commands.fail(model, "NOTICE: no round live; nothing consumed. Type play to start the challenge.")
} else if model.game_hints >= 1 {
    Commands.succeed(model, "Hint already shown this round (15 debt already counted, no extra charge): ${challenge_hint(model.game_variant, model.game_level)}")
} else if model.game_debt >= 120 {
    Commands.fail(model, "NOTICE: hint debt is capped at 120; earn it down before another hint. Nothing consumed.")
} else {
    { ..model, game_hints: 1, game_debt: model.game_debt + 15, ok: Bool.True, message: "Hint (+15 debt, deducted from awards): ${challenge_hint(model.game_variant, model.game_level)}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |model, step, up| if model.game_status != 1 {
    Commands.fail(model, "NOTICE: no round live; nothing consumed. Type play to start the challenge.")
} else {
    pick_now = if up { if model.game_pick + step > 999999999 { 999999999 } else { model.game_pick + step } } else if model.game_pick > step { model.game_pick - step } else { 1 }
    { ..model, game_pick: pick_now, game_prev_pick: model.game_pick, ok: Bool.True, message: "Pick: ${pick_now.to_str()}. Type guess to commit it, undo to swap back, or + / - to move it." }
}

## Undo swaps the pick with the previous pick only. It never refunds a
## try, a life, score or hint debt, so it cannot oracle a guess away.
challenge_undo : Model -> Model
challenge_undo = |model| if model.game_status != 1 {
    Commands.fail(model, "NOTICE: no round live; nothing consumed. Type play to start the challenge.")
} else {
    { ..model, game_pick: model.game_prev_pick, game_prev_pick: model.game_pick, ok: Bool.True, message: "Pick back to ${model.game_prev_pick.to_str()} (undo refunds no try, life or hint debt)." }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |model, guess| {
    if model.game_status != 1 {
        Commands.fail(model, "NOTICE: no round live; nothing consumed. Type play to start the challenge, then guess <n>.")
    } else if guess == challenge_answer(model.game_variant, model.game_level) {
        tries_paid = if model.game_tries > 3 { 3 } else { model.game_tries }
        base_award = 60 + 20 * tries_paid + 10 * model.game_level + 25 * model.game_streak
        award = if model.game_tier == 0 { base_award - 15 } else { base_award + 10 * (model.game_tier - 1) }
        paid = if award > model.game_debt + 10 { award - model.game_debt } else { 10 }
        debt_left = model.game_debt - (award - paid)
        score = model.game_score + paid
        if model.game_level >= 8 {
            final = { ..model, game_score: score, game_debt: debt_left, game_status: 2, game_streak: model.game_streak + 1, game_pick: guess, game_prev_pick: model.game_pick, ok: Bool.True }
            { ..final, message: "Correct! +${paid.to_str()} points${debt_note(final)}. YOU WIN! Final score: ${score.to_str()}  Grade: ${challenge_grade(final)}. Type next to play again a tier harder." }
        } else {
            next_level = model.game_level + 1
            { ..model, game_level: next_level, game_score: score, game_debt: debt_left, game_tries: tries_for(model.game_tier), game_hints: 0, game_streak: model.game_streak + 1, game_pick: 1, game_prev_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points${if debt_left > 0 { " (hint debt ${debt_left.to_str()} carried)" } else { "" }}. Round ${next_level.to_str()}/8: ${challenge_prompt(model.game_variant, next_level)}" }
        }
    } else {
        answer = challenge_answer(model.game_variant, model.game_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if model.game_tries > 1 {
            tries = model.game_tries - 1
            { ..model, game_tries: tries, game_pick: guess, game_prev_pick: model.game_pick, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            # The round's hint stays shown (and its debt owed): losing a
            # life neither re-charges nor forgives it.
            { ..model, game_lives: lives, game_tries: tries_for(model.game_tier), game_streak: 0, game_pick: 1, game_prev_pick: 1, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed, answer withheld until the campaign ends. ${lives.to_str()} lives left; same round again: ${challenge_prompt(model.game_variant, model.game_level)}" }
        } else {
            final = { ..model, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_pick: guess, game_prev_pick: model.game_pick, ok: Bool.True }
            { ..final, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${model.game_score.to_str()}  Grade: ${challenge_grade(final)}${debt_note(final)}. Type next to retry a tier easier." }
        }
    }
}

## A typed guess must be a whole number from 1; a bad one costs no try.
challenge_guess_text : Model, Str -> Model
challenge_guess_text = |model, text| match digits_of(Str.to_utf8(text)) {
    Ok(n) if n >= 1 => challenge_guess(model, n)
    _ => Commands.fail(model, "ERROR: guess a whole number from 1, like guess 20; no try consumed.")
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| match List.get(words, 0) ?? "" {
    "play" => if model.game_status == 1 { Commands.fail(model, "NOTICE: finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Nothing consumed.") } else { challenge_start(model) }
    "start" => if model.game_status == 1 { Commands.fail(model, "NOTICE: finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Nothing consumed.") } else { challenge_start(model) }
    "next" => if model.game_status == 1 { Commands.fail(model, "NOTICE: finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Next restarts after a win or loss; nothing consumed.") } else { challenge_start(model) }
    "again" => if model.game_status == 1 { Commands.fail(model, "NOTICE: finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Nothing consumed.") } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "clue" => challenge_hint_cmd(model)
    "undo" => challenge_undo(model)
    "score" => Commands.succeed(model, challenge_score_text(model))
    "quit" => challenge_quit(model)
    "stop" => challenge_quit(model)
    "+" => challenge_adjust(model, 1, Bool.True)
    "more" => challenge_adjust(model, 1, Bool.True)
    "up" => challenge_adjust(model, 10, Bool.True)
    "-" => challenge_adjust(model, 1, Bool.False)
    "less" => challenge_adjust(model, 1, Bool.False)
    "down" => challenge_adjust(model, 10, Bool.False)
    "guess" => match List.get(words, 1) {
        Ok(text) => challenge_guess_text(model, text)
        Err(_) => challenge_guess(model, model.game_pick)
    }
    "answer" => match List.get(words, 1) {
        Ok(text) => challenge_guess_text(model, text)
        Err(_) => challenge_guess(model, model.game_pick)
    }
    "enter" => challenge_guess(model, model.game_pick)
    "go" => challenge_guess(model, model.game_pick)
    _ => Commands.fail(model, "ERROR: unknown command; nothing consumed. ${help}")
}

## Anything else: a bare number guesses while a round is live, other words
## meet the pause; idle, an ERROR refusal naming the help.
challenge_fallback : Model, List(Str) -> Model
challenge_fallback = |model, words| match words {
    [text] if model.game_status == 1 => match digits_of(Str.to_utf8(text)) {
        Ok(n) if n >= 1 => challenge_guess(model, n)
        _ => Commands.fail(model, "NOTICE: ${paused_text(model)}")
    }
    _ => if List.contains(["play", "start", "next", "again", "restart", "retry", "hint", "clue", "undo", "score", "quit", "stop", "guess", "answer", "wire", "metal", "run", "current", "volts", "max", "help", "reset", "example"], List.get(words, 0) ?? "") {
        Commands.fail(model, "ERROR: that command takes different arguments; nothing consumed. ${help}")
    } else if model.game_status == 1 {
        Commands.fail(model, "NOTICE: ${paused_text(model)}")
    } else {
        Commands.fail(model, "ERROR: unknown command; nothing consumed. ${help}")
    }
}

# --- Snapshots ---

## Challenge state rides as a tenth line. A default idle state (variant 0,
## no debt, normal tier) is byte-for-byte the legacy nine-line form, so
## legacy snapshots restore idle. Older game lines still restore: eight
## fields (no variant) and nine fields (variant, no debt/tier/prev-pick)
## default to variant 0 / debt 0 / tier 1 / prev-pick 1. The current line
## appends debt, tier and prev-pick. The message is stored, so the
## canonical-form check below compares the whole state exactly.
snapshot : Model -> Str
snapshot = |model| snapshot_form(model, 2)

snapshot_form : Model, U64 -> Str
snapshot_form = |model, form| {
    size_line = match model.size {
        NoSize => "wire none"
        Picked(size) => "wire ${size.label}"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    base = ["awg-wire-drop 1", size_line, "metal ${metal_name(model.metal)}", "run ${model.run.to_str()}", "current ${model.current.to_str()}", "volts ${model.volts.to_str()}", "max ${model.most.to_str()}", ok_line, "message ${model.message}"]
    core_game = "game ${model.game_level.to_str()} ${model.game_score.to_str()} ${model.game_lives.to_str()} ${model.game_tries.to_str()} ${model.game_status.to_str()} ${model.game_hints.to_str()} ${model.game_streak.to_str()} ${model.game_pick.to_str()}"
    game_line = if form == 0 { core_game } else if form == 1 { "${core_game} ${model.game_variant.to_str()}" } else { "${core_game} ${model.game_variant.to_str()} ${model.game_debt.to_str()} ${model.game_tier.to_str()} ${model.game_prev_pick.to_str()}" }
    default_idle = model.game_status == 0 and model.game_variant == 0 and model.game_debt == 0 and model.game_tier == 1
    Str.join_with(if form == 2 and default_idle { base } else { List.append(base, game_line) }, "\n")
}

Game : { level : U64, score : U64, lives : U64, tries : U64, status : U64, hints : U64, streak : U64, pick : U64, variant : U64, debt : U64, tier : U64, prev_pick : U64 }

idle_game : Game
idle_game = { level: 0, score: 0, lives: 3, tries: 3, status: 0, hints: 0, streak: 0, pick: 1, variant: 0, debt: 0, tier: 1, prev_pick: 1 }

## Best score reachable before a round: perfect normal rounds pay
## 130, 165, 200, 235, 270, 305, 340, 375 (no tier pays more overall).
max_before : U64 -> U64
max_before = |level| if level <= 1 { 0 } else if level == 2 { 130 } else if level == 3 { 295 } else if level == 4 { 495 } else if level == 5 { 730 } else if level == 6 { 1000 } else if level == 7 { 1305 } else { 1645 }

## Reachable-state bounds, not just ranges: one hint a round, debt capped
## at 120 (and at least 15 while a hint is showing), score between the
## 10-a-round floor and the perfect-play ceiling for the rounds done,
## lives/tries within the tier, a live streak shorter than its round, a
## win only on round 8, a loss with no lives/tries/streak. Forged wins,
## scores and debt outside what play can reach are rejected (restore
## falls back to a fresh idle model).
game_plausible : Game -> Bool
game_plausible = |g| g.variant <= 2 and g.tier <= 4 and g.debt <= 120 and g.hints <= 1 and (g.hints == 0 or g.debt >= 15) and g.pick >= 1 and g.pick <= 999999999 and g.prev_pick >= 1 and g.prev_pick <= 999999999 and ((g.status == 0 and g.level == 0 and g.score == 0 and g.lives == lives_for(g.tier) and g.tries == tries_for(g.tier) and g.hints == 0 and g.streak == 0 and g.pick == 1 and g.prev_pick == 1) or (g.level >= 1 and g.level <= 8 and g.status >= 1 and g.status <= 3 and g.streak <= 8 and g.lives <= lives_for(g.tier) and g.tries <= tries_for(g.tier) and ((g.status == 1 and g.lives >= 1 and g.tries >= 1 and g.streak < g.level and g.score >= 10 * (g.level - 1) and g.score <= max_before(g.level)) or (g.status == 2 and g.level == 8 and g.lives >= 1 and g.tries >= 1 and g.streak >= 1 and g.score >= 80 and g.score <= 2020) or (g.status == 3 and g.lives == 0 and g.tries == 0 and g.streak == 0 and g.score >= 10 * (g.level - 1) and g.score <= max_before(g.level)))))

game_of : Str -> Try(Game, [Invalid])
game_of = |line| match Str.split_on(line, " ") {
    ["game", a, b, c, d, e, f, g, h] => match (digits_of(Str.to_utf8(a)), digits_of(Str.to_utf8(b)), digits_of(Str.to_utf8(c)), digits_of(Str.to_utf8(d)), digits_of(Str.to_utf8(e)), digits_of(Str.to_utf8(f)), digits_of(Str.to_utf8(g)), digits_of(Str.to_utf8(h))) {
        (Ok(level), Ok(score), Ok(lives), Ok(tries), Ok(status), Ok(hints), Ok(streak), Ok(pick_val)) => {
            game = { level, score, lives, tries, status, hints, streak, pick: pick_val, variant: 0, debt: if hints == 1 { 15 } else { 0 }, tier: 1, prev_pick: 1 }
            if game_plausible(game) { Ok(game) } else { Err(Invalid) }
        }
        _ => Err(Invalid)
    }
    ["game", a, b, c, d, e, f, g, h, i] => match (digits_of(Str.to_utf8(a)), digits_of(Str.to_utf8(b)), digits_of(Str.to_utf8(c)), digits_of(Str.to_utf8(d)), digits_of(Str.to_utf8(e)), digits_of(Str.to_utf8(f)), digits_of(Str.to_utf8(g)), digits_of(Str.to_utf8(h)), digits_of(Str.to_utf8(i))) {
        (Ok(level), Ok(score), Ok(lives), Ok(tries), Ok(status), Ok(hints), Ok(streak), Ok(pick_val), Ok(variant)) => {
            game = { level, score, lives, tries, status, hints, streak, pick: pick_val, variant, debt: if hints == 1 { 15 } else { 0 }, tier: 1, prev_pick: 1 }
            if game_plausible(game) { Ok(game) } else { Err(Invalid) }
        }
        _ => Err(Invalid)
    }
    ["game", a, b, c, d, e, f, g, h, i, j, k, l] => match (digits_of(Str.to_utf8(a)), digits_of(Str.to_utf8(b)), digits_of(Str.to_utf8(c)), digits_of(Str.to_utf8(d)), digits_of(Str.to_utf8(e)), digits_of(Str.to_utf8(f)), digits_of(Str.to_utf8(g)), digits_of(Str.to_utf8(h)), digits_of(Str.to_utf8(i)), digits_of(Str.to_utf8(j)), digits_of(Str.to_utf8(k)), digits_of(Str.to_utf8(l))) {
        (Ok(level), Ok(score), Ok(lives), Ok(tries), Ok(status), Ok(hints), Ok(streak), Ok(pick_val), Ok(variant), Ok(debt), Ok(tier), Ok(prev_pick)) => {
            game = { level, score, lives, tries, status, hints, streak, pick: pick_val, variant, debt, tier, prev_pick }
            if game_plausible(game) { Ok(game) } else { Err(Invalid) }
        }
        _ => Err(Invalid)
    }
    _ => Err(Invalid)
}

## A stored message may not claim an ending the state did not reach.
message_plausible : Str, U64 -> Bool
message_plausible = |line, status| (status == 2 or !Str.contains(line, "YOU WIN")) and (status == 3 or !Str.contains(line, "GAME OVER"))

restore : Str -> Model
restore = |text| {
    rebuilt = match Str.split_on(text, "\n") {
        ["awg-wire-drop 1", size_line, metal_line, run_line, current_line, volts_line, max_line, ok_line, message_line] =>
            rebuild(size_line, metal_line, run_line, current_line, volts_line, max_line, ok_line, message_line, idle_game)
        ["awg-wire-drop 1", size_line, metal_line, run_line, current_line, volts_line, max_line, ok_line, message_line, game_line] => match game_of(game_line) {
            Ok(game) => rebuild(size_line, metal_line, run_line, current_line, volts_line, max_line, ok_line, message_line, game)
            Err(e) => Err(e)
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot(state) == text or (state.game_tier == 1 and state.game_prev_pick == 1 and (state.game_debt == 0 or (state.game_hints == 1 and state.game_debt == 15)) and snapshot_form(state, 1) == text) or (state.game_variant == 0 and state.game_tier == 1 and (state.game_debt == 0 or (state.game_hints == 1 and state.game_debt == 15)) and state.game_prev_pick == 1 and snapshot_form(state, 0) == text) => state
        _ => init(0)
    }
}

rebuild : Str, Str, Str, Str, Str, Str, Str, Str, Game -> Try(Model, [Invalid])
rebuild = |size_line, metal_line, run_line, current_line, volts_line, max_line, ok_line, message_line, game| {
    chosen = if size_line == "wire none" {
        Ok(NoSize)
    } else {
        match List.find_first(List.concat(awg, metric), |s| "wire ${s.label}" == size_line) {
            Ok(size) => Ok(Picked(size))
            Err(_) => Err(Invalid)
        }
    }
    metal = match metal_line {
        "metal copper" => Ok(Copper)
        "metal aluminium" => Ok(Aluminium)
        _ => Err(Invalid)
    }
    match (chosen, metal, field(run_line, "run "), field(current_line, "current "), field(volts_line, "volts "), field(max_line, "max ")) {
        (Ok(s), Ok(m), Ok(r), Ok(c), Ok(v), Ok(x)) if (r == 0 or (r >= 100 and r <= 300000)) and c <= 200000 and v >= 1000 and v <= 1000000 and x >= 1 and x <= 500 and (ok_line == "ok 1" or ok_line == "ok 0") and Str.starts_with(message_line, "message ") and message_plausible(message_line, game.status) =>
            Ok({ size: s, metal: m, run: r, current: c, volts: v, most: x, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)), game_level: game.level, game_score: game.score, game_lives: game.lives, game_tries: game.tries, game_status: game.status, game_hints: game.hints, game_streak: game.streak, game_pick: game.pick, game_variant: game.variant, game_debt: game.debt, game_tier: game.tier, game_prev_pick: game.prev_pick })
        _ => Err(Invalid)
    }
}

field : Str, Str -> Try(U64, [Invalid])
field = |line, prefix| {
    if Str.starts_with(line, prefix) {
        digits_of(List.drop_first(Str.to_utf8(line), Str.count_utf8_bytes(prefix)))
    } else {
        Err(Invalid)
    }
}

# --- Tests ---

enter : Model, List(Str) -> Model
enter = |model, commands| List.fold(commands, model, |m, command| update(m, 1, command))

fixture = update(init(0), 1, "example")

# The issue's run: 12 AWG copper, 10 A over 15 m one way on 12 V.
expect lines(fixture) == [
    "12 AWG copper: 3.31 mm², 5.211 mΩ/m at 20°C",
    "Ampacity (NEC 310.16, 30°C ambient, up to 3 conductors): 20 A at 60°C, 25 A at 75°C, 30 A at 90°C",
    "Overcurrent protection at most 20 A (NEC 240.4(D))",
    "10 A is within the 60°C rating.",
    "Over 15 m at 10 A, one conductor drops 0.782 V (6.5% of 12 V)",
    "Out and back (30 m of wire), the circuit drops 1.563 V (13.0% of 12 V)",
    "For at most 3.0% out and back, use 4 AWG or thicker.",
    buttons_line(fixture),
    arcade_idle,
]
expect List.take_first(lines(enter(fixture, ["wire 2.5mm2 aluminium", "current 16", "volts 230", "run 50ft"])), 5) == [
    "2.5 mm² aluminium: 2.50 mm², 11.306 mΩ/m at 20°C",
    "NEC 310.16 gives no ampacity for 2.5 mm² aluminium.",
    "Over 15.24 m at 16 A, one conductor drops 2.757 V (1.2% of 230 V)",
    "Out and back (30.48 m of wire), the circuit drops 5.514 V (2.4% of 230 V)",
    "For at most 3.0% out and back, use 2.5 mm² or thicker.",
]
expect List.get(lines(update(fixture, 1, "wire 0000")), 0) == Ok("4/0 AWG copper: 107.22 mm², 0.161 mΩ/m at 20°C")
expect List.get(lines(enter(fixture, ["metal al", "current 18"])), 3) == Ok("18 A needs 75°C insulation and terminals.")
expect List.get(lines(enter(fixture, ["current 28"])), 3) == Ok("28 A needs 90°C insulation; most terminals are rated 75°C, so size up.")
expect List.get(lines(enter(fixture, ["wire 18", "current 200", "run 300"])), 4) == Ok("No size here keeps the drop out and back within 3.0%; shorten the run or raise the voltage.")
expect lines(update(init(0), 1, "wire 14awg")) == [
    "14 AWG copper: 2.08 mm², 8.286 mΩ/m at 20°C",
    "Ampacity (NEC 310.16, 30°C ambient, up to 3 conductors): 15 A at 60°C, 20 A at 75°C, 25 A at 90°C",
    "Overcurrent protection at most 15 A (NEC 240.4(D))",
    "Enter run and current for the voltage drop.",
    buttons_line(init(0)),
    arcade_idle,
]

# Typed errors leave the inputs alone.
expect update(fixture, 1, "wire 13").message == "ERROR: '13' is not a size here. Use AWG 18 to 4/0, like 12 or 1/0, or mm² 0.75 to 120, like 2.5mm2."
expect update(fixture, 1, "run 301").message == "ERROR: Give the one-way run from 0.1 to 300 m with up to three decimals, like run 15 or run 50ft."
expect update(fixture, 1, "wire 12 gold").message == "ERROR: Choose copper or aluminium."
expect List.all(["wire 13 aluminium", "run 1m5", "current 1A0", "volts 1V2", "max 3%%", "wire 3mm2", "run 0", "run x", "current 0", "current 201", "volts 0.5", "volts 2000", "max 0", "max 60", "metal tin", "nonsense"], |command| {
    after_state = update(fixture, 1, command)
    !after_state.ok and after_state.metal == fixture.metal and after_state.size == fixture.size and after_state.run == fixture.run and after_state.current == fixture.current and after_state.volts == fixture.volts
})

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect {
    busy = enter(fixture, ["wire 2.5mm2 aluminium", "current 16.5", "volts 230", "run 50ft", "max 5", "volts x"])
    restore(snapshot(busy)) == busy
}
expect restore(snapshot(init(0))) == init(0)
expect restore("awg-wire-drop 1\nwire 13 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage hi") == init(0)

# Challenge: a full winning campaign, a losing one, hint/quit/snapshot.
expect {
    won = enter(init(0), ["play", "guess 20", "guess 8", "guess 782", "guess 130", "guess 3277", "guess 5125", "guess 4891", "guess 7095"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(won.message, "YOU WIN")
    and enter(won, ["next"]).game_level == 1 and enter(won, ["next"]).game_score == 0
}
expect enter(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect {
    lost = enter(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    lost.game_status == 3 and lost.game_lives == 0 and Str.contains(lost.message, "GAME OVER")
    and enter(lost, ["again"]).game_status == 1 and enter(lost, ["again"]).game_lives == 4
}
expect {
    hinted = enter(init(0), ["play", "hint", "guess 20"])
    plain = enter(init(0), ["play", "guess 20"])
    hinted.game_hints == 0 and hinted.game_score + 15 == plain.game_score and hinted.game_level == 2
}
expect {
    left = enter(fixture, ["play", "guess 20", "quit"])
    left.game_status == 0 and update(left, 1, "wire 14").ok
}
expect {
    paused = enter(fixture, ["play", "wire 14"])
    !paused.ok and paused.size == fixture.size and paused.game_status == 1 and Str.contains(paused.message, "paused during round 1/8")
}
expect {
    picked = enter(init(0), ["play", "up", "+", "-", "down"])
    picked.game_pick == 1 and enter(picked, ["guess"]).game_tries == 2
}
expect {
    near = enter(init(0), ["play", "19"])
    near.game_tries == 2 and Str.contains(near.message, "Close! 19 is too low")
    and Str.contains(enter(near, ["guess 21"]).message, "Close! 21 is too high")
    and Str.contains(view(enter(near, ["guess 21"])), "DANGER")
}
expect {
    mid = enter(fixture, ["play", "guess 20", "hint"])
    restore(snapshot(mid)) == mid and restore(snapshot(mid)).game_status == 1 and restore(snapshot(mid)).game_level == 2
}
expect {
    legacy = "awg-wire-drop 1\nwire 12 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage hi"
    restore(legacy).game_status == 0 and snapshot(restore(legacy)) == legacy
}
# Legacy 9-line snapshots (no challenge line) still restore.
expect restore("awg-wire-drop 1\nwire 12 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage Supply 12 V.") == fixture
expect Str.contains(view(update(init(0), 1, "play")), "GOAL round 1/8")
expect Str.contains(view(init(0)), "[play]") and Str.contains(view(enter(init(0), ["play"])), "[guess]") and Str.contains(view(enter(init(0), ["play"])), "[hint]") and Str.contains(view(enter(init(0), ["play"])), "[undo]")
expect List.contains(lines(init(0)), "Buttons: [play] [score] [example] [help]") and Str.contains(view(init(0)), "Buttons: [play] [score] [example] [help]")
expect {
    won = enter(init(0), ["PLAY", "Guess 20", "GUESS 8", "guess 782", "guess 130", "guess 3277", "guess 5125", "guess 4891", "guess 7095"])
    won.game_status == 2 and won.game_score == 2020 and Str.contains(won.message, "Grade: S")
    and enter(won, ["NEXT"]).game_variant == 1 and Str.contains(enter(won, ["next"]).message, "10 AWG copper")
}
expect {
    won1 = enter(init(1), ["play", "guess 30", "guess 9", "guess 414", "guess 35", "guess 2473", "guess 3223", "guess 3281", "guess 4009"])
    won1.game_status == 2 and won1.game_score == 2020 and restore(snapshot(won1)) == won1
}
expect {
    won2 = enter(init(2), ["play", "guess 35", "guess 3", "guess 1074", "guess 45", "guess 3111", "guess 3379", "guess 3224", "guess 2521"])
    won2.game_status == 2 and won2.game_score == 2020
}
expect {
    lost = enter(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    lost.game_status == 3 and Str.contains(lost.message, "Grade: F") and enter(lost, ["RETRY"]).game_variant == 1
}
expect {
    failed = enter(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"])
    failed.game_lives == 2 and !Str.contains(failed.message, "answer was 20") and Str.contains(failed.message, "answer withheld")
}
expect {
    twice = enter(init(0), ["play", "hint", "HINT", "guess 20"])
    plain = enter(init(0), ["play", "guess 20"])
    twice.game_score + 15 == plain.game_score and Str.contains(enter(init(0), ["play", "hint", "hint"]).message, "no extra charge")
}
expect {
    kept = enter(fixture, ["play", "guess 20", "RESET"])
    kept.game_status == 0 and kept.size == fixture.size and kept.run == fixture.run and kept.current == fixture.current and kept.volts == fixture.volts
}
expect enter(init(0), ["WIRE 12AWG", "RUN 50FT", "CURRENT 10A", "VOLTS 12V"]).ok
expect {
    big = enter(init(0), ["play", "guess 999999999"])
    restore(snapshot(big)) == big and big.game_pick == 999999999
}
expect {
    old_game = "awg-wire-drop 1\nwire 12 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage Round 2/8\ngame 2 130 3 3 1 1 1 1"
    restore(old_game).game_level == 2 and restore(old_game).game_variant == 0 and restore(snapshot(restore(old_game))) == restore(old_game)
}
expect restore("awg-wire-drop 1\nwire 12 AWG\nmetal copper\nrun 15000\ncurrent 10000\nvolts 12000\nmax 30\nok 1\nmessage YOU WIN\ngame 8 100000 3 3 2 0 8 1 0") == init(0)
expect restore(snapshot(init(1))) == init(1)
expect !update(init(0), 1, "guess 20 extra").ok and !update(init(0), 1, "play now").ok

# Deck labels are verbatim commands in every state; brackets/case/aliases
# canonicalise, and refusals consume nothing.
expect {
    decked = enter(init(0), ["[play]", "up", "up", "-", "[guess]"])
    decked.game_level == 2 and decked.game_score == 130
    and List.contains(lines(enter(init(0), ["play"])), "Buttons: [+] [-] [up] [down] [guess] [hint] [undo] [score] [quit]")
}
expect {
    refused = enter(init(0), ["play", "guess banana", "wire 14", "next", "frobnicate"])
    refused.game_tries == 3 and refused.game_lives == 3 and refused.game_score == 0 and refused.game_debt == 0
    and Str.starts_with(update(enter(init(0), ["play"]), 1, "guess banana").message, "ERROR:")
    and Str.starts_with(update(enter(init(0), ["play"]), 1, "next").message, "NOTICE:")
    and enter(init(0), ["BEGIN", "guess=20"]).game_level == 2
    and enter(init(0), ["play", "submit 20"]).game_level == 2
}
# Hint debt survives undo, reset and quit/restart, and is deducted once.
expect {
    owing = enter(init(0), ["play", "hint", "up", "undo", "reset"])
    owing.game_debt == 15 and owing.game_status == 0
    and enter(owing, ["play", "guess 20"]).game_score == 115
    and enter(owing, ["play", "guess 20"]).game_debt == 0
    and enter(init(0), ["play", "hint", "quit", "play", "guess 30"]).game_score == 115
}
expect {
    undone = enter(init(0), ["play", "guess 19", "undo"])
    undone.game_pick == 1 and undone.game_tries == 2
    and enter(undone, ["undo"]).game_pick == 19 and enter(undone, ["undo"]).game_tries == 2
}
# A preset calculator is hidden mid-round, form included; setup returns.
expect {
    preset = enter(fixture, ["play"])
    !Str.contains(Str.join_with(lines(preset), "\n"), "0.782")
    and !Str.contains(view(preset), "Wire size")
    and Str.contains(Str.join_with(lines(enter(preset, ["quit"])), "\n"), "0.782")
}
# Win escalates a tier (2 tries), loss eases one (4 lives, 4 tries).
expect {
    won = enter(init(0), ["play", "guess 20", "guess 8", "guess 782", "guess 130", "guess 3277", "guess 5125", "guess 4891", "guess 7095"])
    harder = enter(won, ["next"])
    List.contains(lines(won), "Buttons: [next] [score] [reset]")
    and harder.game_tier == 2 and harder.game_tries == 2 and harder.game_variant == 1
    and enter(harder, ["guess 30"]).game_score == 120
}
expect {
    lost = enter(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    eased = enter(lost, ["next"])
    eased.game_tier == 0 and eased.game_lives == 4 and eased.game_tries == 4 and eased.game_variant == 1
}
# New snapshot fields round-trip; forged debt/hints/score/message rejected.
expect {
    owing = enter(init(0), ["play", "hint", "up"])
    restore(snapshot(owing)) == owing
    and restore("awg-wire-drop 1\nwire none\nmetal copper\nrun 0\ncurrent 0\nvolts 12000\nmax 30\nok 1\nmessage hi\ngame 1 0 3 3 1 1 0 1 0 999 1 1") == init(0)
    and restore("awg-wire-drop 1\nwire none\nmetal copper\nrun 0\ncurrent 0\nvolts 12000\nmax 30\nok 1\nmessage hi\ngame 1 0 3 3 1 2 0 1 0 30 1 1") == init(0)
    and restore("awg-wire-drop 1\nwire none\nmetal copper\nrun 0\ncurrent 0\nvolts 12000\nmax 30\nok 1\nmessage hi\ngame 2 500 3 3 1 0 1 1 0 0 1 1") == init(0)
    and restore("awg-wire-drop 1\nwire none\nmetal copper\nrun 0\ncurrent 0\nvolts 12000\nmax 30\nok 1\nmessage YOU WIN\ngame 1 0 3 3 1 0 0 1 0 0 1 1") == init(0)
}
