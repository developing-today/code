import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import util.WorkspaceLine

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
stdio_view = |model| {
    raw_lines = if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n")))
    } else {
        Str.split_on(Panel.text(panel(model)), "\n")
    }
    format_ascii_lines(raw_lines, 78)
}

records : Model -> Str
records = |model| Panel.records(panel(model))

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 300, "Dose a pool. ${help} ${workspace_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| match apply_workspace(model, words) {
    Handled(next) => next
    NotWorkspace => apply(model, words)
}

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Pool Chemistry Calculator"
app_id = "pool-chemistry"
help = "Enter dose 30000 10 30 for a 30000 litre pool raising free chlorine from 1.0 to 3.0 ppm (tenths)."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| { words: [], message: help, ok: Bool.True, workspace: empty_workspace }

example : Model -> Model
example = |model| apply(model, ["dose", "30000", "10", "30"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    if Commands.arg(words, 0) != "dose" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Try dose 30000 10 30: litres, current chlorine in tenths of a ppm, target in tenths." }
    } else if num_ok(Commands.arg(words, 1), 100, 1000000) and num_ok(Commands.arg(words, 2), 0, 100) and num_ok(Commands.arg(words, 3), 0, 100) {
        base = { words, ok: Bool.True, message: "Dose calculated.", workspace: model.workspace }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    } else {
        { ..model, ok: Bool.False, message: "Use 100 to 1000000 litres and chlorine levels of 0.0 to 10.0 ppm, in tenths." }
    }
}

## Pure chlorine needed is volume in litres times the ppm rise in
## milligrams per litre: litres * delta_tenths / 10 gives milligrams.
## Calcium hypochlorite is 65 percent available chlorine, so the dose
## in grams is the pure milligrams times 100 / 65 / 1000, rounded to
## the nearest gram.
lines : Model -> List(Str)
lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        litres = num(Commands.arg(model.words, 1))
        current = num(Commands.arg(model.words, 2))
        target = num(Commands.arg(model.words, 3))
        if target <= current {
            [
                "Free chlorine to add: 0.0 ppm",
                "Calcium hypochlorite (65%): 0 g",
                "No dose needed: the current level already meets the target.",
                "Safety: never mix chlorine products; add chemicals to water, never water to chemicals.",
            ]
        } else {
            delta = target - current
            pure_mg = litres * delta / 10
            dose = (pure_mg * 100 / 65 + 500) / 1000
            [
                "Free chlorine to add: ${decimal1(delta)} ppm",
                "Calcium hypochlorite (65%): ${dose.to_str()} g",
                "Dissolve in a bucket of pool water and spread around the deep end with the pump running.",
                "Safety: never mix chlorine products; add chemicals to water, never water to chemicals.",
            ]
        }
    }
}

calc_label : Model -> Str
calc_label = |m| {
    if List.is_empty(m.words) {
        ""
    } else {
        litres = num(Commands.arg(m.words, 1))
        current = num(Commands.arg(m.words, 2))
        target = num(Commands.arg(m.words, 3))
        "${litres.to_str()}L ${decimal1(current)}->${decimal1(target)}ppm"
    }
}

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| Str.join_with(m.words, " ")

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ words: [], message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        if Commands.arg(words, 0) != "dose" or List.len(words) != 4 {
            Err(BadState)
        } else if num_ok(Commands.arg(words, 1), 100, 1000000) and num_ok(Commands.arg(words, 2), 0, 100) and num_ok(Commands.arg(words, 3), 0, 100) {
            Ok({ words, ok: Bool.True, message: "Dose calculated.", workspace: model.workspace })
        } else {
            Err(BadState)
        }
    }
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
apply_workspace = |model, words| WorkspaceLine.apply(model, words, app_id, { snapshot: legacy_snapshot, summary: calc_summary, active: active_entry, replay: apply_domain_only, compare: compare_slots })

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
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
snapshot_body = |m| {
    legacy = legacy_snapshot(m)
    if legacy == "" and Workspace.is_pristine(m.workspace) {
        ""
    } else if legacy != "" and Workspace.is_single_calculation(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "dose ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |command, ws| Workspace.encode_lines(command, ws)

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| match Workspace.decode_lines(text, empty_workspace) {
    Ok(saved) => match apply_domain_only(init(0), saved.command) {
        Ok(domain) => Ok({ ..domain, workspace: saved.state })
        Err(_) => Err(BadSnapshot)
    }
    Err(_) => Err(BadSnapshot)
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 9 {
            List.append(out, 32)
        } else if b >= 32 and b <= 126 {
            List.append(out, b)
        } else if b >= 128 {
            List.append(out, 63)
        } else {
            out
        }
    })
    Str.from_utf8_lossy(bytes)
}

chunk_ascii : List(U8), U64, List(Str) -> List(Str)
chunk_ascii = |bytes, width, acc| {
    len = List.len(bytes)
    if len == 0 {
        acc
    } else if len <= width {
        List.append(acc, Str.from_utf8_lossy(bytes))
    } else {
        head = List.sublist(bytes, { start: 0, len: width })
        tail = List.drop_first(bytes, width)
        chunk_ascii(tail, width, List.append(acc, Str.from_utf8_lossy(head)))
    }
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |raw_line, max_cols| {
    clean = sanitize_ascii(raw_line)
    if Str.count_utf8_bytes(clean) <= max_cols {
        [clean]
    } else {
        tokens = List.fold(Str.split_on(clean, " "), [], |acc, word| {
            if Str.count_utf8_bytes(word) <= max_cols {
                List.append(acc, word)
            } else {
                List.concat(acc, chunk_ascii(Str.to_utf8(word), max_cols, []))
            }
        })
        folded = List.fold(tokens, { out: [], cur: "" }, |st, tok| {
            cur_len = Str.count_utf8_bytes(st.cur)
            tok_len = Str.count_utf8_bytes(tok)
            if cur_len == 0 {
                { ..st, cur: tok }
            } else if cur_len + 1 + tok_len <= max_cols {
                { ..st, cur: "${st.cur} ${tok}" }
            } else {
                { out: List.append(st.out, st.cur), cur: tok }
            }
        })
        if folded.cur == "" and List.is_empty(folded.out) {
            [""]
        } else if folded.cur == "" {
            folded.out
        } else {
            List.append(folded.out, folded.cur)
        }
    }
}

format_ascii_lines : List(Str), U64 -> Str
format_ascii_lines = |raw_lines, max_cols| {
    wrapped = List.fold(raw_lines, [], |acc, line| List.concat(acc, wrap_ascii_line(line, max_cols)))
    Str.join_with(wrapped, "\n")
}

is_ascii_78 : Str -> Bool
is_ascii_78 = |text| {
    bytes_ok = List.all(Str.to_utf8(text), |b| b == 10 or (b >= 32 and b <= 126))
    lines_ok = List.all(Str.split_on(text, "\n"), |line| Str.count_utf8_bytes(line) <= 78)
    bytes_ok and lines_ok
}

## Oracles: the filed fixture by hand — 30000 litres raised by
## 2.0 ppm needs 30000 * 2 = 60000 mg = 60 g of pure chlorine; at
## 65 percent available chlorine that is 60 * 100 / 65 = 92 g of
## calcium hypochlorite, rounded to the nearest gram.
expect lines(example(init(0))) == ["Free chlorine to add: 2.0 ppm", "Calcium hypochlorite (65%): 92 g", "Dissolve in a bucket of pool water and spread around the deep end with the pump running.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect lines(update(init(0), 1, "dose 10000 20 20")) == ["Free chlorine to add: 0.0 ppm", "Calcium hypochlorite (65%): 0 g", "No dose needed: the current level already meets the target.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect !update(init(0), 1, "dose 99 10 30").ok
expect !update(init(0), 1, "dose 30000 10 101").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "92 g")
expect Str.contains(view(example(init(0))), "Pool Chemistry Calculator")

## Additional domain validation and workspace oracles.
expect !update(init(0), 1, "dose 1000001 10 30").ok
expect !update(init(0), 1, "dose 30000 10").ok
expect lines(update(init(0), 1, "dose 15000 30 10")) == ["Free chlorine to add: 0.0 ppm", "Calcium hypochlorite (65%): 0 g", "No dose needed: the current level already meets the target.", "Safety: never mix chlorine products; add chemicals to water, never water to chemicals."]
expect snapshot_body(example(init(0))) == "dose 30000 10 30"
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save backyard")
    m3 = update(m2, 1, "dose 10000 10 20")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load backyard")
    m6 = update(m5, 1, "preset del backyard")
    m2.ok and m4.ok and Str.contains(m4.message, "backyard") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace)) and
        !update(m6, 1, "preset load backyard").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dose 10000 10 20")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    m3 = update(h2, 1, "dose 50000 5 25")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty") and m3.workspace.next_seq == 4
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "dose 10000 20 20")
    m4 = update(m3, 1, "pin b")
    m5 = update(m4, 1, "history clear")
    cmp = update(m5, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "92 g") and Str.contains(cmp.message, "0 g") and
        !update(init(0), 1, "compare").ok and !update(m2, 1, "compare").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "dose 10000 10 20")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2) and
        !update(u0, 1, "undo").ok and !update(r2, 1, "redo").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save backyard")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:pool-chemistry:preset:backyard\t") and
        !update(m2, 1, "export yaml").ok
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save backyard")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "dose 10000 10 20")
    m5 = update(m4, 1, "pin b")
    restored = restore_body(snapshot_body(m5))
    Str.starts_with(snapshot_body(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
expect {
    restore_body("ws1\nbad") == init(0) and
        restore_body("ws1\nstate\t%ZZ\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore_body("ws1\nstate\tdose 5 10 30\ncaps\t32\t64\t1\nactive\t\t") == init(0) and
        restore_body("ws1\nstate\t\ncaps\t32\t64\t0\nactive\t\t") == init(0) and
        restore_body("unknown") == init(0)
}
expect {
    m0 = init(0)
    m1 = example(m0)
    m2 = update(m1, 1, "help")
    m3 = update(m1, 1, "preset save backyard")
    m4 = update(m3, 1, "export md")
    m5 = update(m3, 1, "export json")
    m6 = update(m3, 1, "pin a")
    m7 = update(m6, 1, "dose 10000 20 20")
    m8 = update(m7, 1, "pin b")
    m9 = update(m8, 1, "compare")
    List.all([m0, m1, m2, m4, m5, m9], |m| is_ascii_78(stdio_view(m)))
}
expect {
    esc_text = Str.from_utf8_lossy([27, 91, 51, 49, 109, 112, 111, 111, 108, 195, 169])
    clean = sanitize_ascii(esc_text)
    !List.contains(Str.to_utf8(clean), 27) and List.all(Str.to_utf8(clean), |b| b >= 32 and b <= 126)
}
