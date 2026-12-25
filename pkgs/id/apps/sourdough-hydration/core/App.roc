import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes
import lib.RocText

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

ViewMode : [
    Calc,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

DoughParams : {
    flour : U64,
    water : U64,
    starter : U64,
    starter_hydration : U64,
    target : U64,
}

Model : {
    flour : U64,
    water : U64,
    starter : U64,
    starter_hydration : U64,
    target : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
    ch_active : Bool,
    ch_set : U64,
    ch_round : U64,
    ch_score : U64,
    ch_banked : U64,
    ch_lives : U64,
    ch_done : Bool,
    ch_won : Bool,
    ch_hinted : Bool,
    ch_correct : U64,
}

ChRound : {
    flour : U64,
    starter : U64,
    pct : U64,
}

title = "Sourdough Hydration"
app_id = "sourdough-hydration"
help = "Enter flour, water and starter in grams, the starter hydration percent and the target total dough in grams. Try dough 500 350 100 100 1000"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(lines(model), arcade_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example, challenge or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "${help} ${workspace_help} Arcade: challenge starts 5 rounds; answer <water grams> (within 5 g), hint (-25), next after a win/lose.", { reset: init, example, apply })

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

init : U64 -> Model
init = |_seed| {
    flour: 0,
    water: 0,
    starter: 0,
    starter_hydration: 0,
    target: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
    ch_active: Bool.False,
    ch_set: 0,
    ch_round: 0,
    ch_score: 0,
    ch_banked: 0,
    ch_lives: 0,
    ch_done: Bool.False,
    ch_won: Bool.False,
    ch_hinted: Bool.False,
    ch_correct: 0,
}

example : Model -> Model
example = |model| apply(model, ["dough", "500", "350", "100", "100", "1000"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" or cmd == "answer" or cmd == "hint" or cmd == "next" {
        apply_challenge(model, words)
    } else {
        match try_workspace(model, words) {
            Ok(next) => next
            Err(NotWorkspace) => apply_calc(model, words)
        }
    }
}

## Arcade challenge: given flour + starter + a target total hydration,
## find the water. Reuses the calculator's own convention that the starter
## counts in both totals: hydration = (water + starter) / (flour + starter),
## so water = pct% of (flour + starter) - starter. Later sets scale the
## flour up by 100 g per set (cycling every 3 sets) for bigger batches.
ch_params : U64, U64 -> ChRound
ch_params = |set, round| {
    off = if set == 0 { 0 } else { ((set - 1) % 3) * 100 }
    match round {
        0 => { flour: 400 + off, starter: 0, pct: 70 }
        1 => { flour: 500 + off, starter: 100, pct: 75 }
        2 => { flour: 600 + off, starter: 100, pct: 80 }
        3 => { flour: 450 + off, starter: 150, pct: 72 }
        _ => { flour: 800 + off, starter: 200, pct: 78 }
    }
}

ch_needed_total : ChRound -> U64
ch_needed_total = |r| (r.flour + r.starter) * r.pct / 100

ch_answer_for : ChRound -> U64
ch_answer_for = |r| ch_needed_total(r) - r.starter

ch_grade : U64 -> Str
ch_grade = |score|
    if score >= 700 { "S" } else if score >= 600 { "A" } else if score >= 500 { "B" } else { "C" }

ch_prompt : Model -> Str
ch_prompt = |m|
    if m.ch_done and m.ch_won {
        "YOU WIN! All 5 rounds cleared. Score: ${m.ch_score.to_str()} Grade: ${ch_grade(m.ch_score)}. Type next for a harder set (score banks)."
    } else if m.ch_done {
        "GAME OVER - out of lives. Score: ${m.ch_score.to_str()}. Type next for a new set (score banks)."
    } else {
        r = ch_params(m.ch_set, m.ch_round)
        "Round ${(m.ch_round + 1).to_str()}/5: flour ${r.flour.to_str()} g + starter ${r.starter.to_str()} g, target hydration ${r.pct.to_str()}%. Enter answer <water grams> (within 5 g)."
    }

arcade_lines : Model -> List(Str)
arcade_lines = |m| {
    goal = "Goal: clear 5 rounds - find the water grams for the target hydration (within 5 g). 3 lives; exact answers earn a +50 bonus."
    buttons = "[Challenge] [Hint] [Next] [Example] [Help] [Reset]"
    if m.ch_active {
        status = "Challenge set ${m.ch_set.to_str()} - Round ${(if m.ch_round >= 5 { 5 } else { m.ch_round + 1 }).to_str()}/5  Score: ${m.ch_score.to_str()}  Banked: ${m.ch_banked.to_str()}  Lives: ${m.ch_lives.to_str()}"
        danger = if !m.ch_done and m.ch_lives == 1 { ["DANGER: 1 life left!"] } else { [] }
        List.concat([goal, status, ch_prompt(m)], List.concat(danger, [buttons]))
    } else {
        [goal, buttons]
    }
}

ch_start : Model, U64, U64 -> Model
ch_start = |model, set, banked| {
    started = {
        ..model,
        mode: Calc,
        ok: Bool.True,
        ch_active: Bool.True,
        ch_set: set,
        ch_round: 0,
        ch_score: 0,
        ch_banked: banked,
        ch_lives: 3,
        ch_done: Bool.False,
        ch_won: Bool.False,
        ch_hinted: Bool.False,
        ch_correct: 0,
        message: "",
    }
    { ..started, message: "Challenge started! ${ch_prompt(started)}" }
}

apply_challenge : Model, List(Str) -> Model
apply_challenge = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "challenge" {
        ch_start(model, 1, model.ch_banked)
    } else if cmd == "next" {
        if model.ch_active and model.ch_done {
            ch_start(model, model.ch_set + 1, model.ch_banked + model.ch_score)
        } else {
            { ..model, ok: Bool.False, message: "Finish the current challenge first (or type challenge to start one)." }
        }
    } else if !model.ch_active or model.ch_done {
        { ..model, ok: Bool.False, message: "No challenge round in play. Type challenge to start, or next after a win/lose." }
    } else if cmd == "hint" {
        ch_hint(model)
    } else {
        ch_answer(model, words)
    }
}

ch_hint : Model -> Model
ch_hint = |model|
    if model.ch_hinted {
        { ..model, ok: Bool.True, message: "Hint already used this round (no extra charge). ${ch_prompt(model)}" }
    } else {
        r = ch_params(model.ch_set, model.ch_round)
        score = if model.ch_score >= 25 { model.ch_score - 25 } else { 0 }
        {
            ..model,
            ok: Bool.True,
            ch_score: score,
            ch_hinted: Bool.True,
            message: "Hint (-25): total flour basis is ${(r.flour + r.starter).to_str()} g, so water + starter should total ${ch_needed_total(r).to_str()} g. Score: ${score.to_str()}. ${ch_prompt(model)}",
        }
    }

ch_answer : Model, List(Str) -> Model
ch_answer = |model, words| {
    guess = Portions.amount(Commands.arg(words, 1), 0)
    if List.len(words) != 2 or guess == 0 or guess > 99999 {
        { ..model, ok: Bool.False, message: "Enter answer <water grams>, e.g. answer 280. ${ch_prompt(model)}" }
    } else {
        r = ch_params(model.ch_set, model.ch_round)
        want = ch_answer_for(r)
        diff = if guess > want { guess - want } else { want - guess }
        if diff <= 5 {
            points = if guess == want { 150 } else { 100 }
            score = model.ch_score + points
            bonus = if guess == want { " (exact +50 bonus)" } else { "" }
            if model.ch_round >= 4 {
                won_model = {
                    ..model,
                    ok: Bool.True,
                    ch_round: 5,
                    ch_score: score,
                    ch_done: Bool.True,
                    ch_won: Bool.True,
                    ch_hinted: Bool.False,
                    ch_correct: model.ch_correct + 1,
                    message: "",
                }
                { ..won_model, message: "Correct! +${points.to_str()} points${bonus}. ${ch_prompt(won_model)}" }
            } else {
                advanced = {
                    ..model,
                    ok: Bool.True,
                    ch_round: model.ch_round + 1,
                    ch_score: score,
                    ch_hinted: Bool.False,
                    ch_correct: model.ch_correct + 1,
                    message: "",
                }
                { ..advanced, message: "Correct! +${points.to_str()} points${bonus}. Score: ${score.to_str()}. ${ch_prompt(advanced)}" }
            }
        } else {
            lives = if model.ch_lives > 0 { model.ch_lives - 1 } else { 0 }
            direction = if guess > want { "too high" } else { "too low" }
            if lives == 0 {
                lost = {
                    ..model,
                    ok: Bool.False,
                    ch_lives: 0,
                    ch_done: Bool.True,
                    ch_won: Bool.False,
                    message: "",
                }
                { ..lost, message: "Wrong - ${direction}. The water was ${want.to_str()} g. ${ch_prompt(lost)}" }
            } else if lives == 1 {
                { ..model, ok: Bool.False, ch_lives: lives, message: "Wrong - ${direction}. DANGER: 1 life left! ${ch_prompt(model)}" }
            } else {
                { ..model, ok: Bool.False, ch_lives: lives, message: "Wrong - ${direction}. Lives left: ${lives.to_str()}. ${ch_prompt(model)}" }
            }
        }
    }
}

parse_dough : List(Str) -> Try(DoughParams, Str)
parse_dough = |words| {
    flour = Portions.amount(Commands.arg(words, 1), 0)
    water = Portions.amount(Commands.arg(words, 2), 0)
    starter = Portions.amount(Commands.arg(words, 3), 0)
    starter_hydration = Portions.amount(Commands.arg(words, 4), 0)
    target = Portions.amount(Commands.arg(words, 5), 0)
    if Commands.arg(words, 0) != "dough" or List.len(words) != 6 {
        Err(help)
    } else if flour == 0 or flour > 99999 {
        Err("Enter flour from 1 to 99999 grams.")
    } else if water > 99999 {
        Err("Enter water from 0 to 99999 grams.")
    } else if starter > 99999 {
        Err("Enter starter from 0 to 99999 grams.")
    } else if starter_hydration == 0 or starter_hydration > 300 {
        Err("Enter the starter hydration as a whole percent from 1 to 300.")
    } else if target == 0 or target > 999999 {
        Err("Enter a target total dough from 1 to 999999 grams.")
    } else {
        Ok({ flour, water, starter, starter_hydration, target })
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_dough(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
    Ok(d) => {
        input = format_dough_cmd(d)
        summary = Str.join_with(calc_lines_for(d), " | ")
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "dough", input, summary)
        {
            ..model,
            flour: d.flour,
            water: d.water,
            starter: d.starter,
            starter_hydration: d.starter_hydration,
            target: d.target,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: "Total hydration counts the starter in both the flour and water totals, per the filed worked example. Scaled amounts round to the nearest gram.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, flour: 0, water: 0, starter: 0, starter_hydration: 0, target: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_dough(Str.split_on(ws.active.input, " ")) {
            Ok(d) => {
                ..model,
                flour: d.flour,
                water: d.water,
                starter: d.starter,
                starter_hydration: d.starter_hydration,
                target: d.target,
                workspace: ws,
                mode: Calc,
                ok: Bool.True,
                message: msg,
            }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| WorkspaceModes.apply(model, words, { preset: handle_preset, pin: handle_pin, restore: load_active_fields, presets_message })

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceModes.preset(model, words, "Run a dough calculation", load_active_fields)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceModes.pin(model, words, "Run a dough calculation")

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
}

fmt_tenths : U64 -> Str
fmt_tenths = |t| "${(t / 10).to_str()}.${(t % 10).to_str()}%"

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_dough(Str.split_on(a.input, " ")), parse_dough(Str.split_on(b.input, " "))) {
                (Ok(da), Ok(db)) => {
                    ha = hydration_tenths_for(da)
                    hb = hydration_tenths_for(db)
                    [slot_a_line, slot_b_line, "Hydration: A=${fmt_tenths(ha)}, B=${fmt_tenths(hb)}"]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

hydration_tenths_for : DoughParams -> U64
hydration_tenths_for = |d| ((d.water + d.starter) * 1000 + (d.flour + d.starter) / 2) / (d.flour + d.starter)

hydration_tenths : Model -> U64
hydration_tenths = |m| hydration_tenths_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })

scaled_for : DoughParams, U64 -> U64
scaled_for = |d, value| {
    total = d.flour + d.water + d.starter
    (value * d.target * 2 + total) / (2 * total)
}

scaled : Model, U64 -> U64
scaled = |m, value| scaled_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target }, value)

calc_lines_for : DoughParams -> List(Str)
calc_lines_for = |d| {
    tenths = hydration_tenths_for(d)
    whole = tenths / 10
    part = tenths % 10
    flour_g = scaled_for(d, d.flour)
    water_g = scaled_for(d, d.water)
    starter_g = scaled_for(d, d.starter)
    [
        "Total hydration: ${whole.to_str()}.${part.to_str()}%",
        "Scaled flour: ${flour_g.to_str()} g",
        "Scaled water: ${water_g.to_str()} g",
        "Scaled starter: ${starter_g.to_str()} g",
    ]
}

format_dough_cmd : DoughParams -> Str
format_dough_cmd = |d|
    "dough ${d.flour.to_str()} ${d.water.to_str()} ${d.starter.to_str()} ${d.starter_hydration.to_str()} ${d.target.to_str()}"

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc =>
        if m.flour == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })
        }
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(m.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(m.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(m.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(m.workspace), "\n")
    Export(Json) => [Workspace.to_json(m.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(m.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

bool_num : Bool -> U64
bool_num = |b| if b { 1 } else { 0 }

ch_snapshot : Model -> Str
ch_snapshot = |m|
    "ch1 ${m.ch_set.to_str()} ${m.ch_round.to_str()} ${m.ch_score.to_str()} ${m.ch_banked.to_str()} ${m.ch_lives.to_str()} ${bool_num(m.ch_done).to_str()} ${bool_num(m.ch_won).to_str()} ${bool_num(m.ch_hinted).to_str()} ${m.ch_correct.to_str()}"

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
snapshot_body = |m| {
    legacy = if m.flour == 0 { "" } else {
        format_dough_cmd({ flour: m.flour, water: m.water, starter: m.starter, starter_hydration: m.starter_hydration, target: m.target })
    }
    if !m.ch_active {
        legacy
    } else if Str.is_empty(legacy) {
        ch_snapshot(m)
    } else {
        "${legacy};${ch_snapshot(m)}"
    }
}

apply_ch_snapshot : Model, Str -> Model
apply_ch_snapshot = |base, text| {
    words = Str.split_on(text, " ")
    if Commands.arg(words, 0) != "ch1" or List.len(words) != 10 {
        base
    } else {
        restored = {
            ..base,
            mode: Calc,
            ok: Bool.True,
            ch_active: Bool.True,
            ch_set: Portions.amount(Commands.arg(words, 1), 0),
            ch_round: Portions.amount(Commands.arg(words, 2), 0),
            ch_score: Portions.amount(Commands.arg(words, 3), 0),
            ch_banked: Portions.amount(Commands.arg(words, 4), 0),
            ch_lives: Portions.amount(Commands.arg(words, 5), 0),
            ch_done: Portions.amount(Commands.arg(words, 6), 0) == 1,
            ch_won: Portions.amount(Commands.arg(words, 7), 0) == 1,
            ch_hinted: Portions.amount(Commands.arg(words, 8), 0) == 1,
            ch_correct: Portions.amount(Commands.arg(words, 9), 0),
            message: "",
        }
        { ..restored, message: ch_prompt(restored) }
    }
}

restore_body : Str -> Model
restore_body = |text| {
    parts = Str.split_on(text, ";")
    first = List.get(parts, 0) ?? ""
    base = if Str.starts_with(first, "dough ") { update(init(0), 1, first) } else { init(0) }
    if List.len(parts) >= 2 {
        apply_ch_snapshot(base, List.get(parts, 1) ?? "")
    } else if Str.starts_with(text, "ch1 ") {
        apply_ch_snapshot(init(0), text)
    } else {
        base
    }
}

## Oracles: the filed worked example (500 g flour, 350 g water, 100 g starter
## at 100% hydration -> 75.0% total hydration; the formula scaled to a 1,000 g
## dough lists 526 g flour, 368 g water, 105 g starter), plus boundary cases.
expect lines(example(init(0))) == ["Total hydration: 75.0%", "Scaled flour: 526 g", "Scaled water: 368 g", "Scaled starter: 105 g"]
expect lines(restore_body("dough 100 0 0 100 100")) == ["Total hydration: 0.0%", "Scaled flour: 100 g", "Scaled water: 0 g", "Scaled starter: 0 g"]
expect lines(restore_body("dough 200 150 0 100 350")) == ["Total hydration: 75.0%", "Scaled flour: 200 g", "Scaled water: 150 g", "Scaled starter: 0 g"]
expect !restore_body("dough 0 350 100 100 1000").ok
expect !restore_body("dough 500 350 100 0 1000").ok
expect !restore_body("dough 500 350 100 301 1000").ok
expect !restore_body("dough 500 350 100 100 0").ok
expect !restore_body("dough 500 350 100.5 100 1000").ok
expect !restore_body("dough 500 350").ok
expect snapshot_body(restore_body("dough 1 2 3 4 5")) == "dough 1 2 3 4 5"
expect snapshot_body(update(example(init(0)), 1, "dough bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "dough bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("drive 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Sourdough Hydration")
expect Str.contains(records(example(init(0))), "75.0%")
expect Str.contains(stdio_view(example(init(0))), "Scaled flour: 526 g")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save boule")
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load boule")
    m5 = update(m4, 1, "preset del boule")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "boule: dough 500 350 100 100 1000")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load boule").ok
}

## Workspace oracle: history newest-first and clear preserves presets and pinned slots.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save country")
    m4 = update(m3, 1, "dough 400 320 80 100 800")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 ") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 ") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Workspace oracle: A/B compare shows hydration percentages for both pinned doughs.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Hydration: A=75.0%, B=83.3%"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dough 400 320 80 100 800")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot_body(m3) == "dough 500 350 100 100 1000" and
        snapshot_body(m4) == "dough 400 320 80 100 800" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save hearth")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "hearth") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:sourdough-hydration:preset:hearth")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore_body("dough 500 350 100 100 1000")
    legacy.ok and legacy == example(init(0))
}

## Arcade oracle: challenge start prompt (round 1: 400 g flour, no starter,
## 70% target -> 280 g water), buttons and goal line in the view.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and
        m.ch_active and
        m.ch_round == 0 and
        m.ch_lives == 3 and
        m.ch_score == 0 and
        Str.contains(m.message, "Round 1/5") and
        Str.contains(m.message, "flour 400 g + starter 0 g") and
        Str.contains(m.message, "target hydration 70%") and
        Str.contains(view(m), "Goal: clear 5 rounds") and
        Str.contains(view(m), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]") and
        Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Example] [Help] [Reset]")
}

## Arcade oracle: exact answer earns +100 and the +50 exact bonus; an answer
## within the 5 g tolerance (354 vs the round-2 answer 350) earns +100.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "answer 354")
    m1.ok and
        m1.ch_score == 150 and
        m1.ch_round == 1 and
        Str.contains(m1.message, "flour 500 g + starter 100 g") and
        m2.ok and
        m2.ch_score == 250 and
        m2.ch_round == 2 and
        m2.ch_lives == 3
}

## Arcade oracle: wrong answers cost a life with too-high/too-low feedback,
## and DANGER shows at 1 life.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 400")
    m2 = update(m1, 1, "answer 100")
    !m1.ok and
        m1.ch_lives == 2 and
        m1.ch_round == 0 and
        Str.contains(m1.message, "too high") and
        !m2.ok and
        m2.ch_lives == 1 and
        Str.contains(m2.message, "too low") and
        Str.contains(m2.message, "DANGER: 1 life left") and
        Str.contains(view(m2), "DANGER: 1 life left")
}

## Arcade oracle: hint costs 25 once per round and reveals the intermediate
## totals (round 2: basis 600 g, water + starter must total 450 g).
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "hint")
    m2.ok and
        m2.ch_score == 125 and
        Str.contains(m2.message, "total flour basis is 600 g") and
        Str.contains(m2.message, "water + starter should total 450 g") and
        m3.ch_score == 125
}

## Arcade oracle: full win path. Answers from (flour + starter) * pct - starter:
## 400*70% = 280; 600*75% - 100 = 350; 700*80% - 100 = 460;
## 600*72% - 150 = 282; 1000*78% - 200 = 580. All exact: 5 * 150 = 750, grade S.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 280")
    m3 = update(m2, 1, "answer 350")
    m4 = update(m3, 1, "answer 460")
    m5 = update(m4, 1, "answer 282")
    m6 = update(m5, 1, "answer 580")
    m6.ok and
        m6.ch_done and
        m6.ch_won and
        m6.ch_correct == 5 and
        m6.ch_score == 750 and
        Str.contains(m6.message, "YOU WIN") and
        Str.contains(m6.message, "Grade: S") and
        Str.contains(view(m6), "YOU WIN")
}

## Arcade oracle: lose path - three wrong answers end the game at 0 lives.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 999")
    m3 = update(m2, 1, "answer 999")
    m4 = update(m3, 1, "answer 999")
    !m4.ok and
        m4.ch_lives == 0 and
        m4.ch_done and
        !m4.ch_won and
        Str.contains(m4.message, "GAME OVER") and
        Str.contains(m4.message, "The water was 280 g") and
        Str.contains(view(m4), "GAME OVER")
}

## Arcade oracle: next after a win banks the score and starts a harder set
## (set 2 round 1: 500 g flour at 70% -> 350 g water); next mid-game refuses.
expect {
    m1 = update(init(0), 1, "challenge")
    refused = update(m1, 1, "next")
    m2 = update(m1, 1, "answer 280")
    m3 = update(m2, 1, "answer 350")
    m4 = update(m3, 1, "answer 460")
    m5 = update(m4, 1, "answer 282")
    m6 = update(m5, 1, "answer 580")
    m7 = update(m6, 1, "next")
    m8 = update(m7, 1, "answer 350")
    !refused.ok and
        refused.ch_round == 0 and
        m7.ok and
        m7.ch_set == 2 and
        m7.ch_banked == 750 and
        m7.ch_score == 0 and
        m7.ch_lives == 3 and
        m7.ch_round == 0 and
        Str.contains(m7.message, "flour 500 g + starter 0 g") and
        m8.ok and
        m8.ch_score == 150
}

## Arcade oracle: snapshot round-trips mid-challenge, with and without a
## dough calculation underneath; legacy snapshots stay byte-identical.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 280")
    m2 = update(m1, 1, "hint")
    back = restore_body(snapshot_body(m2))
    with_dough = update(update(example(init(0)), 1, "challenge"), 1, "answer 280")
    back2 = restore_body(snapshot_body(with_dough))
    snapshot_body(m2) == "ch1 1 1 125 0 3 0 0 1 1" and
        back.ch_active and
        back.ch_round == 1 and
        back.ch_score == 125 and
        back.ch_hinted and
        snapshot_body(back) == snapshot_body(m2) and
        snapshot_body(with_dough) == "dough 500 350 100 100 1000;ch1 1 1 150 0 3 0 0 0 1" and
        back2.flour == 500 and
        back2.ch_score == 150 and
        snapshot_body(back2) == snapshot_body(with_dough) and
        snapshot_body(example(init(0))) == "dough 500 350 100 100 1000" and
        snapshot_body(init(0)) == "" and
        !restore_body("dough 500 350 100 100 1000").ch_active
}

## Arcade oracle: challenge commands never touch workspace history, and
## workspace/calculator paths keep working mid-challenge.
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer 280")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "preset save arcade")
    m5 = update(m4, 1, "dough 400 320 80 100 800")
    m6 = update(m5, 1, "undo")
    List.len(Workspace.recent_entries(m3.workspace)) == 1 and
        m4.ok and
        List.len(Workspace.list_presets(m4.workspace)) == 1 and
        m5.ch_active and
        m5.ch_score == 125 and
        m6.ok and
        m6.ch_active and
        snapshot_body(m6) == "dough 500 350 100 100 1000;ch1 1 1 125 0 3 0 0 1 1"
}
