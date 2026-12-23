import kit.Commands
import kit.Panel
import textkit.AsciiWords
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

Model : {
    input : Str,
    saved : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Text Case & Slug Converter"
app_id = "case-slug-convert"
help = "Enter convert followed by text to see every case, the URL slug and identifier forms. Enter save to keep the current text. Try convert Hello, World App!"
extra_help = "Also: preview <max-bytes> <text>, check <text>, join <sep> <text>, dot <text>."
workspace_help = "Workspace: preset <n|name>, preset save|load|del <name>, presets, history [clear], pin [a|b|clear], compare, undo, redo, export csv|md|json|graph."

max_view_cols : U64
max_view_cols = 78

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

domain_presets : List({ idx : U64, name : Str, text : Str, note : Str })
domain_presets = [
    { idx: 1, name: "greeting", text: "Hello, World App!", note: "Sample greeting phrase" },
    { idx: 2, name: "http", text: "HTTPServer2Mode", note: "Acronym & digit camel humps" },
    { idx: 3, name: "snake", text: "already_snake-case 42", note: "Mixed separators and digits" },
    { idx: 4, name: "api", text: "GetUserProfileV2", note: "PascalCase API method" },
]

wants : Model -> Str
wants = |_model| "{}"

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
    Example => apply_convert(model, "Hello, World App!")
    Submit(words) => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => submit(model, words)
    }
}

init : U64 -> Model
init = |_seed| { input: "", saved: [], message: help, ok: Bool.True, workspace: empty_workspace }

submit : Model, List(Str) -> Model
submit = |model, words| {
    verb = arg(words, 0)
    if verb == "convert" {
        apply_convert(model, join_tail(words, 1))
    } else if verb == "save" and List.len(words) == 1 {
        apply_save(model)
    } else if verb == "preview" {
        apply_preview(model, words)
    } else if verb == "check" {
        apply_check(model, join_tail(words, 1))
    } else if verb == "join" {
        apply_join(model, words)
    } else if verb == "dot" {
        apply_dot(model, join_tail(words, 1))
    } else {
        { ..model, ok: Bool.False, message: "Try convert followed by text, or save on its own. ${help}" }
    }
}

join_tail : List(Str), U64 -> Str
join_tail = |words, start| Str.join_with(List.drop_first(words, start), " ")

## Invalid input is a typed error in the panel: it never crashes and it
## leaves the previous input and saved entries untouched.
apply_convert : Model, Str -> Model
apply_convert = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Enter the text to convert after convert." }
    } else if List.is_empty(words_of(text)) {
        { ..model, ok: Bool.False, message: "That text has no letters or digits to convert. Try convert Hello, World App!" }
    } else {
        base = { ..model, input: text, ok: Bool.True, message: "Converted: ${slug(text)}" }
        input_cmd = "convert ${text}"
        summary = calc_summary(text)
        label = slug(text)
        next_ws = Workspace.finish_calculation(model.workspace, label, { input: input_cmd, summary })
        { ..base, workspace: next_ws }
    }
}

apply_save : Model -> Model
apply_save = |model| {
    if model.input == "" {
        { ..model, ok: Bool.False, message: "Convert some text before saving it." }
    } else if List.contains(model.saved, model.input) {
        { ..model, ok: Bool.True, message: "Already saved: ${model.input}" }
    } else {
        { ..model, saved: List.append(model.saved, model.input), ok: Bool.True, message: "Saved: ${model.input}" }
    }
}

apply_preview : Model, List(Str) -> Model
apply_preview = |model, words| {
    max_raw = arg(words, 1)
    text = join_tail(words, 2)
    if text == "" {
        { ..model, ok: Bool.False, message: "Use preview <max-bytes> <text>." }
    } else {
        match parse_u64(max_raw) {
            Err(_) => { ..model, ok: Bool.False, message: "Enter a whole-number output byte budget for preview." }
            Ok(budget) => match AsciiWords.slug_preview(text, 4096, budget) {
                Err(_) => { ..model, ok: Bool.False, message: "Text exceeds the 4096-byte budget." }
                Ok(res) => {
                    msg = "Preview (${budget.to_str()} B): ${res.slug} | omitted words: ${res.omitted_words.to_str()}"
                    { ..model, ok: Bool.True, message: msg }
                }
            }
        }
    }
}

apply_check : Model, Str -> Model
apply_check = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Use check <text> to test ASCII identifier validity." }
    } else {
        valid = AsciiWords.is_ascii_identifier(text, 4096) ?? Bool.False
        count = AsciiWords.word_count(text, 4096) ?? 0
        verdict = if valid { "valid ASCII identifier" } else { "not an ASCII identifier" }
        { ..model, ok: Bool.True, message: "\"${text}\": ${verdict} | words: ${count.to_str()} | bytes: ${Str.count_utf8_bytes(text).to_str()}" }
    }
}

apply_join : Model, List(Str) -> Model
apply_join = |model, words| {
    sep = arg(words, 1)
    text = join_tail(words, 2)
    if sep == "" or text == "" {
        { ..model, ok: Bool.False, message: "Use join <sep> <text>." }
    } else {
        match AsciiWords.join(text, 4096, sep) {
            Err(_) => { ..model, ok: Bool.False, message: "Text exceeds the 4096-byte budget." }
            Ok(joined) => { ..model, ok: Bool.True, message: "Joined (${sep}): ${joined}" }
        }
    }
}

apply_dot : Model, Str -> Model
apply_dot = |model, text| {
    if text == "" {
        { ..model, ok: Bool.False, message: "Use dot <text>." }
    } else {
        match AsciiWords.convert(text, 4096, AsciiWords.Style.Dot) {
            Err(_) => { ..model, ok: Bool.False, message: "Text exceeds the 4096-byte budget." }
            Ok(dotted) => { ..model, ok: Bool.True, message: "dot.case: ${dotted}" }
        }
    }
}

words_of : Str -> List(Str)
words_of = |source_text| AsciiWords.split(source_text, 4096) ?? []

slug : Str -> Str
slug = |source_text| AsciiWords.format_words(words_of(source_text), AsciiWords.Style.Kebab)

calc_summary : Str -> Str
calc_summary = |source_text| {
    words = words_of(source_text)
    count = AsciiWords.word_count(source_text, 4096) ?? 0
    kebab = AsciiWords.format_words(words, AsciiWords.Style.Kebab)
    camel = AsciiWords.format_words(words, AsciiWords.Style.Camel)
    dot = AsciiWords.format_words(words, AsciiWords.Style.Dot)
    "slug=${kebab} | camel=${camel} | dot=${dot} | words=${count.to_str()}"
}

formats : Str -> List(Str)
formats = |source_text| {
    words = words_of(source_text)
    sentence = Str.join_with(List.map_with_index(words, |word, i|
        if i == 0 { AsciiWords.format_words([word], AsciiWords.Style.Title) } else { word }), " ")
    [
        "Sentence: ${sentence}",
        "Title: ${AsciiWords.format_words(words, AsciiWords.Style.Title)}",
        "camelCase: ${AsciiWords.format_words(words, AsciiWords.Style.Camel)}",
        "PascalCase: ${AsciiWords.format_words(words, AsciiWords.Style.Pascal)}",
        "snake_case: ${AsciiWords.format_words(words, AsciiWords.Style.Snake)}",
        "kebab-case: ${AsciiWords.format_words(words, AsciiWords.Style.Kebab)}",
        "SCREAMING_SNAKE: ${AsciiWords.format_words(words, AsciiWords.Style.Constant)}",
        "Slug: ${AsciiWords.format_words(words, AsciiWords.Style.Kebab)}",
    ]
}

## One panel: the converted forms for the current input, then the
## saved-entries section. Nothing is rendered before the first convert.
lines : Model -> List(Str)
lines = |model| {
    results = if model.input == "" { [] } else { formats(model.input) }
    List.concat(results, List.map(model.saved, |entry| "Saved: ${entry}"))
}

find_domain_preset : Str -> Try({ idx : U64, name : Str, text : Str, note : Str }, [NotFound])
find_domain_preset = |key| {
    trimmed = Str.trim(key)
    List.fold(domain_presets, Err(NotFound), |acc, p| match acc {
        Ok(found) => Ok(found)
        Err(_) => if p.name == trimmed or p.idx.to_str() == trimmed { Ok(p) } else { Err(NotFound) }
    })
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    if model.input == "" {
        Err(NoActive)
    } else {
        input_cmd = "convert ${model.input}"
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input_cmd => Ok(latest)
            _ => Ok({ seq: 0, label: slug(model.input), input: input_cmd, summary: calc_summary(model.input) })
        }
    }
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ ..model, input: "", ok: Bool.True, message: help })
    } else if Str.starts_with(text, "convert ") {
        payload = Str.drop_prefix(text, "convert ")
        if payload == "" or List.is_empty(words_of(payload)) {
            Err(BadState)
        } else {
            Ok({ ..model, input: payload, ok: Bool.True, message: "Converted: ${slug(payload)}" })
        }
    } else {
        Err(BadState)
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
    name = join_tail(words, 2)
    if sub == "" {
        { ..model, ok: Bool.False, message: "Use preset <1-4|name>, preset save|load|del <name>, or presets." }
    } else if sub == "save" {
        if model.input == "" {
            { ..model, ok: Bool.False, message: "Convert some text before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, "convert ${model.input}", calc_summary(model.input)) {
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
        load_named_preset(model, join_tail(words, 1))
    }
}

load_named_preset : Model, Str -> Model
load_named_preset = |model, key| {
    match find_domain_preset(key) {
        Ok(p) => {
            applied = apply_convert(model, p.text)
            { ..applied, message: "Preset ${p.idx.to_str()} (${p.name}): ${slug(p.text)}" }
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
            Err(NoActive) => { ..model, ok: Bool.False, message: "Convert some text before pinning a slot." }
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
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.label} (${entry.summary})." }
                } else {
                    next_ws = Workspace.pin_slot_b(model.workspace, entry)
                    { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.label} (${entry.summary})." }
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
                    msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${restored.input}." }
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
                    msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${restored.input}." }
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
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} (${e.summary})"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        extra = match (ws.slot_a, ws.slot_b) {
            (Pinned(ea), Pinned(eb)) => {
                len_a = Str.count_utf8_bytes(ea.label)
                len_b = Str.count_utf8_bytes(eb.label)
                same = if ea.label == eb.label { "identical slug" } else { "different slugs" }
                " | Slug bytes: ${len_a.to_str()} vs ${len_b.to_str()} (${same})"
            }
            _ => ""
        }
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}${extra}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two conversions." }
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

## Canonical snapshot: empty when untouched; otherwise ws1\n... encoding
## active input, saved entries, presets, history, pinned slots, and undo/redo.
snapshot : Model -> Str
snapshot = |model| {
    if model.input == "" and List.is_empty(model.saved) and is_empty_ws(model.workspace) {
        ""
    } else {
        encode_ws_snapshot(model.input, model.saved, model.workspace)
    }
}

restore : Str -> Model
restore = |text| {
    if text == "" {
        init(0)
    } else if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "saved ") or Str.starts_with(text, "input ") {
        restore_legacy(text)
    } else {
        init(0)
    }
}

restore_legacy : Str -> Model
restore_legacy = |text| {
    step = |model, line| {
        words = Str.split_on(line, " ")
        rest = join_tail(words, 1)
        if arg(words, 0) == "saved" and rest != "" {
            { ..model, saved: List.append(model.saved, rest) }
        } else if arg(words, 0) == "input" and rest != "" {
            { ..model, input: rest }
        } else {
            model
        }
    }
    done = List.fold(Str.split_on(text, "\n"), init(0), step)
    if done.input == "" and List.is_empty(done.saved) {
        init(0)
    } else {
        { ..done, message: help, ok: Bool.True }
    }
}

encode_ws_snapshot : Str, List(Str), Workspace.State -> Str
encode_ws_snapshot = |active_input, saved, ws| {
    header = [
        "ws1",
        "state\t${pct_encode(active_input)}",
        "caps\t${ws.history_cap.to_str()}\t${ws.undo_cap.to_str()}\t${ws.next_seq.to_str()}",
        "active\t${pct_encode(ws.active.input)}\t${pct_encode(ws.active.summary)}",
    ]
    saved_lines = List.map(saved, |item| "saved\t${pct_encode(item)}")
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
        List.concat(List.concat(header, saved_lines), preset_lines),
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
            input: "",
            saved: [],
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
                        Ok(inp) => { ..acc, input: inp, saw_state: Bool.True }
                        Err(_) => { ..acc, ok: Bool.False }
                    }
                } else if tag == "saved" and List.len(cols) == 2 {
                    match pct_decode(arg(cols, 1)) {
                        Ok(item) => { ..acc, saved: List.append(acc.saved, item) }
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
            Ok({ input: parsed.input, saved: parsed.saved, message: help, ok: Bool.True, workspace: parsed.ws })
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

## 1. Golden worked example slug.
expect slug("Hello, World App!") == "hello-world-app"
## 2. camelCase conversion.
expect List.contains(formats("Hello, World App!"), "camelCase: helloWorldApp")
## 3. SCREAMING_SNAKE conversion.
expect List.contains(formats("Hello, World App!"), "SCREAMING_SNAKE: HELLO_WORLD_APP")
## 4. Camel humps and mixed separators.
expect List.contains(formats("helloWorldApp"), "Slug: hello-world-app") and List.contains(formats("already_snake-case 42"), "snake_case: already_snake_case_42")
## 5. Invalid convert inputs leave previous state untouched.
expect !update(init(0), 1, "convert").ok and !update(init(0), 1, "convert !!!").ok and update(init(0), 1, "convert !!!").input == ""
## 6. Save refuses empty input and deduplicates repeats.
expect {
    empty_save = update(init(0), 1, "save")
    m1 = update(init(0), 1, "convert Hello, World App!")
    s1 = update(m1, 1, "save")
    s2 = update(s1, 1, "save")
    !empty_save.ok and s1.ok and s1.saved == ["Hello, World App!"] and s2.saved == ["Hello, World App!"]
}
## 7. id-text-tools slug preview with omitted word count.
expect {
    r = update(init(0), 1, "preview 12 HTTPServer2Mode")
    r.ok and Str.contains(r.message, "http-server2") and Str.contains(r.message, "omitted words: 1")
}
## 8. id-text-tools identifier check, dot.case, and custom join separator.
expect {
    c1 = update(init(0), 1, "check _valid_id9")
    c2 = update(init(0), 1, "check 9bad")
    d = update(init(0), 1, "dot HTTPServer2Mode")
    j = update(init(0), 1, "join / helloWorld_42")
    c1.ok and Str.contains(c1.message, "valid ASCII identifier") and
        c2.ok and Str.contains(c2.message, "not an ASCII identifier") and
        d.ok and d.message == "dot.case: http.server2.mode" and
        j.ok and j.message == "Joined (/): hello/world/42"
}
## 9. Built-in domain presets by number and name.
expect {
    p1 = update(init(0), 1, "preset 1")
    p2 = update(init(0), 1, "preset http")
    pl = update(p2, 1, "presets")
    p1.ok and p1.input == "Hello, World App!" and
        p2.ok and p2.input == "HTTPServer2Mode" and
        pl.ok and Str.contains(pl.message, "greeting") and Str.contains(pl.message, "api")
}
## 10. Unknown preset fails cleanly.
expect !update(init(0), 1, "preset missing").ok
## 11. User-saved preset lifecycle: save, load, delete.
expect {
    m1 = update(init(0), 1, "convert My Custom Title")
    m2 = update(m1, 1, "preset save blog")
    m3 = update(m2, 1, "convert Another One")
    m4 = update(m3, 1, "preset load blog")
    m5 = update(m4, 1, "preset del blog")
    m2.ok and m4.ok and m4.input == "My Custom Title" and m5.ok and List.is_empty(Workspace.list_presets(m5.workspace))
}
## 12. Undo and redo restore active input cleanly.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "convert HTTPServer2Mode")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    ue = update(u0, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and u1.input == "Hello, World App!" and u0.ok and u0.input == "" and !ue.ok and
        r1.ok and r1.input == "Hello, World App!" and r2.ok and r2.input == "HTTPServer2Mode"
}
## 13. Bounded history ring lists newest first and clears without resetting seq.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "convert HTTPServer2Mode")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    m3 = update(h2, 1, "convert Third One")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        m3.workspace.next_seq == 4
}
## 14. Pinned side-by-side comparison reports identical vs different slugs.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "convert helloWorldApp")
    m4 = update(m3, 1, "pin")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and Str.contains(cmp.message, "identical slug")
}
## 15. Pin clear and empty compare.
expect {
    m1 = update(update(init(0), 1, "convert Hello World"), 1, "pin a")
    cleared = update(m1, 1, "pin clear")
    cmp = update(cleared, 1, "compare")
    cleared.ok and !cmp.ok and Str.contains(cmp.message, "Nothing pinned")
}
## 16. Structured exports: csv, md, json, graph match Workspace helpers.
expect {
    m1 = update(init(0), 1, "convert Hello, World App!")
    m2 = update(m1, 1, "preset save hello")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:case-slug-convert:preset:hello\t")
}
## 17. Legacy snapshot compatibility for saved/input lines.
expect {
    recovered = restore("saved Hello, World App!\ninput Hello, World App!")
    recovered.input == "Hello, World App!" and recovered.saved == ["Hello, World App!"]
}
## 18. Canonical ws1 snapshot round-trip preserves saved entries, presets, history, and slots.
expect {
    m1 = update(init(0), 1, "convert HTTPServer2Mode")
    m2 = update(m1, 1, "save")
    m3 = update(m2, 1, "preset save srv")
    m4 = update(m3, 1, "pin a")
    m5 = update(m4, 1, "convert GetUserProfileV2")
    m6 = update(m5, 1, "pin b")
    snap = snapshot(m6)
    restored = restore(snap)
    Str.starts_with(snap, "ws1\n") and restored.input == "GetUserProfileV2" and
        restored.saved == ["HTTPServer2Mode"] and restored.workspace == m6.workspace
}
## 19. Malformed snapshots fall back cleanly to init(0).
expect {
    restore("junk payload") == init(0) and
        restore("ws1\nstate\tHello") == init(0) and
        restore("ws1\nbad\trow") == init(0)
}
## 20. Escape-free ASCII view (no 0x1B, <= 78 cols) across views and records.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "preset 1")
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
        Str.contains(records(m1), "hello-world-app") and
        Str.contains(view(m1), "Text Case & Slug Converter")
}
