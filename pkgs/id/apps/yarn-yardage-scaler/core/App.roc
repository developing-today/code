import kit.Commands
import kit.Panel
import shared.Portions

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
        update: |model, line| update(model, 1, line),
        view: stdio_view,
    }
}

YarnWeight := [Lace, Fingering, Sport, DK, Worsted, Aran, Bulky, SuperBulky, UnknownWeight].{}
ScaleResult : {
    required_milli_meters : U64,
    pattern_weight : YarnWeight,
    substitute_weight : YarnWeight,
    skein_milli_meters : U64,
    skein_milli_grams : U64,
    skeins : U64,
    purchased_milli_meters : U64,
    project_milli_grams : U64,
    gauge_risk : Bool,
}
ScaleCheck := [InvalidInput, Calculated(ScaleResult)].{}
Model : { result : ScaleResult, has_result : Bool, last_input : Str, message : Str, ok : Bool }

app_id = "yarn-yardage-scaler"
title = "Yarn Yardage & Substitution Scaler"
help = "Try scale 1000 worsted dk 150 50 (required m, pattern weight, substitute weight, skein m, grams per skein)."

empty_result : ScaleResult
empty_result = {
    required_milli_meters: 0,
    pattern_weight: Worsted,
    substitute_weight: Worsted,
    skein_milli_meters: 0,
    skein_milli_grams: 0,
    skeins: 0,
    purchased_milli_meters: 0,
    project_milli_grams: 0,
    gauge_risk: Bool.False,
}

init : U64 -> Model
init = |_seed| {
    result: empty_result,
    has_result: Bool.False,
    last_input: "",
    message: help,
    ok: Bool.True,
}

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |words, index| Commands.arg(words, index)

parse_weight : Str -> YarnWeight
parse_weight = |text| match text {
    "lace" => Lace
    "fingering" => Fingering
    "sport" => Sport
    "dk" => DK
    "worsted" => Worsted
    "aran" => Aran
    "bulky" => Bulky
    "super-bulky" => SuperBulky
    _ => UnknownWeight
}

weight_name : YarnWeight -> Str
weight_name = |weight| match weight {
    Lace => "Lace"
    Fingering => "Fingering"
    Sport => "Sport"
    DK => "DK"
    Worsted => "Worsted"
    Aran => "Aran"
    Bulky => "Bulky"
    SuperBulky => "Super-bulky"
    UnknownWeight => "Unknown"
}

weight_token : YarnWeight -> Str
weight_token = |weight| match weight {
    Lace => "lace"
    Fingering => "fingering"
    Sport => "sport"
    DK => "dk"
    Worsted => "worsted"
    Aran => "aran"
    Bulky => "bulky"
    SuperBulky => "super-bulky"
    UnknownWeight => "unknown"
}

## All lengths and masses are integer thousandths of their displayed unit.
## Ceiling division buys enough whole skeins without using floating point.
calculate : U64, YarnWeight, YarnWeight, U64, U64 -> ScaleCheck
calculate = |required_mm, pattern_weight, substitute_weight, skein_mm, skein_mg| {
    if required_mm == 0 or required_mm == Portions.invalid
        or skein_mm == 0 or skein_mm == Portions.invalid
        or skein_mg == 0 or skein_mg == Portions.invalid
        or weight_token(pattern_weight) == "unknown" or weight_token(substitute_weight) == "unknown"
    {
        InvalidInput
    } else {
        base_skeins = required_mm / skein_mm
        extra_skein = if required_mm % skein_mm == 0 { 0 } else { 1 }
        skeins = base_skeins + extra_skein
        Calculated({
            required_milli_meters: required_mm,
            pattern_weight,
            substitute_weight,
            skein_milli_meters: skein_mm,
            skein_milli_grams: skein_mg,
            skeins,
            purchased_milli_meters: skeins * skein_mm,
            project_milli_grams: skeins * skein_mg,
            gauge_risk: weight_token(pattern_weight) != weight_token(substitute_weight),
        })
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| {
    if model.has_result {
        { ..model, ok: Bool.True, message: "Your yarn calculation is unchanged. Use reset before trying the example." }
    } else {
        apply(model, ["scale", "1000", "worsted", "dk", "150", "50"])
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if List.is_empty(words) {
        { ..model, ok: Bool.False, message: "Enter a scale command. Try help for an example." }
    } else if arg(words, 0) != "scale" or List.len(words) != 6 {
        { ..model, ok: Bool.False, message: help }
    } else {
        required_mm = Portions.amount(arg(words, 1), 3)
        pattern_weight = parse_weight(arg(words, 2))
        substitute_weight = parse_weight(arg(words, 3))
        skein_mm = Portions.amount(arg(words, 4), 3)
        skein_mg = Portions.amount(arg(words, 5), 3)
        match calculate(required_mm, pattern_weight, substitute_weight, skein_mm, skein_mg) {
            InvalidInput => {
                { ..model, ok: Bool.False, message: "Use positive yardage, skein length, and skein weight, plus a known yarn weight." }
            }
            Calculated(result) => {
                {
                    ..model,
                    result,
                    has_result: Bool.True,
                    last_input: Str.join_with(words, " "),
                    ok: Bool.True,
                    message: "Amounts use the same length unit. Swatch when the yarn weight changes.",
                }
            }
        }
    }
}

decimal : U64 -> Str
decimal = |amount| {
    whole = amount / 1000
    fraction = amount % 1000
    padded = fraction + 1000
    if fraction == 0 {
        whole.to_str()
    } else {
        digits = if fraction % 100 == 0 { padded / 100 } else if fraction % 10 == 0 { padded / 10 } else { padded }
        tail = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(digits.to_str()), 1))
        "${whole.to_str()}.${tail}"
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_result {
        []
    } else {
        risk = if model.result.gauge_risk {
            "Gauge risk: ${weight_name(model.result.substitute_weight)} substituted for ${weight_name(model.result.pattern_weight)}; swatch before using."
        } else {
            "No yarn-weight mismatch."
        }
        [
            "Buy ${model.result.skeins.to_str()} skeins",
            "Purchased yardage: ${decimal(model.result.purchased_milli_meters)} m",
            "Total project weight: ${decimal(model.result.project_milli_grams)} g",
            risk,
        ]
    }
}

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

snapshot_body : Model -> Str
snapshot_body = |model| if model.has_result { model.last_input } else { "" }

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "scale ") and List.len(Str.to_utf8(text)) <= 160 {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracle: exact integer ceiling arithmetic, total mass, and gauge mismatch.
expect {
    match calculate(1000000, Worsted, DK, 150000, 50000) {
        Calculated(result) =>
            result.skeins == 7
                and result.purchased_milli_meters == 1050000
                and result.project_milli_grams == 350000
                and result.gauge_risk
        InvalidInput => Bool.False
    }
}

## Oracle: exact fit and smallest positive fixed-point quantities stay exact.
expect {
    match calculate(1, Lace, Lace, 1, 1) {
        Calculated(result) =>
            result.skeins == 1
                and result.purchased_milli_meters == 1
                and result.project_milli_grams == 1
                and !result.gauge_risk
        InvalidInput => Bool.False
    }
}

## Largest supported input remains within the exact integer range.
expect {
    max = Portions.amount("999999.999", 3)
    match calculate(max, Worsted, Worsted, 1, 1) {
        Calculated(result) => result.skeins == 999999999 and result.purchased_milli_meters == max
        InvalidInput => Bool.False
    }
}

## The app presentation matches the same hand-calculated worked example.
expect lines(example(init(0))) == [
    "Buy 7 skeins",
    "Purchased yardage: 1050 m",
    "Total project weight: 350 g",
    "Gauge risk: DK substituted for Worsted; swatch before using.",
]

## Zero or malformed measurements return an error and preserve the accepted state.
expect {
    good = update(init(0), 1, "scale 1000 worsted dk 150 50")
    bad = update(good, 1, "scale 1000 worsted dk 0 50")
    malformed = update(init(0), 1, "scale 1.0000 worsted dk 1 50")
    empty = update(init(0), 1, "")
    !bad.ok and snapshot_body(bad) == snapshot_body(good) and !malformed.ok and !empty.ok
}

## Snapshot and restore preserve the accepted calculation and its view.
expect {
    state = update(init(0), 1, "scale 1000 worsted dk 150 50")
    restored = restore_body(snapshot_body(state))
    snapshot_body(restored) == snapshot_body(state)
        and lines(restored) == lines(state)
        and Str.contains(view(restored), "Yarn Yardage & Substitution Scaler")
}

## Oracle: unknown yarn weights are rejected as invalid input.
expect {
    bad_pattern = match calculate(1000, UnknownWeight, Worsted, 150, 50) {
        InvalidInput => Bool.True
        Calculated(_) => Bool.False
    }
    bad_substitute = match calculate(1000, Worsted, UnknownWeight, 150, 50) {
        InvalidInput => Bool.True
        Calculated(_) => Bool.False
    }
    bad_pattern and bad_substitute
}
