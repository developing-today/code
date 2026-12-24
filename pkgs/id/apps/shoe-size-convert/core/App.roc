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

ViewMode : [Calc, Lines(List(Str))]

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Shoe & Clothing Size Converter"
app_id = "shoe-size-convert"
history_cap = 32
max_ascii_cols = 78
help = "Enter shoe men 9 or shoe women 8 for shoe sizes, or clothing M for a letter size."
ws_help = "Workspace: preset save|load|del <name>, preset defaults, presets, history [clear], pin a|b [seq], pin clear, compare, undo, redo, export csv|md|json|graph, chart shoe men|women | chart clothing."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| to_ascii_view(Panel.text(panel(model)), max_ascii_cols)

records : Model -> Str
records = |model| Panel.records(panel(model))

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, words: [] }

example : Model -> Model
example = |model| apply(model, ["shoe", "men", "9"])

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use shoe for shoe sizes or clothing for letter sizes. ${help} ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match handle_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    if Commands.arg(words, 0) == "shoe" {
        apply_shoe(model, words)
    } else if Commands.arg(words, 0) == "clothing" {
        apply_clothing(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try shoe men 9, shoe women 8 or clothing M." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = snapshot_body(next)
        summary = summary_line(next)
        next_ws = Workspace.finish_calculation(model.workspace, cmd, { input: cmd, summary })
        { ..next, workspace: next_ws, workspace_view: Calc }
    }
}

## Shoe sizes are tenths of a US size (Portions, one decimal place) in
## half-size steps. The conversion offsets are the standard published
## table anchors, exact in tenths: men's UK = US - 0.5, EU = US + 33.5,
## JP = US + 18.0 cm; women's UK = US - 2.0, EU = US + 31.0,
## JP = US + 16.5 cm.
apply_shoe : Model, List(Str) -> Model
apply_shoe = |model, words| {
    us = Portions.amount(Commands.arg(words, 2), 1)
    kind = Commands.arg(words, 1)
    if List.len(words) != 3 or (kind != "men" and kind != "women") {
        { ..model, ok: Bool.False, message: "Enter shoe, then men or women, then the US size, like shoe men 9." }
    } else if us == Portions.invalid or us % 5 != 0 {
        { ..model, ok: Bool.False, message: "Enter the US size in half-size steps, like 9 or 9.5." }
    } else if kind == "men" and (us < 50 or us > 160) {
        { ..model, ok: Bool.False, message: "Enter a men's US size from 5 to 16." }
    } else if kind == "women" and (us < 40 or us > 130) {
        { ..model, ok: Bool.False, message: "Enter a women's US size from 4 to 13." }
    } else {
        { ..model, words, ok: Bool.True, message: "Shoe sizes converted." }
    }
}

apply_clothing : Model, List(Str) -> Model
apply_clothing = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter clothing, then a letter size, like clothing M." }
    } else if Str.is_empty(clothing_eu(Commands.arg(words, 1))) {
        { ..model, ok: Bool.False, message: "Use a clothing letter size: S, M, L, XL or XXL." }
    } else {
        { ..model, words, ok: Bool.True, message: "Clothing sizes converted." }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| match words {
    ["preset", "save", ..] => Handled(save_preset(model, join_from(words, 2)))
    ["preset", "load", ..] => Handled(load_preset(model, join_from(words, 2)))
    ["preset", "del", ..] => Handled(delete_preset(model, join_from(words, 2)))
    ["preset", "defaults"] => Handled(load_default_presets(model))
    ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "Use: preset save|load|del <name> | preset defaults" })
    ["presets"] => Handled(show_presets(model))
    ["history"] => Handled(show_history(model))
    ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
    ["history", ..] => Handled({ ..model, ok: Bool.False, message: "Use: history | history clear" })
    ["pin", "a"] => Handled(pin_current(model, SlotA))
    ["pin", "b"] => Handled(pin_current(model, SlotB))
    ["pin", "a", seq_str] => Handled(pin_by_seq(model, SlotA, seq_str))
    ["pin", "b", seq_str] => Handled(pin_by_seq(model, SlotB, seq_str))
    ["pin", "clear"] => Handled({ ..model, workspace: Workspace.clear_slots(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared comparison slots." })
    ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "Use: pin a|b [seq] | pin clear" })
    ["compare"] => Handled(show_compare(model))
    ["undo"] => Handled(do_undo(model))
    ["redo"] => Handled(do_redo(model))
    ["export", "csv"] => Handled(export_workspace(model, Csv))
    ["export", "md"] => Handled(export_workspace(model, Md))
    ["export", "json"] => Handled(export_workspace(model, Json))
    ["export", "graph"] => Handled(export_workspace(model, Graph))
    ["export", ..] => Handled({ ..model, ok: Bool.False, message: "Use: export csv | export md | export json | export graph" })
    ["chart", "shoe", "men"] => Handled(show_shoe_chart(model, "men"))
    ["chart", "shoe", "women"] => Handled(show_shoe_chart(model, "women"))
    ["chart", "clothing"] => Handled(show_clothing_chart(model))
    ["chart", ..] => Handled({ ..model, ok: Bool.False, message: "Use: chart shoe men | chart shoe women | chart clothing" })
    _ => NotWorkspace
}

featured_presets : List({ name : Str, input : Str })
featured_presets = [
    { name: "men-9", input: "shoe men 9" },
    { name: "women-8", input: "shoe women 8" },
    { name: "men-10.5", input: "shoe men 10.5" },
    { name: "clothing-m", input: "clothing M" },
]

load_default_presets : Model -> Model
load_default_presets = |model| {
    next_ws = List.fold(featured_presets, model.workspace, |ws, item| {
        sample = parse_calc(init(0), Str.split_on(item.input, " "))
        summary = summary_line(sample)
        match Workspace.save_preset(ws, item.name, item.input, summary) {
            Ok(updated) => updated
            Err(_) => ws
        }
    })
    rows = List.map(Workspace.list_presets(next_ws), |p| "${p.name}: ${p.input} (${p.summary})")
    { ..model, workspace: next_ws, workspace_view: Lines(rows), ok: Bool.True, message: "Loaded ${List.len(featured_presets).to_str()} featured presets." }
}

summary_line : Model -> Str
summary_line = |model| {
    computed = calc_lines(model)
    if List.is_empty(computed) {
        ""
    } else {
        Str.join_with(computed, " | ")
    }
}

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    base = { ..reset_fields(model), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else {
        loaded = parse_calc(base, Str.split_on(input, " "))
        if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    }
}

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    cmd = snapshot_body(model)
    name = Str.trim(raw_name)
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Convert a valid size before saving a preset." }
    } else {
        summary = summary_line(model)
        match Workspace.save_preset(model.workspace, raw_name, cmd, summary) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: "Saved preset \"${name}\"." }
        }
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}. Enter presets to list saved presets." }
            Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset del <name>" }
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
        }
    }
}

show_presets : Model -> Model
show_presets = |model| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name> | preset defaults" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.input} (${p.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${List.len(saved).to_str()} preset(s). Use: preset load <name> | preset del <name>" }
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "History is empty." }
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} ${e.input} -> ${e.summary}")
        noun = if count == 1 { "entry" } else { "entries" }
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${count.to_str()} recent ${noun} (newest first). Use: pin a|b [seq] | history clear" }
    }
}

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
    }
}

pin_current : Model, [SlotA, SlotB] -> Model
pin_current = |model, slot| {
    cmd = snapshot_body(model)
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "Convert a valid size before pinning slot ${slot_label}." }
    } else {
        entry = current_entry(model, cmd)
        next_ws = match slot {
            SlotA => Workspace.pin_slot_a(model.workspace, entry)
            SlotB => Workspace.pin_slot_b(model.workspace, entry)
        }
        { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot ${slot_label}: ${entry.input}." }
    }
}

pin_by_seq : Model, [SlotA, SlotB], Str -> Model
pin_by_seq = |model, slot, seq_str| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match U64.from_str(seq_str) {
        Err(_) => { ..model, ok: Bool.False, message: "Enter a numeric history sequence, like pin a 1." }
        Ok(seq) => match Workspace.pin_recent(model.workspace, slot, seq) {
            Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned history #${seq.to_str()} to slot ${slot_label}." }
        }
    }
}

shoe_jp_tenths : Str -> U64
shoe_jp_tenths = |cmd| {
    parts = Str.split_on(cmd, " ")
    if Commands.arg(parts, 0) != "shoe" {
        0
    } else {
        us = Portions.amount(Commands.arg(parts, 2), 1)
        if us == Portions.invalid {
            0
        } else if Commands.arg(parts, 1) == "men" {
            us + 180
        } else if Commands.arg(parts, 1) == "women" {
            us + 165
        } else {
            0
        }
    }
}

signed_delta1 : U64, U64 -> Str
signed_delta1 = |a, b| {
    if b >= a {
        "+${decimal1(b - a)}"
    } else {
        "-${decimal1(a - b)}"
    }
}

show_compare : Model -> Model
show_compare = |model| match (model.workspace.slot_a, model.workspace.slot_b) {
    (Empty, Empty) => { ..model, workspace_view: Lines([]), ok: Bool.True, message: "Both comparison slots are empty. Use: pin a and pin b" }
    (Pinned(a), Empty) => {
        out = ["Slot A: ${a.input} -> ${a.summary}", "Slot B: (empty)"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot B with: pin b" }
    }
    (Empty, Pinned(b)) => {
        out = ["Slot A: (empty)", "Slot B: ${b.input} -> ${b.summary}"]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot A with: pin a" }
    }
    (Pinned(a), Pinned(b)) => {
        jp_a = shoe_jp_tenths(a.input)
        jp_b = shoe_jp_tenths(b.input)
        status = if a.input == b.input {
            "Status: Same size"
        } else if jp_a > 0 and jp_b > 0 {
            "JP foot length delta (B-A): ${signed_delta1(jp_a, jp_b)} cm"
        } else {
            "Status: Different size entries"
        }
        out = [
            "Slot A: ${a.input} -> ${a.summary}",
            "Slot B: ${b.input} -> ${b.summary}",
            status,
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Comparing slot A and slot B." }
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty state." } else { "Undid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Redid to empty state." } else { "Redid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

export_workspace : Model, [Csv, Md, Json, Graph] -> Model
export_workspace = |model, format| match format {
    Csv => {
        text = Workspace.to_csv(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as CSV." }
    }
    Md => {
        text = Workspace.to_markdown(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as Markdown." }
    }
    Json => {
        text = Workspace.to_json(model.workspace)
        { ..model, workspace_view: Lines([text]), ok: Bool.True, message: "Exported workspace as JSON." }
    }
    Graph => {
        text = Workspace.to_graph_records(model.workspace, app_id)
        if text == "" {
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet. Convert a size or save a preset first." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
        }
    }
}

show_shoe_chart : Model, Str -> Model
show_shoe_chart = |model, kind| {
    rows = if kind == "men" {
        [
            "US    UK    EU    JP(cm)",
            "7.0   6.5   40.5  25.0",
            "8.0   7.5   41.5  26.0",
            "9.0   8.5   42.5  27.0",
            "10.0  9.5   43.5  28.0",
            "10.5  10.0  44.0  28.5",
            "11.0  10.5  44.5  29.0",
            "12.0  11.5  45.5  30.0",
        ]
    } else {
        [
            "US    UK    EU    JP(cm)",
            "5.0   3.0   36.0  21.5",
            "6.0   4.0   37.0  22.5",
            "7.0   5.0   38.0  23.5",
            "8.0   6.0   39.0  24.5",
            "9.0   7.0   40.0  25.5",
            "10.0  8.0   41.0  26.5",
        ]
    }
    label = if kind == "men" { "Men's" } else { "Women's" }
    { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${label} shoe size reference chart." }
}

show_clothing_chart : Model -> Model
show_clothing_chart = |model| {
    rows = [
        "Size  US   UK   EU  JP",
        "S     S    S    46  M",
        "M     M    M    48  L",
        "L     L    L    50  XL",
        "XL    XL   XL   52  XXL",
        "XXL   XXL  XXL  54  3XL",
    ]
    { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "Clothing letter size reference chart." }
}

## Men's suit / general letter table: EU numeric sizes by letter.
clothing_eu : Str -> Str
clothing_eu = |letter| match letter {
    "S" => "46"
    "M" => "48"
    "L" => "50"
    "XL" => "52"
    "XXL" => "54"
    _ => ""
}

clothing_jp : Str -> Str
clothing_jp = |letter| match letter {
    "S" => "M"
    "M" => "L"
    "L" => "XL"
    "XL" => "XXL"
    "XXL" => "3XL"
    _ => ""
}

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "shoe" {
        shoe_lines(model.words)
    } else {
        clothing_lines(model.words)
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        calc_lines(model)
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => calc_lines(model)
        }
    }
}

shoe_lines : List(Str) -> List(Str)
shoe_lines = |words| {
    us = Portions.amount(Commands.arg(words, 2), 1)
    if Commands.arg(words, 1) == "men" {
        [
            "US men's ${decimal1(us)}",
            "UK ${decimal1(us - 5)}",
            "EU ${decimal1(us + 335)}",
            "JP ${decimal1(us + 180)} cm",
        ]
    } else {
        [
            "US women's ${decimal1(us)}",
            "UK ${decimal1(us - 20)}",
            "EU ${decimal1(us + 310)}",
            "JP ${decimal1(us + 165)} cm",
        ]
    }
}

clothing_lines : List(Str) -> List(Str)
clothing_lines = |words| {
    letter = Commands.arg(words, 1)
    [
        "US ${letter}",
        "UK ${letter}",
        "EU ${clothing_eu(letter)}",
        "JP ${clothing_jp(letter)}",
    ]
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

## Strip ANSI escape sequences, convert non-ASCII bytes to '?', and wrap
## every line to at most max_cols printable ASCII characters.
to_ascii_view : Str, U64 -> Str
to_ascii_view = |text, max_cols| {
    wrapped = List.fold(Str.split_on(text, "\n"), [], |acc, line| {
        List.concat(acc, wrap_ascii_line(line, max_cols))
    })
    Str.join_with(wrapped, "\n")
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |line, max_cols| {
    sanitized = strip_esc_and_ascii(line)
    len = List.len(sanitized)
    if len == 0 {
        [""]
    } else {
        chunk_bytes(sanitized, 0, len, max_cols, [])
    }
}

strip_esc_and_ascii : Str -> List(U8)
strip_esc_and_ascii = |text| {
    res = List.fold(Str.to_utf8(text), { out: [], mode: Normal }, |acc, b| match acc.mode {
        Normal =>
            if b == 27 {
                { out: acc.out, mode: Esc }
            } else if b == 9 {
                { out: List.append(acc.out, 32), mode: Normal }
            } else if b == 13 {
                acc
            } else if b >= 32 and b <= 126 {
                { out: List.append(acc.out, b), mode: Normal }
            } else if b >= 192 {
                { out: List.append(acc.out, 63), mode: Normal }
            } else if b >= 128 {
                acc
            } else {
                { out: List.append(acc.out, 63), mode: Normal }
            }
        Esc =>
            if b == 91 {
                { out: acc.out, mode: Csi }
            } else {
                { out: acc.out, mode: Normal }
            }
        Csi =>
            if b >= 64 and b <= 126 {
                { out: acc.out, mode: Normal }
            } else {
                acc
            }
    })
    res.out
}

chunk_bytes : List(U8), U64, U64, U64, List(Str) -> List(Str)
chunk_bytes = |bytes, start, len, width, acc| {
    if start >= len {
        acc
    } else {
        rem = len - start
        take = if rem > width { width } else { rem }
        piece = Str.from_utf8_lossy(List.sublist(bytes, { start, len: take }))
        chunk_bytes(bytes, start + take, len, width, List.append(acc, piece))
    }
}

is_escape_free_ascii_78 : Str -> Bool
is_escape_free_ascii_78 = |text| {
    List.all(Str.split_on(text, "\n"), |line| {
        bytes = Str.to_utf8(line)
        List.len(bytes) <= max_ascii_cols and List.all(bytes, |b| b >= 32 and b <= 126)
    })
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

snapshot_body : Model -> Str
snapshot_body = |model| Str.join_with(model.words, " ")

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "shoe ") or Str.starts_with(text, "clothing ") {
        restored = update(init(0), 1, text)
        if restored.ok { restored } else { init(0) }
    } else {
        init(0)
    }
}

## Oracles: the filed fixtures — US men's 9 is UK 8.5 and EU 42.5, and
## US women's 8 is EU 39 — plus the JP centimetre anchors (men's 9 is
## 27.0 cm, women's 8 is 24.5 cm) from the standard conversion tables.
expect lines(example(init(0))) == ["US men's 9.0", "UK 8.5", "EU 42.5", "JP 27.0 cm"]
expect lines(update(init(0), 1, "shoe women 8")) == ["US women's 8.0", "UK 6.0", "EU 39.0", "JP 24.5 cm"]
expect lines(update(init(0), 1, "shoe men 10.5")) == ["US men's 10.5", "UK 10.0", "EU 44.0", "JP 28.5 cm"]
expect lines(update(init(0), 1, "clothing M")) == ["US M", "UK M", "EU 48", "JP L"]
expect lines(update(init(0), 1, "clothing XXL")) == ["US XXL", "UK XXL", "EU 54", "JP 3XL"]
expect !update(init(0), 1, "shoe men 9.3").ok
expect !update(init(0), 1, "shoe men 20").ok
expect !update(init(0), 1, "shoe kids 9").ok
expect !update(init(0), 1, "clothing XS").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "clothing M"))) == update(init(0), 1, "clothing M")
expect Str.contains(records(update(init(0), 1, "shoe women 8")), "EU 39.0")
expect Str.contains(view(example(init(0))), "Shoe & Clothing Size Converter")

## Malformed snapshot fallback oracle: bad/legacy/empty text returns init(0).
expect restore_body("{{corrupt") == init(0)
expect restore_body("shoe men 999") == init(0)
expect restore_body("clothing XXXXL") == init(0)
expect restore_body("") == init(0)

## Invalid input preserves previous valid result lines.
expect lines(update(example(init(0)), 1, "shoe men 99")) == ["US men's 9.0", "UK 8.5", "EU 42.5", "JP 27.0 cm"]

## Workspace: presets save, list, load, delete, defaults, and error paths.
expect {
    m1 = update(init(0), 1, "shoe men 9")
    m2 = update(m1, 1, "preset save daily")
    m3 = update(m2, 1, "shoe women 8")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load daily")
    deleted = update(loaded, 1, "preset del daily")
    missing = update(deleted, 1, "preset load daily")
    defaults = update(deleted, 1, "preset defaults")
    m2.ok
    and Str.starts_with(Commands.arg(lines(listed), 0), "daily: shoe men 9")
    and loaded.ok
    and lines(loaded) == ["US men's 9.0", "UK 8.5", "EU 42.5", "JP 27.0 cm"]
    and deleted.ok
    and !missing.ok
    and defaults.ok
    and List.len(lines(defaults)) == 4
}

## Workspace: history ring buffer newest-first order and clear.
expect {
    m1 = update(init(0), 1, "shoe men 9")
    m2 = update(m1, 1, "clothing L")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    empty = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 clothing L")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 shoe men 9")
    and cleared.ok
    and lines(empty) == []
}

## Workspace: pin A/B current and by sequence, compare with JP cm delta, clear.
expect {
    m1 = update(init(0), 1, "shoe men 9")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "shoe men 10.5")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    by_seq = update(m4, 1, "pin b 1")
    cmp_same = update(by_seq, 1, "compare")
    bad_seq = update(m4, 1, "pin a 999")
    cleared = update(m4, 1, "pin clear")
    Workspace.has_comparison(m4.workspace)
    and Str.contains(Commands.arg(lines(cmp), 2), "+1.5 cm")
    and Str.contains(Commands.arg(lines(cmp_same), 2), "Same size")
    and !bad_seq.ok
    and !Workspace.has_comparison(cleared.workspace)
}

## Workspace: undo and redo including empty state boundary and redo clearing.
expect {
    m1 = update(init(0), 1, "shoe men 9")
    m2 = update(m1, 1, "clothing M")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    branch = update(u1, 1, "shoe women 7")
    after_branch = update(branch, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
    and !after_branch.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(init(0), 1, "shoe men 9")
    m2 = update(m1, 1, "preset save runner")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:shoe-size-convert:preset:runner")
}

## Reference chart commands render compact tables.
expect {
    men = update(init(0), 1, "chart shoe men")
    women = update(init(0), 1, "chart shoe women")
    cloth = update(init(0), 1, "chart clothing")
    men.ok and women.ok and cloth.ok
    and Str.contains(Str.join_with(lines(men), "\n"), "42.5")
    and Str.contains(Str.join_with(lines(women), "\n"), "39.0")
    and Str.contains(Str.join_with(lines(cloth), "\n"), "XXL")
}

## Escape-free ASCII stdio_view stays <= 78 columns even for JSON export and ANSI/UTF-8 names.
expect {
    m1 = update(init(0), 1, "shoe men 9")
    m2 = update(m1, 1, "preset save café-\u(001b)[31mred\u(001b)[0m")
    json = update(m2, 1, "export json")
    is_escape_free_ascii_78(stdio_view(m1))
    and is_escape_free_ascii_78(stdio_view(json))
    and is_escape_free_ascii_78(stdio_view(update(init(0), 1, "chart shoe men")))
    and !Str.contains(stdio_view(json), "\u(001b)")
}
