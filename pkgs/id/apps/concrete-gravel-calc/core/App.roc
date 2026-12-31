import kit.Campaign
import kit.Commands
import kit.Panel
import shared.Portions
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
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| if model.game_status == 0 {
    Panel.with_actions(panel(model), "Try an example", [
        { id: "play", action: "play", label: "play" },
        { id: "example", action: "example", label: "example" },
        { id: "help", action: "help", label: "help" },
        { id: "reset", action: "reset", label: "reset" },
    ])
} else if model.game_status == 1 {
    if model.has_prev and undoable(model) {
        Panel.with_actions(panel(model), "Try an example", [
            { id: "answer", action: "answer", label: "answer" },
            { id: "plus", action: "+", label: "+" },
            { id: "minus", action: "-", label: "-" },
            { id: "hint", action: "hint", label: "hint" },
            { id: "undo", action: "undo", label: "undo" },
            { id: "score", action: "score", label: "score" },
            { id: "help", action: "help", label: "help" },
            { id: "quit", action: "quit", label: "quit" },
        ])
    } else {
        Panel.with_actions(panel(model), "Try an example", [
            { id: "answer", action: "answer", label: "answer" },
            { id: "plus", action: "+", label: "+" },
            { id: "minus", action: "-", label: "-" },
            { id: "hint", action: "hint", label: "hint" },
            { id: "score", action: "score", label: "score" },
            { id: "help", action: "help", label: "help" },
            { id: "quit", action: "quit", label: "quit" },
        ])
    }
} else if champion(model) {
    Panel.with_actions(panel(model), "Try an example", [
        { id: "play", action: "play", label: "play" },
        { id: "score", action: "score", label: "score" },
        { id: "help", action: "help", label: "help" },
        { id: "quit", action: "quit", label: "quit" },
    ])
} else {
    Panel.with_actions(panel(model), "Try an example", [
        { id: "next", action: "next", label: "next" },
        { id: "play", action: "play", label: "play" },
        { id: "score", action: "score", label: "score" },
        { id: "help", action: "help", label: "help" },
        { id: "quit", action: "quit", label: "quit" },
    ])
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## Canonicalise before anything else (dispatch, tape, snapshot): ASCII
## case folds and tabs become spaces, so typed button labels and
## SHOUTED commands work exactly like their lowercase forms.
canonical : Str -> Str
canonical = |raw| Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else if b == 9 { 32 } else { b }))

game_help = "GOAL: clear all 8 jobs ordering the exact bag count. answer <n> (or a bare number, or + / - then answer), hint (at most 3 a job, charged off the award and final), score, help, quit. Undo only takes back a + / - pick or banking after a win - answers and hints cannot be probed and taken back. The calculator, example and reset are locked during and after a campaign; quit first. Winning banks once into a harder set with different jobs; winning that set is the championship, so next cannot farm it - play fresh or quit. Losing the harder set: next retries it, play eases back to the normal set. A loss grades F."

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    text = canonical(raw)
    trimmed = Str.trim(text)
    if Str.count_utf8_bytes(text) <= 160 and trimmed == "reset" and model.game_status != 0 {
        Commands.fail(model, "ERROR: reset does not wipe a campaign. Finish the job, or type quit for the calculator, play for a fresh campaign, or next after a win or loss.")
    } else if Str.count_utf8_bytes(text) <= 160 and trimmed == "example" and model.game_status != 0 {
        Commands.fail(model, "ERROR: the example is locked during a campaign so it cannot answer a job. Type quit first.")
    } else if Str.count_utf8_bytes(text) <= 160 and (trimmed == "help" or trimmed == "?") and model.game_status != 0 {
        { ..model, ok: Bool.True, message: game_help }
    } else {
        Commands.dispatch(model, text, 160, "Lengths are metres, depths, widths and diameters are millimetres. For a bag count, add the litres of mixed concrete one bag makes, from its label. ${help}", { reset: init, example, apply: dispatch_submit })
    }
}

## `lines` holds the last result and `command` the input that made it.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_pick : U64,
    game_hints : U64,
    game_streak : U64,
    game_status : U64,
    prev_level : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_pick : U64,
    prev_hints : U64,
    prev_streak : U64,
    prev_status : U64,
    has_prev : Bool,
}

title = "Concrete & Gravel Volume"
app_id = "concrete-gravel-calc"
help = "GOAL: clear 8 jobs ordering the exact bag count. Buttons: play | example | help | reset. Play the 8-job challenge with play (answer <n>, hint, undo, next, quit), or use the calculator. Enter slab 5 2 100 20 for a 5 m by 2 m slab 100 mm deep with bags that make 20 L each, footing 12 400 300 for a 12 m strip 400 mm wide and 300 mm deep, post 300 600 6 for six holes 300 mm across and 600 mm deep, or gravel 20 75 for 20 square metres 75 mm deep. The bag size is optional on the first three."

init : U64 -> Model
init = |_seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

example : Model -> Model
example = |model| if model.game_status != 0 {
    Commands.fail(model, "ERROR: the example is locked during a campaign so it cannot answer a job. Type quit first.")
} else {
    apply(Campaign.cleared(model), ["slab", "5", "2", "100", "20"])
}

done : Model, List(Str), List(Str), Str -> Model
done = |model, words, result, message| { ..Campaign.cleared(model), lines: result, command: Str.join_with(words, " "), ok: Bool.True, message: if model.game_status != 0 { "${message} Campaign cleared." } else { message } }

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { Commands.fail(model, "ERROR: type enter on its own to commit your pick, or answer <n>.") }
    "go" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { Commands.fail(model, "ERROR: type go on its own to commit your pick, or answer <n>.") }
    "reset" => Commands.fail(model, "ERROR: type reset on its own - nothing was cleared.")
    "example" => Commands.fail(model, "ERROR: type example on its own - nothing was changed.")
    "help" => Commands.fail(model, "ERROR: type help on its own.")
    "?" => Commands.fail(model, "ERROR: type ? on its own for help.")
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True, words)
    "up" => adjust_pick(model, Bool.True, words)
    "right" => adjust_pick(model, Bool.True, words)
    "more" => adjust_pick(model, Bool.True, words)
    "w" => adjust_pick(model, Bool.True, words)
    "d" => adjust_pick(model, Bool.True, words)
    "-" => adjust_pick(model, Bool.False, words)
    "down" => adjust_pick(model, Bool.False, words)
    "left" => adjust_pick(model, Bool.False, words)
    "less" => adjust_pick(model, Bool.False, words)
    "s" => adjust_pick(model, Bool.False, words)
    "a" => adjust_pick(model, Bool.False, words)
    "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: score_text(model) } } else { Commands.fail(model, "ERROR: type score on its own.") }
    "quit" => quit_game(model, words)
    "off" => quit_game(model, words)
    "stop" => quit_game(model, words)
    "undo" => if List.len(words) != 1 { Commands.fail(model, "Type undo on its own.") } else if model.has_prev and undoable(model) { game_undo(model) } else { Commands.fail(model, "ERROR: nothing to undo: answers and hints are final; undo only takes back a + / - pick or banking after a win.") }
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 and numeric_like(Commands.arg(words, 0)) {
        Commands.fail(model, "ERROR: answers are one whole count from 1 to 999 bags - that try was not used. Try answer <n> or a bare number on its own.")
    } else if model.game_status != 0 and List.len(words) == 1 and numeric_like(Commands.arg(words, 0)) {
        Commands.fail(model, "ERROR: no job is running - type next to play on, play for a fresh campaign, or quit for the calculator.")
    } else if model.game_status != 0 and Commands.arg(words, 0) != "slab" and Commands.arg(words, 0) != "footing" and Commands.arg(words, 0) != "post" and Commands.arg(words, 0) != "gravel" {
        Commands.fail(model, "ERROR: unknown command. Type help for the campaign commands - nothing was changed and no try was used.")
    } else {
        apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| if model.game_status == 1 {
    Commands.fail(model, "ERROR: the calculator is locked during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.")
} else if model.game_status != 0 {
    Commands.fail(model, "ERROR: the calculator is locked after a campaign so it cannot wipe your score - type next, play, or quit first.")
} else match Commands.arg(words, 0) {
    "slab" => slab(model, words)
    "footing" => footing(model, words)
    "post" => post(model, words)
    "gravel" => gravel(model, words)
    _ => Commands.fail(model, help)
}

spare = "Order a little extra for spillage, spreading and uneven ground."
depth_message = "Use a whole depth from 1 to 3000 mm."
yield_message = "Use the litres one bag makes, from 0.1 to 1000 L, as printed on the bag."

## The litres per bag in tenths, or 0 when the command leaves it out.
bag_yield : List(Str), U64 -> U64
bag_yield = |words, index| if List.len(words) > index { Portions.amount(Commands.arg(words, index), 1) } else { 0 }

slab : Model, List(Str) -> Model
slab = |model, words| {
    count = List.len(words)
    length = Portions.amount(Commands.arg(words, 1), 3)
    width = Portions.amount(Commands.arg(words, 2), 3)
    depth = Portions.amount(Commands.arg(words, 3), 0)
    per_bag = bag_yield(words, 4)
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(length, 1, 999999) or !within(width, 1, 999999) {
        Commands.fail(model, "Use a length and a width from 0.001 to 999.999 m.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if count == 5 and !within(per_bag, 1, 10000) {
        Commands.fail(model, yield_message)
    } else {
        heading = "Slab ${metres(length)} m x ${metres(width)} m x ${depth.to_str()} mm"
        done(model, words, concrete(heading, length * width * depth, per_bag), spare)
    }
}

footing : Model, List(Str) -> Model
footing = |model, words| {
    count = List.len(words)
    length = Portions.amount(Commands.arg(words, 1), 3)
    width = Portions.amount(Commands.arg(words, 2), 0)
    depth = Portions.amount(Commands.arg(words, 3), 0)
    per_bag = bag_yield(words, 4)
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(length, 1, 999999) {
        Commands.fail(model, "Use a footing length from 0.001 to 999.999 m.")
    } else if !within(width, 1, 3000) {
        Commands.fail(model, "Use a whole footing width from 1 to 3000 mm.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if count == 5 and !within(per_bag, 1, 10000) {
        Commands.fail(model, yield_message)
    } else {
        heading = "Footing ${metres(length)} m long, ${width.to_str()} mm wide, ${depth.to_str()} mm deep"
        done(model, words, concrete(heading, length * width * depth, per_bag), spare)
    }
}

post : Model, List(Str) -> Model
post = |model, words| {
    count = List.len(words)
    across = Portions.amount(Commands.arg(words, 1), 0)
    depth = Portions.amount(Commands.arg(words, 2), 0)
    holes = Portions.amount(Commands.arg(words, 3), 0)
    per_bag = bag_yield(words, 4)
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(across, 1, 1000) {
        Commands.fail(model, "Use a whole hole diameter from 1 to 1000 mm.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if !within(holes, 1, 500) {
        Commands.fail(model, "Use from 1 to 500 holes.")
    } else if count == 5 and !within(per_bag, 1, 10000) {
        Commands.fail(model, yield_message)
    } else {
        plural = if holes == 1 { "post hole" } else { "post holes" }
        heading = "${holes.to_str()} ${plural} ${across.to_str()} mm across, ${depth.to_str()} mm deep"
        volume = rounded(pi_scaled * across * across * depth * holes, 4000000)
        message = "Each hole is a cylinder, worked with pi to six decimals. The posts themselves take up some of this space. ${spare}"
        done(model, words, concrete(heading, volume, per_bag), message)
    }
}

gravel : Model, List(Str) -> Model
gravel = |model, words| {
    count = List.len(words)
    area = Portions.amount(Commands.arg(words, 1), 2)
    depth = Portions.amount(Commands.arg(words, 2), 0)
    density = if count == 4 { Portions.amount(Commands.arg(words, 3), 0) } else { 1600 }
    if count < 3 or count > 4 {
        Commands.fail(model, help)
    } else if !within(area, 1, 10000000) {
        Commands.fail(model, "Use an area from 0.01 to 100000 square metres.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if !within(density, 500, 5000) {
        Commands.fail(model, "Use a whole density from 500 to 5000 kg per cubic metre.")
    } else {
        volume = area * 10000 * depth
        tonnes = rounded(volume * density, 10000000000)
        message = if count == 4 {
            "Weight uses the density you gave. Compacted gravel settles, so order a little extra."
        } else {
            "Weight uses 1600 kg per cubic metre, a common estimating figure for loose gravel. Add your supplier's figure as a third number. Compacted gravel settles, so order a little extra."
        }
        done(
            model,
            words,
            [
                "Gravel over ${scaled(area, 2)} m² at ${depth.to_str()} mm deep",
                "Volume ${cubic(volume)}",
                "Weight about ${scaled(tonnes, 2)} t at ${density.to_str()} kg/m³",
            ],
            message,
        )
    }
}

## The volume lines for `mm3` cubic millimetres of concrete, with a bag count
## when `per_bag` (litres in tenths) is set.
concrete : Str, U64, U64 -> List(Str)
concrete = |heading, mm3, per_bag| {
    bags = if per_bag == 0 {
        "Add the litres one bag makes, from its label, for a bag count"
    } else {
        needed = (mm3 + per_bag * 100000 - 1) / (per_bag * 100000)
        noun = if needed == 1 { "bag" } else { "bags" }
        "${needed.to_str()} ${noun} at ${scaled(per_bag, 1)} L each, rounded up"
    }
    [heading, "Concrete ${cubic(mm3)}", bags]
}

## Pi to six decimals, times 10^6.
pi_scaled : U64
pi_scaled = 3141593

## Cubic millimetres as cubic metres and litres, like 1.2 m³ (1200 L).
cubic : U64 -> Str
cubic = |mm3| {
    litres = rounded(mm3, 1000000)
    "${metres(litres)} m³ (${litres.to_str()} L)"
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Thousandths as a decimal, dropping trailing zeros, like 1.2 or 0.045.
metres : U64 -> Str
metres = |n| {
    rest = n % 1000
    if rest == 0 {
        (n / 1000).to_str()
    } else {
        padding = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        digits = "${padding}${rest.to_str()}"
        trimmed = if rest % 100 == 0 { Str.from_utf8_lossy(List.take_first(Str.to_utf8(digits), 1)) } else if rest % 10 == 0 { Str.from_utf8_lossy(List.take_first(Str.to_utf8(digits), 2)) } else { digits }
        "${(n / 1000).to_str()}.${trimmed}"
    }
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = if places == 1 { 10 } else { 100 }
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else if places == 2 and fraction < 10 {
        "${(n / unit).to_str()}.0${fraction.to_str()}"
    } else if places == 2 and fraction % 10 == 0 {
        "${(n / unit).to_str()}.${(fraction / 10).to_str()}"
    } else {
        "${(n / unit).to_str()}.${fraction.to_str()}"
    }
}

lines : Model -> List(Str)
lines = |model| model.lines

snapshot_base : Model -> Str
snapshot_base = |model| model.command

restore_base : Str -> Model
restore_base = |text| if Str.starts_with(text, "slab ") or Str.starts_with(text, "footing ") or Str.starts_with(text, "post ") or Str.starts_with(text, "gravel ") { update(init(0), 1, text) } else { init(0) }

## Hand-checked oracles. A 4 m by 3 m slab 100 mm deep holds 4 x 3 x 0.1 =
## 1.2 cubic metres, which is 1200 L or 60 bags that make 20 L each.

## --- Challenge campaign ---------------------------------------------------
## Eight escalating jobs, exact answers only: too low falls short, too
## high overshoots. Three tries per job, three lives per campaign, hints
## shave the award, undo takes back one move. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The calculator is paused mid-job (quit first) so a
## stale result can never answer a job; using it after a win/loss clears
## the campaign. Quit/off returns the exact idle model. A win grades
## S/A/B/C/D/F (a loss grades F) and next banks the score once into a
## harder set with different jobs (2 tries, 2 lives, 25-point hints,
## marked by the capped streak of 8 so legacy snapshots still
## restore); winning that set marks the champion in the undo slot, so
## next cannot farm it. A verbatim state-aware Buttons row plus
## declared Panel actions drive the same commands as the text box and
## terminal; answers/hints are final, undo only takes back a pick or
## banking, and reset/example are locked during a campaign.

job_prompt : U64, Bool -> Str
job_prompt = |level, hard| if hard {
    if level == 1 { "Job 1: slab 5 x 3 m, 100 mm deep, bags make 20 L. How many bags?" } else if level == 2 { "Job 2: slab 6 x 4 m, 100 mm deep, bags make 20 L. How many bags?" } else if level == 3 { "Job 3: footing 15 m long, 400 mm wide, 300 mm deep, 20 L bags. Bags?" } else if level == 4 { "Job 4: 8 post holes, 300 mm across, 600 mm deep, 10 L bags. Bags?" } else if level == 5 { "Job 5: slab 3 x 1.5 m, 75 mm deep, bags make 10.5 L. How many bags?" } else if level == 6 { "Job 6: footing 24 m, 500 mm wide, 400 mm deep, 25 L bags. Bags?" } else if level == 7 { "Job 7: 12 post holes, 400 mm across, 900 mm deep, 20 L bags. Bags?" } else if level == 8 { "Job 8: slab 7 x 4.5 m, 150 mm deep, bags make 20 L. How many bags?" } else { "" }
} else if level == 1 { "Job 1: slab 4 x 3 m, 100 mm deep, bags make 20 L. How many bags?" } else if level == 2 { "Job 2: slab 5 x 4 m, 100 mm deep, bags make 20 L. How many bags?" } else if level == 3 { "Job 3: footing 12 m long, 400 mm wide, 300 mm deep, 20 L bags. Bags?" } else if level == 4 { "Job 4: 6 post holes, 300 mm across, 600 mm deep, 10 L bags. Bags?" } else if level == 5 { "Job 5: slab 2.5 x 1.25 m, 75 mm deep, bags make 10.5 L. How many bags?" } else if level == 6 { "Job 6: footing 20 m, 500 mm wide, 400 mm deep, 25 L bags. Bags?" } else if level == 7 { "Job 7: 10 post holes, 400 mm across, 900 mm deep, 20 L bags. Bags?" } else if level == 8 { "Job 8: slab 6.5 x 4.5 m, 150 mm deep, bags make 20 L. How many bags?" } else { "" }

job_answer : U64, Bool -> U64
job_answer = |level, hard| if hard {
    if level == 1 { 75 } else if level == 2 { 120 } else if level == 3 { 90 } else if level == 4 { 34 } else if level == 5 { 33 } else if level == 6 { 192 } else if level == 7 { 68 } else if level == 8 { 237 } else { 0 }
} else if level == 1 { 60 } else if level == 2 { 100 } else if level == 3 { 72 } else if level == 4 { 26 } else if level == 5 { 23 } else if level == 6 { 160 } else if level == 7 { 57 } else if level == 8 { 220 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level >= 1 and level <= 8 { "bags" } else { "" }

job_hint : U64, U64, Bool -> Str
job_hint = |level, which, hard| if hard {
    if which == 1 {
        if level == 1 { "Volume is length x width x depth: 5 x 3 x 0.1 m." } else if level == 2 { "6 x 4 x 0.1 m is the slab volume." } else if level == 3 { "Footing volume: 15 x 0.4 x 0.3 m." } else if level == 4 { "Each hole is a cylinder: pi x 0.15^2 x 0.6 m; there are eight." } else if level == 5 { "3 x 1.5 x 0.075 m is the slab volume." } else if level == 6 { "Footing volume: 24 x 0.5 x 0.4 m." } else if level == 7 { "Each hole: pi x 0.2^2 x 0.9 m; there are twelve." } else if level == 8 { "7 x 4.5 x 0.15 m is the slab volume." } else { "" }
    } else if which == 2 {
        if level == 1 { "That is 1.5 cubic metres = 1500 litres." } else if level == 2 { "That is 2.4 cubic metres = 2400 litres." } else if level == 3 { "That is 1.8 cubic metres = 1800 litres." } else if level == 4 { "Eight holes hold about 339 litres." } else if level == 5 { "That is 337.5 litres." } else if level == 6 { "That is 4.8 cubic metres = 4800 litres." } else if level == 7 { "Together about 1357 litres." } else if level == 8 { "That is 4.725 cubic metres = 4725 litres." } else { "" }
    } else {
        if level == 1 { "Divide 1500 L by 20 L per bag; no rounding needed." } else if level == 2 { "Divide 2400 by 20." } else if level == 3 { "Divide 1800 by 20." } else if level == 4 { "Divide by 10 L and round up - part bags still need a bag." } else if level == 5 { "Divide 337.5 by 10.5 and round up." } else if level == 6 { "Divide 4800 by 25." } else if level == 7 { "Divide by 20 and round up." } else if level == 8 { "Divide by 20 and round up." } else { "" }
    }
} else if which == 1 {
    if level == 1 { "Volume is length x width x depth: 4 x 3 x 0.1 m." } else if level == 2 { "5 x 4 x 0.1 m is the slab volume." } else if level == 3 { "Footing volume: 12 x 0.4 x 0.3 m." } else if level == 4 { "Each hole is a cylinder: pi x 0.15^2 x 0.6 m." } else if level == 5 { "2.5 x 1.25 x 0.075 m is the slab volume." } else if level == 6 { "Footing volume: 20 x 0.5 x 0.4 m." } else if level == 7 { "Each hole: pi x 0.2^2 x 0.9 m; there are ten." } else if level == 8 { "6.5 x 4.5 x 0.15 m is the slab volume." } else { "" }
} else if which == 2 {
    if level == 1 { "That is 1.2 cubic metres = 1200 litres." } else if level == 2 { "That is 2.0 cubic metres = 2000 litres." } else if level == 3 { "That is 1.44 cubic metres = 1440 litres." } else if level == 4 { "Six holes hold about 254 litres." } else if level == 5 { "That is about 234 litres." } else if level == 6 { "That is 4 cubic metres = 4000 litres." } else if level == 7 { "Together about 1131 litres." } else if level == 8 { "That is 4.3875 cubic metres, about 4388 litres." } else { "" }
} else {
    if level == 1 { "Divide 1200 L by 20 L per bag; no rounding needed." } else if level == 2 { "Divide 2000 by 20." } else if level == 3 { "Divide 1440 by 20." } else if level == 4 { "Divide by 10 L and round up - part bags still need a bag." } else if level == 5 { "Divide 234 by 10.5 and round up." } else if level == 6 { "Divide 4000 by 25." } else if level == 7 { "Divide by 20 and round up." } else if level == 8 { "Divide by 20 and round up." } else { "" }
}

## Whether a word looks like a mistyped number (starts with a digit or -),
## so a bad bare answer gets answer feedback instead of calculator help.
numeric_like : Str -> Bool
numeric_like = |word| match List.first(Str.to_utf8(word)) {
    Ok(byte) => (byte >= 48 and byte <= 57) or byte == 45
    Err(_) => Bool.False
}

## The harder banked set is marked by a full streak of 8 (the snapshot
## kit caps streak at 8): 2 tries a job, 2 lives, hints cost 25.
is_hard : Model -> Bool
is_hard = |m| m.game_streak >= 8

hint_cost : Model -> U64
hint_cost = |m| if is_hard(m) { 25 } else { 15 }

job_tries : U64 -> U64
job_tries = |streak| if streak >= 8 { 2 } else { 3 }

## A perfect first set scores 1980; grades read off the final score.
grade : U64 -> Str
grade = |score| if score >= 1600 { "S" } else if score >= 1300 { "A" } else if score >= 1000 { "B" } else if score >= 700 { "C" } else if score >= 400 { "D" } else { "F" }

## Winning the harder set is the championship: the undo slot copies
## the final win as a marker (a normal win clears it), which fits the
## legacy snapshot format unchanged and stops next farming the bank.
champion : Model -> Bool
champion = |m| m.game_status == 2 and m.game_streak >= 8 and m.has_prev and m.prev_status == 2
    and m.prev_level == 8 and m.prev_score == m.game_score and m.prev_pick == m.game_pick
    and (m.game_pick == job_answer(8, Bool.False) or m.game_pick == job_answer(8, Bool.True))

## A loss grades F however many points were banked on the way.
final_grade : Model -> Str
final_grade = |m| if m.game_status == 3 { "F" } else { grade(m.game_score) }

score_text : Model -> Str
score_text = |m| if m.game_status == 2 or m.game_status == 3 {
    Str.concat(Campaign.score_text(m), " GRADE: ${final_grade(m)}.")
} else {
    Campaign.score_text(m)
}

## Undo may only take back a pick change (every other field identical)
## or banking after a win. Answers and hints are final, so they can
## never be probed, refunded, or replayed through undo - including
## through a restored legacy snapshot whose undo slot predates them.
undoable : Model -> Bool
undoable = |m| (m.game_status == 1 and m.prev_status == 2 and m.game_level == 1 and m.game_streak >= 8 and m.game_score == m.prev_score and m.game_lives == 2 and m.game_tries == 2 and m.game_pick == 1 and m.game_hints == 0)
    or (m.game_status == 1 and m.prev_status == 1 and m.prev_level == m.game_level and m.prev_score == m.game_score and m.prev_lives == m.game_lives and m.prev_tries == m.game_tries and m.prev_hints == m.game_hints and m.prev_streak == m.game_streak)

game_undo : Model -> Model
game_undo = |m| {
    back = Campaign.undone(m)
    { ..back, ok: Bool.True, message: "Undid the last move. ${score_text(back)}" }
}

start_campaign : Model -> Model
start_campaign = |m| {
    started = Campaign.started(m)
    { ..started,
        ok: Bool.True,
        message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
    }
}

## After a win, next/again banks the score into the harder set (undo
## takes the banking back); play always starts a fresh campaign.
bank_campaign : Model -> Model
bank_campaign = |m| {
    base = Campaign.save_prev(m)
    { ..base,
        game_level: 1,
        game_lives: 2,
        game_tries: 2,
        game_pick: 1,
        game_hints: 0,
        game_streak: 8,
        game_status: 1,
        ok: Bool.True,
        message: "Banked ${m.game_score.to_str()} points (grade ${grade(m.game_score)}) into the harder set: different jobs, 2 tries a job, 2 lives, hints cost 25. Job 1/8 - exact counts only.",
    }
}

## Losing the harder set retries that set (score and bank are gone, so
## nothing can be farmed); play always starts the normal set fresh.
restart_hard : Model -> Model
restart_hard = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 2,
    game_tries: 2,
    game_pick: 1,
    game_hints: 0,
    game_streak: 8,
    game_status: 1,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Harder set again: different jobs, 2 tries a job, 2 lives, hints cost 25, score from 0. Job 1/8 - exact counts only. Play eases back to the normal set.",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type play or next on its own to start a campaign - nothing was changed." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "ERROR: finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next banks the score after a win - nothing was changed." }
    } else if champion(model) and (Commands.arg(words, 0) == "next" or Commands.arg(words, 0) == "again") {
        { ..model, ok: Bool.False, message: "ERROR: champion - the harder set is already cleared, so next cannot bank or farm it again. Type play for a fresh campaign, or quit - nothing was changed." }
    } else if model.game_status == 2 and (Commands.arg(words, 0) == "next" or Commands.arg(words, 0) == "again") {
        bank_campaign(model)
    } else if model.game_status == 3 and is_hard(model) and (Commands.arg(words, 0) == "next" or Commands.arg(words, 0) == "again") {
        restart_hard(model)
    } else {
        start_campaign(model)
    }
}

## Quit/off leaves to the exact idle model: same view and snapshot as
## a fresh start, calculator result included in the clearing.
quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    Commands.fail(m, "ERROR: type quit (or off) on its own to leave the game - nothing was changed.")
} else if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "ERROR: no game running. Type play to start the 8-job challenge - nothing was changed." }
} else {
    init(0)
}

adjust_pick : Model, Bool, List(Str) -> Model
adjust_pick = |model, up, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type + or - on its own to set your pick - nothing was changed." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: no job is running - type play (or next after a win or loss) first, then + / - sets your pick. Nothing was changed." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, message: "ERROR: pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999 - nothing was changed." }
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "ERROR: type hint on its own - nothing was changed and no hint was used." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: no job is running - type play (or next after a win or loss) first; hints belong to a running job. Nothing was changed." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3, is_hard(model))} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        { ..model,
            game_hints: hints,
            has_prev: Bool.False,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints, is_hard(model))} Each hint takes ${hint_cost(model).to_str()} points off this job's award, stays charged if a life is lost, and cannot be undone.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "ERROR: no job is running - type play (or next after a win or loss), then answer the exact count. Nothing was changed." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "ERROR: answer 1 to 999: answer <n>, or + / - then answer - nothing was changed." }
    } else if model.game_tries == 0 or model.game_lives == 0 {
        { ..model, ok: Bool.False, message: "ERROR: no tries or lives left on this job - type next or quit. Nothing was changed." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "ERROR: answer 1 to 999: answer <n>, or + / - then answer. That try was not used and nothing was changed." }
        } else {
            settle_answer({ ..model, has_prev: Bool.False }, pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, is_hard(model))
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - hint_cost(model) * model.game_hints
        score = model.game_score + award
        if level >= 8 and is_hard(model) {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: 8,
                game_status: 2,
                prev_level: 8,
                prev_score: score,
                prev_lives: model.game_lives,
                prev_tries: model.game_tries,
                prev_pick: pick,
                prev_hints: model.game_hints,
                prev_streak: 8,
                prev_status: 2,
                has_prev: Bool.True,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN the harder set with ${score.to_str()} points - grade ${grade(score)}! Champion: next cannot farm the bank again. Type play for a fresh campaign, or quit.",
            }
        } else if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points - grade ${grade(score)}! Type next to bank it once into the harder set, play for a fresh campaign, or quit.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: job_tries(if model.game_streak >= 8 { 8 } else { model.game_streak + 1 }),
                game_hints: 0,
                game_streak: if model.game_streak >= 8 { 8 } else { model.game_streak + 1 },
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        hint_note = if model.game_hints > 0 { " - your ${model.game_hints.to_str()} hint(s) stay charged against its award" } else { "" }
        retry_note = if is_hard(model) { "Type next to retry the harder set, play to ease back to the normal set, or quit to clear." } else { "Type next or play to retry, or quit to clear." }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: job_tries(model.game_streak),
                game_streak: if is_hard(model) { 8 } else { 0 },
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8${hint_note}.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: if is_hard(model) { 8 } else { 0 },
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points - grade F. ${retry_note}",
            }
        }
    }
}

## Verbatim typed commands, state-aware: every label works as typed,
## undo only when it would do something, next only when it would.
button_row : Model -> Str
button_row = |m| if m.game_status == 1 {
    if m.has_prev and undoable(m) { "Buttons: + | - | answer | hint | undo | score | help | quit" } else { "Buttons: + | - | answer | hint | score | help | quit" }
} else if champion(m) {
    "Buttons: play | score | help | quit"
} else {
    "Buttons: next | play | score | help | quit"
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        set_label = if is_hard(m) { "  Harder set" } else { "" }
        head = [
            "GOAL: clear all 8 jobs ordering the exact bag count - no shortage, no overshoot.",
            "Job ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3${set_label}",
            "SCORE: ${m.game_score.to_str()}",
            "GRADE: S at 1600, A at 1300, B at 1000, C at 700, D at 400 (final score; a loss grades F)",
            job_prompt(m.game_level, is_hard(m)),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try on your last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - running out of tries ends the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        next_line = if champion(m) { "Champion: the harder set is cleared. Type play for a fresh campaign, or quit." } else { "Type next to bank the score once into the harder set, play for a fresh campaign, or quit." }
        [
            "GOAL cleared: 8/8 jobs exact.",
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()} - grade ${grade(m.game_score)}.",
            "SCORE: ${m.game_score.to_str()}",
            "GRADE: ${grade(m.game_score)}",
            next_line,
        ]
    } else if m.game_status == 3 {
        retry_line = if is_hard(m) { "Type next to retry the harder set, play to ease back to the normal set, or quit to clear." } else { "Type next or play to retry, or quit to clear." }
        [
            "GOAL missed: clear all 8 jobs ordering the exact bag count.",
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()} - grade F.",
            "SCORE: ${m.game_score.to_str()}",
            "GRADE: F",
            retry_line,
        ]
    } else {
        [
            "GOAL: clear 8 jobs ordering the exact bag count - no shortage, no overshoot.",
            "Buttons: play | example | help | reset",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: calculator rows untouched while idle (records stay
## exact), game rows plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row(m))
}

## Snapshot words must be canonical numbers describing a reachable
## state, not merely in-range fields: a forged tries=0, a win that did
## not order a final job's count, or a score above the perfect-award
## ceiling for that job and set all fall back to idle. Every state earlier versions
## legitimately wrote (including undo slots saved before a hint or an
## answer) still passes; undo itself refuses to refund those.
snap_field : List(Str), U64, U64, U64 -> Bool
snap_field = |words, index, low, high| {
    value = Portions.amount(Commands.arg(words, index), 0)
    value >= low and value <= high and Commands.arg(words, index) == value.to_str()
}

snap_num : List(Str), U64 -> U64
snap_num = |words, index| Portions.amount(Commands.arg(words, index), 0)

game_valid : List(Str) -> Bool
game_valid = |words| Campaign.valid_words(words, 999)
    and snap_field(words, 1, 1, 8) and snap_field(words, 2, 0, 100000)
    and snap_field(words, 3, 0, 3) and snap_field(words, 4, 0, 3)
    and snap_field(words, 5, 1, 999) and snap_field(words, 6, 0, 3)
    and snap_field(words, 7, 0, 8) and snap_field(words, 8, 1, 3)
    and snap_field(words, 9, 0, 8) and snap_field(words, 10, 0, 100000)
    and snap_field(words, 11, 0, 3) and snap_field(words, 12, 0, 3)
    and snap_field(words, 13, 1, 999) and snap_field(words, 14, 0, 3)
    and snap_field(words, 15, 0, 8) and snap_field(words, 16, 0, 3)
    and snap_field(words, 17, 0, 1)
    and reachable(words)

## Most points a campaign can hold before `level`: perfect awards for
## the jobs already cleared (the harder set also carries a banked
## perfect normal set). Misses and hints only lower it.
max_before : U64, Bool -> U64
max_before = |level, hard| if hard {
    if level == 1 { 1980 } else if level == 2 { 2160 } else if level == 3 { 2365 } else if level == 4 { 2595 } else if level == 5 { 2860 } else if level == 6 { 3130 } else if level == 7 { 3435 } else { 3765 }
} else if level == 1 { 0 } else if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else { 1610 }

reachable : List(Str) -> Bool
reachable = |words| {
    level = snap_num(words, 1)
    score = snap_num(words, 2)
    lives = snap_num(words, 3)
    tries = snap_num(words, 4)
    pick = snap_num(words, 5)
    streak = snap_num(words, 7)
    status = snap_num(words, 8)
    prev_level = snap_num(words, 9)
    prev_score = snap_num(words, 10)
    prev_lives = snap_num(words, 11)
    prev_tries = snap_num(words, 12)
    prev_pick = snap_num(words, 13)
    prev_streak = snap_num(words, 15)
    prev_status = snap_num(words, 16)
    current = if status == 1 {
        lives >= 1 and tries >= 1 and score <= max_before(level, streak >= 8)
            and (if streak >= 8 { lives <= 2 and tries <= 2 } else { streak < level })
    } else if status == 2 {
        level == 8 and lives >= 1 and tries >= 1
            and score <= (if streak >= 8 { 4120 } else { 1980 })
            and (pick == job_answer(8, Bool.False) or pick == job_answer(8, Bool.True))
    } else {
        lives == 0 and tries == 0 and (streak == 0 or streak == 8)
            and score <= max_before(level, streak >= 8)
            and pick != job_answer(level, streak >= 8)
    }
    previous = if snap_num(words, 17) == 0 {
        Bool.True
    } else if prev_status == 1 {
        prev_level >= 1 and prev_lives >= 1 and prev_tries >= 1
            and prev_score <= max_before(prev_level, prev_streak >= 8)
            and (if prev_streak >= 8 { prev_lives <= 2 and prev_tries <= 2 } else { prev_streak < prev_level })
    } else if prev_status == 2 {
        prev_level == 8 and prev_lives >= 1 and prev_tries >= 1
            and prev_score <= (if prev_streak >= 8 { 4120 } else { 1980 })
            and (prev_pick == job_answer(8, Bool.False) or prev_pick == job_answer(8, Bool.True))
    } else {
        Bool.False
    }
    current and previous
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    read = Campaign.from_words(m, words)
    { ..read, ok: Bool.True, message: score_text(read) }
}

snapshot : Model -> Str
snapshot = |model| Campaign.attach(snapshot_base(model), model)

restore : Str -> Model
restore = |text| Campaign.restore(text, restore_base, game_valid, with_game, init(0))


expect lines(example(init(0))) == ["Slab 5 m x 2 m x 100 mm", "Concrete 1 m³ (1000 L)", "50 bags at 20 L each, rounded up"]
expect lines(update(init(0), 1, "slab 4 3 100")) == ["Slab 4 m x 3 m x 100 mm", "Concrete 1.2 m³ (1200 L)", "Add the litres one bag makes, from its label, for a bag count"]
expect List.get(lines(update(init(0), 1, "slab 2.5 1.25 75 10.5")), 1) == Ok("Concrete 0.234 m³ (234 L)")
expect List.get(lines(update(init(0), 1, "slab 2.5 1.25 75 10.5")), 2) == Ok("23 bags at 10.5 L each, rounded up")
expect List.get(lines(update(init(0), 1, "slab 0.001 0.001 1 1000")), 2) == Ok("1 bag at 1000 L each, rounded up")
expect List.get(lines(update(init(0), 1, "slab 999.999 999.999 3000")), 1) == Ok("Concrete 2999994 m³ (2999994000 L)")
# 12 m x 0.4 m x 0.3 m = 1.44 cubic metres.
expect lines(update(init(0), 1, "footing 12 400 300 20")) == ["Footing 12 m long, 400 mm wide, 300 mm deep", "Concrete 1.44 m³ (1440 L)", "72 bags at 20 L each, rounded up"]
# pi x 150^2 x 600 x 6 = 254469.0 cm3, so 254 L and 26 bags of 10 L.
expect lines(update(init(0), 1, "post 300 600 6 10")) == ["6 post holes 300 mm across, 600 mm deep", "Concrete 0.254 m³ (254 L)", "26 bags at 10 L each, rounded up"]
expect List.get(lines(update(init(0), 1, "post 100 1000 1")), 0) == Ok("1 post hole 100 mm across, 1000 mm deep")
# 20 square metres 75 mm deep is 1.5 cubic metres, 2.4 t at 1600 kg.
expect lines(update(init(0), 1, "gravel 20 75")) == ["Gravel over 20 m² at 75 mm deep", "Volume 1.5 m³ (1500 L)", "Weight about 2.4 t at 1600 kg/m³"]
expect List.get(lines(update(init(0), 1, "gravel 12.5 50 1750")), 2) == Ok("Weight about 1.09 t at 1750 kg/m³")
expect metres(1200) == "1.2" and metres(45) == "0.045" and metres(1440) == "1.44" and metres(3000) == "3" and metres(1005) == "1.005"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "slab 0 3 100").ok
expect !update(init(0), 1, "slab 4 3 0").ok
expect !update(init(0), 1, "slab 4 3 3001").ok
expect !update(init(0), 1, "slab 4 3 100.5").ok
expect !update(init(0), 1, "slab 4 3 100 0").ok
expect !update(init(0), 1, "slab 4 3").ok
expect !update(init(0), 1, "slab 4 3 100 20 1").ok
expect !update(init(0), 1, "slab -4 3 100").ok
expect !update(init(0), 1, "footing 12 3001 300").ok
expect !update(init(0), 1, "post 1001 600 6").ok
expect !update(init(0), 1, "post 300 600 501").ok
expect !update(init(0), 1, "post 300 600 0").ok
expect !update(init(0), 1, "gravel 0 75").ok
expect !update(init(0), 1, "gravel 20 75 499").ok
expect !update(init(0), 1, "gravel 20 75 5001").ok
expect !update(init(0), 1, "mix 4 3 100").ok
expect !update(init(0), 1, "").ok
expect lines(update(example(init(0)), 1, "slab 4 3 0")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "slab 5 2 100 20"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "post 300 600 6 10"))) == update(init(0), 1, "post 300 600 6 10")
expect restore(snapshot(update(init(0), 1, "gravel 20 75"))) == update(init(0), 1, "gravel 20 75")
expect restore("") == init(0) and restore("mix 1") == init(0) and snapshot(init(0)) == ""
expect view(restore("footing 12 400 300 20")) == view(update(init(0), 1, "footing 12 400 300 20"))
expect Str.contains(view(example(init(0))), "Concrete & Gravel Volume") and Str.contains(records(example(init(0))), "50 bags at 20 L each")

## Challenge campaign: exact answers clear all 8 jobs and win; misses
## cost tries then lives; hint/undo/next/quit and snapshot restore work;
## the calculator is paused mid-job and clears the campaign after.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 60"), 1, "answer 100"), 1, "answer 72"), 1, "answer 26"), 1, "answer 23"), 1, "answer 160"), 1, "answer 57"), 1, "answer 220")
    won.game_status == 2 and won.game_level == 8 and won.game_score > 0
        and Str.contains(view(won), "YOU WIN")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and !m4.ok and m4.game_hints == 1 and m4.game_tries == 2
        and update(update(m1, 1, "+"), 1, "undo").game_pick == 1
        and Str.contains(view(m1), "Buttons: + | - | answer | hint | score | help | quit")
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and update(m1, 1, "quit").game_status == 0
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
}

## Second pass: bare numbers play to a graded win, next banks into the
## harder set and that set also wins, quit/off is exact idle, invalid
## answers keep tries/score, hints stage 1-3, undo un-banks (answers final),
## DANGER covers last try/last life, and nine misses lose with a grade.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "60"), 1, "100"), 1, "72"), 1, "26"), 1, "23"), 1, "160"), 1, "57"), 1, "220")
    banked = update(won, 1, "next")
    rewon = update(update(update(update(update(update(update(update(banked, 1, "75"), 1, "120"), 1, "90"), 1, "34"), 1, "33"), 1, "192"), 1, "68"), 1, "237")
    won.game_status == 2 and won.game_score == 1980 and Str.contains(view(won), "grade S")
        and banked.game_status == 1 and banked.game_level == 1 and banked.game_score == 1980
        and banked.game_tries == 2 and banked.game_lives == 2 and is_hard(banked)
        and Str.contains(view(banked), "Harder set") and Str.contains(view(banked), "undo")
        and snapshot(restore(snapshot(banked))) == snapshot(banked)
        and update(banked, 1, "undo").game_status == 2
        and rewon.game_status == 2 and rewon.game_score == 4120
        and update(rewon, 1, "off") == init(0)
        and update(won, 1, "play").game_score == 0
}
expect {
    m1 = update(init(0), 1, "play")
    bad0 = update(m1, 1, "0")
    bad_big = update(m1, 1, "1000")
    bad_dec = update(m1, 1, "60.5")
    bad_word = update(m1, 1, "answer bags")
    bad_quit = update(m1, 1, "quit now")
    bad_plus = update(m1, 1, "+ 5")
    !bad0.ok and !bad_big.ok and !bad_dec.ok and !bad_word.ok and !bad_quit.ok and !bad_plus.ok
        and bad0.game_tries == 3 and bad_big.game_tries == 3 and bad_dec.game_score == 0
        and bad_quit.game_status == 1 and bad_plus.game_pick == 1
        and Str.contains(bad_dec.message, "not used")
        and update(m1, 1, "quit") == init(0)
        and update(update(example(init(0)), 1, "play"), 1, "off") == init(0)
}
expect {
    m1 = update(init(0), 1, "play")
    h1 = update(m1, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    Str.contains(h1.message, "Hint 1/3") and Str.contains(h2.message, "Hint 2/3")
        and Str.contains(h3.message, "Hint 3/3") and h4.game_hints == 3
        and !update(h3, 1, "undo").ok and update(h3, 1, "undo").game_hints == 3
        and update(h3, 1, "answer 60").game_level == 2
        and update(h3, 1, "answer 60").game_score == 80
}
expect {
    lost = update(update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    last_life = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    last_both = update(update(last_life, 1, "answer 1"), 1, "answer 1")
    lost.game_status == 3 and lost.game_lives == 0 and Str.contains(view(lost), "GAME OVER")
        and Str.contains(view(lost), "grade F")
        and update(lost, 1, "next").game_level == 1 and update(lost, 1, "next").game_score == 0
        and update(lost, 1, "quit") == init(0)
        and Str.contains(view(last_life), "DANGER: last life")
        and Str.contains(view(last_both), "DANGER: last try on your last life")
        and !update(last_both, 1, "undo").ok and update(last_both, 1, "undo").game_tries == 1
        and update(last_both, 1, "answer 60").game_level == 2
}

## Third pass: canonical case/tabs, verbatim Buttons + GOAL, reset and
## example locked mid-campaign, junk words never wipe or commit, and
## unknown commands explain themselves without using a try.
expect {
    m1 = update(init(0), 1, "  PLAY ")
    m2 = update(m1, 1, "Answer 60")
    m3 = update(m2, 1, "answer\t100")
    m1.game_status == 1 and m2.game_level == 2 and m3.game_level == 3
        and Str.contains(view(m1), "GOAL: clear all 8 jobs")
        and Str.contains(view(m1), "Buttons: + | - | answer | hint | score | help | quit")
        and Str.contains(view(update(m1, 1, "+")), "Buttons: + | - | answer | hint | undo | score | help | quit")
        and !update(m1, 1, "reset").ok and update(m1, 1, "reset").game_status == 1
        and !update(m1, 1, "RESET junk").ok and update(m1, 1, "RESET junk").game_tries == 3
        and !update(m1, 1, "example").ok and update(m1, 1, "example").game_status == 1
        and !update(m1, 1, "example junk").ok and !update(init(0), 1, "example junk").ok
        and !update(m1, 1, "help junk").ok and update(m1, 1, "help").ok
        and !update(m1, 1, "enter junk").ok and update(m1, 1, "enter junk").game_tries == 3
        and !update(m1, 1, "go 60").ok and update(m1, 1, "go 60").game_level == 1
        and !update(m1, 1, "answr 60").ok and Str.contains(update(m1, 1, "answr 60").message, "ERROR: unknown command")
        and !update(m1, 1, "60 bags").ok and update(m1, 1, "60 bags").game_tries == 3
        and update(m1, 1, "score").ok and update(m1, 1, "quit") == init(0)
        and snapshot(init(0)) == ""
}

## Answers and hints are final (no oracle probing or hint refund via
## undo), and hint charges survive losing a life on the same job.
expect {
    m1 = update(init(0), 1, "play")
    miss = update(m1, 1, "answer 1")
    hinted = update(update(update(m1, 1, "hint"), 1, "hint"), 1, "hint")
    failed = update(update(update(hinted, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    !update(miss, 1, "undo").ok and update(miss, 1, "undo").game_tries == 2
        and !update(hinted, 1, "undo").ok and update(hinted, 1, "undo").game_hints == 3
        and failed.game_lives == 2 and failed.game_hints == 3 and failed.game_tries == 3
        and update(failed, 1, "answer 60").game_score == 80
        and update(update(m1, 1, "+"), 1, "undo").game_pick == 1
}

## Snapshot forgery is bounded to reachable states, legacy snapshots
## (including a pre-hint undo slot) still restore, and losing the
## harder set retries that set from zero while play starts fresh.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "60"), 1, "100"), 1, "72"), 1, "26"), 1, "23"), 1, "160"), 1, "57"), 1, "220")
    banked = update(won, 1, "next")
    hard_lost = update(update(update(update(banked, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    legacy = restore("game 1 0 3 3 1 1 0 1 1 0 3 3 1 0 0 1 1")
    restore("game 1 0 3 0 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 8 5000 3 3 1 0 8 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 9999 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 01 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and legacy.game_status == 1 and legacy.game_hints == 1 and legacy.has_prev
        and !update(legacy, 1, "undo").ok and update(legacy, 1, "undo").game_hints == 1
        and snapshot(restore(snapshot(banked))) == snapshot(banked)
        and hard_lost.game_status == 3 and is_hard(hard_lost)
        and update(hard_lost, 1, "next").game_status == 1
        and update(hard_lost, 1, "next").game_score == 0
        and update(hard_lost, 1, "next").game_tries == 2
        and update(hard_lost, 1, "next").game_lives == 2
        and is_hard(update(hard_lost, 1, "next"))
        and update(hard_lost, 1, "play").game_tries == 3
        and Str.contains(view(hard_lost), "Buttons: next | play | score | help | quit")
}

## Fourth pass: the harder set has different jobs and its win is a
## championship next cannot farm; the calculator cannot wipe a
## finished campaign; the example no longer answers job 1.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "60"), 1, "100"), 1, "72"), 1, "26"), 1, "23"), 1, "160"), 1, "57"), 1, "220")
    banked = update(won, 1, "next")
    rewon = update(update(update(update(update(update(update(update(banked, 1, "75"), 1, "120"), 1, "90"), 1, "34"), 1, "33"), 1, "192"), 1, "68"), 1, "237")
    farm = update(rewon, 1, "next")
    champion(rewon) and rewon.game_score == 4120
        and !farm.ok and farm.game_status == 2 and farm.game_score == 4120
        and Str.contains(farm.message, "ERROR: champion")
        and !update(rewon, 1, "again").ok
        and Str.contains(view(rewon), "Buttons: play | score | help | quit")
        and Str.contains(view(rewon), "SCORE: 4120") and Str.contains(view(rewon), "GRADE: S")
        and snapshot(restore(snapshot(rewon))) == snapshot(rewon)
        and champion(restore(snapshot(rewon)))
        and update(rewon, 1, "play").game_score == 0
        and !update(won, 1, "slab 5 2 100 20").ok and update(won, 1, "slab 5 2 100 20").game_score == 1980
        and Str.contains(init(0).message, "Buttons: play | example | help | reset")
        and Str.contains(init(0).message, "GOAL:")
}

## Snapshot ceilings are per job and set, and a win after a late life
## loss (streak below 8) still restores byte-identically.
expect {
    a1 = update(init(0), 1, "play")
    a2 = update(a1, 1, "60")
    a3 = update(a2, 1, "100")
    a4 = update(a3, 1, "72")
    a5 = update(a4, 1, "26")
    a6 = update(a5, 1, "23")
    a7 = update(a6, 1, "160")
    a8 = update(a7, 1, "57")
    b1 = update(a8, 1, "answer 1")
    b2 = update(b1, 1, "answer 1")
    b3 = update(b2, 1, "answer 1")
    won = update(b3, 1, "220")
    restore("game 8 1611 3 3 1 0 7 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 1981 2 2 1 0 8 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 8 4121 2 2 237 0 8 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 2 2 1 0 8 1 8 4121 3 3 220 0 8 2 1") == init(0)
        and b3.game_lives == 2 and b3.game_streak == 0
        and won.game_status == 2 and won.game_streak == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and update(won, 1, "next").game_status == 1
}

## Junk is an ERROR with zero game change; SCORE/GRADE lines show
## during play; harder-set hints and answers differ from the normal set.
expect {
    m1 = update(init(0), 1, "play")
    junk = update(m1, 1, "answr 60")
    hard = restore("game 1 1980 2 2 1 0 8 1 0 0 0 0 1 0 0 0 0")
    !junk.ok and Str.contains(junk.message, "ERROR:")
        and junk.game_level == 1 and junk.game_score == 0 and junk.game_tries == 3 and junk.game_pick == 1
        and Str.contains(view(m1), "SCORE: 0") and Str.contains(view(m1), "GRADE: S at 1600")
        and hard.game_status == 1 and Str.contains(update(hard, 1, "hint").message, "5 x 3")
        and update(hard, 1, "answer 60").game_tries == 1
        and update(hard, 1, "answer 75").game_level == 2
}

## A late loss still grades F, and losing the harder set offers
## next to retry it or play to ease back to the normal set.
expect {
    a1 = update(init(0), 1, "play")
    a2 = update(a1, 1, "60")
    a3 = update(a2, 1, "100")
    a4 = update(a3, 1, "72")
    a5 = update(a4, 1, "26")
    a6 = update(a5, 1, "23")
    a7 = update(a6, 1, "160")
    a8 = update(a7, 1, "57")
    l1 = update(a8, 1, "answer 1")
    l2 = update(l1, 1, "answer 1")
    l3 = update(l2, 1, "answer 1")
    l4 = update(l3, 1, "answer 1")
    l5 = update(l4, 1, "answer 1")
    l6 = update(l5, 1, "answer 1")
    l7 = update(l6, 1, "answer 1")
    l8 = update(l7, 1, "answer 1")
    lost = update(l8, 1, "answer 1")
    hard_lost = restore("game 1 1980 0 0 1 0 8 3 0 0 0 0 1 0 0 0 0")
    lost.game_status == 3 and lost.game_score == 1520
        and Str.contains(view(lost), "SCORE: 1520") and Str.contains(view(lost), "GRADE: F")
        and Str.contains(score_text(lost), "GRADE: F")
        and hard_lost.game_status == 3 and Str.contains(view(hard_lost), "ease back to the normal set")
        and update(hard_lost, 1, "play").game_tries == 3 and update(hard_lost, 1, "play").game_lives == 3
        and update(hard_lost, 1, "next").game_tries == 2 and is_hard(update(hard_lost, 1, "next"))
}
