import kit.Campaign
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
    game_seed : U64,
    game_round : U64,
    hint_debt : U64,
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
layout = |model, _w, _h| Panel.with_actions(panel(model), "Buttons", actions_for(model))

## Button deck: ids, actions and labels are the typed commands verbatim,
## and only commands that do something in the current state are offered.
actions_for : Model -> List({ id : Str, action : Str, label : Str })
actions_for = |m| {
    if m.game_status == 1 {
        base = [
            { id: "answer", action: "answer", label: "answer" },
            { id: "plus", action: "+", label: "+" },
            { id: "minus", action: "-", label: "-" },
        ]
        with_hint = if m.game_hints < 3 { List.append(base, { id: "hint", action: "hint", label: "hint" }) } else { base }
        with_undo = if m.has_prev { List.append(with_hint, { id: "undo", action: "undo", label: "undo" }) } else { with_hint }
        List.concat(with_undo, [
            { id: "quit", action: "quit", label: "quit" },
            { id: "reset", action: "reset", label: "reset" },
        ])
    } else if m.game_status == 0 {
        [
            { id: "play", action: "play", label: "play" },
            { id: "reset", action: "reset", label: "reset" },
        ]
    } else {
        [
            { id: "next", action: "next", label: "next" },
            { id: "play", action: "play", label: "play" },
            { id: "quit", action: "quit", label: "quit" },
            { id: "reset", action: "reset", label: "reset" },
        ]
    }
}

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
init = |seed| {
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
    game_seed: seed % 1000,
    game_round: 1,
    hint_debt: 0,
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
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(raw, " "), |w| !Str.is_empty(w))
    if words == ["reset"] {
        reset_preserving(model)
    } else {
        Commands.dispatch(model, raw, 300, "Plan a panel tilt. ${help} ${game_help} ${workspace_help}", { reset: init, example, apply })
    }
}

## Reset clears only the campaign: the plan, workspace, mode, seed
## variant and unpaid hint debt all survive, so reset is never a way
## to wipe setup or dodge hint costs. Round returns to 1.
reset_preserving : Model -> Model
reset_preserving = |model| {
    cleared = { ..clear_game(model), game_round: 1 }
    { ..cleared,
        ok: Bool.True,
        message: "Reset the campaign to round 1; your plan, workspace, seed variant and hint debt (${model.hint_debt.to_str()} pts) are kept. Type play to start.",
    }
}

example : Model -> Model
example = |model| apply_calc(clear_game(model), ["plan", "40", "5"])

apply : Model, List(Str) -> Model
apply = |model, words| dispatch_submit(model, words)

## Game commands route first. Mid-job the calculator (and workspace) is
## paused so a stale result can never answer a job; after a win or loss,
## using the calculator clears the campaign (junk does not). `undo` is
## the game's position-only undo mid-campaign, else the workspace undo.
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
    "enter" => commit_alias(model, words)
    "go" => commit_alias(model, words)
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, words, Bool.True)
    "up" => adjust_pick(model, words, Bool.True)
    "right" => adjust_pick(model, words, Bool.True)
    "more" => adjust_pick(model, words, Bool.True)
    "w" => adjust_pick(model, words, Bool.True)
    "d" => adjust_pick(model, words, Bool.True)
    "-" => adjust_pick(model, words, Bool.False)
    "down" => adjust_pick(model, words, Bool.False)
    "left" => adjust_pick(model, words, Bool.False)
    "less" => adjust_pick(model, words, Bool.False)
    "s" => adjust_pick(model, words, Bool.False)
    "a" => adjust_pick(model, words, Bool.False)
    "score" =>
        if List.len(words) == 1 {
            { ..model, ok: Bool.True, message: score_text(model) }
        } else {
            usage_notice(model, "Usage: score")
        }
    "quit" => quit_game(model, words)
    "stop" => quit_game(model, words)
    "reset" => usage_notice(model, "Usage: reset on its own; it keeps your plan, workspace and hint debt.")
    "undo" => handle_undo_route(model, words)
    _ => {
        head = Commands.arg(words, 0)
        bare = Portions.amount(head, 0)
        if model.game_status == 1 and List.len(words) == 1 and bare >= 1 and bare <= 999 {
            handle_answer(model, ["answer", head])
        } else if model.game_status == 1 and List.len(words) == 1 and bare != Portions.invalid {
            usage_notice(model, "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used.")
        } else if model.game_status == 1 and known_calc_head(head) {
            paused(model)
        } else if model.game_status == 1 {
            unknown_notice(model)
        } else if model.game_status == 0 {
            apply_calc(model, words)
        } else if known_calc_head(head) {
            apply_calc(clear_game(model), words)
        } else {
            unknown_notice(model)
        }
    }
}

commit_alias : Model, List(Str) -> Model
commit_alias = |model, words|
    if List.len(words) == 1 {
        handle_answer(model, ["answer"])
    } else {
        usage_notice(model, "Usage: enter or go on its own commits your pick; use answer <n> for a value.")
    }

known_calc_head : Str -> Bool
known_calc_head = |head|
    head == "plan" or head == "preset" or head == "presets" or head == "history"
        or head == "pin" or head == "pins" or head == "compare" or head == "redo"
        or head == "seasons" or head == "ascii" or head == "export"

## Junk input is always answered and never changes state.
usage_notice : Model, Str -> Model
usage_notice = |model, msg| { ..model, ok: Bool.False, message: msg }

unknown_notice : Model -> Model
unknown_notice = |model| usage_notice(model, "Unknown command - nothing changed. ${buttons_line(model)}")

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, message: "The calculator is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first. ${buttons_line(model)}" }

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) != 1 {
        usage_notice(model, "Usage: undo")
    } else if model.game_status == 1 and model.has_prev {
        game_undo(model)
    } else if model.game_status == 1 {
        usage_notice(model, "Nothing to undo yet on this job.")
    } else if model.game_status == 0 {
        apply_calc(model, words)
    } else {
        usage_notice(model, "The campaign is over - undo cannot revive it. ${buttons_line(model)}")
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
    Err(msg) =>
        if Commands.arg(words, 0) == "plan" {
            { ..model, ok: Bool.False, message: msg }
        } else {
            { ..model, ok: Bool.False, message: "Unknown command - nothing changed. Try plan 40 5, play, or help." }
        }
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
## east of the time-zone meridian. Seed variant (seed % 4) and round
## shift every job input by ((seed % 4) + round - 1) % 6, so seed 0
## round 1 is the original campaign byte-for-byte and memorised
## answers stop working on other seeds and on `next` rounds. Round 2+
## allows 2 tries per job, round 3+ only 2 lives, and each job pays a
## 25-point round bonus. Hints are capped at 3 per job attempt and
## each adds 15 points of debt, paid out of the next award; debt
## survives undo, quit, reset and retry. Undo restores position only:
## it never refunds tries, lives, score, hints or debt, and it cannot
## revive a finished campaign, so miss/hint probing cannot be undone
## for free. Status: 0 idle, 1 playing, 2 won, 3 lost. The calculator
## is paused mid-job (quit first); using it after a win/loss clears
## the campaign. The Buttons row, Panel actions, typed commands and
## terminal all drive the same verbatim commands.

game_shift : Model -> U64
game_shift = |m| (m.game_seed % 4 + (m.game_round - 1)) % 6

shift_for : U64, U64 -> U64
shift_for = |seed, round| (seed % 4 + (round - 1)) % 6

tries_for : U64 -> U64
tries_for = |round| if round >= 2 { 2 } else { 3 }

lives_for : U64 -> U64
lives_for = |round| if round >= 3 { 2 } else { 3 }

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

max_u64 : U64, U64 -> U64
max_u64 = |a, b| if a > b { a } else { b }

job_input : U64 -> U64
job_input = |level| if level == 1 { 40 } else if level == 2 { 40 } else if level == 3 { 5 } else if level == 4 { 55 } else if level == 5 { 20 } else if level == 6 { 12 } else if level == 7 { 65 } else if level == 8 { 15 } else { 0 }

job_is_winter : U64 -> Bool
job_is_winter = |level| level == 1 or level == 4 or level == 7

job_is_noon : U64 -> Bool
job_is_noon = |level| level == 3 or level == 6 or level == 8

job_prompt : U64, U64 -> Str
job_prompt = |level, shift| {
    input = job_input(level) + shift
    if job_is_winter(level) {
        "Job ${level.to_str()}: latitude ${input.to_str()} degrees. Winter tilt in degrees?"
    } else if job_is_noon(level) {
        "Job ${level.to_str()}: ${input.to_str()} degrees east of meridian. Solar noon shift in minutes?"
    } else {
        "Job ${level.to_str()}: latitude ${input.to_str()} degrees. Summer tilt in degrees?"
    }
}

## Hand-checked at shift 0: 40+15=55; 40-15=25; 5x4=20; 55+15=70;
## 20-15=5; 12x4=48; 65+15=80; 15x4=60. A shift s adds s to the
## latitude/offset first, so winter/summer answers move by s and
## noon answers by 4s.
job_answer : U64, U64 -> U64
job_answer = |level, shift| {
    input = job_input(level) + shift
    if job_is_winter(level) {
        input + 15
    } else if job_is_noon(level) {
        input * 4
    } else if input >= 15 {
        input - 15
    } else {
        0
    }
}

job_unit : U64 -> Str
job_unit = |level| if job_is_noon(level) { "minutes" } else { "degrees" }

job_hint : U64, U64, U64 -> Str
job_hint = |level, which, shift| {
    input = job_input(level) + shift
    if which == 1 {
        if job_is_winter(level) { "Winter tilt is steeper than the latitude." } else if job_is_noon(level) { "East of the meridian, solar noon comes earlier." } else { "Summer tilt is shallower than the latitude." }
    } else if which == 2 {
        if job_is_winter(level) { "The winter rule adds a fixed 15 degrees." } else if job_is_noon(level) { "Each degree east shifts noon 4 minutes earlier." } else { "The summer rule subtracts 15, never below zero." }
    } else {
        if job_is_winter(level) { "Add 15 to the latitude, ${input.to_str()}." } else if job_is_noon(level) { "Multiply ${input.to_str()} degrees by 4 minutes per degree." } else { "Subtract 15 from the latitude, ${input.to_str()}." }
    }
}

grade_text : U64 -> Str
grade_text = |score|
    if score >= 1800 { "S" } else if score >= 1500 { "A" } else if score >= 1100 { "B" } else if score >= 700 { "C" } else { "D" }

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Round: ${m.game_round.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Debt: ${m.hint_debt.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}  Grade: ${grade_text(m.game_score)}. Type next for a harder round or play for round 1."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}  Grade: ${grade_text(m.game_score)}. Type next for a harder round or play for round 1."
} else {
    "No game running. Type play to start the 8-job challenge."
}

## Position-only undo: level and pick go back, but tries, lives, score
## and streak keep their worst value and hints/debt are never refunded.
game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: min_u64(m.game_score, m.prev_score),
        game_lives: min_u64(m.game_lives, m.prev_lives),
        game_tries: min_u64(m.game_tries, m.prev_tries),
        game_pick: m.prev_pick,
        game_hints: max_u64(m.game_hints, m.prev_hints),
        game_streak: min_u64(m.game_streak, m.prev_streak),
        game_status: m.prev_status,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move; tries, lives, score, hints and debt are not refunded. ${score_text(back)}" }
}

## Clears the campaign only: seed variant, round and hint debt persist
## (reset_preserving additionally returns the round to 1).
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

start_campaign : Model, U64 -> Model
start_campaign = |m, round| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: lives_for(round),
    game_tries: tries_for(round),
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    game_round: round,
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
    message: "Round ${round.to_str()} job 1/8: answer exactly with ${tries_for(round).to_str()} tries and ${lives_for(round).to_str()} lives. + / - sets your pick, answer commits it (or answer <n>). Hint debt owed: ${m.hint_debt.to_str()} pts.",
}

## `next`/`again` after a win or loss escalates to a harder round;
## `play`/`start`/`begin` there restarts at round 1. From idle, any of
## them starts the current round (round 1 unless quit preserved one).
## Hint debt survives every route.
handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        usage_notice(model, "Type play or next on its own to start a campaign.")
    } else if model.game_status == 1 {
        usage_notice(model, "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next escalates after a win or loss.")
    } else if model.game_status == 0 {
        start_campaign(model, model.game_round)
    } else if Commands.arg(words, 0) == "next" or Commands.arg(words, 0) == "again" {
        start_campaign(model, min_u64(model.game_round + 1, 99))
    } else {
        start_campaign(model, 1)
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| {
    if List.len(words) != 1 {
        usage_notice(m, "Usage: quit")
    } else if m.game_status == 0 {
        usage_notice(m, "No game running. Type play to start the 8-job challenge.")
    } else {
        cleared = clear_game(m)
        { ..cleared,
            ok: Bool.True,
            message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Round ${m.game_round.to_str()} and hint debt ${m.hint_debt.to_str()} pts are kept; type play to start again, or use the calculator.",
        }
    }
}

adjust_pick : Model, List(Str), Bool -> Model
adjust_pick = |model, words, up| {
    if List.len(words) != 1 {
        usage_notice(model, "Usage: + or - on its own sets your pick.")
    } else if model.game_status != 1 {
        usage_notice(model, "Type play first, then + / - sets your pick.")
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 999 {
            usage_notice(model, "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 999.")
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
        usage_notice(model, "Type hint on its own.")
    } else if model.game_status != 1 {
        usage_notice(model, "Type play first; hints belong to a running job.")
    } else if model.game_hints >= 3 {
        usage_notice(model, "No hints left on this job (3/3 used). Hint debt owed: ${model.hint_debt.to_str()} pts.")
    } else {
        hints = model.game_hints + 1
        debt = model.hint_debt + 15
        base = Campaign.save_prev(model)
        { ..base,
            game_hints: hints,
            hint_debt: debt,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints, game_shift(model))} Adds 15 pts of debt (now ${debt.to_str()}), paid from your next award and kept through undo, quit, reset and retry.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        usage_notice(model, "Type play to start a job, then answer the exact value.")
    } else if List.len(words) > 2 {
        usage_notice(model, "Answer 1 to 999: answer <n>, or + / - then answer.")
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { Portions.amount(Commands.arg(words, 1), 0) }
        if pick < 1 or pick > 999 {
            usage_notice(model, "Answer 1 to 999: answer <n>, or + / - then answer. That try was not used.")
        } else {
            settle_answer(Campaign.save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level, game_shift(model))
    if pick == exact {
        gross = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak + 25 * (model.game_round - 1)
        paid = min_u64(model.hint_debt, gross)
        award = gross - paid
        debt = model.hint_debt - paid
        score = model.game_score + award
        debt_note = if paid > 0 { " (${paid.to_str()} pts of hint debt paid, ${debt.to_str()} left)" } else { "" }
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                hint_debt: debt,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points${debt_note}. YOU WIN round ${model.game_round.to_str()} with ${score.to_str()} points! Grade: ${grade_text(score)}. Type next for a harder round, play for round 1, or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(model.game_round),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                hint_debt: debt,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points${debt_note}. Job ${(level + 1).to_str()}/8 is harder.",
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
                game_tries: tries_for(model.game_round),
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8; hint debt ${model.hint_debt.to_str()} pts is still owed.",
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
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Grade: ${grade_text(score)}. Type next for a harder round, play for round 1, or reset to clear.",
            }
        }
    }
}

## Verbatim, state-aware button row: every bracketed word is a command
## that works right now, typed exactly as shown (mirrors actions_for).
buttons_line : Model -> Str
buttons_line = |m| {
    cmds =
        if m.game_status == 1 {
            base = ["[answer]", "[+]", "[-]"]
            with_hint = if m.game_hints < 3 { List.append(base, "[hint]") } else { base }
            with_undo = if m.has_prev { List.append(with_hint, "[undo]") } else { with_hint }
            List.concat(with_undo, ["[quit]", "[reset]"])
        } else if m.game_status == 0 {
            ["[play]", "[reset]"]
        } else {
            ["[next]", "[play]", "[quit]", "[reset]"]
        }
    "Buttons: ${Str.join_with(cmds, " ")}"
}

goal_line : Model -> Str
goal_line = |m|
    if m.game_status == 2 {
        "GOAL met: cleared 8/8 jobs in round ${m.game_round.to_str()}. Grade: ${grade_text(m.game_score)}"
    } else if m.game_status == 3 {
        "GOAL missed on job ${m.game_level.to_str()}/8 in round ${m.game_round.to_str()}. Grade: ${grade_text(m.game_score)}"
    } else if m.game_status == 1 {
        "GOAL: clear job ${m.game_level.to_str()}/8 exact, then all 8 (round ${m.game_round.to_str()}, variant ${(m.game_seed % 4).to_str()})."
    } else {
        "GOAL: clear 8/8 jobs exact (round ${m.game_round.to_str()}, variant ${(m.game_seed % 4).to_str()}); hints add debt."
    }

debt_line : Model -> Str
debt_line = |m| "Hint debt: ${m.hint_debt.to_str()} pts owed; paid from next award, survives reset/retry."

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            goal_line(m),
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level, game_shift(m)),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact value!",
        ]
        warned =
            if m.game_tries == 1 and m.game_lives == 1 {
                List.append(head, "DANGER: last try on your last life - a miss ends the campaign.")
            } else if m.game_tries == 1 {
                List.append(head, "DANGER: last try on this job - a miss costs a life.")
            } else if m.game_lives == 1 {
                List.append(head, "DANGER: last life - running out of tries ends the campaign.")
            } else {
                head
            }
        if m.hint_debt > 0 { List.append(warned, debt_line(m)) } else { warned }
    } else if m.game_status == 2 {
        [
            goal_line(m),
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}  Grade: ${grade_text(m.game_score)}",
            "Type next for a harder round, play for round 1, reset to clear, or use the calculator.",
        ]
    } else if m.game_status == 3 {
        [
            goal_line(m),
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}  Grade: ${grade_text(m.game_score)}",
            "Type next for a harder round, play for round 1, or reset to clear.",
        ]
    } else {
        [goal_line(m)]
    }
}

## Calculator rows stay first while idle, then GOAL/debt/Buttons; during
## and after a campaign the game rows plus the button row replace them.
display_lines : Model -> List(Str)
display_lines = |m| {
    if m.game_status == 0 {
        with_goal = List.append(lines(m), goal_line(m))
        with_debt = if m.hint_debt > 0 { List.append(with_goal, debt_line(m)) } else { with_goal }
        List.append(with_debt, buttons_line(m))
    } else {
        List.append(game_lines(m), buttons_line(m))
    }
}

## Reachable-state validation, additive over the legacy ranges: a
## forged snapshot must at least describe a state play can produce.
## Score is always a multiple of 5 and bounded by the jobs cleared so
## far; streak cannot exceed jobs cleared; a win sits on job 8 with
## the exact pick and lives/tries left, a loss has none of either and
## a wrong pick; a saved prev state is a mid-campaign state one move
## behind. (This rejects impossible states; it is not a signature.)
game_valid : List(Str), U64, U64 -> Bool
game_valid = |words, seed, round| {
    level = Portions.amount(Commands.arg(words, 1), 0)
    score = Portions.amount(Commands.arg(words, 2), 0)
    lives = Portions.amount(Commands.arg(words, 3), 0)
    tries = Portions.amount(Commands.arg(words, 4), 0)
    pick = Portions.amount(Commands.arg(words, 5), 0)
    hints = Portions.amount(Commands.arg(words, 6), 0)
    streak = Portions.amount(Commands.arg(words, 7), 0)
    status = Portions.amount(Commands.arg(words, 8), 0)
    prev_level = Portions.amount(Commands.arg(words, 9), 0)
    prev_score = Portions.amount(Commands.arg(words, 10), 0)
    prev_lives = Portions.amount(Commands.arg(words, 11), 0)
    prev_tries = Portions.amount(Commands.arg(words, 12), 0)
    prev_pick = Portions.amount(Commands.arg(words, 13), 0)
    prev_hints = Portions.amount(Commands.arg(words, 14), 0)
    prev_streak = Portions.amount(Commands.arg(words, 15), 0)
    prev_status = Portions.amount(Commands.arg(words, 16), 0)
    has_prev = Portions.amount(Commands.arg(words, 17), 0)
    shift = shift_for(seed, round)
    cap = 400 + 25 * (round - 1)
    score_cap = if status == 2 { 8 * cap } else if level >= 1 { (level - 1) * cap } else { 0 }
    status_ok =
        (status == 1 and lives >= 1 and lives <= lives_for(round) and tries >= 1 and tries <= tries_for(round) and streak + 1 <= level)
            or (status == 2 and level == 8 and lives >= 1 and lives <= lives_for(round) and tries >= 1 and tries <= tries_for(round) and streak >= 1 and streak <= 8 and pick == job_answer(8, shift))
            or (status == 3 and lives == 0 and tries == 0 and streak == 0 and pick != job_answer(level, shift))
    prev_ok =
        has_prev == 0
            or (prev_status == 1 and prev_level >= 1 and prev_level <= 8
                and prev_lives >= 1 and prev_lives <= lives_for(round)
                and prev_tries >= 1 and prev_tries <= tries_for(round)
                and prev_streak + 1 <= prev_level and prev_score % 5 == 0
                and prev_score <= (if prev_level >= 1 { (prev_level - 1) * cap } else { 0 })
                and (level == prev_level or level == prev_level + 1))
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= score_cap and score % 5 == 0
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and prev_level <= 8 and prev_score <= 100000 and prev_lives <= 3
        and prev_tries <= 3 and prev_pick >= 1 and prev_pick <= 999
        and prev_hints <= 3 and prev_streak <= 8 and prev_status <= 3
        and has_prev <= 1 and status_ok and prev_ok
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

## Seed/round/debt ride in an additive " x2 <seed> <debt> <round>"
## suffix, emitted only when non-default, so seed 0 round 1 debt-free
## snapshots (and every legacy snapshot) stay byte-identical.
snapshot : Model -> Str
snapshot = |model| {
    base = snapshot_base(model)
    core =
        if model.game_status == 0 {
            base
        } else if base == "" {
            Campaign.text(model)
        } else if Str.contains(base, "\n") {
            "${base}\n${Campaign.text(model)}"
        } else {
            "${base} ${Campaign.text(model)}"
        }
    if model.game_seed == 0 and model.hint_debt == 0 and model.game_round == 1 {
        core
    } else if core == "" {
        "idle x2 ${model.game_seed.to_str()} ${model.hint_debt.to_str()} ${model.game_round.to_str()}"
    } else {
        "${core} x2 ${model.game_seed.to_str()} ${model.hint_debt.to_str()} ${model.game_round.to_str()}"
    }
}

parse_meta : Str -> Try({ core : Str, seed : U64, debt : U64, round : U64 }, [BadMeta])
parse_meta = |text| {
    parts = Str.split_on(text, " x2 ")
    if List.len(parts) == 1 {
        Ok({ core: text, seed: 0, debt: 0, round: 1 })
    } else if List.len(parts) == 2 {
        words = Str.split_on(List.get(parts, 1) ?? "", " ")
        seed = Portions.amount(Commands.arg(words, 0), 0)
        debt = Portions.amount(Commands.arg(words, 1), 0)
        round = Portions.amount(Commands.arg(words, 2), 0)
        if List.len(words) == 3
            and seed != Portions.invalid and seed <= 999
            and debt != Portions.invalid and debt % 15 == 0 and debt <= 100000
            and round != Portions.invalid and round >= 1 and round <= 99 {
            Ok({ core: List.get(parts, 0) ?? "", seed, debt, round })
        } else {
            Err(BadMeta)
        }
    } else {
        Err(BadMeta)
    }
}

restore : Str -> Model
restore = |text| match parse_meta(text) {
    Err(BadMeta) => init(0)
    Ok(meta) => {
        parts = Campaign.split(meta.core)
        restored =
            if List.is_empty(parts.game_words) {
                Ok(restore_base(parts.base))
            } else if game_valid(parts.game_words, meta.seed, meta.round) {
                Ok(with_game(restore_base(parts.base), parts.game_words))
            } else {
                Err(BadGame)
            }
        match restored {
            Err(BadGame) => init(0)
            Ok(model) => {
                applied = { ..model, game_seed: meta.seed, hint_debt: meta.debt, game_round: meta.round }
                if applied.game_status == 0 {
                    applied
                } else {
                    { ..applied, message: score_text(applied) }
                }
            }
        }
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

## Test helper: press one button command n times.
press_n : Model, Str, U64 -> Model
press_n = |m, cmd, n| if n == 0 { m } else { press_n(update(m, 1, cmd), cmd, n - 1) }

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 with no misses or hints);
## the calculator then clears the campaign, next escalates to a harder
## shifted round, play restarts round 1, and the campaign snapshot
## round-trips while legacy snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 55"), 1, "answer 25"), 1, "answer 20"), 1, "answer 70"), 1, "answer 5"), 1, "answer 48"), 1, "answer 80"), 1, "answer 60")
    calc = update(won, 1, "plan 25 10")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Grade: S")
        and Str.contains(records(won), "Buttons: [next] [play] [quit] [reset]")
        and update(won, 1, "next").game_status == 1
        and update(won, 1, "next").game_round == 2
        and update(won, 1, "next").game_tries == 2
        and Str.contains(view(update(won, 1, "next")), "latitude 41 degrees")
        and update(won, 1, "play").game_round == 1
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and calc.game_status == 0 and lines(calc) == ["Winter tilt: 40 degrees", "Summer tilt: 10 degrees", "Year-round tilt: 25 degrees", "Solar noon: 11:20 (before any daylight-saving shift)", "Shading: keep the panel clear of shade between 09:00 and 15:00 solar time for the best yield."]
        and snapshot(example(init(0))) == "plan 40 5"
        and display_lines(example(init(0))) == List.concat(lines(example(init(0))), ["GOAL: clear 8/8 jobs exact (round 1, variant 0); hints add debt.", "Buttons: [play] [reset]"])
}

## Challenge oracle: miss costs a try, hint adds debt that undo does
## not refund (gross 100 - 15 debt = 85), +/- sets the pick, a bare
## number commits, the calculator is paused mid-job, and quit returns
## to the calculator.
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
        and m4.game_hints == 1 and m4.game_tries == 2 and m4.hint_debt == 15
        and m5.game_level == 2 and m5.game_score == 85 and m5.hint_debt == 0
        and p1.game_pick == 1 and bare.game_level == 2
        and Str.contains(view(m1), "GOAL: clear job 1/8")
        and Str.contains(view(m1), "Buttons: [answer] [+] [-] [hint] [quit] [reset]")
        and Str.contains(view(update(m1, 1, "+")), "[undo]")
        and is_escape_free_ascii_within(stdio_view(m1), 78)
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and !paused_calc.ok and paused_calc.game_status == 1
        and quit.game_status == 0 and lines(quit) == lines(example(init(0)))
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try); nine misses end the campaign, and
## undo after the loss is refused instead of reviving it.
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
        and Str.contains(view(lost), "Grade: D")
        and update(lost, 1, "undo").game_status == 3
        and !update(lost, 1, "undo").ok
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Button-only oracle: the deck alone (play, +, answer) wins with the
## same 1980/S, and play + answer (pick 1) nine times loses; next then
## escalates the retry to round 2 with 2 tries.
expect {
    j1 = update(press_n(update(init(0), 1, "play"), "+", 54), 1, "answer")
    j2 = update(press_n(j1, "+", 24), 1, "answer")
    j3 = update(press_n(j2, "+", 19), 1, "answer")
    j4 = update(press_n(j3, "+", 69), 1, "answer")
    j5 = update(press_n(j4, "+", 4), 1, "answer")
    j6 = update(press_n(j5, "+", 47), 1, "answer")
    j7 = update(press_n(j6, "+", 79), 1, "answer")
    won = update(press_n(j7, "+", 59), 1, "answer")
    lost = press_n(update(init(0), 1, "play"), "answer", 9)
    retry = update(lost, 1, "next")
    won.game_status == 2 and won.game_score == 1980
        and Str.contains(view(won), "Grade: S")
        and lost.game_status == 3 and lost.game_score == 0 and lost.game_lives == 0
        and Str.contains(view(lost), "Buttons: [next] [play] [quit] [reset]")
        and retry.game_round == 2 and retry.game_tries == 2 and retry.game_status == 1
}

## Seed/debt oracle: seed 1 shifts job 1 to latitude 41 (answer 56)
## and rides in the x2 suffix; hint debt survives reset (setup kept)
## and a lost campaign's next retry, and is paid from the next award
## (gross 125 - 15 = 110 in both routes).
expect {
    seeded = update(init(1), 1, "play")
    seeded_next = update(seeded, 1, "answer 56")
    setup = update(update(example(init(0)), 1, "play"), 1, "hint")
    reset = update(setup, 1, "reset")
    repaid = update(update(reset, 1, "play"), 1, "answer 55")
    lost = press_n(update(update(init(0), 1, "play"), 1, "hint"), "answer 1", 9)
    retry = update(lost, 1, "next")
    retry_paid = update(retry, 1, "answer 56")
    Str.contains(view(seeded), "latitude 41 degrees")
        and seeded_next.game_level == 2 and seeded_next.game_score == 125
        and Str.contains(snapshot(seeded), " x2 1 0 1")
        and snapshot(restore(snapshot(seeded))) == snapshot(seeded)
        and reset.game_status == 0 and reset.hint_debt == 15
        and lines(reset) == lines(example(init(0)))
        and snapshot(reset) == "plan 40 5 x2 0 15 1"
        and restore(snapshot(reset)).hint_debt == 15
        and repaid.game_score == 110 and repaid.hint_debt == 0
        and lost.game_status == 3 and lost.hint_debt == 15
        and retry.game_round == 2 and retry.game_tries == 2 and retry.hint_debt == 15
        and retry_paid.game_score == 110 and retry_paid.hint_debt == 0
}

## Forge/junk oracle: impossible campaign snapshots and bad x2 debt
## fall back to init, a reachable legacy game snapshot restores
## byte-identically, and junk commands change nothing (including
## after a win, and a 4th hint past the cap).
expect {
    legacy = "plan 40 5 game 1 0 3 2 1 0 0 1 1 0 3 3 1 0 0 1 1"
    m1 = update(init(0), 1, "play")
    hinted = press_n(m1, "hint", 3)
    fourth = update(hinted, 1, "hint")
    won = update(update(update(update(update(update(update(update(m1, 1, "answer 55"), 1, "answer 25"), 1, "answer 20"), 1, "answer 70"), 1, "answer 5"), 1, "answer 48"), 1, "answer 80"), 1, "answer 60")
    restore("game 1 100000 3 3 1 0 0 2 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 1 0 0 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("game 2 1000 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0") == init(0)
        and restore("${legacy} x2 0 7 1") == init(0)
        and snapshot(restore(legacy)) == legacy
        and !update(m1, 1, "quit junk").ok and update(m1, 1, "quit junk").game_status == 1
        and !update(m1, 1, "score junk").ok and !update(m1, 1, "+ junk").ok
        and update(m1, 1, "+ junk").game_pick == 1
        and !update(m1, 1, "enter junk").ok and !update(m1, 1, "xyz").ok
        and update(m1, 1, "xyz").game_status == 1
        and hinted.game_hints == 3 and hinted.hint_debt == 45
        and !fourth.ok and fourth.game_hints == 3 and fourth.hint_debt == 45
        and !Str.contains(view(hinted), "[hint]")
        and !update(won, 1, "xyz").ok and update(won, 1, "xyz").game_status == 2
}

## Undo anti-oracle: undoing a miss keeps the spent try, and undoing
## a correct answer returns to the job with the score taken back, so
## neither probing nor award farming is free.
expect {
    m1 = update(init(0), 1, "play")
    probed = update(update(m1, 1, "answer 1"), 1, "undo")
    cleared = update(probed, 1, "answer 55")
    undone = update(cleared, 1, "undo")
    recleared = update(undone, 1, "answer 55")
    probed.game_tries == 2 and probed.game_pick == 1 and probed.game_score == 0
        and cleared.game_level == 2 and cleared.game_score == 100
        and undone.game_level == 1 and undone.game_score == 0 and undone.game_tries == 2
        and recleared.game_level == 2 and recleared.game_score == 100
}
