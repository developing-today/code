import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes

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
    Seasons,
    Ascii,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

PlanParams : {
    lat : U64,
    offset : U64,
}

Model : {
    params : Try(PlanParams, [Empty]),
    workspace : Workspace.State,
    mode : ViewMode,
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

title = "Solar Tilt Planner"
app_id = "solar-tilt-planner"
help = "Enter plan 40 5 for latitude 40 degrees, 5 degrees east of the time-zone meridian."
workspace_help = "Workspace: seasons, ascii, preset save/load/del/defaults, presets, history [clear], pin a|b [seq], pins clear, compare, undo, redo, export csv|md|json|graph."
game_help = "Challenge: play the 8-job arcade campaign (answer <n> or a bare number, + / - sets your pick then answer commits it, hint, undo, next, quit)."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "reset", action: "reset", label: "Reset" },
])

stdio_view : Model -> Str
stdio_view = |model| sanitize_ascii_lines(Panel.text(panel(model)), 78)

records : Model -> Str
records = |model| Panel.records(panel(model))

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

init : U64 -> Model
init = |_seed| {
    params: Err(Empty),
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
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

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 300, "Plan a panel tilt. ${help} ${game_help} ${workspace_help}", { reset: init, example, apply })

example : Model -> Model
example = |model| apply_calc(clear_game(model), ["plan", "40", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| dispatch_submit(model, words)

## Game commands route first. Mid-job the calculator (and workspace) is
## paused so a stale result can never answer a job; after a win or loss,
## using the calculator clears the campaign. `undo` is the game's
## one-move undo while a campaign exists, else the workspace undo.
## `example` bypasses this dispatch and clears any campaign.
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
    "enter" => handle_answer(model, ["answer"])
    "go" => handle_answer(model, ["answer"])
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True)
    "up" => adjust_pick(model, Bool.True)
    "right" => adjust_pick(model, Bool.True)
    "more" => adjust_pick(model, Bool.True)
    "w" => adjust_pick(model, Bool.True)
    "d" => adjust_pick(model, Bool.True)
    "-" => adjust_pick(model, Bool.False)
    "down" => adjust_pick(model, Bool.False)
    "left" => adjust_pick(model, Bool.False)
    "less" => adjust_pick(model, Bool.False)
    "s" => adjust_pick(model, Bool.False)
    "a" => adjust_pick(model, Bool.False)
    "score" => { ..model, ok: Bool.True, message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    "undo" => handle_undo_route(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and Portions.amount(Commands.arg(words, 0), 0) >= 1 and Portions.amount(Commands.arg(words, 0), 0) <= 999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        apply_calc(model, words)
    } else {
        apply_calc(clear_game(model), words)
    }
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) == 1 and model.has_prev and model.game_status != 0 {
        game_undo(model)
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        apply_calc(model, words)
    } else {
        apply_calc(clear_game(model), words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_plan(model, words)
}

parse_plan : List(Str) -> Try(PlanParams, Str)
parse_plan = |words| {
    if Commands.arg(words, 0) != "plan" or List.len(words) != 3 {
        Err("Try plan 40 5: latitude in degrees, then degrees east of the time-zone meridian.")
    } else if num_ok(Commands.arg(words, 1), 1, 70) and num_ok(Commands.arg(words, 2), 0, 60) {
        Ok({ lat: num(Commands.arg(words, 1)), offset: num(Commands.arg(words, 2)) })
    } else {
        Err("Use a latitude of 1 to 70 degrees and an east offset of 0 to 60 degrees.")
    }
}

format_plan_cmd : PlanParams -> Str
format_plan_cmd = |p| "plan ${p.lat.to_str()} ${p.offset.to_str()}"

apply_plan : Model, List(Str) -> Model
apply_plan = |model, words| match parse_plan(words) {
    Err(msg) => { ..model, ok: Bool.False, message: msg }
    Ok(p) => {
        input = format_plan_cmd(p)
        summary = compact_summary(p)
        ws = Workspace.finish_calculation(model.workspace, "plan", { input, summary })
        {
            ..model,
            params: Ok(p),
            workspace: ws,
            mode: Calc,
            ok: Bool.True,
            message: "Tilt planned.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, params: Err(Empty), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_plan(Str.split_on(ws.active.input, " ")) {
            Ok(p) => { ..model, params: Ok(p), workspace: ws, mode: Calc, ok: Bool.True, message: msg }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| match Commands.arg(words, 0) {
    "preset" => Ok(handle_preset(model, words))
    "presets" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Presets, ok: Bool.True, message: presets_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: presets" })
        }
    "history" => Ok(handle_history(model, words))
    "pin" => Ok(handle_pin(model, words))
    "pins" =>
        if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
            Ok({ ..model, workspace: Workspace.clear_slots(model.workspace), mode: Compare, ok: Bool.True, message: "Cleared pinned comparison slots A and B." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: pins clear" })
        }
    "compare" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Compare, ok: Bool.True, message: compare_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: compare" })
        }
    "undo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.undo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to undo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Undid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Undid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: undo" })
        }
    "redo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.redo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to redo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Redid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Redid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: redo" })
        }
    "seasons" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Seasons, ok: Bool.True, message: "Seasonal tilt and noon altitude estimates." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: seasons" })
        }
    "ascii" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Ascii, ok: Bool.True, message: "ASCII view ready (<= 78 cols)." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: ascii" })
        }
    "export" => Ok(handle_export(model, words))
    _ => Err(NotWorkspace)
}

seed_default_presets : Workspace.State -> Workspace.State
seed_default_presets = |ws| {
    defaults = [
        ("tropical", { lat: 15, offset: 0 }),
        ("temperate", { lat: 40, offset: 5 }),
        ("northern", { lat: 60, offset: 10 }),
    ]
    List.fold(defaults, ws, |acc, pair| {
        (name, p) = pair
        match Workspace.save_preset(acc, name, format_plan_cmd(p), compact_summary(p)) {
            Ok(next) => next
            Err(_) => acc
        }
    })
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words|
    match Commands.arg(words, 1) {
        "defaults" =>
            if List.len(words) == 2 {
                ws = seed_default_presets(model.workspace)
                { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Loaded featured presets: tropical, temperate, northern." }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        _ => WorkspaceModes.preset_with(model, words, "Run a tilt plan", load_active_fields, "Usage: preset save|load|del <name> | preset defaults")
    }

handle_history : Model, List(Str) -> Model
handle_history = |model, words| WorkspaceModes.history(model, words)

active_entry_for_pin : Workspace.State -> Try(Workspace.Entry, [NoActive])
active_entry_for_pin = |ws| WorkspaceModes.active_entry(ws)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = Commands.arg(words, 1)
    count = List.len(words)
    if (count != 2 and count != 3) or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a [seq] | pin b [seq]" }
    } else if count == 3 {
        seq = Portions.amount(Commands.arg(words, 2), 0)
        if seq == Portions.invalid or seq == 0 {
            { ..model, ok: Bool.False, message: "Enter a positive history sequence number." }
        } else {
            side = if slot == "a" { SlotA } else { SlotB }
            match Workspace.pin_recent(model.workspace, side, seq) {
                Err(_) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
                Ok(ws) => { ..model, workspace: ws, ok: Bool.True, message: "Pinned #${seq.to_str()} to slot ${if slot == "a" { "A" } else { "B" }}." }
            }
        }
    } else {
        match active_entry_for_pin(model.workspace) {
            Err(_) => { ..model, ok: Bool.False, message: "Run a tilt plan before pinning slot ${slot}." }
            Ok(entry) =>
                if slot == "a" {
                    { ..model, workspace: Workspace.pin_slot_a(model.workspace, entry), ok: Bool.True, message: "Pinned slot A: ${entry.input}" }
                } else {
                    { ..model, workspace: Workspace.pin_slot_b(model.workspace, entry), ok: Bool.True, message: "Pinned slot B: ${entry.input}" }
                }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceModes.export(model, words)

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved. Try preset defaults or preset save <name>." } else { "Showing ${count.to_str()} saved preset(s)." }
}

compare_message : Workspace.State -> Str
compare_message = |ws| WorkspaceModes.compare_message(ws)

clock : U64 -> Str
clock = |minutes| {
    h = minutes / 60
    m = minutes % 60
    m_text = if m < 10 { "0${m.to_str()}" } else { m.to_str() }
    "${h.to_str()}:${m_text}"
}

tilt_metrics : PlanParams -> { winter : U64, summer : U64, year : U64, noon_min : U64 }
tilt_metrics = |p| {
    summer = if p.lat > 15 { p.lat - 15 } else { 0 }
    noon_min = 720 - 4 * p.offset
    { winter: p.lat + 15, summer, year: p.lat, noon_min }
}

compact_summary : PlanParams -> Str
compact_summary = |p| {
    m = tilt_metrics(p)
    "W=${m.winter.to_str()}d Y=${m.year.to_str()}d S=${m.summer.to_str()}d noon=${clock(m.noon_min)}"
}

signed_diff : U64, U64 -> Str
signed_diff = |b, a|
    if b >= a { "+${(b - a).to_str()}" } else { "-${(a - b).to_str()}" }

signed_noon_shift : U64, U64 -> Str
signed_noon_shift = |b, a|
    if b >= a { "+${(b - a).to_str()} min" } else { "-${(a - b).to_str()} min" }

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) =>
            match (parse_plan(Str.split_on(a.input, " ")), parse_plan(Str.split_on(b.input, " "))) {
                (Ok(pa), Ok(pb)) => {
                    ma = tilt_metrics(pa)
                    mb = tilt_metrics(pb)
                    [
                        slot_a_line,
                        "  A: ${compact_summary(pa)}",
                        slot_b_line,
                        "  B: ${compact_summary(pb)}",
                        "Tilt delta (B-A): W=${signed_diff(mb.winter, ma.winter)}d Y=${signed_diff(mb.year, ma.year)}d S=${signed_diff(mb.summer, ma.summer)}d",
                        "Noon shift (B-A): ${signed_noon_shift(mb.noon_min, ma.noon_min)}",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

## Seasonal tilt rules of thumb: winter tilt is latitude plus 15
## degrees, summer tilt is latitude minus 15 (never below zero), and
## the fixed year-round tilt is the latitude itself. Solar noon in
## clock time shifts four minutes earlier per degree east of the
## time-zone meridian: noon = 12:00 minus 4 * offset minutes.
plan_lines_for : PlanParams -> List(Str)
plan_lines_for = |p| {
    m = tilt_metrics(p)
    [
        "Winter tilt: ${m.winter.to_str()} degrees",
        "Summer tilt: ${m.summer.to_str()} degrees",
        "Year-round tilt: ${m.year.to_str()} degrees",
        "Solar noon: ${clock(m.noon_min)} (before any daylight-saving shift)",
        "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield.",
    ]
}

## Approximate solar noon altitude using +/-23 deg declination rule of thumb.
seasons_lines : Model -> List(Str)
seasons_lines = |model| match model.params {
    Err(Empty) => ["No active tilt plan. Try: plan 40 5"]
    Ok(p) => {
        m = tilt_metrics(p)
        equinox_alt = if 90 >= p.lat { 90 - p.lat } else { 0 }
        winter_alt = if equinox_alt >= 23 { equinox_alt - 23 } else { 0 }
        summer_alt = if equinox_alt + 23 <= 90 { equinox_alt + 23 } else { 90 }
        [
            "Site: lat ${p.lat.to_str()} deg, east offset ${p.offset.to_str()} deg (noon ${clock(m.noon_min)})",
            "Winter (Dec):  tilt ${m.winter.to_str()} deg | noon alt ~${winter_alt.to_str()} deg",
            "Equinox (M/S): tilt ${m.year.to_str()} deg | noon alt ~${equinox_alt.to_str()} deg",
            "Summer (Jun):  tilt ${m.summer.to_str()} deg | noon alt ~${summer_alt.to_str()} deg",
            "Clear shade:   09:00 to 15:00 solar time (peak 6 h window)",
        ]
    }
}

## Escape-free ASCII panel strictly <= 78 columns per line.
ascii_lines : Model -> List(Str)
ascii_lines = |model| match model.params {
    Err(Empty) => [
        "+-- Solar Tilt Planner -----------------------------------------------------+",
        "| No active tilt plan. Try: example  or  plan 40 5                          |",
        "+---------------------------------------------------------------------------+",
    ]
    Ok(p) => {
        m = tilt_metrics(p)
        [
            "Solar Tilt | lat ${p.lat.to_str()} deg | east offset ${p.offset.to_str()} deg | noon ${clock(m.noon_min)}",
            "Winter:     [${angle_bar(m.winter, 90, 27)}] ${pad2(m.winter)} deg",
            "Year-round: [${angle_bar(m.year, 90, 27)}] ${pad2(m.year)} deg",
            "Summer:     [${angle_bar(m.summer, 90, 27)}] ${pad2(m.summer)} deg",
            "Shade window: 06...09##########15...18 solar time (clear # zone)",
            "History: ${List.len(model.workspace.history).to_str()} | Presets: ${List.len(model.workspace.presets).to_str()} | Undo:${yesno(Workspace.can_undo(model.workspace))} Redo:${yesno(Workspace.can_redo(model.workspace))}",
        ]
    }
}

angle_bar : U64, U64, U64 -> Str
angle_bar = |deg, max_deg, width| {
    filled = if deg >= max_deg { width } else { deg * width / max_deg }
    Str.from_utf8_lossy(build_bar(0, width, filled, []))
}

build_bar : U64, U64, U64, List(U8) -> List(U8)
build_bar = |idx, width, filled, acc|
    if idx >= width {
        acc
    } else {
        ch = if idx < filled { 61 } else { 46 }
        build_bar(idx + 1, width, filled, List.append(acc, ch))
    }

pad2 : U64 -> Str
pad2 = |n| if n < 10 { " ${n.to_str()}" } else { n.to_str() }

yesno : Bool -> Str
yesno = |flag| if flag { "Y" } else { "N" }

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc => match m.params {
        Err(Empty) => []
        Ok(p) => plan_lines_for(p)
    }
    Seasons => seasons_lines(m)
    Ascii => ascii_lines(m)
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name> or preset defaults."]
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

snapshot_base : Model -> Str
snapshot_base = |m| match m.params {
    Err(Empty) => ""
    Ok(p) => format_plan_cmd(p)
}

restore_base : Str -> Model
restore_base = |text|
    if Str.starts_with(text, "plan ") {
        restored = update(init(0), 1, text)
        if restored.ok { restored } else { init(0) }
    } else {
        init(0)
    }

## --- Challenge campaign ---------------------------------------------------
## Eight escalating solar jobs, exact answers only. Winter tilt is
## latitude + 15, summer tilt is max(latitude - 15, 0), year-round tilt
## is the latitude, and solar noon shifts 4 minutes earlier per degree
## east of the time-zone meridian. Three tries per job, three lives per
## campaign, hints shave the award, undo takes back one move. Status:
## 0 idle, 1 playing, 2 won, 3 lost. The calculator is paused mid-job
## (quit first); using it after a win/loss clears the campaign. Button
## row + Panel actions drive the same commands as text and terminal.

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: latitude 40 degrees. Winter tilt in degrees?" } else if level == 2 { "Job 2: latitude 40 degrees. Summer tilt in degrees?" } else if level == 3 { "Job 3: 5 degrees east of meridian. Solar noon shift in minutes?" } else if level == 4 { "Job 4: latitude 55 degrees. Winter tilt in degrees?" } else if level == 5 { "Job 5: latitude 20 degrees. Summer tilt in degrees?" } else if level == 6 { "Job 6: 12 degrees east of meridian. Solar noon shift in minutes?" } else if level == 7 { "Job 7: latitude 65 degrees. Winter tilt in degrees?" } else if level == 8 { "Job 8: 15 degrees east of meridian. Solar noon shift in minutes?" } else { "" }

## Hand-checked: 40+15=55; 40-15=25; 5x4=20; 55+15=70; 20-15=5;
## 12x4=48; 65+15=80; 15x4=60.
job_answer : U64 -> U64
job_answer = |level| if level == 1 { 55 } else if level == 2 { 25 } else if level == 3 { 20 } else if level == 4 { 70 } else if level == 5 { 5 } else if level == 6 { 48 } else if level == 7 { 80 } else if level == 8 { 60 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 3 or level == 6 or level == 8 { "minutes" } else { "degrees" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Winter tilt is steeper than the latitude." } else if level == 2 { "Summer tilt is shallower than the latitude." } else if level == 3 { "East of the meridian, solar noon comes earlier." } else if level == 4 { "Winter tilt is steeper than the latitude." } else if level == 5 { "Summer tilt is shallower than the latitude." } else if level == 6 { "East of the meridian, solar noon comes earlier." } else if level == 7 { "Winter tilt is steeper than the latitude." } else if level == 8 { "East of the meridian, solar noon comes earlier." } else { "" }
} else if which == 2 {
    if level == 1 { "The winter rule adds a fixed 15 degrees." } else if level == 2 { "The summer rule subtracts 15, never below zero." } else if level == 3 { "Each degree east shifts noon 4 minutes earlier." } else if level == 4 { "The winter rule adds a fixed 15 degrees." } else if level == 5 { "The summer rule subtracts 15, never below zero." } else if level == 6 { "Each degree east shifts noon 4 minutes earlier." } else if level == 7 { "The winter rule adds a fixed 15 degrees." } else if level == 8 { "Each degree east shifts noon 4 minutes earlier." } else { "" }
} else {
    if level == 1 { "Add 15 to the latitude, 40." } else if level == 2 { "Subtract 15 from the latitude, 40." } else if level == 3 { "Multiply 5 degrees by 4 minutes per degree." } else if level == 4 { "Add 15 to the latitude, 55." } else if level == 5 { "Subtract 15 from the latitude, 20." } else if level == 6 { "Multiply 12 degrees by 4 minutes per degree." } else if level == 7 { "Add 15 to the latitude, 65." } else if level == 8 { "Multiply 15 degrees by 4 minutes per degree." } else { "" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_pick: m.prev_pick,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_status: m.prev_status,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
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

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Job 1/8: answer exactly. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the calculator.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999." }
        } else {
            base = save_prev(model)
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
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer the exact value." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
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
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new value.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact value!",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 sites - exact tilt or noon shift, no more, no less.",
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
    List.append(game_lines(m), button_row)
}

## Legacy snapshots stay exactly the calculator command (or ""). A
## running/finished campaign appends one "game ..." record carrying the
## level, score, lives, tries, pick, hints, streak, status and the
## one-step undo state, so host saves restore the whole game.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str) -> Bool
game_valid = |words| {
    level = Portions.amount(Commands.arg(words, 1), 0)
    score = Portions.amount(Commands.arg(words, 2), 0)
    lives = Portions.amount(Commands.arg(words, 3), 0)
    tries = Portions.amount(Commands.arg(words, 4), 0)
    pick = Portions.amount(Commands.arg(words, 5), 0)
    hints = Portions.amount(Commands.arg(words, 6), 0)
    streak = Portions.amount(Commands.arg(words, 7), 0)
    status = Portions.amount(Commands.arg(words, 8), 0)
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and Portions.amount(Commands.arg(words, 9), 0) <= 8
        and Portions.amount(Commands.arg(words, 10), 0) <= 100000
        and Portions.amount(Commands.arg(words, 11), 0) <= 3
        and Portions.amount(Commands.arg(words, 12), 0) <= 3
        and Portions.amount(Commands.arg(words, 13), 0) >= 1
        and Portions.amount(Commands.arg(words, 13), 0) <= 999
        and Portions.amount(Commands.arg(words, 14), 0) <= 3
        and Portions.amount(Commands.arg(words, 15), 0) <= 8
        and Portions.amount(Commands.arg(words, 16), 0) <= 3
        and Portions.amount(Commands.arg(words, 17), 0) <= 1
}

with_game : Model, List(Str) -> Model
with_game = |m, words| {
    restored = { ..m,
        game_level: Portions.amount(Commands.arg(words, 1), 0),
        game_score: Portions.amount(Commands.arg(words, 2), 0),
        game_lives: Portions.amount(Commands.arg(words, 3), 0),
        game_tries: Portions.amount(Commands.arg(words, 4), 0),
        game_pick: Portions.amount(Commands.arg(words, 5), 0),
        game_hints: Portions.amount(Commands.arg(words, 6), 0),
        game_streak: Portions.amount(Commands.arg(words, 7), 0),
        game_status: Portions.amount(Commands.arg(words, 8), 0),
        prev_level: Portions.amount(Commands.arg(words, 9), 0),
        prev_score: Portions.amount(Commands.arg(words, 10), 0),
        prev_lives: Portions.amount(Commands.arg(words, 11), 0),
        prev_tries: Portions.amount(Commands.arg(words, 12), 0),
        prev_pick: Portions.amount(Commands.arg(words, 13), 0),
        prev_hints: Portions.amount(Commands.arg(words, 14), 0),
        prev_streak: Portions.amount(Commands.arg(words, 15), 0),
        prev_status: Portions.amount(Commands.arg(words, 16), 0),
        has_prev: Portions.amount(Commands.arg(words, 17), 0) == 1,
        ok: Bool.True,
    }
    { ..restored, message: score_text(restored) }
}

split_game : Str -> { base : Str, game_words : List(Str) }
split_game = |text| {
    nl_parts = Str.split_on(text, "\ngame ")
    sp_parts = Str.split_on(text, " game ")
    if List.len(nl_parts) == 2 {
        { base: Commands.arg(nl_parts, 0), game_words: Str.split_on("game ${Commands.arg(nl_parts, 1)}", " ") }
    } else if Str.starts_with(text, "game ") {
        { base: "", game_words: Str.split_on(text, " ") }
    } else if List.len(sp_parts) == 2 {
        { base: Commands.arg(sp_parts, 0), game_words: Str.split_on("game ${Commands.arg(sp_parts, 1)}", " ") }
    } else {
        { base: text, game_words: [] }
    }
}

snapshot : Model -> Str
snapshot = |model| {
    base = snapshot_base(model)
    if model.game_status == 0 {
        base
    } else if base == "" {
        game_text(model)
    } else if Str.contains(base, "\n") {
        "${base}\n${game_text(model)}"
    } else {
        "${base} ${game_text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
}

sanitize_ascii_lines : Str, U64 -> Str
sanitize_ascii_lines = |text, max_cols| {
    raw_lines = Str.split_on(text, "\n")
    wrapped = List.fold(raw_lines, [], |acc, line|
        List.concat(acc, wrap_ascii(clean_ascii(line), max_cols)))
    Str.join_with(wrapped, "\n")
}

clean_ascii : Str -> Str
clean_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |acc, b|
        if b >= 32 and b <= 126 { List.append(acc, b) } else { acc })
    Str.from_utf8_lossy(bytes)
}

wrap_ascii : Str, U64 -> List(Str)
wrap_ascii = |text, max_cols| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= max_cols {
        [text]
    } else {
        chunk = Str.from_utf8_lossy(List.take_first(bytes, max_cols))
        rest = Str.from_utf8_lossy(List.drop_first(bytes, max_cols))
        List.concat([chunk], wrap_ascii(rest, max_cols))
    }
}

is_escape_free_ascii_within : Str, U64 -> Bool
is_escape_free_ascii_within = |text, max_cols| {
    bytes_ok = List.all(Str.to_utf8(text), |b| b == 10 or (b >= 32 and b <= 126))
    cols_ok = List.all(Str.split_on(text, "\n"), |l| Str.count_utf8_bytes(l) <= max_cols)
    bytes_ok and cols_ok
}

## Oracles: the filed fixture by hand — at latitude 40 the winter tilt
## is 40 + 15 = 55 degrees and the summer tilt is 40 - 15 = 25 degrees;
## five degrees east of the meridian moves solar noon 20 minutes
## earlier, to 11:40.
expect lines(example(init(0))) == ["Winter tilt: 55 degrees", "Summer tilt: 25 degrees", "Year-round tilt: 40 degrees", "Solar noon: 11:40 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
expect lines(update(init(0), 1, "plan 10 0")) == ["Winter tilt: 25 degrees", "Summer tilt: 0 degrees", "Year-round tilt: 10 degrees", "Solar noon: 12:00 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
expect !update(init(0), 1, "plan 0 5").ok
expect !update(init(0), 1, "plan 40 61").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "55 degrees")
expect Str.contains(view(example(init(0))), "Solar Tilt Planner")

## Snapshot oracle: canonical format, boundaries, and malformed fallback.
expect snapshot(init(0)) == ""
expect snapshot(example(init(0))) == "plan 40 5"
expect restore("") == init(0) and restore("plan bad") == init(0) and restore("plan 0 5") == init(0) and restore("plan 71 0") == init(0) and restore("charge 60 20 80 7.4 30 5") == init(0)
expect snapshot(update(example(init(0)), 1, "plan 99 5")) == "plan 40 5"
expect clock(720 - 4 * 60) == "8:00"

## Preset oracle: save, list, load, delete, and featured defaults.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save roof")
    m2 = update(m1, 1, "plan 55 15")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load roof")
    m5 = update(m4, 1, "preset del roof")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "roof: plan 40 5")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load roof").ok
}
expect {
    m1 = update(init(0), 1, "preset defaults")
    m2 = update(m1, 1, "preset load northern")
    m1.ok and
        m2.ok and
        List.len(Workspace.list_presets(m1.workspace)) == 3 and
        snapshot(m2) == "plan 60 10"
}

## History oracle: newest-first ordering and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save south")
    m4 = update(m3, 1, "plan 25 10")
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

## Compare oracle: side-by-side tilt and noon shift deltas.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 25 10")
    m3 = update(m2, 1, "pin a 1")
    m4 = update(m3, 1, "pin b 2")
    cmp = update(m4, 1, "compare")
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(lines(cmp), |l| Str.contains(l, "Tilt delta (B-A): W=-15d Y=-15d S=-15d")) and
        List.any(lines(cmp), |l| Str.contains(l, "Noon shift (B-A): -20 min"))
}

## Undo/redo oracle: restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "plan 25 10")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "plan 40 5" and
        snapshot(m4) == "plan 25 10" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Export oracle: csv, md, json, and graph emit expected markers.
expect {
    m1 = update(example(init(0)), 1, "preset save shed")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "shed") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:solar-tilt-planner:preset:shed")
}

## Seasons oracle: 90 - 40 = 50 equinox altitude, +/-23 deg solstice bounds.
expect {
    m = update(example(init(0)), 1, "seasons")
    m.ok and
        List.any(lines(m), |l| Str.contains(l, "noon alt ~27 deg")) and
        List.any(lines(m), |l| Str.contains(l, "noon alt ~50 deg")) and
        List.any(lines(m), |l| Str.contains(l, "noon alt ~73 deg"))
}

## ASCII view oracle: escape-free printable ASCII and <= 78 cols per line.
expect {
    m = update(example(init(0)), 1, "ascii")
    rendered = Str.join_with(lines(m), "\n")
    m.ok and
        is_escape_free_ascii_within(rendered, 78) and
        is_escape_free_ascii_within(stdio_view(m), 78) and
        Str.contains(rendered, "Winter:") and
        Str.contains(rendered, "Shade window:")
}
expect is_escape_free_ascii_within(Str.join_with(lines(update(init(0), 1, "ascii")), "\n"), 78)

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 with no misses or hints);
## the calculator then clears the campaign, next restarts it, and the
## campaign snapshot round-trips while legacy snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 55"), 1, "answer 25"), 1, "answer 20"), 1, "answer 70"), 1, "answer 5"), 1, "answer 48"), 1, "answer 80"), 1, "answer 60")
    calc = update(won, 1, "plan 25 10")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(records(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and calc.game_status == 0 and lines(calc) == ["Winter tilt: 40 degrees", "Summer tilt: 10 degrees", "Year-round tilt: 25 degrees", "Solar noon: 11:20 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
        and snapshot(example(init(0))) == "plan 40 5"
        and display_lines(example(init(0))) == lines(example(init(0)))
}

## Challenge oracle: miss costs a try, hint shaves the award, undo takes
## back one move, +/- sets the pick, a bare number commits, the
## calculator is paused mid-job, and quit returns to the calculator.
expect {
    m1 = update(example(init(0)), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m5 = update(m4, 1, "answer 55")
    p1 = update(update(m1, 1, "+"), 1, "-")
    bare = update(m1, 1, "55")
    paused_calc = update(m1, 1, "plan 25 10")
    quit = update(m1, 1, "quit")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and m5.game_level == 2 and m5.game_score == 100
        and p1.game_pick == 1 and bare.game_level == 2
        and Str.contains(view(m1), "[Answer]")
        and is_escape_free_ascii_within(stdio_view(m1), 78)
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and !paused_calc.ok and paused_calc.game_status == 1
        and quit.game_status == 0 and lines(quit) == lines(example(init(0)))
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try); nine misses end the campaign, and
## undo after the loss revives the last move.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    lost = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m3.game_tries == 1 and Str.contains(view(m3), "DANGER: last try")
        and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and lost.game_status == 3 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and update(lost, 1, "undo").game_status == 1
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}
