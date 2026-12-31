import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import primitives.OptionalCap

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
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_status : U64,
    game_hints : U64,
    game_streak : U64,
    game_pick : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_status : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_pick : U64,
    has_prev : Bool,
    game_offset : U64,
    game_epoch : U64,
    game_tier : U64,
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
init = |seed| {
    input: "",
    result: "",
    saved: [],
    journal: [],
    steps: 0,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_status: 0,
    game_hints: 0,
    game_streak: 0,
    game_pick: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_status: 0,
    prev_hints: 0,
    prev_streak: 0,
    prev_pick: 0,
    has_prev: Bool.False,
    game_offset: seed % 8,
    game_epoch: 0,
    game_tier: 2,
    last_msg: "READY dipole-antenna: try dipole f=50MHz, vertical f=70MHz or folded f=21MHz vf=0.97",
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    name = canonical_command(cmd.command)
    stray = stray_notice(name, cmd)
    result = if name == "" {
        { ..model, ok: Bool.False, last_msg: "ERROR: nothing typed. Type help for commands, or play for the challenge. ${challenge_buttons(model)}" }
    } else if stray != "" {
        { ..model, ok: Bool.False, last_msg: stray }
    } else {
        match name {
            "dipole" => calculator_cmd(model, cmd)
            "vertical" => calculator_cmd(model, cmd)
            "folded" => calculator_cmd(model, cmd)
            "wave" => calculator_cmd(model, cmd)
            "save" => if model.game_status == 1 { challenge_paused(model) } else { handle_save(model) }
            "clear" => if model.game_status == 1 { challenge_paused(model) } else if model.result == "" { { ..model, ok: Bool.False, last_msg: "ERROR: nothing_to_clear" } } else { { ..model, input: "", result: "", ok: Bool.True, last_msg: "CLEARED current result; saved entries and any finished campaign are kept." } }
            "help" => { ..model, ok: Bool.True, last_msg: help_for(model) }
            "quit" => if model.game_status == 0 { { ..model, ok: Bool.True, last_msg: "BYE dipole-antenna" } } else { challenge_quit(model) }
            "reset" => challenge_reset(model)
            "game" => { ..model, ok: Bool.False, last_msg: "ERROR: challenge state cannot be typed in. Type play to start, score to see it, or quit to leave it." }
            _ => challenge_route(model, List.prepend(cmd.args, name))
        }
    }
    if result.ok { { ..result, steps: result.steps + 1 } } else { result }
}

## Canonical command word: brackets from a button label (`[Play]`, `[+]`)
## are stripped and aliases fold to one name, so the button deck, the text
## box and the Quake terminal all drive the same commands. The line parser
## has already lowercased the word.
unbracket : Str -> Str
unbracket = |word| {
    bytes = Str.to_utf8(word)
    if List.len(bytes) >= 3 and (List.first(bytes) ?? 0) == 91 and (List.last(bytes) ?? 0) == 93 {
        Str.from_utf8_lossy(List.drop_last(List.drop_first(bytes, 1), 1))
    } else {
        word
    }
}

canonical_command : Str -> Str
canonical_command = |word| {
    bare = unbracket(word)
    match bare {
        "start" => "play"
        "begin" => "play"
        "again" => "next"
        "clue" => "hint"
        "more" => "+"
        "less" => "-"
        "stop" => "quit"
        "enter" => "answer"
        "go" => "answer"
        "guess" => "answer"
        _ => bare
    }
}

## A refusal notice for stray words/params, or "" when the shape is clean.
## Calculator commands validate their own params in `calculated`; every
## other command takes no params, and only `answer` takes a word.
stray_notice : Str, Line.Command -> Str
stray_notice = |name, cmd| {
    calculator = name == "dipole" or name == "vertical" or name == "folded" or name == "wave"
    known = calculator or name == "save" or name == "clear" or name == "help" or name == "quit" or name == "reset" or name == "play" or name == "next" or name == "hint" or name == "score" or name == "+" or name == "-" or name == "up" or name == "down" or name == "undo" or name == "answer" or name == "game"
    if challenge_digits(name) {
        if List.is_empty(cmd.args) and List.is_empty(cmd.params) { "" } else { "ERROR: a bare answer takes no extra words or parameters; type answer <n>." }
    } else if !known {
        ""
    } else if calculator {
        if List.is_empty(cmd.args) { "" } else { "ERROR: ${name} takes no extra words (got ${Line.format_line(arg(cmd.args, 0))}); use ${name} f=<frequency>." }
    } else if !List.is_empty(cmd.params) {
        "ERROR: ${name} takes no parameters; type help for its exact form."
    } else if name == "answer" {
        if List.len(cmd.args) <= 1 { "" } else { "ERROR: answer takes one number at most; type answer <n>." }
    } else if name == "game" {
        ""
    } else if List.is_empty(cmd.args) {
        ""
    } else {
        "ERROR: ${name} takes no extra words (got ${Line.format_line(arg(cmd.args, 0))}); type help for its exact form."
    }
}

calculator_cmd : Model, Line.Command -> Model
calculator_cmd = |model, cmd| if model.game_status == 1 {
    challenge_paused(model)
} else {
    calculated(model, cmd)
}

help_text : Str
help_text = "Challenge: play, answer <n> (or guess/bare number; + / - / up / down set a pick, then answer commits it), hint, undo (pick only), score, next, quit, reset. Each campaign uses new frequencies; a win raises the difficulty tier, a loss lowers it, and quitting or resetting mid-campaign forfeits it for a fresh set of jobs. COMMANDS: dipole f= [vf=] | vertical f= [vf=] | folded f= [vf=] | wave f= | save | clear | quit. Frequencies take Hz, kHz, MHz or GHz, and a bare number is MHz. vf defaults to 0.95."

help_for : Model -> Str
help_for = |model| "${help_text} ${challenge_buttons(model)}"

## Run a calculation and show it, or refuse it and change nothing. A
## finished campaign is kept (next/quit/reset move on from it); a live
## round never reaches here because the calculator pauses.
calculated : Model, Line.Command -> Model
calculated = |model, cmd| {
    input = canonical(cmd)
    match param_problem(cmd) {
        Err(why) => { ..model, ok: Bool.False, last_msg: "ERROR: ${why}" }
        Ok(_) => match compute(cmd) {
            Ok(text) => {
                logged = log({ ..model, input: input, result: text, ok: Bool.True }, "${input} -> ${text}")
                { ..logged, last_msg: text }
            }
            Err(why) => { ..model, ok: Bool.False, last_msg: "ERROR: ${why}" }
        }
    }
}

## Only f= (and vf= except on wave) may appear, each at most once.
param_problem : Line.Command -> Try({}, Str)
param_problem = |cmd| {
    keys = List.map(cmd.params, |p| p.key)
    unknown = List.keep_if(keys, |k| k != "f" and k != "vf")
    if !List.is_empty(unknown) {
        Err("${cmd.command} takes no ${Line.format_line(arg(unknown, 0))}= parameter")
    } else if List.count_if(keys, |k| k == "f") > 1 {
        Err("duplicate f=")
    } else if List.count_if(keys, |k| k == "vf") > 1 {
        Err("duplicate vf=")
    } else {
        Ok({})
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
        { ..model, ok: Bool.False, last_msg: "ERROR: nothing_to_save" }
    } else if List.len(model.saved) >= max_saved {
        { ..model, ok: Bool.False, last_msg: "ERROR: saved_list_full 50" }
    } else {
        kept = { ..model, ok: Bool.True, saved: List.append(model.saved, { input: model.input, result: model.result }) }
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
    live = model.game_status == 1
    result_text = if live { "(hidden while a round is live)" } else { result_line(model) }
    saved_items = if live { [Ui.item_text("(hidden while a round is live)")] } else { List.map(saved_lines(model), Ui.item_text) }
    root = Ui.document([
        Ui.page("Dipole and antenna lengths", [
            Ui.heading(1, "Dipole and antenna length calculator"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Input", [Ui.list("unordered", [Ui.item_text("dipole f=50MHz"), Ui.item_text("vertical f=70MHz vf=0.97"), Ui.item_text("folded f=21MHz"), Ui.item_text("wave f=10MHz")])]),
            Ui.panel("Result", [Ui.list("unordered", [Ui.item_text(result_text)])]),
            Ui.panel("Challenge", [Ui.list("unordered", List.map(challenge_lines(model), Ui.item_text))]),
            Ui.panel("Saved", [Ui.list("ordered", saved_items)]),
            Ui.status_bar_text("dipole-antenna", "DIPOLE saved=${U64.to_str(List.len(model.saved))} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Dipole and antenna lengths", root, List.map(challenge_button_labels(model), |label| match label {
        "Play" => Ui.action("play", "play", "Play")
        "Answer" => Ui.action("answer", "answer", "Answer")
        "+" => Ui.action("plus", "+", "+")
        "-" => Ui.action("minus", "-", "-")
        "Up" => Ui.action("up", "up", "Up")
        "Down" => Ui.action("down", "down", "Down")
        "Hint" => Ui.action("hint", "hint", "Hint")
        "Undo" => Ui.action("undo", "undo", "Undo")
        "Score" => Ui.action("score", "score", "Score")
        "Next" => Ui.action("next", "next", "Next")
        "Save" => Ui.action("save", "save", "Save")
        "Clear" => Ui.action("clear", "clear", "Clear")
        "Help" => Ui.action("help", "help", "Help")
        "Quit" => Ui.action("quit", "quit", "Quit")
        _ => Ui.action("reset", "reset", "Reset")
    })))
}

stdio_view : Model -> Str
stdio_view = |model| {
    live = model.game_status == 1
    head = if live { "DIPOLE (result and saved entries hidden while a round is live)" } else { "DIPOLE ${result_line(model)}" }
    body = if live { [] } else { List.map(saved_lines(model), |l| "  saved ${l}") }
    Line.format_lines(List.concat(List.concat([head], body), List.append(challenge_lines(model), model.last_msg)))
}
# --- Records, snapshot, restore -------------------------------------------------

entry_json : Entry -> RocJson
entry_json = |e| RocJson.Object([
    { key: "input", value: RocJson.String(e.input) },
    { key: "result", value: RocJson.String(e.result) },
])

records : Model -> Str
records = |model| {
    live = model.game_status == 1
    RocJson.encode_or(RocJson.Object(List.concat([
        { key: "app_id", value: RocJson.String("dipole-antenna") },
        { key: "input", value: RocJson.String(if live { "" } else { model.input }) },
        { key: "result", value: RocJson.String(if live { "" } else { model.result }) },
        { key: "saved", value: RocJson.Array(if live { [] } else { List.map(model.saved, entry_json) }) },
        { key: "journal", value: RocJson.from_strings(if live { [] } else { model.journal }) },
        { key: "steps", value: num(model.steps) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ], if model.game_status == 0 { [] } else { [{ key: "game", value: RocJson.String(challenge_suffix(model)) }] })), "{}")
}

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object(List.concat(List.concat(List.concat([
    { key: "v", value: RocJson.String("DIPOLE1") },
    { key: "input", value: RocJson.String(model.input) },
    { key: "saved", value: RocJson.Array(List.map(model.saved, |e| RocJson.String(e.input))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
], if model.game_offset == 0 { [] } else { [{ key: "offset", value: num(model.game_offset) }] }), if model.game_epoch == 0 { [] } else { [{ key: "epoch", value: num(model.game_epoch) }] }), List.concat(if model.game_tier == 2 { [] } else { [{ key: "tier", value: num(model.game_tier) }] }, if model.game_status == 0 { [] } else { [{ key: "game", value: RocJson.String(challenge_suffix(model)) }] }))), "{}")

## The result of a stored input, worked out again, or Err. Only a clean
## calculator command recomputes: stray words or parameters that the live
## command would refuse do not sneak back in through a snapshot.
recomputed : Str -> Try(Str, Str)
recomputed = |input| {
    cmd = Line.parse_line(input)
    calculator = cmd.command == "dipole" or cmd.command == "vertical" or cmd.command == "folded" or cmd.command == "wave"
    if calculator and List.is_empty(cmd.args) {
        match param_problem(cmd) {
            Ok(_) => compute(cmd)
            Err(why) => Err(why)
        }
    } else {
        Err("not a calculator command")
    }
}

## A restore works every result out again from its input, so no result is
## read from a save. It refuses an input that no longer computes, or too many
## saved entries, and starts empty instead.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "DIPOLE1" {
            init(0)
        } else {
            input = Line.format_line(RocJson.get_string_or(obj, "input", ""))
            inputs = List.map(RocJson.get_array_or(obj, "saved", []), |v| Line.format_line(RocJson.as_string_or(v, "")))
            current = if input == "" { Ok("") } else { recomputed(input) }
            saved = List.map(inputs, |s| { input: s, result: recomputed(s) ?? "" })
            if !challenge_snapshot_valid(obj) or RocJson.get_u64_or(obj, "offset", 0) > 7 or RocJson.get_u64_or(obj, "epoch", 0) > 999999 or RocJson.get_u64_or(obj, "tier", 2) > 6 or List.len(inputs) > max_saved or List.any(saved, |e| e.result == "") {
                init(0)
            } else {
                match current {
                    Err(_) => init(0)
                    Ok(result) => {
                        restored_level = challenge_field(obj, 1)
                        restored_status = challenge_field(obj, 5)
                        restored_tier = challenge_tier(obj)
                        restored_hints = if challenge_field(obj, 6) > 3 { 3 } else { challenge_field(obj, 6) }
                        restored_streak = if restored_status == 3 { 0 } else if restored_status == 1 and restored_level >= 1 and challenge_field(obj, 7) > restored_level - 1 { restored_level - 1 } else { challenge_field(obj, 7) }
                        restored_has_prev = challenge_field(obj, 17) == 1 and restored_status == 1 and challenge_field(obj, 9) == restored_level and challenge_field(obj, 10) == challenge_field(obj, 2) and challenge_field(obj, 11) == challenge_field(obj, 3) and challenge_field(obj, 12) == challenge_field(obj, 4) and challenge_field(obj, 13) == 1 and challenge_field(obj, 14) == restored_hints and challenge_field(obj, 15) == restored_streak
                        {
                        input: input,
                        result: result,
                        saved: saved,
                        journal: List.take_last(List.map(RocJson.get_array_or(obj, "journal", []), |v| Line.format_line(RocJson.as_string_or(v, ""))), max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY dipole-antenna")),
                        ok: Bool.True,
                        game_level: restored_level,
                        game_score: challenge_field(obj, 2),
                        game_lives: if restored_level == 0 { challenge_lives_for(restored_tier) } else { challenge_field(obj, 3) },
                        game_tries: if restored_level == 0 { challenge_tries_for(1, restored_tier) } else { challenge_field(obj, 4) },
                        game_status: restored_status,
                        game_hints: restored_hints,
                        game_streak: restored_streak,
                        game_pick: challenge_field(obj, 8),
                        prev_level: challenge_field(obj, 9),
                        prev_score: challenge_field(obj, 10),
                        prev_lives: challenge_field(obj, 11),
                        prev_tries: challenge_field(obj, 12),
                        prev_status: challenge_field(obj, 13),
                        prev_hints: challenge_field(obj, 14),
                        prev_streak: challenge_field(obj, 15),
                        prev_pick: challenge_field(obj, 16),
                        has_prev: restored_has_prev,
                        game_offset: challenge_offset(obj),
                        game_epoch: challenge_epoch(obj),
                        game_tier: restored_tier,
                        }
                    }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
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

expect Str.starts_with(update(init(0), 1, "yagi f=146").last_msg, "ERROR: unknown_command yagi")

# Save keeps results; clear forgets the current one only.
expect {
    m = play(init(0), ["save", "dipole f=146MHz", "save", "vertical f=446MHz", "save", "clear"])
    play(init(0), ["save"]).last_msg == "ERROR: nothing_to_save"
    and List.len(m.saved) == 2
    and m.result == ""
    and Str.starts_with(m.last_msg, "CLEARED")
    and List.any(Str.split_on(stdio_view(m), "\n"), |l| l == "  saved 2. vertical f=446MHz -> element=15.964 cm")
}

expect {
    full = List.fold(RocList.indices(50), play(init(0), ["wave f=10"]), |acc, _k| update(acc, 1, "save"))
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

## --- Challenge campaign (arcade passes TY/UH/IY) ----------------------
## Eight jobs over the calculator's own maths, exact whole-number answers
## only (each is the calculator's own result rounded to a whole cm/m).
## Campaigns are not replayable farming: every finished or forfeited
## campaign advances the epoch, which selects one of five frequency sets
## (epoch % 5; epoch 0 is the original set, so legacy snapshots play the
## same jobs) and rotates the job order, so probing with hints/guesses
## then quitting or resetting cannot be cashed in on the same jobs. The
## difficulty tier (0-6, base 2) rises after a win and falls after a
## loss: higher tiers cost more per hint/miss and eventually cut lives
## and tries, lower tiers ease all of those. Award is 50 + 25*round +
## 25*unused tries (capped at the base allowance) + 10*streak -
## hint_cost*hints, floored at 0; a miss costs the tier base + 5 per
## round past the first, floored at 0 score. Three staged hints a job
## give the method, the substitution and a range - never the exact
## value - and hints stay spent across a life loss. A failed round
## never reveals its answer, and a miss says only too low / too high.
## The pick starts unset (0): bare `answer` with no pick is refused
## instead of committing a trap 1, and a miss clears the pick so the
## Answer button cannot repeat a known-wrong guess. Undo takes back a
## pick move only: hints and guesses reveal information, so they are
## irreversible and cannot resurrect a finished campaign. Status: 0
## idle, 1 playing, 2 won, 3 lost. The calculator (and save/clear)
## pauses while a job is live, and the current result, saved entries
## and journal are hidden from view/stdio/records until the round ends.
## A finished campaign survives calculator use; next/play/reset move
## to the next campaign and quit leaves, all keeping the calculator
## setup. Campaign state rides in a "; game ..." snapshot suffix
## (legacy 8-, 17- and 18-field suffixes and game-less snapshots
## restore; fields 19-20 are epoch and tier, also kept as additive
## top-level keys while idle); it cannot be typed in as a command.
## Declared Buttons rows are state-aware, verbatim accepted commands,
## and the Panel actions send the same words.
challenge_variant : Model -> U64
challenge_variant = |m| m.game_epoch % 5

challenge_prompt : U64, U64 -> Str
challenge_prompt = |job, variant| if variant == 1 {
    if job == 1 { "Dipole at 116.8 MHz, vf 0.95: total length in whole cm, rounded?" } else if job == 2 { "Vertical at 356.8 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 3 { "Dipole at 5.68 MHz, vf 0.95: total length in whole metres, rounded?" } else if job == 4 { "Folded dipole at 11.36 MHz, vf 0.97: total in whole metres, rounded?" } else if job == 5 { "Dipole at 1.92 GHz, vf 0.95: total length in whole cm, rounded?" } else if job == 6 { "Vertical at 22.8 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 7 { "Dipole at 348 MHz, vf 0.92: total length in whole cm, rounded?" } else if job == 8 { "Free-space wavelength at 732 MHz in whole cm, rounded?" } else { "No round." }
} else if variant == 2 {
    if job == 1 { "Dipole at 182.5 MHz, vf 0.95: total length in whole cm, rounded?" } else if job == 2 { "Vertical at 557.5 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 3 { "Dipole at 8.875 MHz, vf 0.95: total length in whole metres, rounded?" } else if job == 4 { "Folded dipole at 17.75 MHz, vf 0.97: total in whole metres, rounded?" } else if job == 5 { "Dipole at 3 GHz, vf 0.95: total length in whole cm, rounded?" } else if job == 6 { "Vertical at 35.625 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 7 { "Dipole at 543.75 MHz, vf 0.92: total length in whole cm, rounded?" } else if job == 8 { "Free-space wavelength at 1143.75 MHz in whole cm, rounded?" } else { "No round." }
} else if variant == 3 {
    if job == 1 { "Dipole at 93.44 MHz, vf 0.95: total length in whole cm, rounded?" } else if job == 2 { "Vertical at 285.44 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 3 { "Dipole at 4.544 MHz, vf 0.95: total length in whole metres, rounded?" } else if job == 4 { "Folded dipole at 9.088 MHz, vf 0.97: total in whole metres, rounded?" } else if job == 5 { "Dipole at 1.536 GHz, vf 0.95: total length in whole cm, rounded?" } else if job == 6 { "Vertical at 18.24 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 7 { "Dipole at 278.4 MHz, vf 0.92: total length in whole cm, rounded?" } else if job == 8 { "Free-space wavelength at 585.6 MHz in whole cm, rounded?" } else { "No round." }
} else if variant == 4 {
    if job == 1 { "Dipole at 228.125 MHz, vf 0.95: total length in whole cm, rounded?" } else if job == 2 { "Vertical at 696.875 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 3 { "Dipole at 11.09375 MHz, vf 0.95: total length in whole metres, rounded?" } else if job == 4 { "Folded dipole at 22.1875 MHz, vf 0.97: total in whole metres, rounded?" } else if job == 5 { "Dipole at 3.75 GHz, vf 0.95: total length in whole cm, rounded?" } else if job == 6 { "Vertical at 44.53125 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 7 { "Dipole at 679.6875 MHz, vf 0.92: total length in whole cm, rounded?" } else if job == 8 { "Free-space wavelength at 1429.6875 MHz in whole cm, rounded?" } else { "No round." }
} else {
    if job == 1 { "Dipole at 146 MHz, vf 0.95: total length in whole cm, rounded?" } else if job == 2 { "Vertical at 446 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 3 { "Dipole at 7.1 MHz, vf 0.95: total length in whole metres, rounded?" } else if job == 4 { "Folded dipole at 14.2 MHz, vf 0.97: total in whole metres, rounded?" } else if job == 5 { "Dipole at 2.4 GHz, vf 0.95: total length in whole cm, rounded?" } else if job == 6 { "Vertical at 28.5 MHz, vf 0.95: element in whole cm, rounded?" } else if job == 7 { "Dipole at 435 MHz, vf 0.92: total length in whole cm, rounded?" } else if job == 8 { "Free-space wavelength at 915 MHz in whole cm, rounded?" } else { "No round." }
}

challenge_answer : U64, U64 -> U64
challenge_answer = |job, variant| if variant == 1 {
    if job == 1 { 122 } else if job == 2 { 20 } else if job == 3 { 25 } else if job == 4 { 13 } else if job == 5 { 7 } else if job == 6 { 312 } else if job == 7 { 40 } else if job == 8 { 41 } else { 0 }
} else if variant == 2 {
    if job == 1 { 78 } else if job == 2 { 13 } else if job == 3 { 16 } else if job == 4 { 8 } else if job == 5 { 5 } else if job == 6 { 200 } else if job == 7 { 25 } else if job == 8 { 26 } else { 0 }
} else if variant == 3 {
    if job == 1 { 152 } else if job == 2 { 25 } else if job == 3 { 31 } else if job == 4 { 16 } else if job == 5 { 9 } else if job == 6 { 390 } else if job == 7 { 50 } else if job == 8 { 51 } else { 0 }
} else if variant == 4 {
    if job == 1 { 62 } else if job == 2 { 10 } else if job == 3 { 13 } else if job == 4 { 7 } else if job == 5 { 4 } else if job == 6 { 160 } else if job == 7 { 20 } else if job == 8 { 21 } else { 0 }
} else {
    if job == 1 { 98 } else if job == 2 { 16 } else if job == 3 { 20 } else if job == 4 { 10 } else if job == 5 { 6 } else if job == 6 { 250 } else if job == 7 { 32 } else if job == 8 { 33 } else { 0 }
}

## Whole fifths, for hint ranges (answers are at most a few hundred).
challenge_div5 : U64 -> U64
challenge_div5 = |n| if n < 5 { 0 } else { 1 + challenge_div5(n - 5) }

## Staged hints: method, substitution, range. None states the exact
## calculator value, so a hint narrows the job without answering it.
challenge_hint : U64, U64, U64 -> Str
challenge_hint = |job, which, variant| if which == 1 {
    if job == 1 { "A dipole total is a half wave shortened by vf." } else if job == 2 { "A vertical element is a quarter wave shortened by vf." } else if job == 3 { "A dipole total is a half wave shortened by vf; work in metres." } else if job == 4 { "A folded dipole is a half wave shortened by vf; work in metres." } else if job == 5 { "A dipole total is a half wave shortened by vf; GHz means a short element." } else if job == 6 { "A vertical element is a quarter wave shortened by vf." } else if job == 7 { "A dipole total is a half wave shortened by vf." } else if job == 8 { "Free-space wavelength is c / f, with no vf." } else { "No hint." }
} else if which == 2 and variant != 0 {
    if job == 1 { "299792458 / f(Hz) / 2 x 0.95 m, converted to cm, with f from the prompt." } else if job == 2 { "299792458 / f(Hz) / 4 x 0.95 m, converted to cm, with f from the prompt." } else if job == 3 { "299792458 / f(Hz) / 2 x 0.95 m, with f from the prompt." } else if job == 4 { "299792458 / f(Hz) / 2 x 0.97 m, with f from the prompt." } else if job == 5 { "299792458 / f(Hz) / 2 x 0.95 m, converted to cm, with f from the prompt." } else if job == 6 { "299792458 / f(Hz) / 4 x 0.95 m, converted to cm, with f from the prompt." } else if job == 7 { "299792458 / f(Hz) / 2 x 0.92 m, converted to cm, with f from the prompt." } else if job == 8 { "299792458 / f(Hz) m, converted to cm, with f from the prompt." } else { "No hint." }
} else if which == 2 {
    if job == 1 { "299792458 / 146000000 / 2 x 0.95 m, converted to cm." } else if job == 2 { "299792458 / 446000000 / 4 x 0.95 m, converted to cm." } else if job == 3 { "299792458 / 7100000 / 2 x 0.95 m." } else if job == 4 { "299792458 / 14200000 / 2 x 0.97 m." } else if job == 5 { "299792458 / 2400000000 / 2 x 0.95 m, converted to cm." } else if job == 6 { "299792458 / 28500000 / 4 x 0.95 m, converted to cm." } else if job == 7 { "299792458 / 435000000 / 2 x 0.92 m, converted to cm." } else if job == 8 { "299792458 / 915000000 m, converted to cm." } else { "No hint." }
} else if variant != 0 {
    range_answer = challenge_answer(job, variant)
    range_low = range_answer - challenge_div5(range_answer + 4)
    range_high = range_answer + challenge_div5(range_answer) + 1
    range_unit = if job == 3 or job == 4 { "m" } else { "cm" }
    "The rounded answer is between ${range_low.to_str()} and ${range_high.to_str()} ${range_unit}."
} else {
    if job == 1 { "The rounded answer is between 90 and 110 cm." } else if job == 2 { "The rounded answer is between 10 and 20 cm." } else if job == 3 { "The rounded answer is between 15 and 25 m." } else if job == 4 { "The rounded answer is between 8 and 12 m." } else if job == 5 { "The rounded answer is between 1 and 10 cm." } else if job == 6 { "The rounded answer is between 200 and 300 cm." } else if job == 7 { "The rounded answer is between 25 and 40 cm." } else if job == 8 { "The rounded answer is between 25 and 40 cm." } else { "No hint." }
}

## The job played in the current round: the seed offset rotates the order.
challenge_job : Model -> U64
challenge_job = |m| {
    base = if m.game_level == 0 { 0 } else { m.game_level - 1 }
    rotated = base + m.game_offset
    (if rotated >= 8 { rotated - 8 } else { rotated }) + 1
}

## Difficulty tier 0-6 (base 2): a win raises it, a loss lowers it.
## Eased tiers grant lives/tries and cheaper hints/misses; hard tiers
## charge more and eventually cut lives and tries.
challenge_tries_for : U64, U64 -> U64
challenge_tries_for = |round, tier| if tier >= 6 and round >= 8 {
    1
} else if tier >= 5 {
    2
} else if round >= 6 {
    if tier <= 1 { 3 } else { 2 }
} else if tier == 0 {
    4
} else {
    3
}

challenge_lives_for : U64 -> U64
challenge_lives_for = |tier| if tier == 0 { 4 } else if tier >= 4 { 2 } else { 3 }

challenge_hint_cost : U64 -> U64
challenge_hint_cost = |tier| if tier <= 2 { 5 + 5 * tier } else { 10 * tier - 5 }

challenge_miss_cost : U64, U64 -> U64
challenge_miss_cost = |round, tier| (if tier <= 1 { 5 } else { 5 * tier }) + 5 * (round - 1)

## Unused-try bonus, capped at the base allowance so eased extra tries
## help survival without inflating the maximum score or grade.
challenge_unused_bonus : U64, U64 -> U64
challenge_unused_bonus = |round, tries| {
    cap = if round >= 6 { 1 } else { 2 }
    unused = if tries == 0 { 0 } else { tries - 1 }
    if unused > cap { cap } else { unused }
}

## The tier the next campaign runs at, given how this one ended.
challenge_next_tier : Model -> U64
challenge_next_tier = |m| if m.game_status == 2 {
    if m.game_tier >= 6 { 6 } else { m.game_tier + 1 }
} else if m.game_status == 3 {
    if m.game_tier == 0 { 0 } else { m.game_tier - 1 }
} else {
    m.game_tier
}

## Move to the next campaign: new epoch (new frequency set), rotated
## job order, and the win/loss tier step. A live forfeit keeps its tier.
challenge_advance : Model -> Model
challenge_advance = |m| { ..m,
    game_epoch: if m.game_epoch >= 999999 { 0 } else { m.game_epoch + 1 },
    game_offset: (m.game_offset + 1) % 8,
    game_tier: challenge_next_tier(m),
}

challenge_grade : Model -> Str
challenge_grade = |m| if m.game_status == 2 {
    if m.game_score >= 1650 { "S" } else if m.game_score >= 1350 { "A" } else if m.game_score >= 950 { "B" } else if m.game_score >= 550 { "C" } else { "D" }
} else {
    "F"
}

## Declared button labels for the current state; the Buttons row and the
## Panel actions are both built from this list, verbatim.
challenge_button_labels : Model -> List(Str)
challenge_button_labels = |m| if m.game_status == 1 {
    List.concat(List.concat(List.concat(if m.game_pick == 0 { ["+", "Up"] } else { ["Answer", "+", "-", "Up", "Down"] }, if m.game_hints < 3 { ["Hint"] } else { [] }), if m.has_prev { ["Undo"] } else { [] }), ["Score", "Help", "Quit", "Reset"])
} else if m.game_status == 0 {
    List.concat(List.concat(["Play"], if m.result == "" { [] } else { ["Save", "Clear"] }), ["Help", "Reset"])
} else {
    List.concat(List.concat(["Next"], if m.result == "" { [] } else { ["Save", "Clear"] }), ["Score", "Help", "Quit", "Reset"])
}

challenge_buttons : Model -> Str
challenge_buttons = |m| {
    labels = List.map(challenge_button_labels(m), |label| Str.concat(Str.concat("[", label), "]"))
    Str.concat("Buttons: ", Str.join_with(labels, " "))
}

challenge_paused : Model -> Model
challenge_paused = |model| { ..model, ok: Bool.False, last_msg: "ERROR: the calculator is paused during round ${U64.to_str(model.game_level)}/8 - answer, hint, or quit first. ${challenge_buttons(model)}" }

challenge_clear : Model -> Model
challenge_clear = |m| { ..m,
    game_level: 0, game_score: 0, game_lives: challenge_lives_for(m.game_tier), game_tries: challenge_tries_for(1, m.game_tier),
    game_status: 0, game_hints: 0, game_streak: 0, game_pick: 0,
    prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0,
    prev_status: 0, prev_hints: 0, prev_streak: 0, prev_pick: 0,
    has_prev: Bool.False,
}

challenge_save_prev : Model -> Model
challenge_save_prev = |m| { ..m,
    prev_level: m.game_level, prev_score: m.game_score,
    prev_lives: m.game_lives, prev_tries: m.game_tries,
    prev_status: m.game_status, prev_hints: m.game_hints,
    prev_streak: m.game_streak, prev_pick: m.game_pick,
    has_prev: Bool.True,
}

## Undo is pick-only. A hint or guess clears the undo state when it is
## made, so information already seen can never be refunded and a won or
## lost campaign cannot be resurrected.
challenge_undo : Model -> Model
challenge_undo = |m| if !m.has_prev or m.game_status != 1 {
    { ..m, ok: Bool.False, last_msg: "ERROR: nothing to undo: undo takes back a pick move (+ / -) only; hints and guesses stand." }
} else {
    back = { ..m,
        game_level: m.prev_level, game_score: m.prev_score,
        game_lives: m.prev_lives, game_tries: m.prev_tries,
        game_status: m.prev_status, game_hints: m.prev_hints,
        game_streak: m.prev_streak, game_pick: m.prev_pick,
        has_prev: Bool.False, ok: Bool.True,
    }
    { ..back, last_msg: "Undid the pick move. ${challenge_score_text(back)}" }
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    pick_text = if m.game_pick == 0 { "none" } else { m.game_pick.to_str() }
    "Score: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${pick_text}  Campaign: ${U64.to_str(m.game_epoch + 1)}  Tier: ${m.game_tier.to_str()}/6"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m)}  Lives left: ${m.game_lives.to_str()}. Type next for campaign ${U64.to_str(m.game_epoch + 2)} at tier ${challenge_next_tier(m).to_str()}/6 with new frequencies."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m)}  Reached round: ${m.game_level.to_str()}/8. Type next for campaign ${U64.to_str(m.game_epoch + 2)} at eased tier ${challenge_next_tier(m).to_str()}/6 with new frequencies."
} else {
    "No game running. Type play to start campaign ${U64.to_str(m.game_epoch + 1)} of the 8-round challenge at tier ${m.game_tier.to_str()}/6."
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["GOAL: type play and clear 8 antenna jobs in campaign ${U64.to_str(m.game_epoch + 1)} at tier ${m.game_tier.to_str()}/6; ${challenge_lives_for(m.game_tier).to_str()} lives, hints cost ${challenge_hint_cost(m.game_tier).to_str()} award each. A win raises the tier, a loss lowers it.", challenge_buttons(m)]
} else if m.game_status == 1 {
    danger = List.concat(
        if m.game_tries == 1 { ["DANGER: last try on this job - a miss costs a life."] } else { [] },
        List.concat(
            if m.game_lives == 1 { ["DANGER: last life - running out of tries ends the campaign."] } else { [] },
            List.concat(
                if m.game_level == 8 { ["DANGER: final round - clear it to win the campaign."] } else { [] },
                if m.game_tier >= 4 { ["DANGER: tier ${m.game_tier.to_str()}/6 - hints cost ${challenge_hint_cost(m.game_tier).to_str()} award and a miss costs ${challenge_miss_cost(m.game_level, m.game_tier).to_str()} points."] } else { [] },
            ),
        ),
    )
    List.concat(List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(challenge_job(m), challenge_variant(m))}", challenge_score_text(m), "Hints: ${m.game_hints.to_str()}/3 (-${challenge_hint_cost(m.game_tier).to_str()} award each, spent for good). Answer with answer <n> or a bare number; + / - / up / down set the pick, then answer commits it."], danger), [challenge_buttons(m)])
} else {
    [challenge_score_text(m), "GOAL: type next for a fresh campaign with new frequencies (calculator setup is kept), or quit to return to the calculator.", challenge_buttons(m)]
}

challenge_start : Model -> Model
## Starting from idle runs the current campaign; starting over a live
## or finished campaign first advances to the next one, so no route
## (play, next or reset) replays the jobs just probed or finished.
challenge_start = |m| {
    base = if m.game_status == 0 { m } else { challenge_advance(m) }
    started = { ..challenge_clear(base), game_level: 1, game_status: 1, ok: Bool.True }
    { ..started, last_msg: "Campaign ${U64.to_str(started.game_epoch + 1)}, tier ${started.game_tier.to_str()}/6. Round 1/8: ${challenge_prompt(challenge_job(started), challenge_variant(started))} Guess the exact whole number; ${started.game_tries.to_str()} tries, ${started.game_lives.to_str()} lives, hints cost ${challenge_hint_cost(started.game_tier).to_str()} award each. ${challenge_buttons(started)}" }
}

## Reset forfeits a live campaign for the next one (or clears the
## current result when idle) and always keeps the saved entries.
challenge_reset : Model -> Model
challenge_reset = |m| if m.game_status == 0 {
    { ..m, input: "", result: "", ok: Bool.True, last_msg: "Reset: current result cleared; ${U64.to_str(List.len(m.saved))} saved entries kept. Type play for the challenge. ${challenge_buttons(m)}" }
} else {
    started = challenge_start(m)
    forfeit = if m.game_status == 1 { "Reset: campaign forfeited; " } else { "Reset: " }
    { ..started, last_msg: "${forfeit}fresh campaign with new frequencies, calculator setup kept (${U64.to_str(List.len(m.saved))} saved entries). ${started.last_msg}" }
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, last_msg: "ERROR: no game running. Type play to start the 8-round challenge." }
} else if m.game_status == 1 {
    left = challenge_clear(challenge_advance(m))
    { ..left, ok: Bool.True, last_msg: "Forfeited the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. The next campaign has new frequencies; type play to start it, or use the calculator." }
} else {
    closed = challenge_clear(challenge_advance(m))
    { ..closed, ok: Bool.True, last_msg: "Closed the finished campaign (final score ${m.game_score.to_str()}, grade ${challenge_grade(m)}). The next campaign runs at tier ${closed.game_tier.to_str()}/6 with new frequencies; type play to start it, or use the calculator." }
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, last_msg: "ERROR: no round live. Type play to start the challenge." }
} else if m.game_hints >= 3 {
    { ..m, ok: Bool.False, last_msg: "ERROR: no hints left on this job (3/3 spent). Answer with your best whole number." }
} else {
    hints = m.game_hints + 1
    { ..m, game_hints: hints, has_prev: Bool.False, ok: Bool.True, last_msg: "Hint ${hints.to_str()}/3 (-${challenge_hint_cost(m.game_tier).to_str()} award, cannot be undone): ${challenge_hint(challenge_job(m), hints, challenge_variant(m))}" }
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, last_msg: "ERROR: no round live. Type play to start the challenge." }
} else {
    pick = if up { if m.game_pick + step > 999999 { 999999 } else { m.game_pick + step } } else if m.game_pick == 0 { 0 } else if m.game_pick > step { m.game_pick - step } else { 1 }
    if pick == m.game_pick {
        { ..m, ok: Bool.False, last_msg: "ERROR: pick stays ${if pick == 0 { "unset" } else { pick.to_str() }}; set it with + / up first (range 1 to 999999)." }
    } else {
        { ..challenge_save_prev(m), game_pick: pick, ok: Bool.True, last_msg: "Pick: ${pick.to_str()}. Type answer to commit it, or + / - to move it." }
    }
}

challenge_guess : Model, U64 -> Model
challenge_guess = |model, guess| {
    m = { ..model, has_prev: Bool.False }
    if m.game_status != 1 {
        { ..m, ok: Bool.False, last_msg: "ERROR: no round live. Type play to start the challenge, then answer <n>." }
    } else if guess == challenge_answer(challenge_job(m), challenge_variant(m)) {
        award = 50 + 25 * m.game_level + 25 * challenge_unused_bonus(m.game_level, m.game_tries) + 10 * m.game_streak
        hint_charge = challenge_hint_cost(m.game_tier) * m.game_hints
        paid = if award > hint_charge { award - hint_charge } else { 0 }
        score = m.game_score + paid
        if m.game_level >= 8 {
            won = { ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, game_pick: 0, ok: Bool.True }
            { ..won, last_msg: "Correct! +${paid.to_str()} points. ${challenge_score_text(won)} ${challenge_buttons(won)}" }
        } else {
            next_level = m.game_level + 1
            advanced = { ..m, game_level: next_level, game_score: score, game_tries: challenge_tries_for(next_level, m.game_tier), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 0, ok: Bool.True }
            { ..advanced, last_msg: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(challenge_job(advanced), challenge_variant(advanced))} ${advanced.game_tries.to_str()} tries." }
        }
    } else {
        answer = challenge_answer(challenge_job(m), challenge_variant(m))
        direction = if guess < answer { "too low" } else { "too high" }
        cost = challenge_miss_cost(m.game_level, m.game_tier)
        score = if m.game_score >= cost { m.game_score - cost } else { 0 }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            { ..m, game_score: score, game_tries: tries, game_pick: 0, ok: Bool.True, last_msg: "${guess.to_str()} is ${direction}. -${cost.to_str()} points, ${tries.to_str()} tries left this round." }
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            { ..m, game_score: score, game_lives: lives, game_tries: challenge_tries_for(m.game_level, m.game_tier), game_streak: 0, game_pick: 0, ok: Bool.True, last_msg: "${guess.to_str()} is ${direction} - round failed. -${cost.to_str()} points, ${lives.to_str()} lives left; hints stay spent (${m.game_hints.to_str()}/3). Same job again: ${challenge_prompt(challenge_job(m), challenge_variant(m))}" }
        } else {
            lost = { ..m, game_score: score, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_pick: 0, ok: Bool.True }
            { ..lost, last_msg: "${guess.to_str()} is ${direction} - round failed. ${challenge_score_text(lost)} ${challenge_buttons(lost)}" }
        }
    }
}

challenge_suffix : Model -> Str
challenge_suffix = |m| if m.game_status == 0 { "" } else {
    "; game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_status.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_pick.to_str()} ${if m.has_prev { "1" } else { "0" }} ${m.game_offset.to_str()} ${m.game_epoch.to_str()} ${m.game_tier.to_str()}"
}

challenge_digits : Str -> Bool
challenge_digits = |text| List.len(Str.to_utf8(text)) >= 1 and List.all(Str.to_utf8(text), |b| b >= 48 and b <= 57)

challenge_num : List(Str), U64 -> U64
challenge_num = |words, idx| U64.from_str(arg(words, idx)) ?? 999999999

## Highest score reachable before a round (legacy three-try awards), so a
## forged snapshot cannot carry an impossible score.
challenge_max_score : U64, U64 -> U64
challenge_max_score = |level, status| if status == 2 {
    1980
} else if level == 1 {
    0
} else if level == 2 {
    125
} else if level == 3 {
    285
} else if level == 4 {
    480
} else if level == 5 {
    710
} else if level == 6 {
    975
} else if level == 7 {
    1275
} else {
    1610
}

## Highest score reachable at a tier before a round (or in a won
## campaign): first-try awards with the capped unused-try bonus.
challenge_max_before : U64, U64, U64, U64 -> U64
challenge_max_before = |round, upto, tier, acc| if round >= upto or round > 8 {
    acc
} else {
    award = 50 + 25 * round + 25 * challenge_unused_bonus(round, challenge_tries_for(round, tier)) + 10 * (round - 1)
    challenge_max_before(round + 1, upto, tier, acc + award)
}

challenge_max_score_tier : U64, U64, U64 -> U64
challenge_max_score_tier = |level, status, tier| if status == 2 {
    challenge_max_before(1, 9, tier, 0)
} else {
    challenge_max_before(1, level, tier, 0)
}

## Validate the numeric fields after "game" (offset points at the level):
## the legacy 8 fields, 17 with the undo state, 18 with the seed offset,
## or 20 with epoch and tier. Crafted 0-tries/0-lives live states,
## impossible scores and out-of-range fields are rejected. The 20-field
## format is held to exactly reachable lives/tries/streak/score for its
## tier; legacy formats keep their looser bounds, but restore drops an
## undo state that is not a plain pick move (see `restore`), so a
## crafted legacy suffix cannot resurrect score or rounds either. A
## finished campaign's undo flag is dropped the same way rather than
## refusing the whole snapshot, since undo is live-round only.
challenge_state_valid : List(Str), U64 -> Bool
challenge_state_valid = |words, offset| if List.len(words) <= offset {
    Bool.False
} else {
    count = List.len(words) - offset
    level = challenge_num(words, offset)
    score = challenge_num(words, offset + 1)
    lives = challenge_num(words, offset + 2)
    tries = challenge_num(words, offset + 3)
    status = challenge_num(words, offset + 4)
    hints = challenge_num(words, offset + 5)
    streak = challenge_num(words, offset + 6)
    tier = if count == 20 { challenge_num(words, offset + 19) } else { 2 }
    (count == 8 or count == 17 or count == 18 or count == 20)
        and List.all(RocList.indices(count), |i| challenge_digits(arg(words, offset + i)))
        and level >= 1 and level <= 8
        and score <= (if count == 20 { challenge_max_score_tier(level, status, tier) } else { challenge_max_score(level, status) })
        and lives <= (if count == 20 { challenge_lives_for(tier) } else { 3 })
        and tries <= (if count == 20 and status == 1 { challenge_tries_for(level, tier) } else if count == 20 and status == 2 { challenge_tries_for(8, tier) } else { 3 })
        and status >= 1 and status <= 3
        and hints <= (if count == 8 { 99 } else { 3 })
        and streak <= 8
        and (count != 20 or status != 1 or streak <= level - 1)
        and (count != 20 or status != 2 or streak >= 1)
        and (count != 20 or status != 3 or streak == 0)
        and challenge_num(words, offset + 7) <= 999999
        and (count == 20 or challenge_num(words, offset + 7) >= 1)
        and (status != 1 or (lives >= 1 and tries >= 1))
        and (status != 2 or (level == 8 and lives >= 1 and tries >= 1))
        and (status != 3 or (lives == 0 and tries == 0))
        and (count == 8 or (
            challenge_num(words, offset + 8) <= 8
            and challenge_num(words, offset + 9) <= 1980
            and challenge_num(words, offset + 10) <= 4
            and challenge_num(words, offset + 11) <= 4
            and challenge_num(words, offset + 12) <= 3
            and challenge_num(words, offset + 13) <= 3
            and challenge_num(words, offset + 14) <= 8
            and challenge_num(words, offset + 15) <= 999999
            and (count == 20 or challenge_num(words, offset + 15) >= 1)
            and challenge_num(words, offset + 16) <= 1
            and (challenge_num(words, offset + 16) == 0 or status != 1 or (challenge_num(words, offset + 12) == 1 and challenge_num(words, offset + 8) >= 1 and challenge_num(words, offset + 10) >= 1 and challenge_num(words, offset + 11) >= 1))
            and (count < 18 or challenge_num(words, offset + 17) <= 7)
            and (count != 20 or (challenge_num(words, offset + 18) <= 999999 and tier <= 6))
        ))
}

challenge_snapshot_valid : RocJson -> Bool
challenge_snapshot_valid = |obj| {
    suffix = RocJson.get_string_or(obj, "game", "")
    if suffix == "" {
        Bool.True
    } else {
        words = Str.split_on(suffix, " ")
        List.len(words) >= 3 and arg(words, 0) == ";" and arg(words, 1) == "game" and challenge_state_valid(words, 2)
    }
}

## The seed offset from an 18- or 20-field suffix, else the additive
## top-level snapshot field, else 0 (legacy campaigns keep their order).
challenge_offset : RocJson -> U64
challenge_offset = |obj| {
    words = Str.split_on(RocJson.get_string_or(obj, "game", ""), " ")
    if List.len(words) == 20 or List.len(words) == 22 {
        challenge_num(words, 19)
    } else {
        RocJson.get_u64_or(obj, "offset", 0)
    }
}

## Epoch and tier from a 20-field suffix; while idle (no suffix) from
## the additive top-level keys; a legacy suffix means epoch 0, tier 2,
## whatever top-level keys a crafted snapshot also carries.
challenge_epoch : RocJson -> U64
challenge_epoch = |obj| {
    suffix = RocJson.get_string_or(obj, "game", "")
    words = Str.split_on(suffix, " ")
    if List.len(words) == 22 {
        challenge_num(words, 20)
    } else if suffix == "" {
        RocJson.get_u64_or(obj, "epoch", 0)
    } else {
        0
    }
}

challenge_tier : RocJson -> U64
challenge_tier = |obj| {
    suffix = RocJson.get_string_or(obj, "game", "")
    words = Str.split_on(suffix, " ")
    if List.len(words) == 22 {
        challenge_num(words, 21)
    } else if suffix == "" {
        RocJson.get_u64_or(obj, "tier", 2)
    } else {
        2
    }
}

## `answer` commits a set pick; `answer <n>` commits n. With no pick
## set, a bad number, or an out-of-range number, it is refused loudly
## and does not use a try.
challenge_answer_cmd : Model, List(Str) -> Model
challenge_answer_cmd = |model, words| {
    picked = unbracket(arg(words, 1))
    if List.len(words) == 1 and model.game_status == 1 and model.game_pick == 0 {
        { ..model, ok: Bool.False, last_msg: "ERROR: no pick set. Type answer <n>, or set a pick with + / - / up / down then answer. That try was not used." }
    } else if List.len(words) == 1 {
        challenge_guess(model, model.game_pick)
    } else if List.len(words) == 2 and challenge_digits(picked) and (U64.from_str(picked) ?? 0) >= 1 and (U64.from_str(picked) ?? 999999999) <= 999999 {
        challenge_guess(model, U64.from_str(picked) ?? 0)
    } else {
        { ..model, ok: Bool.False, last_msg: "ERROR: answer 1 to 999999: answer <n>, or set a pick then answer. That try was not used." }
    }
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| match arg(words, 0) {
    "play" => if model.game_status == 1 { { ..model, ok: Bool.False, last_msg: "ERROR: finish round ${model.game_level.to_str()}/8 first: answer, hint, or quit. ${challenge_buttons(model)}" } } else { challenge_start(model) }
    "next" => if model.game_status == 1 { { ..model, ok: Bool.False, last_msg: "ERROR: finish round ${model.game_level.to_str()}/8 first: answer, hint, or quit. Next moves on after a win or loss." } } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "score" => { ..model, ok: Bool.True, last_msg: "${challenge_score_text(model)} ${challenge_buttons(model)}" }
    "quit" => challenge_quit(model)
    "+" => challenge_adjust(model, 1, Bool.True)
    "up" => challenge_adjust(model, 10, Bool.True)
    "-" => challenge_adjust(model, 1, Bool.False)
    "down" => challenge_adjust(model, 10, Bool.False)
    "undo" => challenge_undo(model)
    "answer" => challenge_answer_cmd(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and challenge_digits(arg(words, 0)) and challenge_num(words, 0) >= 1 and challenge_num(words, 0) <= 999999 {
        challenge_guess(model, challenge_num(words, 0))
    } else if model.game_status == 1 and List.len(words) == 1 and challenge_digits(arg(words, 0)) {
        { ..model, ok: Bool.False, last_msg: "ERROR: answer 1 to 999999: answer <n>, or set a pick then answer. That try was not used." }
    } else {
        { ..model, ok: Bool.False, last_msg: "ERROR: unknown_command ${Line.format_line(arg(words, 0))}. Type help. ${challenge_buttons(model)}" }
    }
}

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Challenge: a full winning campaign to completion (awards 125+160+195
## +230+265+275+310+345 = 1905 first-try, no hints; rounds 6-8 allow
## two tries), grade, state-aware Buttons, setup-preserving next, and a
## finished campaign surviving calculator use.
expect {
    won = challenge_play(init(0), ["play", "answer 98", "answer 16", "answer 20", "answer 10", "answer 6", "answer 250", "answer 32", "answer 33"])
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1905 and won.game_lives == 3
        and Str.contains(challenge_score_text(won), "YOU WIN")
        and Str.contains(challenge_score_text(won), "Grade: S")
        and Str.contains(view(won), "Buttons: [Next] [Score] [Help] [Quit] [Reset]")
        and challenge_play(won, ["next"]).game_status == 1
        and challenge_play(won, ["next"]).game_score == 0
        and !challenge_play(won, ["undo"]).ok and challenge_play(won, ["undo"]).game_status == 2
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and challenge_play(won, ["dipole f=50MHz"]).game_status == 2
        and challenge_play(won, ["dipole f=50MHz"]).result != ""
        and challenge_play(won, ["clear"]).game_status == 2
}
## The seed rotates the job order: seed 1 starts on the second job and
## wraps around, and the offset survives a snapshot.
expect {
    seeded = challenge_play(init(1), ["play"])
    seeded_won = challenge_play(init(1), ["play", "answer 16", "answer 20", "answer 10", "answer 6", "answer 250", "answer 32", "answer 33", "answer 98"])
    Str.contains(seeded.last_msg, "Vertical at 446 MHz")
        and seeded_won.game_status == 2 and seeded_won.game_score == 1905
        and restore(snapshot(seeded)).game_offset == 1
        and snapshot(restore(snapshot(seeded))) == snapshot(seeded)
        and restore(snapshot(init(3))).game_offset == 3
}
## A losing campaign to completion: three lives of misses, no answer
## revealed, no undo resurrection, next retries with setup kept.
expect {
    setup = challenge_play(init(0), ["dipole f=50MHz", "save"])
    lost = challenge_play(setup, List.concat(["play"], List.repeat("guess 999999", 9)))
    lost.game_status == 3 and lost.game_lives == 0 and lost.game_tries == 0 and lost.game_score == 0
        and Str.contains(challenge_score_text(lost), "GAME OVER")
        and Str.contains(challenge_score_text(lost), "Grade: F")
        and !Str.contains(lost.last_msg, "answer was")
        and !challenge_play(lost, ["undo"]).ok and challenge_play(lost, ["undo"]).game_status == 3
        and challenge_play(lost, ["next"]).game_status == 1
        and List.len(challenge_play(lost, ["next"]).saved) == 1
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 98"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 98", "hint"])
    snapshot(restore(snapshot(mid))) == snapshot(mid) and restore(snapshot(mid)).game_status == 1 and restore(snapshot(mid)).game_level == 2
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")
expect Str.contains(view(init(0)), "Buttons: [Play] [Help] [Reset]")
expect Str.contains(view(challenge_play(init(0), ["play"])), "Buttons: [+] [Up] [Hint] [Score] [Help] [Quit] [Reset]")
## Misses escalate and floor at 0; hints are staged, capped, never exact
## and never refundable (undo or life loss); undo is pick-only; the
## calculator and save pause mid-job.
expect {
    m1 = challenge_play(init(0), ["play"])
    m2 = challenge_play(m1, ["answer 1"])
    m3 = challenge_play(m2, ["hint"])
    hinted = challenge_play(m1, ["hint", "hint", "hint", "hint"])
    picked = challenge_play(m1, ["+", "+", "-"])
    round2_miss = challenge_play(m1, ["answer 98", "answer 1"])
    life_lost = challenge_play(m1, ["hint", "hint", "answer 1", "answer 1", "answer 1"])
    m2.game_tries == 2 and m2.game_score == 0
        and round2_miss.game_score == 110
        and m3.game_hints == 1 and !challenge_play(m3, ["undo"]).ok and challenge_play(m3, ["undo"]).game_hints == 1
        and !challenge_play(m2, ["undo"]).ok and challenge_play(m2, ["undo"]).game_tries == 2
        and hinted.game_hints == 3 and !hinted.ok
        and !Str.contains(challenge_play(m1, ["hint"]).last_msg, "97")
        and Str.contains(challenge_play(m1, ["hint", "hint", "hint"]).last_msg, "between 90 and 110")
        and !Str.contains(view(hinted), "[Hint]")
        and life_lost.game_lives == 2 and life_lost.game_hints == 2 and life_lost.game_tries == 3
        and !Str.contains(life_lost.last_msg, "answer was")
        and challenge_play(life_lost, ["answer 98"]).game_score == 95
        and picked.game_pick == 1 and challenge_play(picked, ["undo"]).game_pick == 2
        and Str.contains(view(picked), "[Undo]")
        and challenge_play(m1, ["98"]).game_level == 2
        and challenge_play(challenge_play(m1, ["+"]), ["answer"]).game_tries == 2
        and !challenge_play(m1, ["answer 0"]).ok and challenge_play(m1, ["answer 0"]).game_tries == 3
        and !challenge_play(m1, ["dipole f=146MHz"]).ok
        and challenge_play(m1, ["dipole f=146MHz"]).game_status == 1
        and !challenge_play(m1, ["save"]).ok
        and Str.contains(view(challenge_play(m1, ["answer 1", "answer 1"])), "DANGER: last try")
        and snapshot(restore(snapshot(picked))) == snapshot(picked)
        and restore(snapshot(picked)).has_prev
        and challenge_play(restore(snapshot(picked)), ["undo"]).game_pick == 2
}
## Pre-play calculator work is hidden while a round is live, so neither
## the result, the saved list nor the journal is an oracle.
expect {
    setup = challenge_play(init(0), ["dipole f=146MHz", "save", "play"])
    !Str.contains(view(setup), "97.535")
        and !Str.contains(stdio_view(setup), "97.535")
        and !Str.contains(records(setup), "97.535")
        and Str.contains(view(setup), "hidden while a round is live")
        and List.len(challenge_play(setup, ["quit"]).saved) == 1
        and Str.contains(stdio_view(challenge_play(setup, ["quit"])), "97.535")
}
## Bracketed button labels, case and aliases drive the same commands;
## stray words/params and typed-in challenge state are refused with a
## notice and change nothing.
expect {
    m1 = challenge_play(init(0), ["[Play]"])
    m1.game_status == 1
        and challenge_play(m1, ["clue"]).game_hints == 1
        and challenge_play(m1, ["[98]"]).game_level == 2
        and challenge_play(init(0), ["PLAY", "guess 98"]).game_level == 2
        and !challenge_play(m1, ["hint please"]).ok and challenge_play(m1, ["hint please"]).game_hints == 0
        and !challenge_play(m1, ["answer 98 98"]).ok and challenge_play(m1, ["answer 98 98"]).game_level == 1
        and !challenge_play(m1, ["game 8 1905 3 3 1 0 8 33"]).ok and challenge_play(m1, ["game 8 1905 3 3 1 0 8 33"]).game_level == 1
        and !challenge_play(init(0), ["play now"]).ok and challenge_play(init(0), ["play now"]).game_status == 0
        and !challenge_play(init(0), ["dipole f=50MHz extra"]).ok
        and !challenge_play(init(0), ["dipole f=50MHz gain=3"]).ok
        and !challenge_play(init(0), ["dipole f=50MHz f=60MHz"]).ok
        and !challenge_play(init(0), ["save x"]).ok
        and !challenge_play(init(0), ["reset x"]).ok
        and !challenge_play(m1, ["frobnicate"]).ok and challenge_play(m1, ["frobnicate"]).game_status == 1
        and !challenge_play(init(0), [""]).ok
}
## Reset and next keep the calculator setup; rounds 6-8 allow two tries.
expect {
    setup = challenge_play(init(0), ["dipole f=50MHz", "save", "play", "answer 98"])
    reset = challenge_play(setup, ["reset"])
    round6 = challenge_play(init(0), ["play", "answer 98", "answer 16", "answer 20", "answer 10", "answer 6"])
    reset.game_status == 1 and reset.game_level == 1 and reset.game_score == 0 and List.len(reset.saved) == 1
        and round6.game_level == 6 and round6.game_tries == 2
        and List.len(challenge_play(init(0), ["dipole f=50MHz", "save", "reset"]).saved) == 1
}
## Idle records/snapshots carry no game row; legacy snapshots (no game
## key, the old 8- or 17-field suffix, a legacy 1980 win) restore
## unchanged; crafted impossible states refuse.
expect {
    legacy = restore("{\"v\":\"DIPOLE1\",\"input\":\"dipole f=146MHz\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\",\"game\":\"; game 2 125 3 3 1 0 1 1\"}")
    legacy17 = restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\",\"game\":\"; game 2 125 3 3 1 0 1 1 0 0 0 0 0 0 0 1 0\"}")
    legacy_won = restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\",\"game\":\"; game 8 1980 3 3 2 0 8 33\"}")
    legacy_prev_forge = restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\",\"game\":\"; game 8 1905 3 2 2 0 8 33 8 1560 3 2 1 0 7 33 1 0\"}")
    !Str.contains(records(init(0)), "\"game\"")
        and !Str.contains(snapshot(init(0)), "\"game\"")
        and Str.contains(records(challenge_play(init(0), ["play"])), "\"game\"")
        and legacy.game_status == 1 and legacy.game_level == 2 and legacy.game_score == 125 and !legacy.has_prev and legacy.game_offset == 0
        and legacy17.game_status == 1 and legacy17.game_level == 2 and !legacy17.has_prev
        and legacy_won.game_status == 2 and legacy_won.game_score == 1980
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game\":\"; game 1 0 0 0 1 0 0 1\"}") == init(0)
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game\":\"; game 8 99999 3 3 1 0 7 33\"}") == init(0)
        and legacy_prev_forge.game_status == 2 and legacy_prev_forge.game_score == 1905 and !legacy_prev_forge.has_prev
        and challenge_play(challenge_play(init(0), ["play", "answer 98"]), ["quit"]).game_status == 0
}

## A win escalates: the next campaign runs at tier 3 on the next
## frequency set in rotated order, and winning that raises tier 4
## (two lives). The second campaign is played to completion too.
expect {
    won = challenge_play(init(0), ["play", "answer 98", "answer 16", "answer 20", "answer 10", "answer 6", "answer 250", "answer 32", "answer 33"])
    second = challenge_play(won, ["next"])
    second_won = challenge_play(second, ["answer 20", "answer 25", "answer 13", "answer 7", "answer 312", "answer 40", "answer 41", "answer 122"])
    second.game_epoch == 1 and second.game_tier == 3 and second.game_level == 1
        and Str.contains(second.last_msg, "356.8 MHz")
        and second_won.game_status == 2 and second_won.game_score == 1905
        and challenge_play(second_won, ["next"]).game_tier == 4
        and challenge_play(second_won, ["next"]).game_lives == 2
        and snapshot(restore(snapshot(second))) == snapshot(second)
}
## A loss eases: tier falls, and losing again reaches tier 0 with four
## lives and four tries, on yet another frequency set.
expect {
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    retry = challenge_play(lost, ["next"])
    lost_again = challenge_play(retry, List.repeat("guess 999999", 9))
    retry_eased = challenge_play(lost_again, ["next"])
    retry.game_epoch == 1 and retry.game_tier == 1 and Str.contains(retry.last_msg, "356.8 MHz")
        and lost_again.game_status == 3
        and retry_eased.game_epoch == 2 and retry_eased.game_tier == 0
        and retry_eased.game_lives == 4 and retry_eased.game_tries == 4
        and Str.contains(retry_eased.last_msg, "8.875 MHz")
        and challenge_play(retry_eased, ["answer 16"]).game_score == 125
}
## Probing then quitting or resetting cannot be farmed: the forfeit
## advances to new frequencies in a new order at the same tier.
expect {
    probed = challenge_play(init(0), ["play", "hint", "hint", "hint", "answer 1"])
    reset = challenge_play(probed, ["reset"])
    quit = challenge_play(probed, ["quit"])
    replay = challenge_play(quit, ["play"])
    reset.game_epoch == 1 and reset.game_tier == 2 and reset.game_score == 0 and reset.game_hints == 0
        and Str.contains(reset.last_msg, "356.8 MHz") and !Str.contains(reset.last_msg, "146 MHz")
        and quit.game_status == 0 and quit.game_epoch == 1
        and Str.contains(replay.last_msg, "356.8 MHz")
        and challenge_play(reset, ["reset"]).game_epoch == 2
        and Str.contains(challenge_play(reset, ["reset"]).last_msg, "8.875 MHz")
        and restore(snapshot(quit)) == quit
}
## The pick starts unset, so [Answer] is not a trap commit of 1, a
## miss clears the pick so it cannot repeat a known-wrong guess, and
## Save/Clear buttons appear only when there is a result to act on.
expect {
    m1 = challenge_play(init(0), ["play"])
    bare = challenge_play(m1, ["answer"])
    missed = challenge_play(m1, ["answer 1"])
    computed = challenge_play(init(0), ["dipole f=50MHz"])
    !bare.ok and Str.starts_with(bare.last_msg, "ERROR") and bare.game_tries == 3 and bare.steps == m1.steps
        and missed.game_pick == 0 and !challenge_play(missed, ["answer"]).ok and challenge_play(missed, ["answer"]).game_tries == 2
        and challenge_play(m1, ["up", "up", "down"]).game_pick == 10
        and Str.contains(view(challenge_play(m1, ["up"])), "Buttons: [Answer] [+] [-] [Up] [Down] [Hint] [Undo] [Score] [Help] [Quit] [Reset]")
        and challenge_play(challenge_play(m1, ["up", "up", "down"]), ["undo"]).game_pick == 20
        and !challenge_play(m1, ["down"]).ok and challenge_play(m1, ["down"]).game_pick == 0
        and Str.contains(view(computed), "Buttons: [Play] [Save] [Clear] [Help] [Reset]")
        and List.len(challenge_play(computed, ["[Save]"]).saved) == 1
        and !challenge_play(init(0), ["clear"]).ok
        and challenge_play(m1, ["answer [98]"]).game_level == 2
}
## A refused command is a loud ERROR and changes no game or step state.
challenge_refused_clean : Model, Str -> Bool
challenge_refused_clean = |m1, cmd| {
    refused = challenge_play(m1, [cmd])
    !refused.ok and Str.starts_with(refused.last_msg, "ERROR") and refused.steps == m1.steps and refused.game_level == 1 and refused.game_tries == 3 and refused.game_hints == 1 and refused.game_score == 0 and refused.game_epoch == 0
}
## Junk is a loud ERROR with zero game/step change, including the
## parameter forms that used to execute silently.
expect {
    m1 = challenge_play(init(0), ["play", "hint"])
    List.all(["answer f=98", "98 f=1", "98 99", "answer 98 98", "frobnicate", "", "hint please", "dipole f=146MHz", "save", "clear", "play", "next"], |cmd| challenge_refused_clean(m1, cmd))
}
## Forged snapshots: a crafted legacy undo state is dropped rather
## than resurrecting score, the 20-field format rejects unreachable
## score/tries/streak/tier, legacy hint counts clamp, and a stored
## input with stray words does not recompute.
expect {
    legacy_forge = restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\",\"game\":\"; game 1 0 3 3 1 0 0 1 8 1980 3 3 1 0 8 33 1\"}")
    legacy_hints = restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\",\"game\":\"; game 1 0 3 3 1 99 0 1\"}")
    idle_tier = restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"offset\":2,\"epoch\":2,\"tier\":0}")
    legacy_forge.game_status == 1 and legacy_forge.game_level == 1 and legacy_forge.game_score == 0 and !legacy_forge.has_prev
        and !challenge_play(legacy_forge, ["undo"]).ok and challenge_play(legacy_forge, ["undo"]).game_score == 0
        and legacy_hints.game_hints == 3
        and idle_tier.game_epoch == 2 and idle_tier.game_tier == 0 and idle_tier.game_lives == 4 and idle_tier.game_tries == 4
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game\":\"; game 8 1610 3 2 1 0 7 0 0 0 0 0 0 0 0 0 0 0 0 2\"}") == init(0)
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game\":\"; game 6 975 3 3 1 0 5 0 0 0 0 0 0 0 0 0 0 0 0 2\"}") == init(0)
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game\":\"; game 2 125 3 3 1 0 8 0 0 0 0 0 0 0 0 0 0 0 0 2\"}") == init(0)
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[],\"journal\":[],\"steps\":0,\"last_msg\":\"x\",\"game\":\"; game 1 0 3 3 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 7\"}") == init(0)
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"dipole f=146MHz extra\",\"saved\":[],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)
        and restore("{\"v\":\"DIPOLE1\",\"input\":\"\",\"saved\":[\"dipole f=146MHz gain=3\"],\"journal\":[],\"steps\":1,\"last_msg\":\"x\"}") == init(0)
}
## Tier prices bite and hint ranges on later frequency sets bracket
## without naming the answer; a miss gives direction only, no Close.
expect {
    won = challenge_play(init(0), ["play", "answer 98", "answer 16", "answer 20", "answer 10", "answer 6", "answer 250", "answer 32", "answer 33"])
    second = challenge_play(won, ["next"])
    hinted = challenge_play(second, ["hint", "hint", "hint"])
    Str.contains(challenge_play(second, ["hint"]).last_msg, "-25 award")
        and challenge_play(second, ["hint", "answer 20"]).game_score == 100
        and Str.contains(hinted.last_msg, "between 16 and 25 cm")
        and !Str.contains(challenge_play(second, ["answer 19"]).last_msg, "Close")
        and challenge_miss_cost(1, 3) == 15 and challenge_miss_cost(8, 6) == 65 and challenge_hint_cost(0) == 5
}

## One numeric field of the stored challenge suffix ("; game L S ..."), 0 when absent.
challenge_field : RocJson, U64 -> U64
challenge_field = |obj, idx| {
    suffix = RocJson.get_string_or(obj, "game", "")
    words = Str.split_on(suffix, " ")
    U64.from_str(arg(words, idx + 1)) ?? 0
}
