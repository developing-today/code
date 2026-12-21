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
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Convert with mode or symbolic, or apply a mask with umask. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## is_umask distinguishes a plain mode reading from a umask application,
## whose lines also name the requested mode and the mask.
Model : { value : U64, requested : U64, mask : U64, is_umask : Bool, has_value : Bool, message : Str, ok : Bool }

title = "chmod and umask Helper"
app_id = "chmod-bitmask"
help = "Enter a mode to convert. Try mode 750"

init : U64 -> Model
init = |_seed| { value: 0, requested: 0, mask: 0, is_umask: Bool.False, has_value: Bool.False, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["mode", "750"])

## Parse exactly three octal digits into a 9-bit mode.
parse_octal : Str -> Try(U64, Str)
parse_octal = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 3 or !List.all(bytes, |b| b >= 48 and b <= 55) {
        Err("BAD")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 8 + (b - 48).to_u64()))
    }
}

## Parse the nine-character symbolic form; each position accepts only its
## own letter or '-'.
parse_symbolic : Str -> Try(U64, Str)
parse_symbolic = |text| {
    bytes = Str.to_utf8(text)
    letters = [114, 119, 120, 114, 119, 120, 114, 119, 120]
    if List.len(bytes) != 9 {
        Err("BAD")
    } else {
        List.fold_with_index(bytes, Ok(0), |acc, b, i| match acc {
            Err(_) => Err("BAD")
            Ok(v) => {
                letter = List.get(letters, i) ?? 0
                if b == letter {
                    Ok(v + bit(8 - i))
                } else if b == 45 {
                    Ok(v)
                } else {
                    Err("BAD")
                }
            }
        })
    }
}

bit : U64 -> U64
bit = |n| if n == 0 { 1 } else { 2 * bit(n - 1) }

## Render a 9-bit mode as three octal digits, e.g. 488 -> "750".
octal_text : U64 -> Str
octal_text = |v| Str.from_utf8_lossy([
    (48 + ((v / 64) % 8)).to_u8_wrap(),
    (48 + ((v / 8) % 8)).to_u8_wrap(),
    (48 + (v % 8)).to_u8_wrap(),
])

## Render a 9-bit mode in symbolic form, e.g. 488 -> "rwxr-x---".
symbolic_text : U64 -> Str
symbolic_text = |v| {
    letters = [114, 119, 120, 114, 119, 120, 114, 119, 120]
    bytes = List.map_with_index(letters, |letter, i| if U64.bitwise_and(v, bit(8 - i)) > 0 { letter } else { 45 })
    Str.from_utf8_lossy(bytes)
}

## One permission class ("Owner", "Group" or "Other") as "rwx (7)".
class_text : U64, U64 -> Str
class_text = |v, shift| {
    digit = (v / bit(shift)) % 8
    letters = if digit == 0 {
        "---"
    } else {
        part = List.map_with_index([114, 119, 120], |letter, i| if U64.bitwise_and(digit, bit(2 - i)) > 0 { letter } else { 45 })
        Str.from_utf8_lossy(part)
    }
    "${letters} (${digit.to_str()})"
}

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "mode" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try mode 750 to read an octal mode." }
        } else {
            match parse_octal(arg(words, 1)) {
                Ok(v) => { value: v, requested: 0, mask: 0, is_umask: Bool.False, has_value: Bool.True, ok: Bool.True, message: "Mode ${octal_text(v)} is ${symbolic_text(v)}." }
                Err(_) => { ..model, ok: Bool.False, message: "Enter exactly three octal digits, each from 0 to 7, e.g. mode 750." }
            }
        }
    }
    "symbolic" => {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Try symbolic rwxr-x--- to read a symbolic mode." }
        } else {
            match parse_symbolic(arg(words, 1)) {
                Ok(v) => { value: v, requested: 0, mask: 0, is_umask: Bool.False, has_value: Bool.True, ok: Bool.True, message: "Mode ${symbolic_text(v)} is ${octal_text(v)}." }
                Err(_) => { ..model, ok: Bool.False, message: "Enter nine characters: r, w or x or - in each of the nine positions, e.g. symbolic rwxr-x---." }
            }
        }
    }
    "umask" => {
        if List.len(words) != 3 {
            { ..model, ok: Bool.False, message: "Try umask 022 666 to apply mask 022 to a requested 666." }
        } else {
            match parse_octal(arg(words, 1)) {
                Err(_) => { ..model, ok: Bool.False, message: "Enter the mask as three octal digits, e.g. umask 022 666." }
                Ok(mask) => match parse_octal(arg(words, 2)) {
                    Err(_) => { ..model, ok: Bool.False, message: "Enter the requested mode as three octal digits, e.g. umask 022 666." }
                    Ok(requested) => {
                        v = U64.bitwise_and(requested, U64.bitwise_xor(mask, 511))
                        { value: v, requested, mask, is_umask: Bool.True, has_value: Bool.True, ok: Bool.True, message: "umask ${octal_text(mask)} turns ${octal_text(requested)} into ${octal_text(v)}." }
                    }
                }
            }
        }
    }
    _ => { ..model, ok: Bool.False, message: "Try mode 750, symbolic rwxr-x--- or umask 022 666." }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_value {
        []
    } else if model.is_umask {
        [
            "Requested: ${octal_text(model.requested)}",
            "Umask: ${octal_text(model.mask)}",
            "Result: ${octal_text(model.value)}",
            "Symbolic: ${symbolic_text(model.value)}",
        ]
    } else {
        [
            "Octal: ${octal_text(model.value)}",
            "Symbolic: ${symbolic_text(model.value)}",
            "Owner: ${class_text(model.value, 6)}",
            "Group: ${class_text(model.value, 3)}",
            "Other: ${class_text(model.value, 0)}",
        ]
    }
}

## Snapshot the validated input, never the calculated result.
snapshot : Model -> Str
snapshot = |model| {
    if !model.has_value {
        ""
    } else if model.is_umask {
        "umask ${octal_text(model.mask)} ${octal_text(model.requested)}"
    } else {
        "mode ${octal_text(model.value)}"
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "mode ") or Str.starts_with(text, "umask ") or Str.starts_with(text, "symbolic ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: the issue's worked examples — rwxr-x--- is 750 by the POSIX
## bit layout, and umask 022 turns requested 666 into 644 and 777 into
## 755 (requested AND NOT mask) — plus typed errors and round-trips.
expect lines(example(init(0))) == [
    "Octal: 750",
    "Symbolic: rwxr-x---",
    "Owner: rwx (7)",
    "Group: r-x (5)",
    "Other: --- (0)",
]
expect lines(update(init(0), 1, "symbolic rwxr-x---")) == [
    "Octal: 750",
    "Symbolic: rwxr-x---",
    "Owner: rwx (7)",
    "Group: r-x (5)",
    "Other: --- (0)",
]
expect lines(update(init(0), 1, "umask 022 666")) == [
    "Requested: 666",
    "Umask: 022",
    "Result: 644",
    "Symbolic: rw-r--r--",
]
expect lines(update(init(0), 1, "umask 022 777")) == [
    "Requested: 777",
    "Umask: 022",
    "Result: 755",
    "Symbolic: rwxr-xr-x",
]
expect lines(update(init(0), 1, "mode 000")) == [
    "Octal: 000",
    "Symbolic: ---------",
    "Owner: --- (0)",
    "Group: --- (0)",
    "Other: --- (0)",
]
expect !update(init(0), 1, "mode 888").ok
expect !update(init(0), 1, "mode 75").ok
expect !update(init(0), 1, "symbolic rwxr-x--y").ok
expect !update(init(0), 1, "symbolic rwxr-x--").ok
expect !update(init(0), 1, "umask 022 888").ok
expect update(example(init(0)), 1, "mode 888").value == 488
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "umask 022 666"))) == update(init(0), 1, "umask 022 666")
expect restore(snapshot(update(init(0), 1, "symbolic rwxr-x---"))).value == 488
expect Str.contains(records(example(init(0))), "rwxr-x---")
expect Str.contains(view(example(init(0))), "chmod and umask Helper")
expect Str.contains(stdio_view(update(init(0), 1, "umask 022 777")), "Result: 755")
