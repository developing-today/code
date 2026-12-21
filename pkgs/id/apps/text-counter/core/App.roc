import kit.Commands
import kit.Panel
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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 4000) {
    TooLong => { ..model, ok: Bool.False, extra_lines: [], message: "Use at most 4000 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, extra_lines: [], message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, extra_lines: [], message: "Count pasted text with count followed by the text. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => dispatch_submit(model, words)
}

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
}

title = "Text Counter"
app_id = "text-counter"
help = "Enter count followed by your text to count its words, characters and sentences."
workspace_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
}

example : Model -> Model
example = |model| apply(model, ["count", "The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog.", "The", "dog", "was", "not", "amused."])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match arg(words, 0) {
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" => handle_compare(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    _ => apply(model, words)
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    if arg(words, 0) != "count" {
        { ..model, ok: Bool.False, extra_lines: [], message: "Try count followed by the text to analyse." }
    } else if List.len(words) < 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Enter some text after count." }
    } else {
        next = { ..model, words: List.drop_first(words, 1), ok: Bool.True, extra_lines: [], message: "Counted the text below." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = snapshot(next)
    summary = summary_text(next)
    ws1 = Workspace.commit(prev.workspace, { input, summary })
    ws2 = Workspace.record_entry(ws1, input, input, summary)
    { ..next, workspace: ws2, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        words = Str.split_on(workspace.active.input, " ")
        if arg(words, 0) == "count" and List.len(words) >= 2 {
            { ..model, words: List.drop_first(words, 1), workspace, ok: Bool.True, extra_lines: [], message: msg }
        } else {
            { ..init(0), workspace, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "save" {
        current = snapshot(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, current, summary_text(model)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, extra_lines: [], message: "Enter a preset name after preset save." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Saved preset ${Str.trim(name)}." }
            }
        }
    } else if sub == "load" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset load <name>" }
        } else {
            match Workspace.load_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => apply_workspace_snapshot(model, workspace, "Loaded preset ${Str.trim(name)}.")
            }
        }
    } else if sub == "del" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset del <name>" }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Deleted preset ${Str.trim(name)}." }
            }
        }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." }
    }
}

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use presets with no arguments." }
    } else {
        saved = Workspace.list_presets(model.workspace)
        if List.is_empty(saved) {
            { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: "Use preset save <name> to save the current calculation." }
        } else {
            rows = List.map(saved, |p| "${p.name}: ${p.input} -> ${p.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(saved))} saved preset(s)." }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        if List.is_empty(recent) {
            { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: "Run a calculation to record history." }
        } else {
            rows = List.map(recent, |e| "#${U64.to_str(e.seq)} ${e.input} -> ${e.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(recent))} history entry(ies), newest first." }
        }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        workspace = Workspace.clear_history(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared history." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use history or history clear." }
    }
}

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| {
    recent = Workspace.recent_entries(model.workspace)
    match List.get(recent, 0) {
        Ok(latest) if latest.input == current => latest
        _ => { seq: 0, label: current, input: current, summary }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a or pin b." }
    } else {
        current = snapshot(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }
        } else {
            entry = active_entry(model, current, summary_text(model))
            if slot == "a" {
                workspace = Workspace.pin_slot_a(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }
            } else {
                workspace = Workspace.pin_slot_b(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }
            }
        }
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: (empty)"
    Pinned(e) => "Slot ${label}: #${U64.to_str(e.seq)} ${e.input} -> ${e.summary}"
}

handle_compare : Model, List(Str) -> Model
handle_compare = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
    } else {
        ws = model.workspace
        row_a = format_slot("A", ws.slot_a)
        row_b = format_slot("B", ws.slot_b)
        if Workspace.has_comparison(ws) {
            diff_line = match (ws.slot_a, ws.slot_b) {
                (Pinned(a), Pinned(b)) => if a.input == b.input { "Comparison: Same input" } else { "Comparison: Different inputs" }
                _ => "Comparison: Incomplete"
            }
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b, diff_line], message: "Comparing pinned slots A and B." }
        } else {
            { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use undo with no arguments." }
    } else {
        match Workspace.undo(model.workspace) {
            Err(NothingToUndo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to undo." }
            Ok(workspace) => {
                msg = if workspace.active.input == "" { "Undid to empty state." } else { "Undid to ${workspace.active.input}." }
                apply_workspace_snapshot(model, workspace, msg)
            }
        }
    }
}

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use redo with no arguments." }
    } else {
        match Workspace.redo(model.workspace) {
            Err(NothingToRedo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to redo." }
            Ok(workspace) => {
                msg = if workspace.active.input == "" { "Redid to empty state." } else { "Redid to ${workspace.active.input}." }
                apply_workspace_snapshot(model, workspace, msg)
            }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
    } else {
        match arg(words, 1) {
            "csv" => {
                out = Workspace.to_csv(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as CSV." }
            }
            "md" => {
                out = Workspace.to_markdown(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as Markdown." }
            }
            "json" => {
                out = Workspace.to_json(model.workspace)
                { ..model, ok: Bool.True, extra_lines: Str.split_on(out, "\n"), message: "Exported workspace as JSON." }
            }
            "graph" => {
                out = Workspace.to_graph_records(model.workspace, app_id)
                rows = if out == "" { ["(no graph records)"] } else { Str.split_on(out, "\n") }
                { ..model, ok: Bool.True, extra_lines: rows, message: "Exported workspace as ID-graph records." }
            }
            _ => { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
        }
    }
}

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        count = List.len(model.words)
        chars = List.fold(model.words, 0, |sum, word| sum + Str.count_utf8_bytes(word)) + (count - 1)
        sentences : U64
        sentences = List.fold(model.words, 0, |sum, word| sum + if ends_sentence(word) { 1 } else { 0 })
        top = top_word(model.words)
        [
            "Words: ${count.to_str()}",
            "Characters: ${chars.to_str()}",
            "Sentences: ${sentences.to_str()}",
            "Paragraphs: 1",
            "Lines: 1",
            "Reading time: ${decimal1(count * 3)} seconds at 200 wpm",
            "Speaking time: ${decimal1(count * 4)} seconds at 150 wpm",
            "Top word: ${top.word} (${top.count.to_str()})",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| Str.join_with(calc_lines(m), " | ")

## Words are the whitespace-separated tokens of the submitted line; the
## character count restores the single spaces between them.
lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model)
    }
}

ends_sentence : Str -> Bool
ends_sentence = |word| match List.last(Str.to_utf8(word)) {
    Ok(b) => b == 46 or b == 33 or b == 63
    Err(_) => Bool.False
}

## Normalise a token for frequency counting: ASCII-lowercase it and strip
## trailing sentence punctuation, so "Dog." and "dog" count together.
clean : Str -> Str
clean = |word| {
    bytes = List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(drop_trailing_punct(bytes))
}

drop_trailing_punct : List(U8) -> List(U8)
drop_trailing_punct = |bytes| match List.last(bytes) {
    Ok(b) => if b == 46 or b == 44 or b == 33 or b == 63 or b == 59 or b == 58 { drop_trailing_punct(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => bytes
}

top_word : List(Str) -> { word : Str, count : U64 }
top_word = |words| {
    entries = List.fold(words, [], |acc, word| bump(acc, clean(word)))
    List.fold(entries, { word: "", count: 0 }, |best, entry| if entry.count > best.count { entry } else { best })
}

bump : List({ word : Str, count : U64 }), Str -> List({ word : Str, count : U64 })
bump = |entries, word| {
    if List.any(entries, |entry| entry.word == word) {
        List.map(entries, |entry| if entry.word == word { { ..entry, count: entry.count + 1 } } else { entry })
    } else {
        List.append(entries, { word, count: 1 })
    }
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

snapshot : Model -> Str
snapshot = |model| if List.is_empty(model.words) { "" } else { Str.concat("count ", Str.join_with(model.words, " ")) }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "count ") { update(init(0), 1, text) } else { init(0) }

## Oracles: the fixture paragraph counted by hand (14 words, 68 characters
## including the 13 spaces, 2 sentences, "the" three times), 200 wpm
## reading and 150 wpm speaking rates, and round-trip equality.
expect lines(example(init(0))) == ["Words: 14", "Characters: 68", "Sentences: 2", "Paragraphs: 1", "Lines: 1", "Reading time: 4.2 seconds at 200 wpm", "Speaking time: 5.6 seconds at 150 wpm", "Top word: the (3)"]
expect lines(update(init(0), 1, "count One")) == ["Words: 1", "Characters: 3", "Sentences: 0", "Paragraphs: 1", "Lines: 1", "Reading time: 0.3 seconds at 200 wpm", "Speaking time: 0.4 seconds at 150 wpm", "Top word: one (1)"]
expect !update(init(0), 1, "count").ok
expect !update(init(0), 1, "tally some words").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "Top word: the (3)")
expect Str.contains(view(example(init(0))), "Text Counter")

## Workspace oracle: presets save/load/list/del and legacy snapshot round-trip.
expect {
    m1 = update(init(0), 1, "count Hello world!")
    m2 = update(m1, 1, "preset save greet")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "presets")
    m5 = update(m4, 1, "preset load greet")
    m6 = update(m5, 1, "preset del greet")
    m7 = update(m6, 1, "presets")
    m2.ok and m5.ok and snapshot(m5) == "count Hello world!"
        and List.any(lines(m4), |l| Str.contains(l, "greet:"))
        and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
        and lines(m7) == ["No saved presets."]
        and !update(m6, 1, "preset load greet").ok
        and restore("count The quick brown fox jumps over the lazy dog. The dog was not amused.") == example(init(0))
}

## Workspace oracle: history newest-first, clear, A/B pin and compare.
expect {
    m1 = update(init(0), 1, "count Hello world!")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    List.len(lines(h)) == 2
        and Str.contains(arg(lines(h), 0), "#2 count The quick brown fox")
        and Str.contains(arg(lines(h), 1), "#1 count Hello world!")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Different inputs"))
        and cleared.ok and lines(update(cleared, 1, "history")) == ["No history entries."]
}

## Workspace oracle: undo/redo restores active calculation fields and handles empty stacks.
expect {
    m1 = update(init(0), 1, "count Hello world!")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "count Hello world!"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "count Hello world!"
        and r2.ok and snapshot(r2) == snapshot(example(init(0)))
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save sample")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:text-counter:preset:sample")
}
