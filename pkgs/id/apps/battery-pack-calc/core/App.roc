import kit.Commands
import kit.Panel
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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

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
    List.append(append_all(chrome, lines(model), 0), button_row(model))
}

append_all : List(Str), List(Str), U64 -> List(Str)
append_all = |acc, extra, idx| {
    if idx >= List.len(extra) {
        acc
    } else {
        append_all(List.append(acc, Commands.arg(extra, idx)), extra, idx + 1)
    }
}

## Declared verbatim button row, state-aware: only commands that
## can act right now are offered, and every label typed exactly as
## shown (any case) drives the same command through the aliases.
button_row : Model -> Str
button_row = |model| {
    spec = spec_for(model)
    example_fits = spec.cell_v == 370 and spec.cell_ah == 300 and spec.need_s == 4 and spec.need_p == 2
    if model.over {
        "Buttons: [Reset] [Status] [Help]"
    } else if solved_pack(model) {
        "Buttons: [Next] [Status] [Reset] [Help]"
    } else if model.demo {
        ## Example is already loaded (and Next/Hint cannot act on a
        ## fitting demo), so only live commands are declared.
        if model.hints < 3 and !exact_fit(model) {
            "Buttons: [Hint] [Status] [Reset] [Help]"
        } else {
            "Buttons: [Status] [Reset] [Help]"
        }
    } else if model.hints >= 3 {
        ## No Hint left; Example too is dead where it would show the
        ## exact fit, because that reveal is refused once spent.
        if example_fits {
            "Buttons: [Status] [Reset] [Help]"
        } else {
            "Buttons: [Status] [Reset] [Example] [Help]"
        }
    } else {
        ## Next is locked until solved, so it is not declared here.
        "Buttons: [Hint] [Status] [Reset] [Example] [Help]"
    }
}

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
    ## The dispatcher's reset step restarts the current round
    ## (preserving round, solved and banked points) however the
    ## bare reset arrived - button, alias or trailing newline.
    Commands.dispatch(model, input, 160, "Give the cell voltage, cell capacity in amp-hours, then the series and parallel counts. ${help}", { reset: |_seed| restart_model(model), example, apply })
}

## Lowercase ASCII, turn tabs into spaces, collapse runs of spaces,
## and map the first word through the alias table. Newlines are kept
## so the dispatcher refuses pasted multi-line input instead of
## joining two commands into one. Numeric arguments and non-ASCII
## bytes pass through unchanged.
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
        mapped = if byte >= 65 and byte <= 90 { byte + 32 } else if byte == 9 { 32 } else { byte }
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
            mapped = if first_done { word } else { alias_first(word) }
            joined = if out == "" { mapped } else { "${out} ${mapped}" }
            join_canonical(words, idx + 1, joined, Bool.True)
        }
    }
}

## Alias-map the first word even when a trailing line terminator
## rides on it ("[Reset]\n" from a terminal), keeping the
## terminator itself so the dispatcher still sees - and refuses -
## any further lines.
alias_first : Str -> Str
alias_first = |word| {
    core = strip_terminator(word)
    suffix = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(word), Str.count_utf8_bytes(core)))
    Str.concat(alias_word(core), suffix)
}

strip_terminator : Str -> Str
strip_terminator = |word| {
    bytes = Str.to_utf8(word)
    last = List.last(bytes) ?? 0
    if last == 10 or last == 13 {
        strip_terminator(Str.from_utf8_lossy(List.drop_last(bytes, 1)))
    } else {
        word
    }
}

alias_word : Str -> Str
alias_word = |word| {
    if word == "[hint]" or word == "clue" or word == "tip" {
        "hint"
    } else if word == "[next]" or word == "advance" or word == "continue" {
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

Model : { cell_v : U64, cell_ah : U64, series : U64, parallel : U64, crate : U64, round : U64, solved : U64, best : U64, hints : U64, tries : U64, banked : U64, demo : Bool, over : Bool, variant : U64, relief : U64, message : Str, ok : Bool }

title = "Battery Pack Calculator"
app_id = "battery-pack-calc"
help = "Use pack <cell V> <cell Ah> <series> <parallel> [C-rate]; also hint (-15 banked pts each, 3 max), next, status, example (demo only, full hint debt where it fits), help, reset (restart round, keep banked/hints/attempts; loss grants relief), reset all (fresh game, same variant, hint debt kept)."

## Seed picks one of four target variants; variant 0 (seed 0, 4, ...)
## is exactly the legacy game, the others shift the required
## series/parallel counts so memorised pack commands miss.
init : U64 -> Model
init = |seed| {
    variant = seed % 4
    {
        cell_v: 0, cell_ah: 0, series: 0, parallel: 0, crate: 0,
        round: 1, solved: 0, best: 0, hints: 0, tries: 0, banked: 0,
        demo: Bool.False, over: Bool.False, variant, relief: 0,
        message: if variant == 0 { "Hit the goal with the fewest cells; 6 correct-cell misses lose the round. ${help}" } else { "Seed variant ${variant.to_str()}: targets are shifted from the legacy game. Hit the GOAL with the fewest cells. ${help}" },
        ok: Bool.True,
    }
}

## The worked example is a demo, never a free solve: it sets no best
## score, uses no attempt, and cannot be banked with next. Typing the
## same pack yourself is what solves the round. It also refuses to
## overwrite a solved pack or revive a lost round.
example : Model -> Model
example = |model| {
    if model.over {
        { ..model, ok: Bool.False, message: "GAME OVER - press [Reset] to restart round ${model.round.to_str()}; banked points are kept." }
    } else if solved_pack(model) {
        { ..model, ok: Bool.False, message: "Already solved - press [Next] to bank it. Example will not overwrite a solved pack." }
    } else if model.demo {
        { ..model, ok: Bool.False, message: "Example already loaded - type that pack yourself to solve it; reloading is not free." }
    } else {
        candidate = { ..model, cell_v: 370, cell_ah: 300, series: 4, parallel: 2, crate: 0, demo: Bool.True, ok: Bool.True, message: "" }
        ## Where the demo is the exact fit it is an answer key, so it
        ## is charged the FULL hint debt (all three tiers, less any
        ## already spent) and refused once hints are spent; in rounds
        ## it does not fit it stays a free demo.
        if exact_fit(candidate) and model.hints >= 3 {
            { ..model, ok: Bool.False, message: "Example would show the exact fit and no hints are left - work it out from the GOAL line." }
        } else if exact_fit(candidate) {
            charged = { ..candidate, hints: 3 }
            debt = (3 - model.hints) * hint_cost
            { ..charged, message: "${pack_message(charged)} (-${debt.to_str()} banked pts, full hint debt: example shows the exact fit)" }
        } else {
            { ..candidate, message: pack_message(candidate) }
        }
    }
}

## Restart the current round, preserving the setup that matters:
## round, solved total, banked points, best score, and crucially
## the hints and attempts already spent - otherwise reset would
## refund hint costs and refill the miss allowance for free. A
## lost round eases with +2 relief misses per loss (cap +4) while
## keeping its debt. Only "reset all" returns to a fresh game,
## and even that keeps the seed variant and any hint debt.
restart_model : Model -> Model
restart_model = |model| {
    ## Loss eases: restarting a lost round grants +2 misses of
    ## relief (capped at +4 per round). Tries and hints are kept,
    ## so the miss/hint debt still comes off the banked points -
    ## losing on purpose cannot refund anything.
    relief = if model.over and model.relief < 4 { model.relief + 2 } else { model.relief }
    restarted = { ..model, cell_v: 0, cell_ah: 0, series: 0, parallel: 0, crate: 0, demo: Bool.False, over: Bool.False, relief, ok: Bool.True, message: "" }
    if model.over {
        { ..restarted, message: "Round ${model.round.to_str()} restarted - loss relief: ${tries_limit(restarted).to_str()} misses now; solved, banked, hint and attempt debt kept. ${goal_line(restarted)}" }
    } else {
        { ..restarted, message: "Round ${model.round.to_str()} restarted - solved, banked, hints and attempts kept. ${goal_line(restarted)}" }
    }
}

## Parse a non-negative decimal with at most `places` fraction digits into
## an integer scaled by 10^places. Returns 0 on malformed input; callers
## reject 0 wherever a positive value is required. Whole parts over 12
## digits also return 0, so scaling can never overflow U64 before the
## caller's range check sees the value.
parse_scaled : Str, U64 -> U64
parse_scaled = |text, places| {
    parts = Str.split_on(text, ".")
    match parts {
        [whole] => if is_digits(whole) and Str.count_utf8_bytes(whole) <= 12 { (U64.from_str(whole) ?? 0) * pow10(places) } else { 0 }
        [whole, frac] => {
            frac_len = Str.count_utf8_bytes(frac)
            if is_digits(whole) and Str.count_utf8_bytes(whole) <= 12 and frac_len <= places and (frac == "" or is_digits(frac)) {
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

## Correct-cell packs that miss the exact fit are attempts; the
## sixth miss loses the round. Wrong-cell calculator entries and
## the demo example use no attempt, so tool use stays free.
max_tries : U64
max_tries = 6

## Later laps escalate instead of replaying identically for the
## same money: from the second lap (12 solved) a round allows
## only 4 misses and banks at most 50 points.
base_tries : Model -> U64
base_tries = |model| if model.solved >= max_round { 4 } else { max_tries }

tries_limit : Model -> U64
tries_limit = |model| base_tries(model) + model.relief

hint_cost : U64
hint_cost = 15

miss_cost : U64
miss_cost = 5

## Points banked by next for a solved round: 100 less hint and
## miss costs, floored at 10 so a hard-won solve still counts.
bank_points : Model -> U64
bank_points = |model| {
    base = if model.solved >= max_round { 50 } else { 100 }
    penalty = model.hints * hint_cost + model.tries * miss_cost
    if penalty + 10 >= base { 10 } else { base - penalty }
}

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

## Variant offsets on the legacy round spec: 1 = +1S/+1P,
## 2 = +2S, 3 = +2P. Variant 0 is the legacy spec unchanged.
spec_for : Model -> { cell_v : U64, cell_ah : U64, need_s : U64, need_p : U64 }
spec_for = |model| {
    base = challenge(model.round)
    if model.variant == 1 {
        { ..base, need_s: base.need_s + 1, need_p: base.need_p + 1 }
    } else if model.variant == 2 {
        { ..base, need_s: base.need_s + 2 }
    } else if model.variant == 3 {
        { ..base, need_p: base.need_p + 2 }
    } else {
        base
    }
}

goal_v : Model -> U64
goal_v = |model| spec_for(model).cell_v * spec_for(model).need_s

goal_ah : Model -> U64
goal_ah = |model| spec_for(model).cell_ah * spec_for(model).need_p

budget_cells : Model -> U64
budget_cells = |model| spec_for(model).need_s * spec_for(model).need_p

pack_volts : Model -> U64
pack_volts = |model| model.cell_v * model.series

pack_amps : Model -> U64
pack_amps = |model| model.cell_ah * model.parallel

cell_count : Model -> U64
cell_count = |model| model.series * model.parallel

correct_cell : Model -> Bool
correct_cell = |model| model.cell_v == spec_for(model).cell_v and model.cell_ah == spec_for(model).cell_ah

exact_fit : Model -> Bool
exact_fit = |model| model.series > 0 and correct_cell(model) and pack_volts(model) >= goal_v(model) and pack_amps(model) >= goal_ah(model) and cell_count(model) <= budget_cells(model)

## A demo pack that happens to fit is not solved until typed.
solved_pack : Model -> Bool
solved_pack = |model| exact_fit(model) and !model.demo and !model.over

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
    spec = spec_for(model)
    "GOAL R${model.round.to_str()}/${max_round.to_str()}: >=${fmt_scaled(goal_v(model), 2)} V, >=${fmt_scaled(goal_ah(model), 2)} Ah, ${fmt_scaled(spec.cell_v, 2)} V/${fmt_scaled(spec.cell_ah, 2)} Ah cells, <=${budget_cells(model).to_str()} cells, ${tries_limit(model).to_str()} misses"
}

score_line : Model -> Str
score_line = |model| "Score: ${score_of(model).to_str()}/100 Grade: ${grade_of(model)} Best: ${model.best.to_str()} Banked: ${model.banked.to_str()} Solved: ${model.solved.to_str()} Hints: ${model.hints.to_str()} Tries: ${model.tries.to_str()}/${tries_limit(model).to_str()}"

warning_line : Model -> Str
warning_line = |model| {
    spec = spec_for(model)
    if model.over {
        "DANGER: GAME OVER - out of attempts. Press [Reset] to retry this round."
    } else if model.demo and exact_fit(model) {
        "Demo pack fits - type it yourself to solve; [Next] will not bank a demo."
    } else if model.series == 0 {
        "Warning: no pack yet - both targets are unmet."
    } else if !correct_cell(model) {
        "DANGER: wrong cell - this round needs ${fmt_scaled(spec.cell_v, 2)} V, ${fmt_scaled(spec.cell_ah, 2)} Ah cells."
    } else if solved_pack(model) {
        "Exact fit - SOLVED. Press [Next] to bank ${bank_points(model).to_str()} pts."
    } else if model.tries + 1 >= tries_limit(model) {
        "DANGER: last attempt - one more correct-cell miss loses the round."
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
    left = if tries_limit(model) > model.tries { tries_limit(model) - model.tries } else { 0 }
    attempts = if left == 1 { "1 attempt left" } else { "${left.to_str()} attempts left" }
    if model.over {
        "${base} GAME OVER - press [Reset] to retry; banked points are kept."
    } else if model.demo and exact_fit(model) {
        "${base} Demo only - type this pack yourself to solve it."
    } else if model.demo {
        "${base} Demo pack; no attempt used."
    } else if solved_pack(model) {
        "${base} SOLVED - press [Next] to bank ${bank_points(model).to_str()} pts."
    } else if !correct_cell(model) {
        "${base} Wrong cell for this round; no attempt used."
    } else if pack_volts(model) < goal_v(model) or pack_amps(model) < goal_ah(model) {
        "${base} Under target - see warning. ${attempts}."
    } else {
        "${base} Over cell budget. ${attempts}."
    }
}

solution_command : Model -> Str
solution_command = |model| {
    spec = spec_for(model)
    "pack ${fmt_scaled(spec.cell_v, 2)} ${fmt_scaled(spec.cell_ah, 2)} ${spec.need_s.to_str()} ${spec.need_p.to_str()}"
}

## Hints escalate: the idea, then the counts, then the exact command.
## Each costs banked points and there are only three; pressing hint
## again, on a solved pack, on a fitting demo, or after game over
## explains itself without burning another hint.
hint_model : Model -> Model
hint_model = |model| {
    spec = spec_for(model)
    if model.over {
        { ..model, ok: Bool.False, message: "GAME OVER - press [Reset] to restart round ${model.round.to_str()}; banked points are kept." }
    } else if solved_pack(model) {
        { ..model, ok: Bool.True, message: "Already solved - press [Next] for the next round." }
    } else if model.demo and exact_fit(model) {
        { ..model, ok: Bool.False, message: "That demo already fits - type that pack yourself to solve it." }
    } else if model.hints >= 3 {
        { ..model, ok: Bool.False, message: "No more hints - all three are spent; use the GOAL and warning lines." }
    } else {
        text = if model.hints == 0 {
            "Hint: series adds volts, parallel adds amp-hours; divide targets by cell."
        } else if model.hints == 1 {
            "Hint: need at least ${spec.need_s.to_str()}S for voltage and ${spec.need_p.to_str()}P for capacity (round up)."
        } else {
            "Hint: try ${solution_command(model)} - the exact minimum-cell fit."
        }
        { ..model, hints: model.hints + 1, ok: Bool.True, message: "${text} (-${hint_cost.to_str()} banked pts)" }
    }
}

## Next is locked until the round is solved by a typed pack;
## advancing banks the round points, clears the pack, hints and
## attempts, and keeps the solved total, banked points and best.
## Solving round 12 is the win: it banks, announces WIN, and wraps
## to round 1 for another lap.
next_model : Model -> Model
next_model = |model| {
    if model.over {
        { ..model, ok: Bool.False, message: "GAME OVER - press [Reset] to restart round ${model.round.to_str()}; banked points are kept." }
    } else if model.demo and exact_fit(model) {
        { ..model, ok: Bool.False, message: "Next will not bank a demo - type that pack yourself first." }
    } else if !solved_pack(model) {
        { ..model, ok: Bool.False, message: "Next is locked: solve round ${model.round.to_str()} first (score ${score_of(model).to_str()}/100). Try [Hint]." }
    } else {
        points = bank_points(model)
        advanced = {
            ..model,
            cell_v: 0,
            cell_ah: 0,
            series: 0,
            parallel: 0,
            crate: 0,
            round: if model.round >= max_round { 1 } else { model.round + 1 },
            solved: model.solved + 1,
            hints: 0,
            tries: 0,
            relief: 0,
            banked: model.banked + points,
            demo: Bool.False,
            over: Bool.False,
            message: "",
            ok: Bool.True,
        }
        if model.round >= max_round {
            { ..advanced, message: "WIN - all ${max_round.to_str()} rounds solved! Banked ${points.to_str()} pts, total ${advanced.banked.to_str()}. Harder lap: 4 misses, 50-pt rounds. ${goal_line(advanced)}" }
        } else {
            { ..advanced, message: "Banked ${points.to_str()} pts (total ${advanced.banked.to_str()}). ${goal_line(advanced)}" }
        }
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
            { ..model, ok: Bool.False, message: "ERROR: ${cmd} takes no arguments. Just type ${cmd}." }
        } else if cmd == "hint" {
            hint_model(model)
        } else if cmd == "next" {
            next_model(model)
        } else {
            { ..model, ok: Bool.True, message: "${goal_line(model)} | ${score_line(model)} | ${warning_line(model)}" }
        }
    } else if cmd == "" {
        { ..model, ok: Bool.False, message: "ERROR: enter a command: pack, hint, next, status, example, help, or reset." }
    } else if cmd == "reset" {
        ## Bare reset is handled by the dispatcher step; only "reset all"
        ## reaches here, anything else is refused with the fix.
        if List.len(words) == 2 and Commands.arg(words, 1) == "all" {
            ## Fresh game, but the seed variant and any hint debt
            ## survive: hint-then-reset-all cannot refund the reveal.
            fresh = init(model.variant)
            if model.hints == 0 {
                fresh
            } else {
                { ..fresh, hints: model.hints, message: "Fresh game on variant ${model.variant.to_str()} - hint debt kept: ${model.hints.to_str()} hint(s) already spent. ${goal_line(fresh)}" }
            }
        } else {
            { ..model, ok: Bool.False, message: "ERROR: reset restarts this round and keeps banked points; reset all starts a fresh game (hint debt kept)." }
        }
    } else if cmd == "example" or cmd == "help" {
        { ..model, ok: Bool.False, message: "ERROR: ${cmd} takes no arguments. Just type ${cmd}." }
    } else if cmd != "pack" {
        { ..model, ok: Bool.False, message: "ERROR: unknown '${cmd}'. Try pack, hint, next, status, example, help, reset." }
    } else if List.len(words) != 5 and List.len(words) != 6 {
        { ..model, ok: Bool.False, message: "ERROR: try pack <cell V> <cell Ah> <series> <parallel> [C-rate]." }
    } else if cell_v < 10 or cell_v > 9999 {
        { ..model, ok: Bool.False, message: "ERROR: enter a cell voltage from 0.10 to 99.99 volts." }
    } else if cell_ah < 1 or cell_ah > 99999 {
        { ..model, ok: Bool.False, message: "ERROR: enter a cell capacity from 0.01 to 999.99 amp-hours." }
    } else if series < 1 or series > 99 or parallel < 1 or parallel > 99 {
        { ..model, ok: Bool.False, message: "ERROR: choose series and parallel counts from 1 to 99." }
    } else if List.len(words) == 6 and (crate < 1 or crate > 500) {
        { ..model, ok: Bool.False, message: "ERROR: enter a discharge rate from 0.1 to 50.0 C." }
    } else if model.over {
        { ..model, ok: Bool.False, message: "GAME OVER - press [Reset] to restart round ${model.round.to_str()}; banked points are kept." }
    } else if solved_pack(model) {
        { ..model, ok: Bool.False, message: "Already solved - press [Next] to bank it, or [Reset] to retry the round." }
    } else if !model.demo and model.series > 0 and cell_v == model.cell_v and cell_ah == model.cell_ah and series == model.series and parallel == model.parallel and crate != model.crate {
        ## Same pack, new discharge rate: a calculator update, not
        ## another attempt at the round.
        updated = { ..model, crate, ok: Bool.True, message: "" }
        { ..updated, message: pack_message(updated) }
    } else if !model.demo and model.series > 0 and cell_v == model.cell_v and cell_ah == model.cell_ah and series == model.series and parallel == model.parallel and crate == model.crate {
        { ..model, ok: Bool.False, message: "ERROR: same pack as current - no attempt used. Change series or parallel." }
    } else {
        candidate = {
            ..model,
            cell_v,
            cell_ah,
            series,
            parallel,
            crate,
            demo: Bool.False,
            over: Bool.False,
            ok: Bool.True,
            message: "",
        }
        scored = score_of(candidate)
        miss = correct_cell(candidate) and !exact_fit(candidate)
        tries = if miss { model.tries + 1 } else { model.tries }
        settled = {
            ..candidate,
            tries,
            over: tries >= tries_limit(model) and !exact_fit(candidate),
            best: if scored > model.best { scored } else { model.best },
        }
        { ..settled, message: pack_message(settled) }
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

## Snapshot flags bitfield (1 = demo pack, 2 = game over). The U64
## annotation matters: an unconstrained numeric literal here does not
## render as a plain integer, which would break both the exact
## snapshot text and restore's all-digits field validation.
flag_bits : Model -> U64
flag_bits = |model| (if model.demo { 1 } else { 0 }) + (if model.over { 2 } else { 0 })

## Snapshot the validated input, never the calculated result. The
## legacy pack command stays first and unchanged; challenge state is
## an additive " | challenge <round> <solved> <best> <hints> <tries>
## <banked> <flags> <variant> <relief>" suffix (flags: 1 = demo
## pack, 2 = game over),
## or a bare "challenge ..." line when no pack is set yet, and a
## final " | msg <ok> <message>" suffix so even hint, refusal and
## game-over states restore exactly instead of regaining attempts
## or turning a demo into a typed solve. A fresh model still
## snapshots to "" exactly as before. No message this app produces
## contains " | msg ", so the suffix splits unambiguously.
snapshot : Model -> Str
snapshot = |model| {
    if model == init(0) {
        ""
    } else {
        flags = flag_bits(model)
        state = "${model.round.to_str()} ${model.solved.to_str()} ${model.best.to_str()} ${model.hints.to_str()} ${model.tries.to_str()} ${model.banked.to_str()} ${flags.to_str()} ${model.variant.to_str()} ${model.relief.to_str()}"
        base = if model.series == 0 {
            "challenge ${state}"
        } else if model.crate > 0 {
            "pack ${fmt_scaled(model.cell_v, 2)} ${fmt_scaled(model.cell_ah, 2)} ${model.series.to_str()} ${model.parallel.to_str()} ${fmt_trim(model.crate, 1)} | challenge ${state}"
        } else {
            "pack ${fmt_scaled(model.cell_v, 2)} ${fmt_scaled(model.cell_ah, 2)} ${model.series.to_str()} ${model.parallel.to_str()} | challenge ${state}"
        }
        ok_text = if model.ok { "1" } else { "0" }
        "${base} | msg ${ok_text} ${model.message}"
    }
}

## Restore accepts the new suffixed form, the bare challenge form,
## older 4- and 7-field challenge suffixes, and legacy snapshots that are
## just a pack command (round 1, best recomputed from that pack, no
## attempt charged for replaying it). Corrupt challenge fields -
## wrong field count or non-numeric values - and anything else fall
## back to init instead of being silently half-applied.
restore : Str -> Model
restore = |text| {
    msg_parts = Str.split_on(text, " | msg ")
    base_text = Commands.arg(msg_parts, 0)
    parts = Str.split_on(base_text, " | challenge ")
    parsed = if Str.starts_with(base_text, "pack ") and List.len(parts) == 2 and challenge_words_valid(Str.split_on(Commands.arg(parts, 1), " "), 0) and challenge_plausible(Str.split_on(Commands.arg(parts, 1), " "), 0) {
        replayed = update(init(0), 1, Commands.arg(parts, 0))
        if replayed.series == 0 {
            { model: init(0), valid: Bool.False }
        } else {
            fresh = { ..replayed, tries: 0, demo: Bool.False, over: Bool.False }
            stated = with_state(fresh, Str.split_on(Commands.arg(parts, 1), " "), 0)
            { model: { ..stated, ok: Bool.True, message: pack_message(stated) }, valid: Bool.True }
        }
    } else if Str.starts_with(base_text, "pack ") and List.len(parts) == 1 {
        replayed = update(init(0), 1, base_text)
        if replayed.series == 0 {
            { model: init(0), valid: Bool.False }
        } else {
            fresh = { ..replayed, tries: 0, demo: Bool.False, over: Bool.False }
            { model: { ..fresh, ok: Bool.True, message: pack_message(fresh) }, valid: Bool.True }
        }
    } else if Str.starts_with(base_text, "challenge ") and challenge_words_valid(Str.split_on(base_text, " "), 1) and challenge_plausible(Str.split_on(base_text, " "), 1) {
        stated = with_state(init(0), Str.split_on(base_text, " "), 1)
        { model: { ..stated, ok: Bool.True, message: goal_line(stated) }, valid: Bool.True }
    } else if base_text == "" and List.len(msg_parts) == 1 {
        { model: init(0), valid: Bool.True }
    } else {
        { model: init(0), valid: Bool.False }
    }
    if !parsed.valid or List.len(msg_parts) == 1 {
        parsed.model
    } else if List.len(msg_parts) == 2 {
        msg_words = Str.split_on(Commands.arg(msg_parts, 1), " ")
        message = join_words(msg_words, 1, "")
        if (Commands.arg(msg_words, 0) == "0" or Commands.arg(msg_words, 0) == "1") and message != "" {
            { ..parsed.model, ok: Commands.arg(msg_words, 0) == "1", message }
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

join_words : List(Str), U64, Str -> Str
join_words = |words, idx, out| {
    if idx >= List.len(words) {
        out
    } else {
        word = Commands.arg(words, idx)
        join_words(words, idx + 1, if out == "" { word } else { "${out} ${word}" })
    }
}

## Exactly the legacy 4 fields, the previous 7, or the current
## 9 (adding variant and relief), all numeric.
challenge_words_valid : List(Str), U64 -> Bool
challenge_words_valid = |words, offset| {
    count = if List.len(words) > offset { List.len(words) - offset } else { 0 }
    (count == 4 or count == 7 or count == 9) and all_digits_from(words, offset)
}

all_digits_from : List(Str), U64 -> Bool
all_digits_from = |words, idx| {
    if idx >= List.len(words) {
        Bool.True
    } else {
        is_digits(Commands.arg(words, idx)) and all_digits_from(words, idx + 1)
    }
}

## Cross-field plausibility, so a forged snapshot cannot mint
## banked points, solved rounds or hints the game never awarded:
## round is where the solved total says it must be, hints are at
## most the three the game sells, a solved history implies a best
## of 100, banked points lie between the 10-pt floor and the
## per-round ceiling (100, then 50 on later laps) for the solved
## total, and game over implies the miss allowance was spent.
## Legacy 4-field suffixes state no tries/banked/flags/variant/
## relief (7-field state no variant/relief), so only
## the fields they do state are checked.
challenge_plausible : List(Str), U64 -> Bool
challenge_plausible = |words, offset| {
    count = List.len(words) - offset
    round_raw = whole_num(Commands.arg(words, offset))
    solved_raw = whole_num(Commands.arg(words, offset + 1))
    best_raw = whole_num(Commands.arg(words, offset + 2))
    hints_raw = whole_num(Commands.arg(words, offset + 3))
    tries_raw = whole_num(Commands.arg(words, offset + 4))
    banked_raw = whole_num(Commands.arg(words, offset + 5))
    flags_raw = whole_num(Commands.arg(words, offset + 6))
    variant_raw = whole_num(Commands.arg(words, offset + 7))
    relief_raw = whole_num(Commands.arg(words, offset + 8))
    capped_solved = if solved_raw > 9999 { 9999 } else { solved_raw }
    bank_ceiling = if capped_solved <= max_round { capped_solved * 100 } else { max_round * 100 + (capped_solved - max_round) * 50 }
    base_limit = if solved_raw >= max_round { 4 } else { max_tries }
    limit = base_limit + (if count == 9 { relief_raw } else { 0 })
    round_raw >= 1 and round_raw <= max_round and solved_raw <= 9999 and solved_raw % max_round == round_raw - 1 and best_raw <= 100 and (solved_raw == 0 or best_raw == 100) and hints_raw <= 3 and (count == 4 or (tries_raw <= max_tries + 4 and banked_raw >= solved_raw * 10 and banked_raw <= bank_ceiling and flags_raw <= 3 and ((flags_raw / 2) % 2 == 0 or tries_raw >= limit))) and (count != 9 or (variant_raw <= 3 and relief_raw <= 4 and relief_raw % 2 == 0 and (relief_raw == 0 or tries_raw >= base_limit)))
}

## Apply "<round> <solved> <best> <hints> [<tries> <banked> <flags>]"
## words at `offset`, with corrupt values clamped back into range.
## The stated best is authoritative, not floored at what replaying
## the pack would earn: a demo pack sets no best, so flooring would
## invent a best of 100 for the example and break exact restore.
## (Legacy pack-only snapshots, which state no best, recompute it
## from the replay in their own branch above.) A demo flag with no
## pack is dropped as inconsistent.
with_state : Model, List(Str), U64 -> Model
with_state = |model, words, offset| {
    round_raw = whole_num(Commands.arg(words, offset))
    solved_raw = whole_num(Commands.arg(words, offset + 1))
    best_raw = whole_num(Commands.arg(words, offset + 2))
    hints_raw = whole_num(Commands.arg(words, offset + 3))
    tries_raw = whole_num(Commands.arg(words, offset + 4))
    banked_raw = whole_num(Commands.arg(words, offset + 5))
    flags_raw = whole_num(Commands.arg(words, offset + 6))
    variant_raw = whole_num(Commands.arg(words, offset + 7))
    relief_raw = whole_num(Commands.arg(words, offset + 8))
    best_capped = if best_raw > 100 { 100 } else { best_raw }
    {
        ..model,
        round: if round_raw >= 1 and round_raw <= max_round { round_raw } else { 1 },
        solved: if solved_raw > 9999 { 9999 } else { solved_raw },
        best: best_capped,
        hints: if hints_raw > 9999 { 9999 } else { hints_raw },
        tries: if tries_raw > max_tries { max_tries } else { tries_raw },
        banked: if banked_raw > 999999 { 999999 } else { banked_raw },
        demo: model.series > 0 and flags_raw % 2 == 1,
        over: (flags_raw / 2) % 2 == 1,
        variant: if variant_raw <= 3 { variant_raw } else { 0 },
        relief: if relief_raw > 4 { 4 } else { relief_raw },
    }
}

## Oracle helpers: a typed round-1 solve (not the demo), playing a
## whole lap by typing each round's exact pack and pressing next,
## and replaying a list of pack commands for the lose path.
solve1 : Model
solve1 = update(init(0), 1, "pack 3.7 3.0 4 2")

play_lap : Model, U64 -> Model
play_lap = |model, left| {
    if left == 0 {
        model
    } else {
        play_lap(update(update(model, 1, solution_command(model)), 1, "next"), left - 1)
    }
}

play_packs : Model, List(Str), U64 -> Model
play_packs = |model, commands, idx| {
    if idx >= List.len(commands) {
        model
    } else {
        play_packs(update(model, 1, Commands.arg(commands, idx)), commands, idx + 1)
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
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "pack 3.7 3.0 4 2 10"))) == update(init(0), 1, "pack 3.7 3.0 4 2 10")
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
expect Str.contains(view(init(0)), "[Hint] [Status] [Reset] [Example] [Help]")
expect Str.contains(view(init(0)), "GOAL R1/12: >=14.8 V, >=6.0 Ah, 3.7 V/3.0 Ah cells, <=8 cells, 6 misses")
expect Str.contains(view(init(0)), "Score: 0/100 Grade: - Best: 0 Banked: 0 Solved: 0 Hints: 0 Tries: 0/6")
expect Str.contains(stdio_view(init(0)), "[Hint] [Status] [Reset] [Example] [Help]")
expect Str.contains(records(example(init(0))), "GOAL R1/12")
expect score_of(example(init(0))) == 100
expect grade_of(example(init(0))) == "S"
expect score_line(example(init(0))) == "Score: 100/100 Grade: S Best: 0 Banked: 0 Solved: 0 Hints: 3 Tries: 0/6"
expect warning_line(example(init(0))) == "Demo pack fits - type it yourself to solve; [Next] will not bank a demo."
expect warning_line(solve1) == "Exact fit - SOLVED. Press [Next] to bank 100 pts."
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
expect update(solve1, 1, "pack 3.7 3.0 4 1").best == 100
expect !update(solve1, 1, "pack 3.7 3.0 4 1").ok
expect update(solve1, 1, "pack 3.7 3.0 4 1").series == 4
expect update(init(0), 1, "[Hint]") == update(init(0), 1, "hint")
expect update(init(0), 1, "hint").hints == 1
expect Str.contains(update(update(init(0), 1, "hint"), 1, "clue").message, "at least 4S for voltage and 2P")
expect Str.contains(update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "tip").message, "try pack 3.7 3.0 4 2")
expect !update(init(0), 1, "hint please").ok
expect update(init(0), 1, "hint please").hints == 0
expect Str.contains(update(solve1, 1, "hint").message, "Already solved")
expect update(solve1, 1, "hint").hints == 0
expect !update(init(0), 1, "next").ok
expect update(init(0), 1, "next").round == 1
expect update(solve1, 1, "advance") == update(solve1, 1, "next")
expect update(solve1, 1, "next").round == 2
expect update(solve1, 1, "next").solved == 1
expect update(solve1, 1, "next").series == 0
expect update(solve1, 1, "next").best == 100
expect update(solve1, 1, "next").banked == 100
expect Str.contains(view(update(solve1, 1, "next")), "GOAL R2/12: >=22.2 V, >=9.0 Ah, 3.7 V/3.0 Ah cells, <=18 cells, 6 misses")
expect score_of(update(update(solve1, 1, "next"), 1, "pack 3.7 3.0 6 3")) == 100
expect update(update(update(solve1, 1, "next"), 1, "pack 3.7 3.0 6 3"), 1, "next").round == 3
expect update(update(update(solve1, 1, "next"), 1, "pack 3.7 3.0 6 3"), 1, "next").banked == 200
expect score_of(update(restore("challenge 12 11 100 0"), 1, "pack 3.6 3.4 18 12")) == 100
expect update(update(restore("challenge 12 11 100 0"), 1, "pack 3.6 3.4 18 12"), 1, "next").round == 1
expect update(update(restore("challenge 12 11 100 0"), 1, "pack 3.6 3.4 18 12"), 1, "next").solved == 12
expect update(init(0), 1, "PACK 3.7 3.0 4 2") == solve1
expect update(init(0), 1, "build 3.7 3.0 4 2") == solve1
expect update(init(0), 1, "demo") == example(init(0))
expect update(example(init(0)), 1, "[Reset]").series == 0
expect update(update(solve1, 1, "next"), 1, "[Reset]").round == 2
expect update(update(solve1, 1, "next"), 1, "[Reset]").solved == 1
expect update(update(solve1, 1, "next"), 1, "[Reset]").banked == 100
expect update(update(solve1, 1, "next"), 1, "reset all") == init(0)
expect update(init(0), 1, "?") == update(init(0), 1, "help")
expect Str.contains(update(solve1, 1, "score").message, "Score: 100/100 Grade: S")
expect !update(init(0), 1, "frobnicate").ok
expect Str.contains(update(init(0), 1, "frobnicate").message, "ERROR: unknown 'frobnicate'")
expect update(example(init(0)), 1, "bogus").cell_v == 370
expect !update(init(0), 1, "next please").ok
expect snapshot(init(0)) == ""
expect snapshot(example(init(0))) == "pack 3.7 3.0 4 2 | challenge 1 0 0 3 0 0 1 0 0 | msg 1 4S2P pack of 3.7 V, 3.0 Ah cells. Demo only - type this pack yourself to solve it. (-45 banked pts, full hint debt: example shows the exact fit)"
expect snapshot(solve1) == "pack 3.7 3.0 4 2 | challenge 1 0 100 0 0 0 0 0 0 | msg 1 4S2P pack of 3.7 V, 3.0 Ah cells. SOLVED - press [Next] to bank 100 pts."
expect restore("pack 3.7 3.0 4 2") == solve1
expect restore("pack 3.7 3.0 4 2") != example(init(0))
expect restore("pack 3.7 3.0 4 2 10") == update(init(0), 1, "pack 3.7 3.0 4 2 10")
expect snapshot(update(solve1, 1, "next")) == "challenge 2 1 100 0 0 100 0 0 0 | msg 1 Banked 100 pts (total 100). GOAL R2/12: >=22.2 V, >=9.0 Ah, 3.7 V/3.0 Ah cells, <=18 cells, 6 misses"
expect restore(snapshot(update(solve1, 1, "next"))) == update(solve1, 1, "next")
expect restore(snapshot(update(update(solve1, 1, "next"), 1, "pack 3.7 3.0 6 3"))) == update(update(solve1, 1, "next"), 1, "pack 3.7 3.0 6 3")
expect restore("") == init(0)
expect restore("garbage") == init(0)
expect restore("challenge 99 0 0 0").round == 1

## Second-pass regressions: demo cannot bank, hints are capped and
## cost banked points, misses cost points and the sixth loses, and
## a full typed lap wins. Banked trace: 100 - 15 (one hint) - 5
## (one miss) = 80; a clean lap banks 12 x 100 = 1200.
expect !update(example(init(0)), 1, "next").ok
expect update(example(init(0)), 1, "next").banked == 0
expect solved_pack(update(example(init(0)), 1, "pack 3.7 3.0 4 2"))
expect update(example(init(0)), 1, "pack 3.7 3.0 4 2").hints == 3
expect update(update(example(init(0)), 1, "pack 3.7 3.0 4 2"), 1, "next").banked == 55
expect !update(solve1, 1, "example").ok
expect !update(solve1, 1, "example").demo
expect update(update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "hint"), 1, "hint").hints == 3
expect !update(update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "hint"), 1, "hint").ok
expect update(update(update(update(init(0), 1, "hint"), 1, "pack 3.7 3.0 4 1"), 1, "pack 3.7 3.0 4 2"), 1, "next").banked == 80
expect update(init(0), 1, "pack 3.7 3.0 4 1").tries == 1
expect update(update(init(0), 1, "pack 3.7 3.0 4 1"), 1, "pack 3.7 3.0 4 1").tries == 1
expect !update(update(init(0), 1, "pack 3.7 3.0 4 1"), 1, "pack 3.7 3.0 4 1").ok
expect update(init(0), 1, "pack 14.8 6.0 1 1").tries == 0
expect warning_line(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1"], 0)) == "DANGER: last attempt - one more correct-cell miss loses the round."
expect play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0).over
expect play_lap(init(0), 11).round == 12
expect play_lap(init(0), 11).solved == 11
expect play_lap(init(0), 12).round == 1
expect play_lap(init(0), 12).solved == 12
expect play_lap(init(0), 12).banked == 1200
expect Str.contains(play_lap(init(0), 12).message, "WIN - all 12 rounds solved!")
expect restore(snapshot(play_lap(init(0), 12))) == play_lap(init(0), 12)
expect List.all(panel_lines(play_lap(init(0), 12)), |line| Str.count_utf8_bytes(line) <= 78)
expect List.all(panel_lines(solve1), |line| Str.count_utf8_bytes(line) <= 78)

## Lose path in round 2, after banking round 1: six correct-cell
## misses end the round, every play command refuses with feedback,
## and reset retries round 2 keeping solved and banked points.
expect play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0).over
expect play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0).banked == 100
expect Str.contains(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0).message, "GAME OVER")
expect !update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "pack 3.7 3.0 6 3").ok
expect update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "pack 3.7 3.0 6 3").series == 7
expect !update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "hint").ok
expect !update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "next").ok
expect !update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "example").ok
expect update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "reset").round == 2
expect update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "reset").banked == 100
expect !update(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0), 1, "reset").over
expect restore(snapshot(play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0))) == play_packs(update(solve1, 1, "next"), ["pack 3.7 3.0 6 2", "pack 3.7 3.0 5 3", "pack 3.7 3.0 7 3", "pack 3.7 3.0 6 4", "pack 3.7 3.0 5 2", "pack 3.7 3.0 7 2"], 0)

## Input regressions: no single-letter next, pasted lines are not
## joined, argument-taking forms of bare commands explain
## themselves, and huge numbers refuse instead of overflowing.
expect canonical("n") == "n"
expect update(solve1, 1, "n").round == 1
expect !update(init(0), 1, "hint\nnext").ok
expect update(init(0), 1, "hint\nnext").hints == 0
expect Str.contains(update(init(0), 1, "hint\nnext").message, "one command at a time")
expect update(init(0), 1, "hint\n").hints == 1
expect !update(solve1, 1, "reset please").ok
expect update(solve1, 1, "reset please").series == 4
expect Str.contains(update(solve1, 1, "reset please").message, "reset all")
expect !update(solve1, 1, "example please").ok
expect update(solve1, 1, "example please").series == 4
expect !update(solve1, 1, "help please").ok
expect !update(init(0), 1, "pack 99999999999999999 3.0 4 2").ok
expect !update(init(0), 1, "pack 3.7 99999999999999999 4 2").ok
expect update(example(init(0)), 1, "pack 99999999999999999 3.0 4 2").cell_v == 370
expect update(init(0), 1, "[Status]").ok
expect update(init(0), 1, "[Help]").ok
expect update(init(0), 1, "[Example]") == example(init(0))

## Snapshot regressions: transient states restore exactly, older
## 4-field suffixes still restore, corrupt fields fall back to
## init, and legacy replay charges no attempt.
expect restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
expect restore(snapshot(update(solve1, 1, "bogus"))) == update(solve1, 1, "bogus")
expect restore(snapshot(update(init(0), 1, "bogus"))) == update(init(0), 1, "bogus")
expect !solved_pack(restore(snapshot(example(init(0)))))
expect restore("pack 3.7 3.0 4 2 | challenge 1 0 100 0") == solve1
expect restore("challenge 2 1 100 0").round == 2
expect restore("challenge 2 1 100 0").banked == 0
expect restore("challenge 2") == init(0)
expect restore("challenge 2 x y z") == init(0)
expect restore("pack 3.7 3.0 4 2 | challenge 1 0") == init(0)
expect restore("pack bogus 3.0 4 2") == init(0)
expect restore("pack 3.7 3.0 4 1").tries == 0
expect restore("pack 3.7 3.0 4 1").series == 4
expect restore(snapshot(update(solve1, 1, "status"))) == update(solve1, 1, "status")
expect restore(snapshot(update(init(0), 1, "help"))) == update(init(0), 1, "help")
expect update(update(solve1, 1, "next"), 1, "[Reset]\n").banked == 100
expect update(update(solve1, 1, "next"), 1, "reset\n").round == 2
expect update(solve1, 1, "[Reset]\n").series == 0
expect !update(init(0), 1, "hint\n\n").ok
expect update(init(0), 1, "[Hint]\n").hints == 1
expect restore("challenge 1 0 0 0 6 0 2").over
expect !restore("challenge 1 0 0 0 6 0 0").over

## Third-pass regressions: declared state-aware Buttons row with
## every label driving its command, example charged where it is
## the exact fit, reset preserving spent hints/attempts, harder
## later laps, crate-only updates burning no attempt, forged
## snapshots refused, and invalid input always answered.
expect Str.contains(view(init(0)), "Buttons: [Hint] [Status] [Reset] [Example] [Help]")
expect Str.contains(view(solve1), "Buttons: [Next] [Status] [Reset] [Help]")
expect Str.contains(view(example(init(0))), "Buttons: [Status] [Reset] [Help]")
expect Str.contains(view(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0)), "Buttons: [Reset] [Status] [Help]")
expect update(init(0), 1, "[HINT]") == update(init(0), 1, "hint")
expect update(solve1, 1, "[NEXT]") == update(solve1, 1, "next")
expect update(init(0), 1, "[EXAMPLE]") == example(init(0))
expect update(init(0), 1, "[STATUS]").ok
expect example(init(0)).hints == 3
expect !update(example(init(0)), 1, "example").ok
expect update(example(init(0)), 1, "example").hints == 3
expect !update(play_packs(init(0), ["hint", "hint", "hint"], 0), 1, "example").ok
expect update(play_packs(init(0), ["hint", "hint", "hint"], 0), 1, "example").series == 0
expect update(update(init(0), 1, "hint"), 1, "reset").hints == 1
expect update(update(init(0), 1, "pack 3.7 3.0 4 1"), 1, "reset").tries == 1
expect update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0), 1, "reset").tries == 6
expect solved_pack(update(update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0), 1, "reset"), 1, "pack 3.7 3.0 4 2"))
expect !update(update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0), 1, "reset"), 1, "pack 3.7 3.0 4 1").over
expect play_lap(init(0), 24).banked == 1800
expect play_lap(init(0), 24).solved == 24
expect Str.contains(play_lap(init(0), 12).message, "Harder lap: 4 misses, 50-pt rounds.")
expect play_packs(play_lap(init(0), 12), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3"], 0).over
expect restore(snapshot(play_lap(init(0), 24))) == play_lap(init(0), 24)
expect update(update(init(0), 1, "pack 3.7 3.0 4 1"), 1, "pack 3.7 3.0 4 1 10").tries == 1
expect update(update(init(0), 1, "pack 3.7 3.0 4 1"), 1, "pack 3.7 3.0 4 1 10").crate == 100
expect update(update(init(0), 1, "pack 3.7 3.0 4 1"), 1, "pack 3.7 3.0 4 1 10").ok
expect restore("challenge 1 0 100 0 0 999999 0") == init(0)
expect restore("challenge 12 0 100 0") == init(0)
expect restore("challenge 1 0 0 9") == init(0)
expect restore("pack 3.7 3.0 4 2 | challenge 1 0 100 0 0 500 0") == init(0)
expect restore("challenge 2 1 50 0") == init(0)
expect !update(init(0), 1, "pack 3.7 3.0 4 2 10 extra").ok
expect !update(init(0), 1, "status please").ok
expect !update(init(0), 1, "reset all please").ok
expect !update(init(0), 1, "").ok
expect update(init(0), 1, "pack 3.70 3.00 4 2") == solve1
expect !update(init(0), 1, "pack .7 3.0 4 2").ok

## Arcade-quarter regressions: seed variants (0 = legacy), no dead
## Buttons, example/hint reveal debt surviving reset and restore,
## loss relief easing without refunding debt, junk ERROR
## zero-change, and forged variant/relief snapshots refused.
expect init(4) == init(0)
expect init(5).variant == 1
expect Str.contains(view(init(1)), "GOAL R1/12: >=18.5 V, >=9.0 Ah, 3.7 V/3.0 Ah cells, <=15 cells, 6 misses")
expect Str.contains(view(init(2)), "GOAL R1/12: >=22.2 V, >=6.0 Ah, 3.7 V/3.0 Ah cells, <=12 cells, 6 misses")
expect Str.contains(view(init(3)), "GOAL R1/12: >=14.8 V, >=12.0 Ah, 3.7 V/3.0 Ah cells, <=16 cells, 6 misses")
expect !solved_pack(update(init(1), 1, "pack 3.7 3.0 4 2"))
expect update(init(1), 1, "pack 3.7 3.0 4 2").tries == 1
expect solved_pack(update(init(1), 1, "pack 3.7 3.0 5 3"))
expect play_lap(init(1), 12).banked == 1200
expect Str.contains(play_lap(init(3), 12).message, "WIN")
expect List.all(panel_lines(play_lap(init(1), 11)), |line| Str.count_utf8_bytes(line) <= 78)
expect restore(snapshot(init(1))) == init(1)
expect restore(snapshot(update(init(2), 1, "hint"))) == update(init(2), 1, "hint")
expect restore("pack 3.7 3.0 4 2 | challenge 1 0 100 0 0 0 0") == solve1
expect restore("challenge 1 0 0 0 0 0 0 9 0") == init(0)
expect restore("challenge 1 0 0 0 0 0 0 0 2") == init(0)
expect Str.contains(view(play_packs(init(0), ["hint", "hint", "hint"], 0)), "Buttons: [Status] [Reset] [Help]")
expect Str.contains(view(example(init(1))), "Buttons: [Hint] [Status] [Reset] [Help]")
expect example(init(1)).hints == 0
expect !Str.contains(update(play_packs(init(0), ["hint", "hint", "hint"], 0), 1, "hint").message, "pack 3.7")
expect update(update(init(0), 1, "hint"), 1, "example").hints == 3
expect update(play_packs(init(0), ["hint", "hint", "reset all"], 0), 1, "pack 3.7 3.0 4 2").hints == 2
expect update(play_packs(init(0), ["hint", "hint", "reset all", "pack 3.7 3.0 4 2"], 0), 1, "next").banked == 70
expect play_packs(init(1), ["hint", "reset all"], 0).variant == 1
expect play_packs(init(1), ["hint", "reset all"], 0).hints == 1
expect restore(snapshot(play_packs(init(1), ["hint", "reset all"], 0))) == play_packs(init(1), ["hint", "reset all"], 0)
expect update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0), 1, "reset").relief == 2
expect play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2", "reset", "pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2"], 0).over
expect update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2", "reset", "pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2"], 0), 1, "reset").relief == 4
expect restore(snapshot(update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0), 1, "reset"))) == update(play_packs(init(0), ["pack 3.7 3.0 4 1", "pack 3.7 3.0 3 2", "pack 3.7 3.0 5 2", "pack 3.7 3.0 4 3", "pack 3.7 3.0 3 1", "pack 3.7 3.0 6 2"], 0), 1, "reset")
expect grade_of(update(init(0), 1, "pack 3.7 3.0 1 1")) == "F"
expect Str.contains(update(play_packs(init(0), ["hint", "pack 3.7 3.0 4 1"], 0), 1, "bogus").message, "ERROR:")
expect update(play_packs(init(0), ["hint", "pack 3.7 3.0 4 1"], 0), 1, "bogus").hints == 1
expect update(play_packs(init(0), ["hint", "pack 3.7 3.0 4 1"], 0), 1, "bogus").tries == 1
expect update(play_packs(init(0), ["hint", "pack 3.7 3.0 4 1"], 0), 1, "pack 99 99 99 100").series == 4
expect Str.contains(update(solve1, 1, "pack x").message, "ERROR:")
expect update(solve1, 1, "pack x").series == 4
