import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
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

ViewMode : [Calc, Lines(List(Str))]

## Challenge arcade state. Idle means no run has started (legacy
## snapshots restore to exactly this); Finished keeps the final round,
## score and win/loss tally so the grade survives a snapshot.
ChallengePhase : [Idle, Playing, RoundWon, RoundLost, Finished]

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    ch_round : U64,
    ch_score : U64,
    ch_streak : U64,
    ch_wins : U64,
    ch_losses : U64,
    ch_hints : U64,
    ch_hint_used : Bool,
    ch_tries : U64,
    ch_set : U64,
    ch_variant : U64,
    ch_phase : ChallengePhase,
}

title = "Shoe & Clothing Size Converter"
app_id = "shoe-size-convert"
history_cap = 32
max_ascii_cols = 78
help = "Enter shoe men 9 or shoe women 8 for shoe sizes, or clothing M for a letter size."
ch_help = "Challenge arcade: challenge/play starts 6 rounds (seed-varied sizes, 3 tries, 100/60/30 + streak), answer/guess <size>, hint/clue costs 30+ pts (once/round, refused if unaffordable), next/continue advances; winning escalates (5+ wins needed, pricier hints, 2 tries from set 3), losing retries the same set, restart restarts the set, reset clears the run keeping setup. WIN 4+ rounds in set 1."
ws_help = "Workspace: preset save|load|del <name>, preset defaults, presets, history [clear], pin a|b [seq], pin clear, compare, undo, redo, export csv|md|json|graph, chart shoe men|women | chart clothing."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: panel_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| to_ascii_view(Panel.text(panel(model)), max_ascii_cols)

records : Model -> Str
records = |model| Panel.records(panel(model))

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

init : U64 -> Model
init = |seed| {
    words: [],
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
    ch_round: 0,
    ch_score: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_losses: 0,
    ch_hints: 0,
    ch_hint_used: Bool.False,
    ch_tries: 0,
    ch_set: 0,
    ch_variant: seed % 11,
    ch_phase: Idle,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, words: [] }

example : Model -> Model
example = |model|
    if is_active(model) {
        locked_model(model)
    } else {
        apply(model, ["shoe", "men", "9"])
    }

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    head = normalize_head(Str.trim(raw))
    if head == "reset" {
        reset_model(model)
    } else {
        canonical = if head == "help" or head == "?" {
            "help"
        } else if head == "example" {
            "example"
        } else {
            raw
        }
        Commands.dispatch(model, canonical, 400, "Use shoe for shoe sizes or clothing for letter sizes. ${help} ${ch_help} ${ws_help}", { reset: init, example, apply: run_words })
    }
}

## Case-insensitive command keywords and aliases (buttons, text box,
## terminal): [Challenge], CHALLENGE, play and challenge are the same
## command, canonicalised before dispatch. Only keyword positions are
## lowercased, so preset names keep their case; the clothing letter is
## canonicalised to uppercase (clothing xl stores as clothing XL).
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper_ascii : Str -> Str
upper_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

normalize_head : Str -> Str
normalize_head = |word| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(lower_ascii(word)), |b| b != 91 and b != 93))

normalize_words : List(Str) -> List(Str)
normalize_words = |words| {
    if List.is_empty(words) {
        words
    } else {
        head_raw = normalize_head(Commands.arg(words, 0))
        head = match head_raw {
            "play" => "challenge"
            "start" => "challenge"
            "guess" => "answer"
            "clue" => "hint"
            "continue" => "next"
            _ => head_raw
        }
        rest = List.drop_first(words, 1)
        lowered = if head == "shoe" or head == "chart" {
            List.map(rest, lower_ascii)
        } else if head == "clothing" {
            List.map(rest, upper_ascii)
        } else if List.contains(["preset", "pin", "export", "history"], head) and !List.is_empty(rest) {
            List.concat([lower_ascii(Commands.arg(rest, 0))], List.drop_first(rest, 1))
        } else {
            rest
        }
        List.concat([head], lowered)
    }
}

run_words : Model, List(Str) -> Model
run_words = |model, raw_words| {
    words = normalize_words(raw_words)
    match handle_challenge(model, words) {
        Handled(next) => next
        NotWorkspace => match handle_workspace(model, words) {
            Handled(next) => next
            NotWorkspace => apply(model, words)
        }
    }
}

parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    if Commands.arg(words, 0) == "shoe" {
        apply_shoe(model, words)
    } else if Commands.arg(words, 0) == "clothing" {
        apply_clothing(model, words)
    } else {
        { ..model, ok: Bool.False, message: "ERROR: Try shoe men 9, shoe women 8 or clothing M." }
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        cmd = calc_snapshot(next)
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
        { ..model, ok: Bool.False, message: "ERROR: Enter shoe, then men or women, then the US size, like shoe men 9." }
    } else if us == Portions.invalid or us % 5 != 0 {
        { ..model, ok: Bool.False, message: "ERROR: Enter the US size in half-size steps, like 9 or 9.5." }
    } else if kind == "men" and (us < 50 or us > 160) {
        { ..model, ok: Bool.False, message: "ERROR: Enter a men's US size from 5 to 16." }
    } else if kind == "women" and (us < 40 or us > 130) {
        { ..model, ok: Bool.False, message: "ERROR: Enter a women's US size from 4 to 13." }
    } else {
        { ..model, words, ok: Bool.True, message: "Shoe sizes converted." }
    }
}

apply_clothing : Model, List(Str) -> Model
apply_clothing = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "ERROR: Enter clothing, then a letter size, like clothing M." }
    } else if Str.is_empty(clothing_eu(Commands.arg(words, 1))) {
        { ..model, ok: Bool.False, message: "ERROR: Use a clothing letter size: S, M, L, XL or XXL." }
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
    ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: preset save|load|del <name> | preset defaults" })
    ["presets"] => Handled(show_presets(model))
    ["history"] => Handled(show_history(model))
    ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
    ["history", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: history | history clear" })
    ["pin", "a"] => Handled(pin_current(model, SlotA))
    ["pin", "b"] => Handled(pin_current(model, SlotB))
    ["pin", "a", seq_str] => Handled(pin_by_seq(model, SlotA, seq_str))
    ["pin", "b", seq_str] => Handled(pin_by_seq(model, SlotB, seq_str))
    ["pin", "clear"] => Handled({ ..model, workspace: Workspace.clear_slots(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared comparison slots." })
    ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: pin a|b [seq] | pin clear" })
    ["compare"] => Handled(show_compare(model))
    ["undo"] => Handled(do_undo(model))
    ["redo"] => Handled(do_redo(model))
    ["export", "csv"] => Handled(export_workspace(model, Csv))
    ["export", "md"] => Handled(export_workspace(model, Md))
    ["export", "json"] => Handled(export_workspace(model, Json))
    ["export", "graph"] => Handled(export_workspace(model, Graph))
    ["export", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: export csv | export md | export json | export graph" })
    ["chart", "shoe", "men"] => Handled(show_shoe_chart(model, "men"))
    ["chart", "shoe", "women"] => Handled(show_shoe_chart(model, "women"))
    ["chart", "clothing"] => Handled(show_clothing_chart(model))
    ["chart", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: chart shoe men | chart shoe women | chart clothing" })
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
    cmd = calc_snapshot(model)
    name = Str.trim(raw_name)
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "ERROR: Convert a valid size before saving a preset." }
    } else {
        summary = summary_line(model)
        match Workspace.save_preset(model.workspace, raw_name, cmd, summary) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "ERROR: Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: "Saved preset \"${name}\"." }
        }
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "ERROR: Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "ERROR: Preset not found: ${name}. Enter presets to list saved presets." }
            Ok(next_ws) => apply_snapshot(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "ERROR: Enter a preset name. Try: preset del <name>" }
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "ERROR: Preset not found: ${name}." }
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
    cmd = calc_snapshot(model)
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    if cmd == "" or !model.ok {
        { ..model, ok: Bool.False, message: "ERROR: Convert a valid size before pinning slot ${slot_label}." }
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
        Err(_) => { ..model, ok: Bool.False, message: "ERROR: Enter a numeric history sequence, like pin a 1." }
        Ok(seq) => match Workspace.pin_recent(model.workspace, slot, seq) {
            Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, message: "ERROR: History entry #${seq.to_str()} not found." }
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
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "ERROR: Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty state." } else { "Undid to ${next_ws.active.input}." }
        apply_snapshot(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "ERROR: Nothing to redo." }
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

## --- Challenge arcade -------------------------------------------------
## Six seed-varied rounds per set (init seed % 11 shifts every posed
## size, so set 1 is not one memorisable answer key; seed 0 keeps the
## original sizes), computed from the same conversion
## offsets as the converter (men EU +33.5 / JP +18.0, women UK -2.0 /
## EU +31.0, clothing EU 46 + 2 per letter step, plus an inverse
## EU -> US men's round). Three tries per round pay 100/60/30 pts plus
## a 25-pt streak bonus per consecutive win already banked; a wrong try
## breaks the streak and warns DANGER, the third wrong try loses the
## round (-50 pts) and reveals the answer. A hint costs 30 pts, once
## per round. WIN set 1 by winning 4+ of 6 rounds (grade
## S/A/B/C/D for 6/5/4/3/fewer wins); otherwise LOSE. `next` after a
## WIN escalates: fresh sizes, 5+ wins needed from set 2, hints cost
## 40 pts in set 2 and 50 from set 3, and only 2 tries per round from
## set 3. `next` after a LOSS retries the same set at the same
## difficulty instead of escalating a beaten player. `challenge`
## restarts set 1 from idle/finished and is
## refused mid-run, `restart` replays the current set and `reset`
## clears the run, both keeping the calculator/workspace setup. A
## hint is refused (no charge) below its cost, so it is never free. The converter, charts, workspace lookups and the previous
## conversion output are locked/hidden for the whole active run,
## between rounds included, so no answer can be looked up.

challenge_rounds = 6
wrong_cost = 50

## Real escalation, not just shifted sizes: later sets demand more
## round wins, charge more per hint, and eventually allow fewer tries.
win_rounds_for : U64 -> U64
win_rounds_for = |set| if set >= 2 { 5 } else { 4 }

hint_cost_for : U64 -> U64
hint_cost_for = |set| if set >= 3 { 50 } else if set == 2 { 40 } else { 30 }

tries_allowed : U64 -> U64
tries_allowed = |set| if set >= 3 { 2 } else { 3 }

## A run is active from the first round until the finish verdict,
## including between rounds: the converter stays locked the whole time
## so the next round cannot be pre-answered during the pause.
is_active : Model -> Bool
is_active = |model| model.ch_phase == Playing or model.ch_phase == RoundWon or model.ch_phase == RoundLost

next_set : U64 -> U64
next_set = |set| if set >= 999 { 1 } else { set + 1 }

## State-aware declared buttons: every label shown works verbatim
## (typed, text box or terminal) in the state that shows it. Hint is
## only offered when it can actually be bought; Next only when it
## advances; Challenge only when it starts a fresh set 1.
button_row : Model -> Str
button_row = |model| match model.ch_phase {
    Idle => "Buttons: [Challenge] [Example] [Help] [Reset]"
    Playing =>
        if !model.ch_hint_used and model.ch_score >= hint_cost_for(model.ch_set) {
            "Buttons: [Hint] [Restart] [Help] [Reset]"
        } else {
            "Buttons: [Restart] [Help] [Reset]"
        }
    RoundWon => "Buttons: [Next] [Restart] [Help] [Reset]"
    RoundLost => "Buttons: [Next] [Restart] [Help] [Reset]"
    Finished => "Buttons: [Next] [Challenge] [Restart] [Help] [Reset]"
}

## US size (tenths) posed by a round, shifted per set and per seed
## variant so each harder set (and each seed) poses fresh sizes
## inside the converter's valid ranges.
round_us : U64, U64, U64 -> U64
round_us = |variant, set, round| {
    offset = variant + (if set <= 1 { 0 } else { set - 1 })
    if round == 1 {
        90 + (offset * 25) % 60
    } else if round == 2 {
        80 + (offset * 15) % 40
    } else if round == 4 {
        105 + (offset * 20) % 40
    } else if round == 5 {
        95 + (offset * 15) % 45
    } else {
        105 + (offset * 20) % 50
    }
}

clothing_index : U64, U64 -> U64
clothing_index = |variant, set| (set + variant) % 5

clothing_letter : U64, U64 -> Str
clothing_letter = |variant, set| match clothing_index(variant, set) {
    0 => "S"
    1 => "M"
    2 => "L"
    3 => "XL"
    _ => "XXL"
}

## Expected answer in tenths of a size, matching Portions.amount(_, 1)
## and computed with the converter's own offsets.
round_answer : U64, U64, U64 -> U64
round_answer = |variant, set, round| {
    us = round_us(variant, set, round)
    if round == 1 {
        us + 335
    } else if round == 2 {
        us - 20
    } else if round == 3 {
        (46 + 2 * clothing_index(variant, set)) * 10
    } else if round == 4 {
        us + 180
    } else if round == 5 {
        us + 310
    } else {
        us
    }
}

round_scenario : U64, U64, U64 -> Str
round_scenario = |variant, set, round| {
    us = decimal1(round_us(variant, set, round))
    if round == 1 {
        "Round 1: a runner wears US men's ${us}. What is the EU size?"
    } else if round == 2 {
        "Round 2: US women's ${us} boots ship from London. UK size?"
    } else if round == 3 {
        "Round 3: a clothing ${clothing_letter(variant, set)} jacket, EU numeric size?"
    } else if round == 4 {
        "Round 4: US men's ${us}, foot length in JP cm?"
    } else if round == 5 {
        "Round 5: US women's ${us}, EU size?"
    } else {
        "Round 6: EU men's ${decimal1(round_us(variant, set, round) + 335)} in the shop. US size?"
    }
}

round_hint : U64 -> Str
round_hint = |round|
    if round == 1 {
        "Hint: men's EU = US + 33.5."
    } else if round == 2 {
        "Hint: women's UK = US - 2.0."
    } else if round == 3 {
        "Hint: letter sizes step by 2 from S = EU 46."
    } else if round == 4 {
        "Hint: men's JP cm = US + 18.0."
    } else if round == 5 {
        "Hint: women's EU = US + 31.0."
    } else {
        "Hint: men's US = EU - 33.5."
    }

grade_for : U64 -> Str
grade_for = |wins| if wins >= 6 { "S" } else if wins == 5 { "A" } else if wins == 4 { "B" } else if wins == 3 { "C" } else { "D" }

verdict : Model -> Str
verdict = |model| if model.ch_wins >= win_rounds_for(model.ch_set) { "YOU WIN!" } else { "YOU LOSE" }

try_points : U64 -> U64
try_points = |tries| if tries == 0 { 100 } else if tries == 1 { 60 } else { 30 }

score_line : Model -> Str
score_line = |model|
    if model.ch_phase == Idle {
        "GOAL: WIN ${win_rounds_for(1).to_str()}+ of ${challenge_rounds.to_str()} size rounds (100/60/30, 3 tries) - challenge"
    } else if model.ch_phase == Finished {
        "GOAL: WIN ${win_rounds_for(model.ch_set).to_str()}+/${challenge_rounds.to_str()} | Final set ${model.ch_set.to_str()}: score ${model.ch_score.to_str()} | W ${model.ch_wins.to_str()} L ${model.ch_losses.to_str()} | grade ${grade_for(model.ch_wins)}"
    } else {
        "GOAL: WIN ${win_rounds_for(model.ch_set).to_str()}+/${challenge_rounds.to_str()} | Set ${model.ch_set.to_str()} Round ${model.ch_round.to_str()}/${challenge_rounds.to_str()} | Score ${model.ch_score.to_str()} | Streak ${model.ch_streak.to_str()} | Tries ${(tries_allowed(model.ch_set) - model.ch_tries).to_str()} | W ${model.ch_wins.to_str()} L ${model.ch_losses.to_str()}"
    }

## View-only lines: GOAL/score, the live scenario or verdict, a
## DANGER warning, and the state-aware Buttons row the
## default-controls deck / text box / terminal can drive.
panel_lines : Model -> List(Str)
panel_lines = |model| {
    extra = match model.ch_phase {
        Idle => [
            score_line(model),
            "DANGER: wrong tries lose a round (-50 pts); converter locks mid-run.",
        ]
        Playing => [
            score_line(model),
            round_scenario(model.ch_variant, model.ch_set, model.ch_round),
            "DANGER: converter locked. Wrong tries drop the payout and break streaks.",
        ]
        RoundWon => [score_line(model), "Round won! DANGER: converter locked between rounds - type next."]
        RoundLost => [score_line(model), "DANGER: round lost, streak broken, converter locked - type next."]
        Finished => [score_line(model), if model.ch_wins >= win_rounds_for(model.ch_set) { "${verdict(model)} grade ${grade_for(model.ch_wins)} - next = harder set ${next_set(model.ch_set).to_str()}." } else { "${verdict(model)} grade ${grade_for(model.ch_wins)} - next = retry set ${model.ch_set.to_str()}." }]
    }
    ## Calculator/workspace output is suppressed while a run is active:
    ## a conversion done before starting (or a preset summary) would
    ## otherwise sit in the view leaking the live or next answer. The
    ## setup itself is preserved and reappears at the finish or reset.
    shown = if is_active(model) { [] } else { lines(model) }
    List.concat(shown, List.append(extra, button_row(model)))
}

start_set : Model, U64 -> Model
start_set = |model, set| {
    ..model,
    workspace_view: Calc,
    ch_round: 1,
    ch_score: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_losses: 0,
    ch_hints: 0,
    ch_hint_used: Bool.False,
    ch_tries: 0,
    ch_set: set,
    ch_phase: Playing,
    ok: Bool.True,
    message: "Challenge set ${set.to_str()} started! WIN ${win_rounds_for(set).to_str()}+/${challenge_rounds.to_str()}, ${tries_allowed(set).to_str()} tries/round, hint ${hint_cost_for(set).to_str()} pts. ${round_scenario(model.ch_variant, set, 1)} Answer: answer <size>",
}

## Challenge starts set 1 from idle or after a finish; mid-run it is
## refused (with a notice) instead of silently abandoning the run -
## restart/reset are the explicit ways out, and both keep the setup.
start_challenge : Model -> Model
start_challenge = |model|
    if is_active(model) {
        { ..model, ok: Bool.False, message: "ERROR: set ${model.ch_set.to_str()} round ${model.ch_round.to_str()} is live - answer <size>, restart the set, or reset the run." }
    } else {
        start_set(model, 1)
    }

## Setup-preserving reset: the run is cleared, the calculator words
## and the whole workspace (presets, history, pins) survive.
reset_model : Model -> Model
reset_model = |model| {
    ..model,
    workspace_view: Calc,
    ch_round: 0,
    ch_score: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_losses: 0,
    ch_hints: 0,
    ch_hint_used: Bool.False,
    ch_tries: 0,
    ch_set: 0,
    ch_phase: Idle,
    ok: Bool.True,
    message: "Reset done: run cleared, calculator + workspace setup kept. ${help}",
}

## Setup-preserving restart: replay the current set from round 1
## (set 1 from idle), keeping calculator words and workspace.
restart_model : Model -> Model
restart_model = |model|
    if model.ch_phase == Idle {
        start_set(model, 1)
    } else {
        started = start_set(model, model.ch_set)
        { ..started, message: "Restarted set ${model.ch_set.to_str()} (setup kept). ${round_scenario(model.ch_variant, model.ch_set, 1)} Answer: answer <size>" }
    }

next_round : Model -> Model
next_round = |model| match model.ch_phase {
    Idle => start_challenge(model)
    Playing => { ..model, ok: Bool.False, message: "ERROR: finish round ${model.ch_round.to_str()} first - answer <size> or hint." }
    Finished => if model.ch_wins >= win_rounds_for(model.ch_set) { start_set(model, next_set(model.ch_set)) } else { start_set(model, model.ch_set) }
    RoundWon => advance_round(model)
    RoundLost => advance_round(model)
}

advance_round : Model -> Model
advance_round = |model|
    if model.ch_round >= challenge_rounds {
        {
            ..model,
            workspace_view: Calc,
            ch_phase: Finished,
            ok: Bool.True,
            message: if model.ch_wins >= win_rounds_for(model.ch_set) { "${verdict(model)} Score ${model.ch_score.to_str()}, ${model.ch_wins.to_str()} wins, grade ${grade_for(model.ch_wins)}. Next = harder set ${next_set(model.ch_set).to_str()}." } else { "${verdict(model)} Score ${model.ch_score.to_str()}, ${model.ch_wins.to_str()} wins, grade ${grade_for(model.ch_wins)}. Next = retry set ${model.ch_set.to_str()} (no escalation)." },
        }
    } else {
        round = model.ch_round + 1
        {
            ..model,
            workspace_view: Calc,
            ch_round: round,
            ch_hint_used: Bool.False,
            ch_tries: 0,
            ch_phase: Playing,
            ok: Bool.True,
            message: "${round_scenario(model.ch_variant, model.ch_set, round)} Answer: answer <size>",
        }
    }

use_hint : Model -> Model
use_hint = |model|
    if model.ch_phase != Playing {
        { ..model, ok: Bool.False, message: "ERROR: No live round. Type challenge to start, next to advance." }
    } else if model.ch_hint_used {
        { ..model, ok: Bool.False, message: "ERROR: hint already used this round - no extra charge." }
    } else if model.ch_score < hint_cost_for(model.ch_set) {
        { ..model, ok: Bool.False, message: "ERROR: hint costs ${hint_cost_for(model.ch_set).to_str()} pts and you have ${model.ch_score.to_str()} - win a round first. No charge, hint not used." }
    } else {
        score = model.ch_score - hint_cost_for(model.ch_set)
        {
            ..model,
            workspace_view: Calc,
            ch_score: score,
            ch_hints: model.ch_hints + 1,
            ch_hint_used: Bool.True,
            ok: Bool.True,
            message: "${round_hint(model.ch_round)} (-${hint_cost_for(model.ch_set).to_str()} pts)",
        }
    }

answer_round : Model, List(Str) -> Model
answer_round = |model, words| {
    given = Portions.amount(Commands.arg(words, 1), 1)
    if model.ch_phase != Playing {
        { ..model, ok: Bool.False, message: "ERROR: No live round to answer. Type challenge to start, next to advance." }
    } else if List.len(words) != 2 or given == Portions.invalid {
        { ..model, ok: Bool.False, message: "ERROR: enter one numeric answer, like answer 42.5 - no penalty." }
    } else if given == round_answer(model.ch_variant, model.ch_set, model.ch_round) {
        bonus = 25 * model.ch_streak
        gained = try_points(model.ch_tries) + bonus
        {
            ..model,
            workspace_view: Calc,
            ch_score: model.ch_score + gained,
            ch_streak: model.ch_streak + 1,
            ch_wins: model.ch_wins + 1,
            ch_phase: RoundWon,
            ok: Bool.True,
            message: "Correct! +${gained.to_str()} pts (streak bonus ${bonus.to_str()}). Type next.",
        }
    } else if model.ch_tries + 1 >= tries_allowed(model.ch_set) {
        deducted = if model.ch_score > wrong_cost { wrong_cost } else { model.ch_score }
        score = model.ch_score - deducted
        {
            ..model,
            workspace_view: Calc,
            ch_score: score,
            ch_streak: 0,
            ch_losses: model.ch_losses + 1,
            ch_tries: tries_allowed(model.ch_set),
            ch_phase: RoundLost,
            ok: Bool.True,
            message: "DANGER: wrong - correct answer was ${decimal1(round_answer(model.ch_variant, model.ch_set, model.ch_round))}. -${deducted.to_str()} pts, streak lost. Type next.",
        }
    } else {
        tries = model.ch_tries + 1
        {
            ..model,
            workspace_view: Calc,
            ch_streak: 0,
            ch_tries: tries,
            ok: Bool.False,
            message: "DANGER: wrong, streak broken. ${(tries_allowed(model.ch_set) - tries).to_str()} tries left, worth ${try_points(tries).to_str()} pts.",
        }
    }
}

locked_model : Model -> Model
locked_model = |model|
    if model.ch_phase == Playing {
        { ..model, ok: Bool.False, message: "DANGER: converter locked during round ${model.ch_round.to_str()} - answer <size> from memory, hint/clue, restart or reset." }
    } else {
        { ..model, ok: Bool.False, message: "DANGER: converter locked until the run finishes - type next, restart or reset." }
    }

## Every refusal carries a notice: extra words after a verb, a verb in
## the wrong phase, and any other command while a run is active (the
## converter, charts, workspace lookups and unknown words alike, so a
## typo mid-round is told the live verbs instead of a shoe example).
handle_challenge : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_challenge = |model, words| match words {
    ["challenge"] => Handled(start_challenge(model))
    ["challenge", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: challenge | answer <size> | hint | next | restart | reset" })
    ["restart"] => Handled(restart_model(model))
    ["restart", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: restart (replay the current set, setup kept)" })
    ["reset"] => Handled(reset_model(model))
    ["reset", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: reset (clear the run, setup kept)" })
    ["next"] => Handled(next_round(model))
    ["next", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: next (advance after a verdict; win escalates, loss retries)" })
    ["hint"] => Handled(use_hint(model))
    ["hint", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: hint (formula for the live round, ${hint_cost_for(model.ch_set).to_str()} pts)" })
    ["answer", ..] => Handled(answer_round(model, words))
    ["help", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: help" })
    ["example", ..] => Handled({ ..model, ok: Bool.False, message: "ERROR: Use: example" })
    [_, ..] if is_active(model) => Handled(locked_model(model))
    _ => NotWorkspace
}

## Snapshot: an idle seed-0 challenge keeps the legacy format exactly
## (the last accepted shoe/clothing command, or empty), so old
## snapshots and the workspace history/preset inputs are unchanged.
## Any other state appends a canonical "#ch ..." tape after the
## calculator words: round score streak wins losses hints phase
## hint_used ok tries set variant, then " ~" and the exact message,
## so restore rebuilds the challenge state (and, by replaying the
## calculator words, the workspace) exactly, seed variant included.
## The previous 12-token tape (no variant, seed 0) and 10-token tape
## (no tries/set, set 1) still restore.
calc_snapshot : Model -> Str
calc_snapshot = |model| Str.join_with(model.words, " ")

phase_code : ChallengePhase -> U64
phase_code = |phase| match phase {
    Idle => 0
    Playing => 1
    RoundWon => 2
    RoundLost => 3
    Finished => 4
}

phase_of : U64 -> ChallengePhase
phase_of = |code| if code == 1 { Playing } else if code == 2 { RoundWon } else if code == 3 { RoundLost } else if code == 4 { Finished } else { Idle }

snapshot : Model -> Str
snapshot = |model|
    if model.ch_phase == Idle and model.ch_round == 0 and model.ch_variant == 0 {
        calc_snapshot(model)
    } else {
        prefix = if List.is_empty(model.words) { "" } else { "${calc_snapshot(model)} " }
        hint_used = if model.ch_hint_used { "1" } else { "0" }
        ok_flag = if model.ok { "1" } else { "0" }
        "${prefix}#ch ${model.ch_round.to_str()} ${model.ch_score.to_str()} ${model.ch_streak.to_str()} ${model.ch_wins.to_str()} ${model.ch_losses.to_str()} ${model.ch_hints.to_str()} ${phase_code(model.ch_phase).to_str()} ${hint_used} ${ok_flag} ${model.ch_tries.to_str()} ${model.ch_set.to_str()} ${model.ch_variant.to_str()} ~${model.message}"
    }

num_or : Str, U64 -> U64
num_or = |text, fallback| match U64.from_str(text) {
    Ok(n) => n
    Err(_) => fallback
}

join_tilde : List(Str) -> Str
join_tilde = |parts| List.fold(parts, "", |acc, part| if acc == "" { part } else { "${acc} ~${part}" })

restore : Str -> Model
restore = |text| {
    if Str.contains(text, "#ch ") {
        restore_challenge(text)
    } else if Str.starts_with(text, "shoe ") or Str.starts_with(text, "clothing ") {
        restored = update(init(0), 1, text)
        if restored.ok { restored } else { init(0) }
    } else {
        init(0)
    }
}

## Best score bankable with a given win count: 100/60/30 base plus
## the 25-pt streak ladder, wins taken back to back from round 1.
max_score_for_wins : U64 -> U64
max_score_for_wins = |wins|
    if wins == 0 { 0 } else if wins == 1 { 100 } else if wins == 2 { 225 } else if wins == 3 { 375 } else if wins == 4 { 550 } else if wins == 5 { 750 } else { 975 }

restore_challenge : Str -> Model
restore_challenge = |text| {
    parts = Str.split_on(text, " ~")
    tokens = Str.split_on(Commands.arg(parts, 0), " ")
    count = List.len(tokens)
    tape = if count >= 13 and Commands.arg(tokens, count - 13) == "#ch" {
        13
    } else if count >= 12 and Commands.arg(tokens, count - 12) == "#ch" {
        12
    } else if count >= 10 and Commands.arg(tokens, count - 10) == "#ch" {
        10
    } else {
        0
    }
    if tape == 0 {
        init(0)
    } else {
        base_at = count - tape
        round = num_or(Commands.arg(tokens, base_at + 1), 999)
        score = num_or(Commands.arg(tokens, base_at + 2), 999999)
        streak = num_or(Commands.arg(tokens, base_at + 3), 999)
        wins = num_or(Commands.arg(tokens, base_at + 4), 999)
        losses = num_or(Commands.arg(tokens, base_at + 5), 999)
        hints = num_or(Commands.arg(tokens, base_at + 6), 999)
        phase = num_or(Commands.arg(tokens, base_at + 7), 999)
        hint_used = num_or(Commands.arg(tokens, base_at + 8), 999)
        ok_flag = num_or(Commands.arg(tokens, base_at + 9), 999)
        tries = if tape >= 12 { num_or(Commands.arg(tokens, base_at + 10), 999) } else { 0 }
        set = if tape >= 12 { num_or(Commands.arg(tokens, base_at + 11), 999) } else { 1 }
        variant = if tape == 13 { num_or(Commands.arg(tokens, base_at + 12), 999) } else { 0 }
        words = List.take_first(tokens, base_at)
        base = if List.is_empty(words) { init(0) } else { update(init(0), 1, Str.join_with(words, " ")) }
        msg = join_tilde(List.drop_first(parts, 1))
        completed = if wins <= challenge_rounds and losses <= challenge_rounds { wins + losses } else { 999 }
        hint_cap = if hint_used == 1 { round } else if phase == 1 { completed } else if completed == 0 { 0 } else { completed - 1 }
        ## Forgery is bounded to states the game can actually reach:
        ## completed rounds must match round/phase, tries must match
        ## the verdict and the set's try allowance, a spent wrong try
        ## forces the streak it broke (0 live, exactly 1 after a
        ## comeback win), the streak cannot exceed wins, hints cannot
        ## exceed rounds that could have bought one, and score plus
        ## hint spend cannot exceed the best bankable for the win
        ## count (975). An idle tape must be exactly the zero state
        ## plus a seed variant.
        allowed = tries_allowed(set)
        phase_consistent = (phase == 1 and completed + 1 == round and tries < allowed and (tries == 0 or streak == 0))
            or (phase == 2 and completed == round and tries < allowed and wins >= 1 and (tries == 0 or streak == 1))
            or (phase == 3 and completed == round and tries == allowed and losses >= 1 and streak == 0)
            or (phase == 4 and round == challenge_rounds and completed == challenge_rounds and tries <= allowed and ((tries == allowed and losses >= 1 and streak == 0) or (tries < allowed and wins >= 1 and streak >= 1 and (tries == 0 or streak == 1))))
        valid = if phase == 0 {
            round == 0 and score == 0 and streak == 0 and wins == 0 and losses == 0
            and hints == 0 and hint_used == 0 and tries == 0 and set == 0 and variant <= 10
            and ok_flag <= 1 and base.ok
            and List.len(Str.to_utf8(msg)) <= 800 and !Str.contains(msg, "\n")
            and (List.is_empty(words) or base.words == words)
        } else {
            round >= 1 and round <= challenge_rounds and score + hint_cost_for(set) * hints <= max_score_for_wins(wins)
            and streak <= wins and wins <= challenge_rounds
            and losses <= challenge_rounds and completed <= challenge_rounds
            and hints <= hint_cap and phase >= 1 and phase <= 4 and phase_consistent
            and hint_used <= 1 and ok_flag <= 1 and tries <= allowed
            and set >= 1 and set <= 999 and variant <= 10 and base.ok
            and List.len(Str.to_utf8(msg)) <= 800 and !Str.contains(msg, "\n")
            and (List.is_empty(words) or base.words == words)
        }
        if !valid {
            init(0)
        } else {
            {
                ..base,
                workspace_view: Calc,
                ch_round: round,
                ch_score: score,
                ch_streak: streak,
                ch_wins: wins,
                ch_losses: losses,
                ch_hints: hints,
                ch_hint_used: hint_used == 1,
                ch_tries: tries,
                ch_set: set,
                ch_variant: variant,
                ch_phase: phase_of(phase),
                ok: ok_flag == 1,
                message: msg,
            }
        }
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
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "clothing M"))) == update(init(0), 1, "clothing M")
expect Str.contains(records(update(init(0), 1, "shoe women 8")), "EU 39.0")
expect Str.contains(view(example(init(0))), "Shoe & Clothing Size Converter")

## Malformed snapshot fallback oracle: bad/legacy/empty text returns init(0).
expect restore("{{corrupt") == init(0)
expect restore("shoe men 999") == init(0)
expect restore("clothing XXXXL") == init(0)
expect restore("") == init(0)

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


## Challenge: starts at round 1 with scenario, goal/score line and the
## declared button row in the view; the converter and workspace lookups
## are locked while Playing. Buttons and keywords are case-insensitive.
expect {
    m = update(init(0), 1, "[Challenge]")
    locked = update(m, 1, "shoe men 9")
    chart_locked = update(m, 1, "CHART shoe men")
    m.ok
    and m.ch_round == 1
    and m.ch_set == 1
    and m.ch_phase == Playing
    and Str.contains(view(m), "Buttons: [Restart] [Help] [Reset]")
    and Str.contains(view(init(0)), "Buttons: [Challenge] [Example] [Help] [Reset]")
    and Str.contains(view(m), "US men's 9")
    and Str.contains(view(m), "Score 0")
    and Str.contains(view(init(0)), "GOAL: WIN 4+ of 6")
    and Str.contains(view(init(0)), "DANGER:")
    and !locked.ok
    and Str.contains(locked.message, "DANGER")
    and !chart_locked.ok
    and lines(m) == []
    and update(init(0), 1, "SHOE MEN 9").ok
    and update(init(0), 1, "Clothing M").ok
    and snapshot(update(init(0), 1, "clothing m")) == "clothing M"
    and update(init(0), 1, "clothing xl").ok
    and Str.contains(update(m, 1, "[Help]").message, "Challenge arcade")
    and update(m, 1, "[Reset]").ch_phase == Idle
    and Str.contains(update(m, 1, "[Reset]").message, "setup kept")
}

## Challenge: a correct first try pays 100 plus the streak bonus; next
## advances. Exact set-1 answers: 42.5, 6.0, 48, 28.5, 40.5, 10.5.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "ANSWER 42.5")
    early = update(m1, 1, "next")
    m3 = update(m2, 1, "[Next]")
    m4 = update(m3, 1, "answer 6")
    m2.ch_phase == RoundWon
    and m2.ch_score == 100
    and m2.ch_streak == 1
    and !early.ok
    and early.ch_round == 1
    and m3.ch_round == 2
    and Str.contains(view(m3), "US women's 8")
    and m4.ch_score == 225
    and m4.ch_wins == 2
}

## Challenge: three tries pay 100/60/30; a wrong try breaks the streak
## and warns DANGER without ending the round, the third wrong try loses
## it (-50 pts, answer revealed); a malformed answer is free.
expect {
    m1 = update(init(0), 1, "challenge")
    bad = update(m1, 1, "answer banana")
    w1 = update(m1, 1, "answer 1")
    second = update(w1, 1, "answer 42.5")
    w2 = update(update(m1, 1, "answer 1"), 1, "answer 2")
    third = update(w2, 1, "answer 42.5")
    lost = update(w2, 1, "answer 3")
    !bad.ok
    and bad.ch_tries == 0
    and w1.ch_phase == Playing
    and w1.ch_tries == 1
    and Str.contains(w1.message, "DANGER")
    and second.ch_score == 60
    and third.ch_score == 30
    and lost.ch_phase == RoundLost
    and lost.ch_losses == 1
    and lost.ch_score == 0
    and Str.contains(lost.message, "42.5")
    and Str.contains(view(lost), "DANGER")
}

## Challenge: hint costs 30 pts once per round and reveals the formula.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 42.5")
    m3 = update(m2, 1, "next")
    m4 = update(m3, 1, "[Hint]")
    m5 = update(m4, 1, "hint")
    m4.ok
    and m4.ch_score == 70
    and m4.ch_hints == 1
    and Str.contains(m4.message, "women's UK = US - 2.0")
    and !m5.ok
    and m5.ch_score == 70
    and m5.ch_hints == 1
}

## Challenge: snapshot round-trips a live run exactly (round, score,
## streak, tries, set, hint flag, message), idle snapshots stay legacy
## plain text byte-identical, and the old 10-token tape still restores.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 42.5")
    m3 = update(m2, 1, "next")
    m4 = update(update(m3, 1, "hint"), 1, "answer 1")
    old = restore("#ch 2 100 1 1 0 0 1 0 1 ~Round 2 live")
    snapshot(example(init(0))) == "shoe men 9"
    and snapshot(init(0)) == ""
    and restore(snapshot(m4)) == m4
    and restore("shoe men 9") == update(init(0), 1, "shoe men 9")
    and restore("#ch 9 0 0 0 0 0 1 0 1 ~bogus") == init(0)
    and old.ch_round == 2
    and old.ch_set == 1
    and old.ch_tries == 0
    and old.ch_phase == Playing
}

## Challenge: full win path through all six rounds scores 975 (600 base
## + 375 streak bonuses), grades S and YOU WIN; next then starts the
## harder set 2 (exact answers 45.0, 7.5, 50, 30.5, 42.0, 12.5).
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(update(m1, 1, "answer 42.5"), 1, "next")
    m3 = update(update(m2, 1, "answer 6"), 1, "next")
    m4 = update(update(m3, 1, "answer 48"), 1, "next")
    m5 = update(update(m4, 1, "answer 28.5"), 1, "next")
    m6 = update(update(m5, 1, "answer 40.5"), 1, "next")
    m7 = update(update(m6, 1, "answer 10.5"), 1, "next")
    harder = update(m7, 1, "next")
    harder2 = update(update(harder, 1, "answer 45"), 1, "next")
    m7.ch_phase == Finished
    and m7.ch_wins == 6
    and m7.ch_losses == 0
    and m7.ch_score == 975
    and Str.contains(view(m7), "YOU WIN!")
    and Str.contains(view(m7), "grade S")
    and update(m7, 1, "shoe men 9").ok
    and restore(snapshot(m7)) == m7
    and harder.ch_set == 2
    and harder.ch_round == 1
    and harder.ch_score == 0
    and Str.contains(view(harder), "US men's 11.5")
    and harder2.ch_wins == 1
    and restore(snapshot(harder)) == harder
}

## Challenge: winning exactly 4 of 6 still WINs with grade B; the full
## losing path (3 wrong tries every round) grades D, YOU LOSE, and
## challenge restarts at set 1.
expect {
    a1 = update(init(0), 1, "challenge")
    a2 = update(update(a1, 1, "answer 42.5"), 1, "next")
    a3 = update(update(a2, 1, "answer 6"), 1, "next")
    a4 = update(update(a3, 1, "answer 48"), 1, "next")
    a5 = update(update(a4, 1, "answer 28.5"), 1, "next")
    a6 = update(update(update(update(a5, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    a7 = update(update(update(update(a6, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m1 = update(init(0), 1, "challenge")
    m2 = update(update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m3 = update(update(update(update(m2, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m4 = update(update(update(update(m3, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m5 = update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m6 = update(update(update(update(m5, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m7 = update(update(update(update(m6, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    again = update(m7, 1, "challenge")
    a7.ch_phase == Finished
    and a7.ch_wins == 4
    and Str.contains(view(a7), "YOU WIN!")
    and Str.contains(view(a7), "grade B")
    and m7.ch_phase == Finished
    and m7.ch_losses == 6
    and m7.ch_score == 0
    and Str.contains(view(m7), "YOU LOSE")
    and Str.contains(view(m7), "grade D")
    and again.ch_round == 1
    and again.ch_set == 1
    and again.ch_phase == Playing
}

## Challenge: next from idle starts a run, answer/hint with no live
## round are refused, and every challenge view line fits 78 columns.
expect {
    m = update(init(0), 1, "next")
    m.ch_phase == Playing
    and !update(init(0), 1, "answer 42.5").ok
    and !update(init(0), 1, "hint").ok
    and is_escape_free_ascii_78(stdio_view(m))
    and is_escape_free_ascii_78(stdio_view(init(0)))
}

## Second pass, win to completion: a conversion done before starting
## (and its preset) never leaks into the active view, the hint is
## refused free at score 0, challenge/next cannot abandon or skip a
## live round, the converter stays locked between rounds, buttons are
## state-aware, aliases (play/guess/continue/clue) canonicalise, and
## reset/restart keep the calculator + workspace setup. Exact answers
## 42.5, 6, 48, 28.5, 40.5, 10.5 score 975, grade S, YOU WIN.
expect {
    setup = update(update(init(0), 1, "shoe men 9"), 1, "preset save daily")
    m1 = update(setup, 1, "play")
    hint0 = update(m1, 1, "[Hint]")
    abandon = update(m1, 1, "challenge")
    w1 = update(m1, 1, "guess 42.5")
    between = update(w1, 1, "shoe women 8")
    between_chart = update(w1, 1, "preset defaults")
    reset_branch = update(w1, 1, "[Reset]")
    restart_branch = update(w1, 1, "[Restart]")
    m2 = update(w1, 1, "continue")
    clue_branch = update(m2, 1, "clue")
    m3 = update(update(m2, 1, "guess 6"), 1, "continue")
    m4 = update(update(m3, 1, "guess 48"), 1, "continue")
    m5 = update(update(m4, 1, "guess 28.5"), 1, "continue")
    m6 = update(update(m5, 1, "guess 40.5"), 1, "continue")
    m7 = update(update(m6, 1, "guess 10.5"), 1, "continue")
    m1.ch_phase == Playing
    and !Str.contains(view(m1), "EU 42.5")
    and Str.contains(view(m1), "Buttons: [Restart] [Help] [Reset]")
    and !hint0.ok
    and hint0.ch_score == 0
    and !hint0.ch_hint_used
    and hint0.ch_hints == 0
    and Str.contains(hint0.message, "No charge")
    and !abandon.ok
    and abandon.ch_round == 1
    and w1.ch_score == 100
    and Str.contains(view(w1), "Buttons: [Next] [Restart] [Help] [Reset]")
    and !Str.contains(view(w1), "EU 42.5")
    and !between.ok
    and Str.contains(between.message, "DANGER")
    and !between_chart.ok
    and reset_branch.ch_phase == Idle
    and reset_branch.words == ["shoe", "men", "9"]
    and Str.contains(Str.join_with(lines(update(reset_branch, 1, "presets")), "\n"), "daily")
    and Str.contains(view(reset_branch), "EU 42.5")
    and restart_branch.ch_round == 1
    and restart_branch.ch_score == 0
    and restart_branch.words == ["shoe", "men", "9"]
    and Str.contains(view(m2), "Buttons: [Hint] [Restart] [Help] [Reset]")
    and clue_branch.ch_score == 70
    and m7.ch_phase == Finished
    and m7.ch_wins == 6
    and m7.ch_score == 975
    and Str.contains(view(m7), "YOU WIN!")
    and Str.contains(view(m7), "grade S")
    and Str.contains(view(m7), "Buttons: [Next] [Challenge] [Restart] [Help] [Reset]")
    and restore(snapshot(m7)).ch_score == 975
    and restore(snapshot(m7)).ch_phase == Finished
    and restore(snapshot(m7)).words == ["shoe", "men", "9"]
}

## Second pass, lose to completion: three wrong guesses every round
## (aliases included) grade D, YOU LOSE, score 0; the pre-start
## conversion never leaks, next then retries the same set 1 (a loss
## never escalates), and reset/restart from there keep the setup.
expect {
    setup = update(init(0), 1, "shoe women 8")
    m1 = update(setup, 1, "start")
    w1 = update(m1, 1, "guess 1")
    abandon = update(w1, 1, "challenge")
    m2 = update(update(update(w1, 1, "guess 1"), 1, "guess 1"), 1, "continue")
    m3 = update(update(update(update(m2, 1, "guess 1"), 1, "guess 1"), 1, "guess 1"), 1, "continue")
    m4 = update(update(update(update(m3, 1, "guess 1"), 1, "guess 1"), 1, "guess 1"), 1, "continue")
    m5 = update(update(update(update(m4, 1, "guess 1"), 1, "guess 1"), 1, "guess 1"), 1, "continue")
    m6 = update(update(update(update(m5, 1, "guess 1"), 1, "guess 1"), 1, "guess 1"), 1, "continue")
    m7 = update(update(update(update(m6, 1, "guess 1"), 1, "guess 1"), 1, "guess 1"), 1, "continue")
    harder = update(m7, 1, "next")
    reset_branch = update(harder, 1, "reset")
    restart_branch = update(harder, 1, "restart")
    !Str.contains(view(m1), "EU 39.0")
    and !Str.contains(view(m1), "UK 6.0")
    and !abandon.ok
    and abandon.ch_tries == 1
    and m7.ch_phase == Finished
    and m7.ch_losses == 6
    and m7.ch_wins == 0
    and m7.ch_score == 0
    and Str.contains(view(m7), "YOU LOSE")
    and Str.contains(view(m7), "grade D")
    and harder.ch_set == 1
    and harder.ch_round == 1
    and harder.ch_score == 0
    and Str.contains(m7.message, "Next = retry set 1 (no escalation)")
    and Str.contains(harder.message, "Challenge set 1 started! WIN 4+/6, 3 tries/round, hint 30 pts")
    and Str.contains(view(harder), "US men's 9")
    and !Str.contains(view(harder), "EU 39.0")
    and reset_branch.ch_phase == Idle
    and reset_branch.words == ["shoe", "women", "8"]
    and restart_branch.ch_set == 1
    and restart_branch.ch_round == 1
    and restart_branch.words == ["shoe", "women", "8"]
}

## Second pass: extra words after any verb are refused with a notice
## (never a silent or misleading fall-through), and forged snapshots
## outside the reachable state space restore to init - inflated
## score, wins ahead of the round, a finish that never played, a
## lost round without three tries, and a newline-smuggled message.
expect {
    !update(init(0), 1, "next please").ok
    and !update(init(0), 1, "hint please").ok
    and !update(init(0), 1, "restart please").ok
    and !update(init(0), 1, "reset please").ok
    and !update(init(0), 1, "help please").ok
    and !update(init(0), 1, "example please").ok
    and !update(update(init(0), 1, "challenge"), 1, "answr 42.5").ok
    and restore("#ch 6 100000 6 6 0 0 4 0 1 0 1 ~fake") == init(0)
    and restore("#ch 1 975 6 6 0 0 1 0 1 0 1 ~fake") == init(0)
    and restore("#ch 1 975 6 6 0 0 4 0 1 0 1 ~fake") == init(0)
    and restore("#ch 2 0 0 0 1 0 3 0 1 1 1 ~fake") == init(0)
    and restore("#ch 1 0 0 0 0 0 1 0 1 0 1 ~a\nb") == init(0)
    and restore("#ch 6 975 6 6 0 0 4 0 1 0 1 ~real shape").ch_phase == Finished
}

## Quarter pass, seed variant: init seed shifts every posed size, so
## set 1 is not one memorisable key (seed 1 poses US men's 11.5, EU
## 45.0); the variant survives live and idle snapshots, seed 0 keeps
## the legacy idle snapshot byte-identical.
expect {
    m1 = update(init(1), 1, "challenge")
    won = update(m1, 1, "answer 45")
    idle_seeded = update(init(1), 1, "shoe men 9")
    init(1).ch_variant == 1
    and init(11).ch_variant == 0
    and Str.contains(view(m1), "US men's 11.5")
    and won.ch_phase == RoundWon
    and restore(snapshot(m1)) == m1
    and restore(snapshot(idle_seeded)) == idle_seeded
    and snapshot(update(init(0), 1, "shoe men 9")) == "shoe men 9"
}

## Quarter pass, win escalates for real: winning set 1 opens set 2
## (WIN 5+, hint 40 pts), winning set 2 opens set 3 (hint 50 pts,
## only 2 tries - the second wrong guess loses the round).
expect {
    a1 = update(init(0), 1, "challenge")
    a2 = update(update(a1, 1, "answer 42.5"), 1, "next")
    a3 = update(update(a2, 1, "answer 6"), 1, "next")
    a4 = update(update(a3, 1, "answer 48"), 1, "next")
    a5 = update(update(a4, 1, "answer 28.5"), 1, "next")
    a6 = update(update(a5, 1, "answer 40.5"), 1, "next")
    a7 = update(update(a6, 1, "answer 10.5"), 1, "next")
    b1 = update(a7, 1, "next")
    b_hint0 = update(b1, 1, "hint")
    b2 = update(update(b1, 1, "answer 45"), 1, "next")
    b_hint = update(b2, 1, "hint")
    b3 = update(update(b2, 1, "answer 7.5"), 1, "next")
    b4 = update(update(b3, 1, "answer 50"), 1, "next")
    b5 = update(update(b4, 1, "answer 30.5"), 1, "next")
    b6 = update(update(b5, 1, "answer 42"), 1, "next")
    b7 = update(update(b6, 1, "answer 12.5"), 1, "next")
    c1 = update(b7, 1, "next")
    c_lost = update(update(c1, 1, "answer 1"), 1, "answer 1")
    b1.ch_set == 2
    and Str.contains(view(b1), "GOAL: WIN 5+/6")
    and !b_hint0.ok
    and Str.contains(b_hint0.message, "ERROR: hint costs 40 pts")
    and b_hint.ch_score == 60
    and b7.ch_phase == Finished
    and b7.ch_wins == 6
    and c1.ch_set == 3
    and Str.contains(c1.message, "2 tries/round, hint 50 pts")
    and c_lost.ch_phase == RoundLost
    and c_lost.ch_tries == 2
    and c_lost.ch_losses == 1
    and restore(snapshot(c_lost)) == c_lost
}

## Quarter pass, lose retries: losing every round grades D and next
## retries set 1 at the same difficulty (no escalation), where the
## revealed answers can now be banked.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(update(update(update(m1, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m3 = update(update(update(update(m2, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m4 = update(update(update(update(m3, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m5 = update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m6 = update(update(update(update(m5, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    m7 = update(update(update(update(m6, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "next")
    retry = update(m7, 1, "[Next]")
    banked = update(retry, 1, "answer 42.5")
    m7.ch_phase == Finished
    and Str.contains(view(m7), "YOU LOSE")
    and Str.contains(view(m7), "next = retry set 1")
    and retry.ch_set == 1
    and retry.ch_round == 1
    and Str.contains(view(retry), "GOAL: WIN 4+/6")
    and banked.ch_phase == RoundWon
    and banked.ch_score == 100
}

## Quarter pass, junk is loud and free: unknown verbs, malformed
## answers and locked converter calls mid-run (and junk while idle)
## refuse with ERROR/DANGER and change no game or calculator state.
expect {
    setup = update(init(0), 1, "shoe men 9")
    idle_junk = update(setup, 1, "banana split")
    m1 = update(setup, 1, "challenge")
    w1 = update(m1, 1, "answer 1")
    junk1 = update(w1, 1, "answr 42.5")
    junk2 = update(w1, 1, "answer banana")
    junk3 = update(w1, 1, "shoe men 9")
    junk4 = update(w1, 1, "hint please")
    !idle_junk.ok
    and Str.starts_with(idle_junk.message, "ERROR:")
    and idle_junk.words == ["shoe", "men", "9"]
    and !junk1.ok and !junk2.ok and !junk3.ok and !junk4.ok
    and Str.starts_with(junk1.message, "DANGER:")
    and Str.starts_with(junk2.message, "ERROR:")
    and Str.starts_with(junk4.message, "ERROR:")
    and junk1.ch_round == 1 and junk2.ch_tries == 1 and junk3.ch_score == 0
    and junk4.ch_hints == 0 and !junk4.ch_hint_used
    and junk1.words == ["shoe", "men", "9"]
}

## Quarter pass, forged tapes: score that ignores hint spend, a
## streak surviving spent wrong tries, a finish whose last round was
## won with no streak, and an out-of-range seed variant all restore
## to init; the 12-token tape and a valid idle variant tape restore.
expect {
    restore("#ch 6 975 6 6 0 6 4 1 1 0 1 0 ~fake") == init(0)
    and restore("#ch 3 60 1 1 1 0 1 0 1 2 1 0 ~fake") == init(0)
    and restore("#ch 6 550 0 4 2 0 4 0 1 0 1 0 ~fake") == init(0)
    and restore("#ch 1 0 0 0 0 0 1 0 1 0 1 11 ~fake") == init(0)
    and restore("#ch 2 100 1 1 0 0 1 0 1 0 1 ~old tape").ch_variant == 0
    and restore("#ch 0 0 0 0 0 0 0 0 1 0 0 3 ~idle").ch_variant == 3
    and restore("#ch 0 0 0 0 0 0 0 0 1 0 0 3 ~idle").ch_phase == Idle
}
