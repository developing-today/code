import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace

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

Mode := [
    None,
    Change({ tank_cL : U64, current_ppm : U64, target_ppm : U64 }),
    SourceMix({ tank_cL : U64, current_ppm : U64, target_ppm : U64, source_ppm : U64 }),
    Series({ tank_cL : U64, current_ppm : U64, pct : U64, steps : U64 }),
    Stock({ tank_cL : U64, fish_cm : U64 }),
].{}

Model : {
    mode : Mode,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Aquarium Water-Change Calculator"
app_id = "aquarium-stocking"
disclaimer = "Calculation only, not veterinary advice."
help = "Calculation only, not veterinary advice. Try change 75 40 20 (tank L, current ppm, target ppm)."
extra_help = "Also: mix <L> <cur> <tgt> <tap>, series <L> <cur> <pct> <steps>, stock <L> <fish-cm>."
workspace_help = "Workspace: preset <n|name>, preset save|load|del <name>, presets, history [clear], pin [a|b|clear], compare, undo, redo, export csv|md|json|graph."

max_view_cols : U64
max_view_cols = 78

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

domain_presets : List({ idx : U64, name : Str, cmd : Str, note : Str })
domain_presets = [
    { idx: 1, name: "nano", cmd: "change 20 40 20", note: "Nano 20 L tank: 40 -> 20 ppm" },
    { idx: 2, name: "community", cmd: "change 75 40 20", note: "Community 75 L tank: 40 -> 20 ppm" },
    { idx: 3, name: "planted", cmd: "change 120 30 15", note: "Planted 120 L tank: 30 -> 15 ppm" },
    { idx: 4, name: "cichlid", cmd: "change 240 60 20", note: "Cichlid 240 L tank: 60 -> 20 ppm" },
]

wants : Model -> Str
wants = |_model| "{}"

init : U64 -> Model
init = |_seed| { mode: Mode.None, message: help, ok: Bool.True, workspace: empty_workspace }

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: sanitize_ascii(model.message), ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| sanitize_ascii(Panel.with_help(panel(model), "Try an example"))

stdio_view : Model -> Str
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    clean_lines = List.map(raw_lines, sanitize_ascii)
    Str.join_with(wrap_all_lines(clean_lines, max_view_cols), "\n")
}

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "${help} ${extra_help} ${workspace_help}" }
    Reset => init(0)
    Example => apply(model, ["change", "75", "40", "20"])
    Submit(words) => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = arg(words, 0)
    if verb == "change" {
        apply_change(model, words)
    } else if verb == "mix" {
        apply_mix(model, words)
    } else if verb == "series" {
        apply_series(model, words)
    } else if verb == "stock" {
        apply_stock(model, words)
    } else {
        { ..model, ok: Bool.False, message: help }
    }
}

apply_change : Model, List(Str) -> Model
apply_change = |model, words| {
    tank_cL = Portions.amount(arg(words, 1), 2)
    current = Portions.amount(arg(words, 2), 0)
    target = Portions.amount(arg(words, 3), 0)
    if List.len(words) != 4 {
        { ..model, ok: Bool.False, message: help }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or target == Portions.invalid or current == 0 or current > 1000000 or target > current {
        { ..model, ok: Bool.False, message: "Enter current nitrate above 0 ppm and a target from 0 to current ppm." }
    } else {
        base = {
            mode: Mode.Change({ tank_cL, current_ppm: current, target_ppm: target }),
            ok: Bool.True,
            message: "Dilution assumes replacement water has 0 ppm nitrate. ${disclaimer}",
            workspace: model.workspace,
        }
        commit_model(model, base)
    }
}

apply_mix : Model, List(Str) -> Model
apply_mix = |model, words| {
    tank_cL = Portions.amount(arg(words, 1), 2)
    current = Portions.amount(arg(words, 2), 0)
    target = Portions.amount(arg(words, 3), 0)
    source = Portions.amount(arg(words, 4), 0)
    if List.len(words) != 5 {
        { ..model, ok: Bool.False, message: "Use mix <tank-L> <current-ppm> <target-ppm> <source-ppm>." }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or target == Portions.invalid or source == Portions.invalid or current == 0 or current > 1000000 {
        { ..model, ok: Bool.False, message: "Enter whole-number ppm values up to 1000000." }
    } else if target > current or source >= current or source >= target {
        { ..model, ok: Bool.False, message: "Require source-ppm < target-ppm <= current-ppm so dilution can reach target." }
    } else {
        base = {
            mode: Mode.SourceMix({ tank_cL, current_ppm: current, target_ppm: target, source_ppm: source }),
            ok: Bool.True,
            message: "Accounts for source-water nitrate assuming complete mixing. ${disclaimer}",
            workspace: model.workspace,
        }
        commit_model(model, base)
    }
}

apply_series : Model, List(Str) -> Model
apply_series = |model, words| {
    tank_cL = Portions.amount(arg(words, 1), 2)
    current = Portions.amount(arg(words, 2), 0)
    pct = Portions.amount(arg(words, 3), 0)
    steps = Portions.amount(arg(words, 4), 0)
    if List.len(words) != 5 {
        { ..model, ok: Bool.False, message: "Use series <tank-L> <current-ppm> <pct> <steps>." }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if current == Portions.invalid or current == 0 or current > 1000000 {
        { ..model, ok: Bool.False, message: "Enter current nitrate from 1 to 1000000 ppm." }
    } else if pct == Portions.invalid or pct == 0 or pct > 95 {
        { ..model, ok: Bool.False, message: "Enter change percent from 1 to 95." }
    } else if steps == Portions.invalid or steps == 0 or steps > 20 {
        { ..model, ok: Bool.False, message: "Enter steps from 1 to 20." }
    } else {
        base = {
            mode: Mode.Series({ tank_cL, current_ppm: current, pct, steps }),
            ok: Bool.True,
            message: "Sequential partial changes assume 0 ppm replacement water. ${disclaimer}",
            workspace: model.workspace,
        }
        commit_model(model, base)
    }
}

apply_stock : Model, List(Str) -> Model
apply_stock = |model, words| {
    tank_cL = Portions.amount(arg(words, 1), 2)
    fish_cm = Portions.amount(arg(words, 2), 0)
    if List.len(words) != 3 {
        { ..model, ok: Bool.False, message: "Use stock <tank-L> <total-fish-cm>." }
    } else if tank_cL == Portions.invalid or tank_cL == 0 or tank_cL > 100000000 {
        { ..model, ok: Bool.False, message: "Enter tank volume from 0.01 to 1000000.00 L." }
    } else if fish_cm == Portions.invalid or fish_cm == 0 or fish_cm > 100000 {
        { ..model, ok: Bool.False, message: "Enter total adult fish length from 1 to 100000 cm." }
    } else {
        base = {
            mode: Mode.Stock({ tank_cL, fish_cm }),
            ok: Bool.True,
            message: "Rule-of-thumb only (approx 1 cm small fish per 1-2 L). ${disclaimer}",
            workspace: model.workspace,
        }
        commit_model(model, base)
    }
}

commit_model : Model, Model -> Model
commit_model = |prev, next| {
    input = legacy_snapshot(next)
    summary = calc_summary(next)
    next_ws = Workspace.finish_calculation(prev.workspace, calc_label(next), { input, summary })
    { ..next, workspace: next_ws }
}

fixed : U64, U64 -> Str
fixed = |value, divisor| {
    whole = value / divisor
    tail = divisor + value % divisor
    digits = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(tail.to_str()), 1))
    "${whole.to_str()}.${digits}"
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.mode {
            Mode.None => []
            Mode.Change(c) => {
                changed = c.current_ppm - c.target_ppm
                percent = (changed * 100 + c.current_ppm / 2) / c.current_ppm
                volume_cL = (c.tank_cL * changed + c.current_ppm / 2) / c.current_ppm
                ["Nitrate reduction: ${percent.to_str()}%", "Water change: ${fixed(volume_cL, 100)} L"]
            }
            Mode.SourceMix(m) => {
                denom = m.current_ppm - m.source_ppm
                changed = m.current_ppm - m.target_ppm
                percent = (changed * 100 + denom / 2) / denom
                volume_cL = (m.tank_cL * changed + denom / 2) / denom
                [
                    "Source water: ${m.source_ppm.to_str()} ppm nitrate",
                    "Effective change: ${percent.to_str()}%",
                    "Water change: ${fixed(volume_cL, 100)} L",
                ]
            }
            Mode.Series(s) => {
                step_vol_cL = (s.tank_cL * s.pct + 50) / 100
                final_tenths = iterate_dilution(s.current_ppm * 10, s.pct, s.steps)
                total_vol_cL = step_vol_cL * s.steps
                [
                    "Each change (${s.pct.to_str()}%): ${fixed(step_vol_cL, 100)} L",
                    "After ${s.steps.to_str()} changes: ${fixed(final_tenths, 10)} ppm nitrate",
                    "Total water used: ${fixed(total_vol_cL, 100)} L",
                ]
            }
            Mode.Stock(st) => {
                ## Liters per cm in tenths: (tank_cL / 100) / fish_cm * 10 = tank_cL / (10 * fish_cm)
                l_per_cm_tenths = (st.tank_cL + 5 * st.fish_cm) / (10 * st.fish_cm)
                band = if l_per_cm_tenths >= 20 {
                    "Guideline band: light bioload (>= 2.0 L/cm)."
                } else if l_per_cm_tenths >= 10 {
                    "Guideline band: moderate bioload (1.0-1.9 L/cm)."
                } else {
                    "Guideline band: heavy bioload (< 1.0 L/cm)."
                }
                [
                    "Tank: ${fixed(st.tank_cL, 100)} L | Fish length: ${st.fish_cm.to_str()} cm",
                    "Water per cm: ${fixed(l_per_cm_tenths, 10)} L/cm",
                    band,
                ]
            }
        }
    }
}

iterate_dilution : U64, U64, U64 -> U64
iterate_dilution = |ppm_tenths, pct, remaining| {
    if remaining == 0 {
        ppm_tenths
    } else {
        keep = 100 - pct
        next_tenths = (ppm_tenths * keep + 50) / 100
        iterate_dilution(next_tenths, pct, remaining - 1)
    }
}

calc_label : Model -> Str
calc_label = |m| match m.mode {
    Mode.None => ""
    Mode.Change(c) => "${fixed(c.tank_cL, 100)}L ${c.current_ppm.to_str()}->${c.target_ppm.to_str()}ppm"
    Mode.SourceMix(x) => "mix ${fixed(x.tank_cL, 100)}L src=${x.source_ppm.to_str()}"
    Mode.Series(s) => "${s.steps.to_str()}x${s.pct.to_str()}% ${fixed(s.tank_cL, 100)}L"
    Mode.Stock(st) => "stock ${fixed(st.tank_cL, 100)}L ${st.fish_cm.to_str()}cm"
}

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| match m.mode {
    Mode.None => ""
    Mode.Change(c) => "change ${fixed(c.tank_cL, 100)} ${c.current_ppm.to_str()} ${c.target_ppm.to_str()}"
    Mode.SourceMix(x) => "mix ${fixed(x.tank_cL, 100)} ${x.current_ppm.to_str()} ${x.target_ppm.to_str()} ${x.source_ppm.to_str()}"
    Mode.Series(s) => "series ${fixed(s.tank_cL, 100)} ${s.current_ppm.to_str()} ${s.pct.to_str()} ${s.steps.to_str()}"
    Mode.Stock(st) => "stock ${fixed(st.tank_cL, 100)} ${st.fish_cm.to_str()}"
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ mode: Mode.None, message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        next = apply(init(0), words)
        if next.ok {
            Ok({ ..next, workspace: model.workspace })
        } else {
            Err(BadState)
        }
    }
}

find_domain_preset : Str -> Try({ idx : U64, name : Str, cmd : Str, note : Str }, [NotFound])
find_domain_preset = |key| {
    trimmed = Str.trim(key)
    List.fold(domain_presets, Err(NotFound), |acc, p| match acc {
        Ok(found) => Ok(found)
        Err(_) => if p.name == trimmed or p.idx.to_str() == trimmed { Ok(p) } else { Err(NotFound) }
    })
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    input = legacy_snapshot(model)
    if input == "" {
        Err(NoActive)
    } else {
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input => Ok(latest)
            _ => Ok({ seq: 0, label: calc_label(model), input, summary: calc_summary(model) })
        }
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| {
    cmd = arg(words, 0)
    if cmd == "presets" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use presets with no arguments." })
        } else {
            builtin = List.map(domain_presets, |p| "${p.idx.to_str()}:${p.name} (${p.note})")
            saved = Workspace.list_presets(model.workspace)
            saved_part = if List.is_empty(saved) {
                "Saved: none."
            } else {
                rows = List.map(saved, |p| "${p.name} (${p.summary})")
                "Saved (${List.len(saved).to_str()}): ${Str.join_with(rows, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: "Built-in: ${Str.join_with(builtin, "; ")}. ${saved_part}" })
        }
    } else if cmd == "preset" {
        Handled(handle_preset(model, words))
    } else if cmd == "history" {
        Handled(handle_history(model, words))
    } else if cmd == "pin" {
        Handled(handle_pin(model, words))
    } else if cmd == "compare" and List.len(words) == 1 {
        Handled(compare_slots(model))
    } else if cmd == "undo" {
        Handled(handle_undo(model, words))
    } else if cmd == "redo" {
        Handled(handle_redo(model, words))
    } else if cmd == "export" {
        Handled(handle_export(model, words))
    } else {
        NotWorkspace
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "" {
        { ..model, ok: Bool.False, message: "Use preset <1-4|name>, preset save|load|del <name>, or presets." }
    } else if sub == "save" {
        input = legacy_snapshot(model)
        if input == "" {
            { ..model, ok: Bool.False, message: "Run a calculation before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, input, calc_summary(model)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." }
            }
        }
    } else if sub == "load" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." }
        } else {
            load_named_preset(model, name)
        }
    } else if sub == "del" {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${name}\" not found." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
            }
        }
    } else {
        key = Str.join_with(List.drop_first(words, 1), " ")
        load_named_preset(model, key)
    }
}

load_named_preset : Model, Str -> Model
load_named_preset = |model, key| {
    match find_domain_preset(key) {
        Ok(p) => {
            applied = apply(model, Str.split_on(p.cmd, " "))
            { ..applied, message: "Preset ${p.idx.to_str()} (${p.name}): ${p.note}. ${disclaimer}" }
        }
        Err(_) => match Workspace.load_preset(model.workspace, key) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${key}\" not found. Try preset 1..4 or presets." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(loaded) => { ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${key}\"." }
                Err(BadState) => { ..model, ok: Bool.False, message: "Preset \"${key}\" contains invalid input." }
            }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        msg = if List.is_empty(recent) {
            "History is empty."
        } else {
            rows = List.map(recent, |e| "#${e.seq.to_str()} ${e.label} -> ${e.summary}")
            "History (newest first): ${Str.join_with(rows, "; ")}"
        }
        { ..model, ok: Bool.True, message: msg }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, message: "History cleared." }
    } else {
        { ..model, ok: Bool.False, message: "Use history or history clear." }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) == 2 and slot == "clear" {
        { ..model, workspace: Workspace.clear_slots(model.workspace), ok: Bool.True, message: "Cleared comparison slots." }
    } else if List.len(words) > 2 or (List.len(words) == 2 and slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Use pin, pin a, pin b, or pin clear." }
    } else {
        match active_entry(model) {
            Err(NoActive) => { ..model, ok: Bool.False, message: "Run a calculation before pinning a slot." }
            Ok(entry) => {
                target = if List.len(words) == 1 {
                    match model.workspace.slot_a {
                        Empty => "a"
                        Pinned(_) => "b"
                    }
                } else {
                    slot
                }
                if target == "a" {
                    next_ws = Workspace.pin_slot_a(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.input} (${entry.summary})." }
                } else {
                    next_ws = Workspace.pin_slot_b(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.input} (${entry.summary})." }
                }
            }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use undo with no arguments." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${next_ws.active.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore previous state." }
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Use redo with no arguments." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
            Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                Ok(restored) => {
                    msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${next_ws.active.input}." }
                    { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                }
                Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore next state." }
            }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    fmt = arg(words, 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." }
    } else if fmt == "csv" {
        { ..model, ok: Bool.True, message: Workspace.to_csv(model.workspace) }
    } else if fmt == "md" {
        { ..model, ok: Bool.True, message: Workspace.to_markdown(model.workspace) }
    } else if fmt == "json" {
        { ..model, ok: Bool.True, message: Workspace.to_json(model.workspace) }
    } else if fmt == "graph" {
        { ..model, ok: Bool.True, message: Workspace.to_graph_records(model.workspace, app_id) }
    } else {
        { ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"
}

change_volume_cL : Str -> Try(U64, [NotChange])
change_volume_cL = |cmd| {
    words = Str.split_on(cmd, " ")
    if arg(words, 0) == "change" and List.len(words) == 4 {
        tank_cL = Portions.amount(arg(words, 1), 2)
        cur = Portions.amount(arg(words, 2), 0)
        tgt = Portions.amount(arg(words, 3), 0)
        if tank_cL != Portions.invalid and cur != Portions.invalid and tgt != Portions.invalid and cur > 0 and tgt <= cur {
            Ok((tank_cL * (cur - tgt) + cur / 2) / cur)
        } else {
            Err(NotChange)
        }
    } else {
        Err(NotChange)
    }
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        delta = match (ws.slot_a, ws.slot_b) {
            (Pinned(ea), Pinned(eb)) => match (change_volume_cL(ea.input), change_volume_cL(eb.input)) {
                (Ok(va), Ok(vb)) => {
                    diff = if vb >= va { "+${fixed(vb - va, 100)}" } else { "-${fixed(va - vb, 100)}" }
                    " | Delta volume (B - A): ${diff} L"
                }
                _ => ""
            }
            _ => ""
        }
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}${delta}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

is_empty_ws : Workspace.State -> Bool
is_empty_ws = |ws| {
    ws.active.input == "" and
    ws.active.summary == "" and
    List.is_empty(ws.presets) and
    List.is_empty(ws.history) and
    ws.next_seq == 1 and
    ws.slot_a == Empty and
    ws.slot_b == Empty and
    List.is_empty(ws.undo_stack) and
    List.is_empty(ws.redo_stack) and
    ws.history_cap == Workspace.default_history_cap and
    ws.undo_cap == Workspace.default_undo_cap
}

is_single_calc_ws : Workspace.State, Str -> Bool
is_single_calc_ws = |ws, cmd| {
    List.is_empty(ws.presets) and
    ws.slot_a == Empty and
    ws.slot_b == Empty and
    List.is_empty(ws.redo_stack) and
    List.len(ws.history) == 1 and
    List.len(ws.undo_stack) == 1 and
    ws.next_seq == 2 and
    ws.history_cap == Workspace.default_history_cap and
    ws.undo_cap == Workspace.default_undo_cap and
    ws.active.input == cmd
}

snapshot : Model -> Str
snapshot = |m| {
    legacy = legacy_snapshot(m)
    if legacy == "" and is_empty_ws(m.workspace) {
        ""
    } else if legacy != "" and is_single_calc_ws(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "change ") or Str.starts_with(text, "mix ") or Str.starts_with(text, "series ") or Str.starts_with(text, "stock ") {
        next = update(init(0), 1, text)
        if next.ok { next } else { init(0) }
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |state_cmd, ws| {
    header = [
        "ws1",
        "state\t${pct_encode(state_cmd)}",
        "caps\t${ws.history_cap.to_str()}\t${ws.undo_cap.to_str()}\t${ws.next_seq.to_str()}",
        "active\t${pct_encode(ws.active.input)}\t${pct_encode(ws.active.summary)}",
    ]
    preset_lines = List.map(ws.presets, |p|
        "preset\t${pct_encode(p.name)}\t${pct_encode(p.input)}\t${pct_encode(p.summary)}")
    history_lines = List.map(ws.history, |e|
        "history\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}")
    slot_a_lines = match ws.slot_a {
        Empty => []
        Pinned(e) => ["slot_a\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}"]
    }
    slot_b_lines = match ws.slot_b {
        Empty => []
        Pinned(e) => ["slot_b\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}"]
    }
    undo_lines = List.map(ws.undo_stack, |s|
        "undo\t${pct_encode(s.input)}\t${pct_encode(s.summary)}")
    redo_lines = List.map(ws.redo_stack, |s|
        "redo\t${pct_encode(s.input)}\t${pct_encode(s.summary)}")
    all = List.concat(
        List.concat(header, preset_lines),
        List.concat(
            List.concat(history_lines, List.concat(slot_a_lines, slot_b_lines)),
            List.concat(undo_lines, redo_lines),
        ),
    )
    Str.join_with(all, "\n")
}

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| {
    if Str.count_utf8_bytes(text) > 65536 {
        Err(BadSnapshot)
    } else {
        rows = List.drop_first(Str.split_on(text, "\n"), 1)
        init_acc = {
            ok: Bool.True,
            state_cmd: "",
            ws: empty_workspace,
            saw_state: Bool.False,
            saw_caps: Bool.False,
            saw_active: Bool.False,
        }
        parsed = List.fold(rows, init_acc, |acc, line| {
            if !acc.ok {
                acc
            } else {
                cols = Str.split_on(line, "\t")
                tag = arg(cols, 0)
                if tag == "state" and List.len(cols) == 2 {
                    match pct_decode(arg(cols, 1)) {
                        Ok(cmd) => { ..acc, state_cmd: cmd, saw_state: Bool.True }
                        Err(_) => { ..acc, ok: Bool.False }
                    }
                } else if tag == "caps" and List.len(cols) == 4 {
                    match (parse_u64(arg(cols, 1)), parse_u64(arg(cols, 2)), parse_u64(arg(cols, 3))) {
                        (Ok(hcap), Ok(ucap), Ok(nseq)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, history_cap: hcap, undo_cap: ucap, next_seq: nseq }, saw_caps: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "active" and List.len(cols) == 3 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, active: { input: inp, summary: sum } }, saw_active: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "preset" and List.len(cols) == 4 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2)), pct_decode(arg(cols, 3))) {
                        (Ok(name), Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, presets: List.append(ws.presets, { name, input: inp, summary: sum }) } }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "history" or tag == "slot_a" or tag == "slot_b") and List.len(cols) == 5 {
                    match (parse_u64(arg(cols, 1)), pct_decode(arg(cols, 2)), pct_decode(arg(cols, 3)), pct_decode(arg(cols, 4))) {
                        (Ok(seq), Ok(lbl), Ok(inp), Ok(sum)) => {
                            entry = { seq, label: lbl, input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "history" {
                                { ..ws, history: List.append(ws.history, entry) }
                            } else if tag == "slot_a" {
                                { ..ws, slot_a: Pinned(entry) }
                            } else {
                                { ..ws, slot_b: Pinned(entry) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "undo" or tag == "redo") and List.len(cols) == 3 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            snap = { input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "undo" {
                                { ..ws, undo_stack: List.append(ws.undo_stack, snap) }
                            } else {
                                { ..ws, redo_stack: List.append(ws.redo_stack, snap) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else {
                    { ..acc, ok: Bool.False }
                }
            }
        })
        if !parsed.ok or !parsed.saw_state or !parsed.saw_caps or !parsed.saw_active {
            Err(BadSnapshot)
        } else {
            match apply_domain_only(init(0), parsed.state_cmd) {
                Ok(domain) => Ok({ ..domain, workspace: parsed.ws })
                Err(_) => Err(BadSnapshot)
            }
        }
    }
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 27 or b == 13 {
            out
        } else if b == 9 {
            List.append(out, 32)
        } else if b < 32 and b != 10 {
            out
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

wrap_all_lines : List(Str), U64 -> List(Str)
wrap_all_lines = |src, width| List.fold(src, [], |acc, line| List.concat(acc, wrap_one_line(line, width)))

wrap_one_line : Str, U64 -> List(Str)
wrap_one_line = |line, width| {
    if Str.count_utf8_bytes(line) <= width {
        [line]
    } else {
        chunks = wrap_bytes_step(Str.to_utf8(line), width, [])
        List.map(chunks, Str.from_utf8_lossy)
    }
}

wrap_bytes_step : List(U8), U64, List(List(U8)) -> List(List(U8))
wrap_bytes_step = |bytes, width, acc| {
    len = List.len(bytes)
    if len <= width {
        List.append(acc, bytes)
    } else {
        cut = find_break(bytes, width, width)
        head = List.sublist(bytes, { start: 0, len: cut })
        skip = if cut < len and (List.get(bytes, cut) ?? 0) == 32 { cut + 1 } else { cut }
        tail = List.sublist(bytes, { start: skip, len: len - skip })
        wrap_bytes_step(tail, width, List.append(acc, head))
    }
}

find_break : List(U8), U64, U64 -> U64
find_break = |bytes, pos, fallback| {
    if pos == 0 {
        fallback
    } else if (List.get(bytes, pos - 1) ?? 0) == 32 {
        pos - 1
    } else {
        find_break(bytes, pos - 1, fallback)
    }
}

has_no_esc_and_fits_78 : Str -> Bool
has_no_esc_and_fits_78 = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    fits = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= max_view_cols)
    no_esc and fits
}

parse_u64 : Str -> Try(U64, [BadUint])
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 18 {
        Err(BadUint)
    } else {
        res = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ..acc, ok: Bool.False }
            } else {
                { value: acc.value * 10 + (b - 48).to_u64(), ok: Bool.True }
            }
        })
        if res.ok { Ok(res.value) } else { Err(BadUint) }
    }
}

pct_encode : Str -> Str
pct_encode = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 37 or b == 9 or b == 10 or b == 13 or b < 32 {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

hex_val : U8 -> Try(U8, [BadHex])
hex_val = |b| {
    if b >= 48 and b <= 57 {
        Ok(b - 48)
    } else if b >= 65 and b <= 70 {
        Ok(b - 55)
    } else if b >= 97 and b <= 102 {
        Ok(b - 87)
    } else {
        Err(BadHex)
    }
}

pct_decode : Str -> Try(Str, [BadEncoding])
pct_decode = |text| {
    bytes = Str.to_utf8(text)
    decode_pct_loop(bytes, 0, List.len(bytes), [])
}

decode_pct_loop : List(U8), U64, U64, List(U8) -> Try(Str, [BadEncoding])
decode_pct_loop = |bytes, pos, len, out| {
    if pos >= len {
        match Str.from_utf8(out) {
            Ok(s) => Ok(s)
            Err(_) => Err(BadEncoding)
        }
    } else {
        b = List.get(bytes, pos) ?? 0
        if b == 37 {
            if pos + 2 >= len {
                Err(BadEncoding)
            } else {
                hi_b = List.get(bytes, pos + 1) ?? 0
                lo_b = List.get(bytes, pos + 2) ?? 0
                match (hex_val(hi_b), hex_val(lo_b)) {
                    (Ok(hi), Ok(lo)) => decode_pct_loop(bytes, pos + 3, len, List.append(out, hi * 16 + lo))
                    _ => Err(BadEncoding)
                }
            }
        } else {
            decode_pct_loop(bytes, pos + 1, len, List.append(out, b))
        }
    }
}

## 1. Golden hand calculation: (40-20)/40 = 50%; half of 75 L is 37.50 L.
expect lines(update(init(0), 1, "change 75 40 20")) == ["Nitrate reduction: 50%", "Water change: 37.50 L"]
## 2. Example action matches golden calculation.
expect lines(update(init(0), 1, "example")) == ["Nitrate reduction: 50%", "Water change: 37.50 L"]
## 3. Source-water dilution: (40-20)/(40-10) = 67%; 75 * 20/30 = 50.00 L.
expect lines(update(init(0), 1, "mix 75 40 20 10")) == ["Source water: 10 ppm nitrate", "Effective change: 67%", "Water change: 50.00 L"]
## 4. Reject source nitrate >= target nitrate.
expect !update(init(0), 1, "mix 75 40 20 20").ok
## 5. Sequential partial changes: two 50% changes drop 40 ppm to 10.0 ppm.
expect lines(update(init(0), 1, "series 80 40 50 2")) == ["Each change (50%): 40.00 L", "After 2 changes: 10.0 ppm nitrate", "Total water used: 80.00 L"]
## 6. Stocking guideline band: 100 L / 40 cm = 2.5 L/cm (light bioload).
expect lines(update(init(0), 1, "stock 100 40")) == ["Tank: 100.00 L | Fish length: 40 cm", "Water per cm: 2.5 L/cm", "Guideline band: light bioload (>= 2.0 L/cm)."]
## 7. Invalid change inputs fail cleanly and preserve previous state.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "change 0 40 20")
    m3 = update(m1, 1, "change 75 20 40")
    !m2.ok and !m3.ok and snapshot(m2) == snapshot(m1) and snapshot(m3) == snapshot(m1)
}
## 8. Built-in domain presets by number and name.
expect {
    p1 = update(init(0), 1, "preset 1")
    p4 = update(init(0), 1, "preset cichlid")
    pl = update(p4, 1, "presets")
    p1.ok and lines(p1) == ["Nitrate reduction: 50%", "Water change: 10.00 L"] and
        p4.ok and lines(p4) == ["Nitrate reduction: 67%", "Water change: 160.00 L"] and
        pl.ok and Str.contains(pl.message, "nano") and Str.contains(pl.message, "cichlid")
}
## 9. Unknown preset returns error.
expect !update(init(0), 1, "preset nonexistent").ok
## 10. User-saved preset lifecycle: save, load, delete.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "preset save reef")
    m3 = update(m2, 1, "change 20 50 10")
    m4 = update(m3, 1, "preset load reef")
    m5 = update(m4, 1, "preset del reef")
    m2.ok and m4.ok and lines(m4) == lines(m1) and m5.ok and List.is_empty(Workspace.list_presets(m5.workspace))
}
## 11. Undo and redo walk active state without losing history.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "change 120 30 15")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    ue = update(u0, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    re = update(r2, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and !ue.ok and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2) and !re.ok
}
## 12. Bounded history ring shows newest first and clears cleanly.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "change 120 30 15")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and Str.contains(h3.message, "empty")
}
## 13. Pinned side-by-side comparison with delta volume.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "change 100 40 10")
    m4 = update(m3, 1, "pin")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and Str.contains(cmp.message, "37.50 L") and
        Str.contains(cmp.message, "75.00 L") and Str.contains(cmp.message, "+37.50 L")
}
## 14. Pin clear and empty compare report cleanly.
expect {
    m1 = update(update(init(0), 1, "change 75 40 20"), 1, "pin a")
    cleared = update(m1, 1, "pin clear")
    cmp = update(cleared, 1, "compare")
    cleared.ok and !cmp.ok and Str.contains(cmp.message, "Nothing pinned")
}
## 15. Structured exports: json, csv, md, graph match id-utility-kit helpers.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "preset save main")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(js.message, "id.utility-workspace/v1")
}
## 16. Legacy single-calculation snapshot round-trip.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    snapshot(m1) == "change 75.00 40 20" and restore(snapshot(m1)) == m1
}
## 17. Canonical ws1 snapshot round-trip preserves presets, history, and slots.
expect {
    m1 = update(init(0), 1, "change 75 40 20")
    m2 = update(m1, 1, "preset save main")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "mix 75 40 20 10")
    m5 = update(m4, 1, "pin b")
    snap = snapshot(m5)
    restored = restore(snap)
    Str.starts_with(snap, "ws1\n") and lines(restored) == lines(m5) and restored.workspace == m5.workspace
}
## 18. Malformed snapshots fall back cleanly to init(0).
expect {
    restore("garbage data") == init(0) and
        restore("ws1\nstate\tchange 10 20 5") == init(0) and
        restore("ws1\ncorrupt\tline") == init(0) and
        restore("change 0 40 20") == init(0)
}
## 19. Escape-free ASCII view (no 0x1B, <= 78 cols) across all major views.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "preset 2")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset 4")
    m4 = update(m3, 1, "pin b")
    m_cmp = update(m4, 1, "compare")
    m_hist = update(m4, 1, "history")
    m_pre = update(m4, 1, "presets")
    m_md = update(m4, 1, "export md")
    has_no_esc_and_fits_78(stdio_view(m0)) and
        has_no_esc_and_fits_78(stdio_view(m1)) and
        has_no_esc_and_fits_78(stdio_view(m_cmp)) and
        has_no_esc_and_fits_78(stdio_view(m_hist)) and
        has_no_esc_and_fits_78(stdio_view(m_pre)) and
        has_no_esc_and_fits_78(stdio_view(m_md)) and
        !List.any(Str.to_utf8(view(m_cmp)), |b| b == 27)
}
