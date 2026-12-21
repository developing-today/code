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

ViewMode : [
    Calc,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

Model : {
    words : List(Str),
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Laundry & Fabric Care Symbol Decoder"
app_id = "laundry-symbols"
help = "Enter decode wash40 nobleach tumblelow to decode a label. Symbols: wash30, wash40, wash60, handwash, nowash, bleach, nobleach, tumblelow, tumble, notumble, ironlow, iron, ironhigh, noiron, dryclean, nodryclean."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 400 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use decode with one or more care symbol names. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

init : U64 -> Model
init = |_seed| {
    words: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["decode", "wash40", "nobleach", "tumblelow"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_calc(model, words)
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    symbols = List.drop_first(words, 1)
    if arg(words, 0) != "decode" {
        { ..model, mode: Calc, ok: Bool.False, message: "Try decode wash40 nobleach tumblelow." }
    } else if List.is_empty(symbols) {
        { ..model, mode: Calc, ok: Bool.False, message: "Enter decode followed by at least one care symbol name." }
    } else if List.all(symbols, |symbol| Str.is_empty(decode(symbol)) == Bool.False) {
        input = Str.join_with(words, " ")
        summary = summary_for_words(words)
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "decode", input, summary)
        {
            words,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            message: "Care label decoded. The decoded label is the saved entry.",
        }
    } else {
        { ..model, mode: Calc, ok: Bool.False, message: "Unknown care symbol. Try wash40, nobleach, tumblelow, iron or dryclean." }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, words: [], workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        words = Str.split_on(ws.active.input, " ")
        { ..model, words, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    }
}

summary_for_words : List(Str) -> Str
summary_for_words = |words| Str.join_with(List.map(List.drop_first(words, 1), decode), " | ")

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| match arg(words, 0) {
    "preset" => Ok(handle_preset(model, words))
    "presets" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Presets, ok: Bool.True, message: presets_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: presets" })
        }
    "history" => Ok(handle_history(model, words))
    "pin" => Ok(handle_pin(model, words))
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
    "export" => Ok(handle_export(model, words))
    _ => Err(NotWorkspace)
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    name = Str.join_with(List.drop_first(words, 2), " ")
    match arg(words, 1) {
        "save" =>
            if Str.is_empty(model.workspace.active.input) {
                { ..model, ok: Bool.False, message: "Decode a care label before saving a preset." }
            } else {
                match Workspace.save_preset(model.workspace, name, model.workspace.active.input, model.workspace.active.summary) {
                    Err(_) => { ..model, ok: Bool.False, message: "Usage: preset save <name>" }
                    Ok(ws) => { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Saved preset '${Str.trim(name)}'." }
                }
            }
        "load" =>
            if Str.is_empty(Str.trim(name)) {
                { ..model, ok: Bool.False, message: "Usage: preset load <name>" }
            } else {
                match Workspace.load_preset(model.workspace, name) {
                    Err(_) => { ..model, ok: Bool.False, message: "Preset '${Str.trim(name)}' not found." }
                    Ok(ws) => load_active_fields(model, ws, "Loaded preset '${Str.trim(name)}'.")
                }
            }
        "del" =>
            if Str.is_empty(Str.trim(name)) {
                { ..model, ok: Bool.False, message: "Usage: preset del <name>" }
            } else {
                match Workspace.delete_preset(model.workspace, name) {
                    Err(_) => { ..model, ok: Bool.False, message: "Preset '${Str.trim(name)}' not found." }
                    Ok(ws) => { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Deleted preset '${Str.trim(name)}'." }
                }
            }
        _ => { ..model, ok: Bool.False, message: "Usage: preset save <name> | preset load <name> | preset del <name>" }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        { ..model, mode: History, ok: Bool.True, message: history_message(model.workspace) }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), mode: History, ok: Bool.True, message: "History cleared. Saved presets and pinned slots are kept." }
    } else {
        { ..model, ok: Bool.False, message: "Usage: history | history clear" }
    }
}

active_entry_for_pin : Workspace.State -> Try(Workspace.Entry, [NoActive])
active_entry_for_pin = |ws| {
    if Str.is_empty(ws.active.input) {
        Err(NoActive)
    } else {
        match List.get(Workspace.recent_entries(ws), 0) {
            Ok(latest) =>
                if latest.input == ws.active.input {
                    Ok(latest)
                } else {
                    Ok({ seq: ws.next_seq, label: "active", input: ws.active.input, summary: ws.active.summary })
                }
            Err(_) => Ok({ seq: ws.next_seq, label: "active", input: ws.active.input, summary: ws.active.summary })
        }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a | pin b" }
    } else {
        match active_entry_for_pin(model.workspace) {
            Err(_) => { ..model, ok: Bool.False, message: "Decode a care label before pinning slot ${slot}." }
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
handle_export = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
    } else {
        match arg(words, 1) {
            "csv" => { ..model, mode: Export(Csv), ok: Bool.True, message: "CSV export ready." }
            "md" => { ..model, mode: Export(Md), ok: Bool.True, message: "Markdown export ready." }
            "json" => { ..model, mode: Export(Json), ok: Bool.True, message: "JSON export ready (id.utility-workspace/v1)." }
            "graph" => { ..model, mode: Export(Graph), ok: Bool.True, message: "ID-graph triple export ready." }
            _ => { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
        }
    }
}

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
}

history_message : Workspace.State -> Str
history_message = |ws| {
    count = List.len(Workspace.recent_entries(ws))
    if count == 0 { "No history entries yet." } else { "Showing ${count.to_str()} recent history entry(s), newest first." }
}

compare_message : Workspace.State -> Str
compare_message = |ws| {
    if Workspace.has_comparison(ws) {
        "Comparing pinned slots A and B."
    } else {
        "Pin both slots with pin a and pin b to compare."
    }
}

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
        (Pinned(a), Pinned(b)) => {
            count_a = List.len(List.drop_first(Str.split_on(a.input, " "), 1))
            count_b = List.len(List.drop_first(Str.split_on(b.input, " "), 1))
            [slot_a_line, slot_b_line, "Symbols: A=${count_a.to_str()}, B=${count_b.to_str()}"]
        }
        _ => [slot_a_line, slot_b_line]
    }
}

## The ISO care-symbol table, keyed by the short names used on the
## command line. An empty string means the name is not a known symbol,
## which the caller turns into a typed error.
decode : Str -> Str
decode = |symbol| match symbol {
    "wash30" => "Machine wash cold, at most 30 degrees C."
    "wash40" => "Machine wash warm, at most 40 degrees C."
    "wash60" => "Machine wash hot, at most 60 degrees C."
    "handwash" => "Hand wash only, at most 40 degrees C."
    "nowash" => "Do not wash."
    "bleach" => "Bleaching allowed."
    "nobleach" => "Do not bleach."
    "tumblelow" => "Tumble dry on low heat."
    "tumble" => "Tumble dry on normal heat."
    "notumble" => "Do not tumble dry."
    "ironlow" => "Iron on low heat, at most 110 degrees C."
    "iron" => "Iron on medium heat, at most 150 degrees C."
    "ironhigh" => "Iron on high heat, at most 200 degrees C."
    "noiron" => "Do not iron."
    "dryclean" => "Dry clean, any solvent."
    "nodryclean" => "Do not dry clean."
    _ => ""
}

lines : Model -> List(Str)
lines = |model| match model.mode {
    Calc => List.map(List.drop_first(model.words, 1), decode)
    Presets => {
        presets = Workspace.list_presets(model.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(model.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(model.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(model.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(model.workspace), "\n")
    Export(Json) => [Workspace.to_json(model.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(model.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.words, " ")

restore : Str -> Model
restore = |text| if Str.starts_with(text, "decode ") { update(init(0), 1, text) } else { init(0) }

## Oracle: the filed fixture label (wash 40, do not bleach, tumble low)
## decodes to exactly its three plain-language instructions, in order.
expect lines(example(init(0))) == ["Machine wash warm, at most 40 degrees C.", "Do not bleach.", "Tumble dry on low heat."]
expect lines(update(init(0), 1, "decode wash30 ironhigh dryclean")) == ["Machine wash cold, at most 30 degrees C.", "Iron on high heat, at most 200 degrees C.", "Dry clean, any solvent."]
expect lines(update(init(0), 1, "decode nowash")) == ["Do not wash."]
expect decode("handwash") == "Hand wash only, at most 40 degrees C."
expect decode("nodryclean") == "Do not dry clean."
expect !update(init(0), 1, "decode steamfresh").ok
expect !update(init(0), 1, "decode").ok
expect !update(init(0), 1, "wash40").ok
expect !update(init(0), 1, "decode wash40 bogus").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(update(init(0), 1, "decode wash40 nobleach tumblelow")), "Do not bleach.")
expect Str.contains(view(example(init(0))), "Laundry & Fabric Care Symbol Decoder")

# Portions is imported for parity with the sibling utility apps; the
# decoder itself is a pure table lookup with no arithmetic.
expect Portions.amount("40", 0) == 40

## Workspace oracle: presets save/list/load/delete round-trip and error cases.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save shirts")
    m2 = update(m1, 1, "decode nowash nodryclean")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load shirts")
    m5 = update(m4, 1, "preset del shirts")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "shirts: decode wash40 nobleach tumblelow")) and
        lines(m4) == ["Machine wash warm, at most 40 degrees C.", "Do not bleach.", "Tumble dry on low heat."] and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load shirts").ok
}

## Workspace oracle: history records newest-first and clear keeps presets and pins.
expect {
    m1 = update(init(0), 1, "decode wash30")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save delicates")
    m4 = update(m3, 1, "decode wash60")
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

## Workspace oracle: A/B pin and compare view shows both slots and symbol counts.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "decode nowash")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Slot A")) and
        List.any(cmp_lines, |l| Str.contains(l, "Slot B")) and
        List.any(cmp_lines, |l| Str.contains(l, "Symbols: A=3, B=1"))
}

## Workspace oracle: undo/redo restores domain state cleanly without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "decode nowash")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        lines(m3) == lines(m1) and
        lines(m4) == ["Do not wash."] and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "daily") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:laundry-symbols:preset:daily")
}

## Workspace oracle: legacy plain-command snapshot restores identically.
expect {
    legacy = restore("decode wash30 iron")
    legacy.ok and
        lines(legacy) == ["Machine wash cold, at most 30 degrees C.", "Iron on medium heat, at most 150 degrees C."] and
        snapshot(legacy) == "decode wash30 iron" and
        restore("unknown legacy") == init(0)
}
