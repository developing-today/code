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
panel = |model| { app_id, title, lines: panel_lines(model), message: model.message, ok: model.ok }

## Challenge chrome around the calculator lines: goal, live score and
## warning first, the declared button row last. Every line here is at
## most 78 columns so the deck, auto text box and Quake terminal agree.
panel_lines : Model -> List(Str)
panel_lines = |model| {
    chrome = [goal_line(model), score_line(model), warning_line(model)]
    List.append(append_all(chrome, lines(model), 0), button_row)
}

append_all : List(Str), List(Str), U64 -> List(Str)
append_all = |acc, extra, idx| {
    if idx >= List.len(extra) {
        acc
    } else {
        append_all(List.append(acc, Commands.arg(extra, idx)), extra, idx + 1)
    }
}

button_row = "[Hint] [Next] [Status] [Reset] [Example] [Help]"

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    ## Canonicalise word/button aliases BEFORE dispatch, so any tape,
    ## command-log or snapshot recording downstream only ever sees the
    ## canonical command. Over-cap input passes through untouched so
    ## the dispatcher's own 160-byte cap and feedback still apply.
    input = if Str.count_utf8_bytes(raw) > 160 { raw } else { canonical(raw) }
    Commands.dispatch(model, input, 160, "Give the cell voltage, cell capacity in amp-hours, then the series and parallel counts. ${help}", { reset: init, example, apply })
}

## Lowercase ASCII, turn tabs/newlines into spaces, collapse runs of
## spaces, and map the first word through the alias table. Numeric
## arguments and non-ASCII bytes pass through unchanged.
canonical : Str -> Str
canonical = |raw| join_canonical(Str.split_on(sanitize(raw), " "), 0, "", Bool.False)

sanitize : Str -> Str
sanitize = |raw| Str.from_utf8_lossy(sanitize_bytes(Str.to_utf8(raw), 0, []))

sanitize_bytes : List(U8), U64, List(U8) -> List(U8)
sanitize_bytes = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        byte = List.get(bytes, idx) ?? 0
        mapped = if byte >= 65 and byte <= 90 { byte + 32 } else if byte == 9 or byte == 10 or byte == 13 { 32 } else { byte }
        sanitize_bytes(bytes, idx + 1, List.append(acc, mapped))
    }
}

join_canonical : List(Str), U64, Str, Bool -> Str
join_canonical = |words, idx, out, first_done| {
    if idx >= List.len(words) {
        out
    } else {
        word = Commands.arg(words, idx)
        if word == "" {
            join_canonical(words, idx + 1, out, first_done)
        } else {
            mapped = if first_done { word } else { alias_word(word) }
            joined = if out == "" { mapped } else { "${out} ${mapped}" }
            join_canonical(words, idx + 1, joined, Bool.True)
        }
    }
}

alias_word : Str -> Str
alias_word = |word| {
    if word == "[hint]" or word == "clue" or word == "tip" {
        "hint"
    } else if word == "[next]" or word == "advance" or word == "continue" or word == "n" {
        "next"
    } else if word == "[status]" or word == "score" or word == "goal" or word == "challenge" {
        "status"
    } else if word == "[reset]" or word == "restart" or word == "clear" {
        "reset"
    } else if word == "[example]" or word == "demo" {
        "example"
    } else if word == "[help]" or word == "?" {
        "help"
    } else if word == "build" or word == "design" or word == "calc" {
        "pack"
    } else {
        word
    }
}

Model : { cell_v : U64, cell_ah : U64, series : U64, parallel : U64, crate : U64, round : U64, solved : U64, best : U64, hints : U64, message : Str, ok : Bool }

title = "Battery Pack Calculator"
app_id = "battery-pack-calc"
help = "Use pack <cell V> <cell Ah> <series> <parallel> [C-rate]; also hint, next, status, example, help, reset."

init : U64 -> Model
init = |_seed| { cell_v: 0, cell_ah: 0, series: 0, parallel: 0, crate: 0, round: 1, solved: 0, best: 0, hints: 0, message: "Hit the goal with the fewest cells. ${help}", ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["pack", "3.7", "3.0", "4", "2"])

## Parse a non-negative decimal with at most `places` fraction digits into
## an integer scaled by 10^places. Returns 0 on malformed input; callers
## reject 0 wherever a positive value is required.
parse_scaled : Str, U64 -> U64
parse_scaled = |text, places| {
    parts = Str.split_on(text, ".")
    match parts {
        [whole] => if is_digits(whole) { (U64.from_str(whole) ?? 0) * pow10(places) } else { 0 }
        [whole, frac] => {
            frac_len = Str.count_utf8_bytes(frac)
            if is_digits(whole) and frac_len <= places and (frac == "" or is_digits(frac)) {
                (U64.from_str(whole) ?? 0) * pow10(places) + (U64.from_str(frac) ?? 0) * pow10(places - frac_len)
            } else {
                0
            }
        }
        _ => 0
    }
}

is_digits : Str -> Bool
is_digits = |text| !Str.is_empty(text) and List.all(Str.to_utf8(text), |b| b >= 48 and b <= 57)

pow10 : U64 -> U64
pow10 = |n| if n == 0 { 1 } else { 10 * pow10(n - 1) }

## Like fmt_scaled but drops the fraction entirely when it is zero:
## 100 at scale 1 is "10", 105 is "10.5".
fmt_trim : U64, U64 -> Str
fmt_trim = |value, places| {
    scale = pow10(places)
    if value % scale == 0 { (value / scale).to_str() } else { fmt_scaled(value, places) }
}

whole_num : Str -> U64
whole_num = |text| U64.from_str(text) ?? 0

## Challenge rounds. Each round fixes the cell and asks for at least
## need_s * cell_v volts and need_p * cell_ah amp-hours using at most
## need_s * need_p cells, so the only perfect pack is the exact
## need_s S need_p P minimum. Rounds 1-6 tour common chemistries;
## rounds 7-12 keep the 3.6 V / 3.4 Ah cell and grow both counts.
## Solving round 12 wraps to round 1 for another lap.
max_round : U64
max_round = 12

challenge : U64 -> { cell_v : U64, cell_ah : U64, need_s : U64, need_p : U64 }
challenge = |round| {
    if round == 1 {
        { cell_v: 370, cell_ah: 300, need_s: 4, need_p: 2 }
    } else if round == 2 {
        { cell_v: 370, cell_ah: 300, need_s: 6, need_p: 3 }
    } else if round == 3 {
        { cell_v: 320, cell_ah: 250, need_s: 4, need_p: 4 }
    } else if round == 4 {
        { cell_v: 370, cell_ah: 260, need_s: 10, need_p: 5 }
    } else if round == 5 {
        { cell_v: 120, cell_ah: 200, need_s: 8, need_p: 3 }
    } else if round == 6 {
        { cell_v: 360, cell_ah: 340, need_s: 12, need_p: 6 }
    } else {
        { cell_v: 360, cell_ah: 340, need_s: round + 6, need_p: round }
    }
}

goal_v : Model -> U64
goal_v = |model| challenge(model.round).cell_v * challenge(model.round).need_s

goal_ah : Model -> U64
goal_ah = |model| challenge(model.round).cell_ah * challenge(model.round).need_p

budget_cells : Model -> U64
budget_cells = |model| challenge(model.round).need_s * challenge(model.round).need_p

pack_volts : Model -> U64
pack_volts = |model| model.cell_v * model.series

pack_amps : Model -> U64
pack_amps = |model| model.cell_ah * model.parallel

cell_count : Model -> U64
cell_count = |model| model.series * model.parallel

correct_cell : Model -> Bool
correct_cell = |model| model.cell_v == challenge(model.round).cell_v and model.cell_ah == challenge(model.round).cell_ah

solved_pack : Model -> Bool
solved_pack = |model| model.series > 0 and correct_cell(model) and pack_volts(model) >= goal_v(model) and pack_amps(model) >= goal_ah(model) and cell_count(model) <= budget_cells(model)

## Live score out of 100: 45 for voltage, 45 for capacity (each
## proportional while under target), 10 for staying in the cell
## budget (scaled down while over). A wrong-cell pack is capped at
## 49, so entering one giant custom cell cannot cheat the round.
## Only the exact minimum pack scores 100 and earns the S.
score_of : Model -> U64
score_of = |model| {
    if model.series == 0 {
        0
    } else {
        v_pts = if pack_volts(model) >= goal_v(model) { 45 } else { 45 * pack_volts(model) / goal_v(model) }
        ah_pts = if pack_amps(model) >= goal_ah(model) { 45 } else { 45 * pack_amps(model) / goal_ah(model) }
        eff_pts = if cell_count(model) <= budget_cells(model) { 10 } else { 10 * budget_cells(model) / cell_count(model) }
        raw = v_pts + ah_pts + eff_pts
        if correct_cell(model) or raw <= 49 { raw } else { 49 }
    }
}

grade_of : Model -> Str
grade_of = |model| {
    score = score_of(model)
    if model.series == 0 {
        "-"
    } else if score >= 100 {
        "S"
    } else if score >= 90 {
        "A"
    } else if score >= 80 {
        "B"
    } else if score >= 70 {
        "C"
    } else if score >= 50 {
        "D"
    } else {
        "F"
    }
}

goal_line : Model -> Str
goal_line = |model| {
    spec = challenge(model.round)
    "Goal R${model.round.to_str()}/${max_round.to_str()}: >=${fmt_scaled(goal_v(model), 2)} V, >=${fmt_scaled(goal_ah(model), 2)} Ah, ${fmt_scaled(spec.cell_v, 2)} V/${fmt_scaled(spec.cell_ah, 2)} Ah cells, <=${budget_cells(model).to_str()} cells"
}

score_line : Model -> Str
score_line = |model| "Score: ${score_of(model).to_str()}/100 Grade: ${grade_of(model)} Best: ${model.best.to_str()} Solved: ${model.solved.to_str()} Hints: ${model.hints.to_str()}"

warning_line : Model -> Str
warning_line = |model| {
    spec = challenge(model.round)
    if model.series == 0 {
        "Warning: no pack yet - both targets are unmet."
    } else if !correct_cell(model) {
        "DANGER: wrong cell - this round needs ${fmt_scaled(spec.cell_v, 2)} V, ${fmt_scaled(spec.cell_ah, 2)} Ah cells."
    } else if solved_pack(model) {
        "Exact fit - SOLVED. Press [Next] to continue."
    } else if pack_volts(model) < goal_v(model) and pack_amps(model) < goal_ah(model) {
        "Warning: UNDER voltage and capacity - add series and parallel."
    } else if pack_volts(model) < goal_v(model) and pack_amps(model) > goal_ah(model) {
        "Warning: UNDER voltage, OVER capacity - shift parallel to series."
    } else if pack_volts(model) < goal_v(model) {
        "Warning: UNDER voltage - add series cells."
    } else if pack_amps(model) < goal_ah(model) and pack_volts(model) > goal_v(model) {
        "Warning: UNDER capacity, OVER voltage - shift series to parallel."
    } else if pack_amps(model) < goal_ah(model) {
        "Warning: UNDER capacity - add parallel cells."
    } else {
        "Warning: OVER budget - ${cell_count(model).to_str()} cells vs ${budget_cells(model).to_str()} max; trim the pack."
    }
}

pack_message : Model -> Str
pack_message = |model| {
    base = "${model.series.to_str()}S${model.parallel.to_str()}P pack of ${fmt_scaled(model.cell_v, 2)} V, ${fmt_scaled(model.cell_ah, 2)} Ah cells."
    if solved_pack(model) {
        "${base} SOLVED - press [Next]."
    } else if !correct_cell(model) {
        "${base} Wrong cell for this round."
    } else if pack_volts(model) < goal_v(model) or pack_amps(model) < goal_ah(model) {
        "${base} Under target - see warning."
    } else {
        "${base} Over cell budget."
    }
}

solution_command : Model -> Str
solution_command = |model| {
    spec = challenge(model.round)
    "pack ${fmt_scaled(spec.cell_v, 2)} ${fmt_scaled(spec.cell_ah, 2)} ${spec.need_s.to_str()} ${spec.need_p.to_str()}"
}

## Hints escalate: the idea, then the counts, then the exact command.
hint_model : Model -> Model
hint_model = |model| {
    spec = challenge(model.round)
    if solved_pack(model) {
        { ..model, ok: Bool.True, message: "Already solved - press [Next] for the next round." }
    } else {
        text = if model.hints == 0 {
            "Hint: series adds volts, parallel adds amp-hours; divide targets by cell."
        } else if model.hints == 1 {
            "Hint: need at least ${spec.need_s.to_str()}S for voltage and ${spec.need_p.to_str()}P for capacity (round up)."
        } else {
            "Hint: try ${solution_command(model)} - the exact minimum-cell fit."
        }
        { ..model, hints: model.hints + 1, ok: Bool.True, message: text }
    }
}

## Next is locked until the round is solved; advancing clears the
## pack and the hint count but keeps the solved total and best score.
next_model : Model -> Model
next_model = |model| {
    if !solved_pack(model) {
        { ..model, ok: Bool.False, message: "Next is locked: solve round ${model.round.to_str()} first (score ${score_of(model).to_str()}/100). Try [Hint]." }
    } else {
        advanced = {
            cell_v: 0,
            cell_ah: 0,
            series: 0,
            parallel: 0,
            crate: 0,
            round: if model.round >= max_round { 1 } else { model.round + 1 },
            solved: model.solved + 1,
            best: model.best,
            hints: 0,
            message: "",
            ok: Bool.True,
        }
        { ..advanced, message: goal_line(advanced) }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    cell_v = parse_scaled(Commands.arg(words, 1), 2)
    cell_ah = parse_scaled(Commands.arg(words, 2), 2)
    series = whole_num(Commands.arg(words, 3))
    parallel = whole_num(Commands.arg(words, 4))
    crate = if List.len(words) >= 6 { parse_scaled(Commands.arg(words, 5), 1) } else { 0 }
    cmd = Commands.arg(words, 0)
    if cmd == "hint" or cmd == "next" or cmd == "status" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "${cmd} takes no arguments. Just type ${cmd}." }
        } else if cmd == "hint" {
            hint_model(model)
        } else if cmd == "next" {
            next_model(model)
        } else {
            { ..model, ok: Bool.True, message: "${goal_line(model)} | ${score_line(model)} | ${warning_line(model)}" }
        }
    } else if cmd == "" {
        { ..model, ok: Bool.False, message: "Enter a command: pack, hint, next, status, example, help, or reset." }
    } else if cmd != "pack" {
        { ..model, ok: Bool.False, message: "Unknown '${cmd}'. Try pack, hint, next, status, example, help, reset." }
    } else if List.len(words) != 5 and List.len(words) != 6 {
        { ..model, ok: Bool.False, message: "Try pack <cell V> <cell Ah> <series> <parallel> [C-rate]." }
    } else if cell_v < 10 or cell_v > 9999 {
        { ..model, ok: Bool.False, message: "Enter a cell voltage from 0.10 to 99.99 volts." }
    } else if cell_ah < 1 or cell_ah > 99999 {
        { ..model, ok: Bool.False, message: "Enter a cell capacity from 0.01 to 999.99 amp-hours." }
    } else if series < 1 or series > 99 or parallel < 1 or parallel > 99 {
        { ..model, ok: Bool.False, message: "Choose series and parallel counts from 1 to 99." }
    } else if List.len(words) == 6 and (crate < 1 or crate > 500) {
        { ..model, ok: Bool.False, message: "Enter a discharge rate from 0.1 to 50.0 C." }
    } else {
        candidate = {
            cell_v,
            cell_ah,
            series,
            parallel,
            crate,
            round: model.round,
            solved: model.solved,
            best: model.best,
            hints: model.hints,
            ok: Bool.True,
            message: "",
        }
        scored = score_of(candidate)
        {
            ..candidate,
            best: if scored > model.best { scored } else { model.best },
            message: pack_message(candidate),
        }
    }
}

## Render a scaled integer with trailing fraction zeros trimmed, always
## keeping one fraction digit: 1480 at scale 2 is "14.8", 600 is "6.0".
fmt_scaled : U64, U64 -> Str
fmt_scaled = |value, places| {
    scale = pow10(places)
    whole = value / scale
    frac = value % scale
    trimmed = trim_frac(frac, places)
    "${whole.to_str()}.${trimmed}"
}

trim_frac : U64, U64 -> Str
trim_frac = |frac, places| {
    padded = pad_frac(frac, places)
    drop = count_trailing_zeros(padded)
    keep = if places - drop < 1 { 1 } else { places - drop }
    Str.from_utf8_lossy(List.take_first(Str.to_utf8(padded), keep))
}

pad_frac : U64, U64 -> Str
pad_frac = |frac, places| {
    text = frac.to_str()
    missing = places - Str.count_utf8_bytes(text)
    if missing == 0 { text } else { Str.concat(Str.repeat("0", missing), text) }
}

count_trailing_zeros : Str -> U64
count_trailing_zeros = |text| {
    bytes = Str.to_utf8(text)
    count_tz(bytes, List.len(bytes))
}

count_tz : List(U8), U64 -> U64
count_tz = |bytes, idx| {
    if idx == 0 {
        0
    } else if (List.get(bytes, idx - 1) ?? 0) == 48 {
        1 + count_tz(bytes, idx - 1)
    } else {
        0
    }
}

lines : Model -> List(Str)
lines = |model| {
    if model.series == 0 {
        []
    } else {
        pack_v = model.cell_v * model.series
        pack_ah = model.cell_ah * model.parallel
        energy = model.cell_v * model.cell_ah * model.series * model.parallel
        base = [
            "Cells: ${(model.series * model.parallel).to_str()} (${model.series.to_str()}S${model.parallel.to_str()}P)",
            "Pack voltage: ${fmt_scaled(pack_v, 2)} V",
            "Pack capacity: ${fmt_scaled(pack_ah, 2)} Ah",
            "Pack energy: ${fmt_scaled(energy, 4)} Wh",
        ]
        with_rate = if model.crate > 0 {
            current = pack_ah * model.crate
            List.append(base, "Max continuous current: ${fmt_scaled(current, 3)} A at ${fmt_trim(model.crate, 1)} C")
        } else {
            base
        }
        if model.series > 1 or model.parallel > 1 {
            List.append(with_rate, "Use matched cells from the same batch; the weakest cell limits the whole pack.")
        } else {
            with_rate
        }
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

## Snapshot the validated input, never the calculated result. The
## legacy pack command stays first and unchanged; challenge state is
## an additive " | challenge <round> <solved> <best> <hints>" suffix,
## or a bare "challenge ..." line when no pack is set yet. A fresh
## model still snapshots to "" exactly as before.
snapshot_body : Model -> Str
snapshot_body = |model| {
    state = "${model.round.to_str()} ${model.solved.to_str()} ${model.best.to_str()} ${model.hints.to_str()}"
    if model.series == 0 {
        if model.round == 1 and model.solved == 0 and model.best == 0 and model.hints == 0 {
            ""
        } else {
            "challenge ${state}"
        }
    } else if model.crate > 0 {
        "pack ${fmt_scaled(model.cell_v, 2)} ${fmt_scaled(model.cell_ah, 2)} ${model.series.to_str()} ${model.parallel.to_str()} ${fmt_trim(model.crate, 1)} | challenge ${state}"
    } else {
        "pack ${fmt_scaled(model.cell_v, 2)} ${fmt_scaled(model.cell_ah, 2)} ${model.series.to_str()} ${model.parallel.to_str()} | challenge ${state}"
    }
}

## Restore accepts the new suffixed form, the bare challenge form,
## and legacy snapshots that are just a pack command (round 1, best
## recomputed from that pack). Anything else falls back to init.
restore_body : Str -> Model
restore_body = |text| {
    parts = Str.split_on(text, " | challenge ")
    if Str.starts_with(text, "pack ") and List.len(parts) == 2 {
        replayed = update(init(0), 1, Commands.arg(parts, 0))
        if replayed.series == 0 {
            init(0)
        } else {
            stated = with_state(replayed, Str.split_on(Commands.arg(parts, 1), " "), 0)
            { ..stated, ok: Bool.True, message: pack_message(stated) }
        }
    } else if Str.starts_with(text, "pack ") and List.len(parts) == 1 {
        update(init(0), 1, text)
    } else if Str.starts_with(text, "challenge ") {
        stated = with_state(init(0), Str.split_on(text, " "), 1)
        { ..stated, ok: Bool.True, message: goal_line(stated) }
    } else {
        init(0)
    }
}

## Apply "<round> <solved> <best> <hints>" words at `offset`, with
## corrupt values clamped back into range. Best never drops below
## what the replayed pack already earned.
with_state : Model, List(Str), U64 -> Model
with_state = |model, words, offset| {
    round_raw = whole_num(Commands.arg(words, offset))
    solved_raw = whole_num(Commands.arg(words, offset + 1))
    best_raw = whole_num(Commands.arg(words, offset + 2))
    hints_raw = whole_num(Commands.arg(words, offset + 3))
    best_capped = if best_raw > 100 { 100 } else { best_raw }
    {
        ..model,
        round: if round_raw >= 1 and round_raw <= max_round { round_raw } else { 1 },
        solved: if solved_raw > 9999 { 9999 } else { solved_raw },
        best: if best_capped > model.best { best_capped } else { model.best },
        hints: if hints_raw > 9999 { 9999 } else { hints_raw },
    }
}

## Oracles: the issue's worked example (4S2P of 3.7 V, 3.0 Ah cells is
## 14.8 V, 6.0 Ah, 88.8 Wh by hand calculation), C-rate current, typed
## errors that leave prior state untouched, and round-trip equality.
expect lines(example(init(0))) == [
    "Cells: 8 (4S2P)",
    "Pack voltage: 14.8 V",
    "Pack capacity: 6.0 Ah",
    "Pack energy: 88.8 Wh",
    "Use matched cells from the same batch; the weakest cell limits the whole pack.",
]
expect lines(update(init(0), 1, "pack 3.7 3.0 4 2 10")) == [
    "Cells: 8 (4S2P)",
    "Pack voltage: 14.8 V",
    "Pack capacity: 6.0 Ah",
    "Pack energy: 88.8 Wh",
    "Max continuous current: 60.0 A at 10 C",
    "Use matched cells from the same batch; the weakest cell limits the whole pack.",
]
expect lines(update(init(0), 1, "pack 1.2 2.5 1 1")) == [
    "Cells: 1 (1S1P)",
    "Pack voltage: 1.2 V",
    "Pack capacity: 2.5 Ah",
    "Pack energy: 3.0 Wh",
]
expect !update(init(0), 1, "pack 3.7 3.0 0 2").ok
expect !update(init(0), 1, "pack 3.7 3.0 4").ok
expect !update(init(0), 1, "pack x 3.0 4 2").ok
expect !update(init(0), 1, "pack 3.705 3.0 4 2").ok
expect update(example(init(0)), 1, "pack 3.7 3.0 0 2").cell_v == 370
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "pack 3.7 3.0 4 2 10"))) == update(init(0), 1, "pack 3.7 3.0 4 2 10")
expect Str.contains(records(example(init(0))), "88.8 Wh")
expect Str.contains(view(example(init(0))), "Battery Pack Calculator")
expect Str.contains(stdio_view(example(init(0))), "Pack voltage: 14.8 V")

## Challenge oracles. Scores traced by hand: 45 voltage + 45 capacity
## + 10 budget. 4S1P is 45 + 22 + 10 = 77 (capacity half of 6.0 Ah),
## 4S4P is 45 + 45 + 5 = 95 (16 cells against an 8 budget), 3S2P is
## 33 + 45 + 10 = 88, and a wrong-cell exact pack caps at 49.
expect canonical("[Hint]") == "hint"
expect canonical("  CLUE ") == "hint"
expect canonical("[Next]") == "next"
expect canonical("Advance") == "next"
expect canonical("[Reset]") == "reset"
expect canonical("score") == "status"
expect canonical("?") == "help"
expect canonical("BUILD   3.7 3.0 4 2") == "pack 3.7 3.0 4 2"
expect Str.contains(view(init(0)), "[Hint] [Next] [Status] [Reset] [Example] [Help]")
expect Str.contains(view(init(0)), "Goal R1/12: >=14.8 V, >=6.0 Ah, 3.7 V/3.0 Ah cells, <=8 cells")
expect Str.contains(view(init(0)), "Score: 0/100 Grade: - Best: 0 Solved: 0 Hints: 0")
expect Str.contains(stdio_view(init(0)), "[Hint] [Next] [Status] [Reset] [Example] [Help]")
expect Str.contains(records(example(init(0))), "Goal R1/12")
expect score_of(example(init(0))) == 100
expect grade_of(example(init(0))) == "S"
expect score_line(example(init(0))) == "Score: 100/100 Grade: S Best: 100 Solved: 0 Hints: 0"
expect warning_line(example(init(0))) == "Exact fit - SOLVED. Press [Next] to continue."
expect score_of(update(init(0), 1, "pack 3.7 3.0 4 1")) == 77
expect warning_line(update(init(0), 1, "pack 3.7 3.0 4 1")) == "Warning: UNDER capacity - add parallel cells."
expect score_of(update(init(0), 1, "pack 3.7 3.0 4 4")) == 95
expect grade_of(update(init(0), 1, "pack 3.7 3.0 4 4")) == "A"
expect warning_line(update(init(0), 1, "pack 3.7 3.0 4 4")) == "Warning: OVER budget - 16 cells vs 8 max; trim the pack."
expect score_of(update(init(0), 1, "pack 14.8 6.0 1 1")) == 49
expect warning_line(update(init(0), 1, "pack 14.8 6.0 1 1")) == "DANGER: wrong cell - this round needs 3.7 V, 3.0 Ah cells."
expect warning_line(update(init(0), 1, "pack 3.7 3.0 8 1")) == "Warning: UNDER capacity, OVER voltage - shift series to parallel."
expect score_of(update(init(0), 1, "pack 3.7 3.0 3 2")) == 88
expect warning_line(update(init(0), 1, "pack 3.7 3.0 3 2")) == "Warning: UNDER voltage - add series cells."
expect update(example(init(0)), 1, "pack 3.7 3.0 4 1").best == 100
expect update(init(0), 1, "[Hint]") == update(init(0), 1, "hint")
expect update(init(0), 1, "hint").hints == 1
expect Str.contains(update(update(init(0), 1, "hint"), 1, "clue").message, "at least 4S for voltage and 2P")
expect Str.contains(update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "tip").message, "try pack 3.7 3.0 4 2")
expect !update(init(0), 1, "hint please").ok
expect update(init(0), 1, "hint please").hints == 0
expect Str.contains(update(example(init(0)), 1, "hint").message, "Already solved")
expect !update(init(0), 1, "next").ok
expect update(init(0), 1, "next").round == 1
expect update(example(init(0)), 1, "advance") == update(example(init(0)), 1, "next")
expect update(example(init(0)), 1, "next").round == 2
expect update(example(init(0)), 1, "next").solved == 1
expect update(example(init(0)), 1, "next").series == 0
expect update(example(init(0)), 1, "next").best == 100
expect Str.contains(view(update(example(init(0)), 1, "next")), "Goal R2/12: >=22.2 V, >=9.0 Ah, 3.7 V/3.0 Ah cells, <=18 cells")
expect score_of(update(update(example(init(0)), 1, "next"), 1, "pack 3.7 3.0 6 3")) == 100
expect update(update(update(example(init(0)), 1, "next"), 1, "pack 3.7 3.0 6 3"), 1, "next").round == 3
expect score_of(update(restore_body("challenge 12 11 100 0"), 1, "pack 3.6 3.4 18 12")) == 100
expect update(update(restore_body("challenge 12 11 100 0"), 1, "pack 3.6 3.4 18 12"), 1, "next").round == 1
expect update(update(restore_body("challenge 12 11 100 0"), 1, "pack 3.6 3.4 18 12"), 1, "next").solved == 12
expect update(init(0), 1, "PACK 3.7 3.0 4 2") == example(init(0))
expect update(init(0), 1, "build 3.7 3.0 4 2") == example(init(0))
expect update(init(0), 1, "demo") == example(init(0))
expect update(example(init(0)), 1, "[Reset]") == init(0)
expect update(init(0), 1, "?") == update(init(0), 1, "help")
expect Str.contains(update(example(init(0)), 1, "score").message, "Score: 100/100 Grade: S")
expect !update(init(0), 1, "frobnicate").ok
expect Str.contains(update(init(0), 1, "frobnicate").message, "Unknown 'frobnicate'")
expect update(example(init(0)), 1, "bogus").cell_v == 370
expect !update(init(0), 1, "next please").ok
expect snapshot_body(init(0)) == ""
expect snapshot_body(example(init(0))) == "pack 3.7 3.0 4 2 | challenge 1 0 100 0"
expect restore_body("pack 3.7 3.0 4 2") == example(init(0))
expect restore_body("pack 3.7 3.0 4 2 10") == update(init(0), 1, "pack 3.7 3.0 4 2 10")
expect snapshot_body(update(example(init(0)), 1, "next")) == "challenge 2 1 100 0"
expect restore_body(snapshot_body(update(example(init(0)), 1, "next"))) == update(example(init(0)), 1, "next")
expect restore_body(snapshot_body(update(update(example(init(0)), 1, "next"), 1, "pack 3.7 3.0 6 3"))) == update(update(example(init(0)), 1, "next"), 1, "pack 3.7 3.0 6 3")
expect restore_body("") == init(0)
expect restore_body("garbage") == init(0)
expect restore_body("challenge 99 0 0 0").round == 1
