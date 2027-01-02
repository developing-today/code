import util.Workspace
import util.WorkspaceCommands
import util.WorkspaceLine
import util.WorkspaceModes
import util.WorkspaceView

Consumer := {}.{}

# Stable sequence selections do not move to a new result after eviction.
expect {
    first = Workspace.record_entry(Workspace.initial(2), "first", "1", "one")
    second = Workspace.record_entry(first, "second", "2", "two")
    match Workspace.pin_recent(second, SlotA, 1) {
        Ok(left) => {
            latest = Workspace.record_entry(left, "third", "3", "three")
            match Workspace.pin_recent(latest, SlotB, 2) {
                Ok(both) =>
                    both.slot_a == Pinned({ seq: 1, label: "first", input: "1", summary: "one" })
                        and both.slot_b == Pinned({ seq: 2, label: "second", input: "2", summary: "two" })
                        and Workspace.pin_recent(both, SlotB, 1) == Err(HistoryEntryNotFound)
                        and Workspace.pin_recent(Workspace.clear_history(both), SlotA, 3) == Err(HistoryEntryNotFound)
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}

# Oracle: initial workspace starts empty, with no presets, history, slots, or undo/redo entries.
expect {
    ws = Workspace.initial(4)
    ws.active.input == "" and
        ws.active.summary == "" and
        ws.history_cap == 4 and
        ws.next_seq == 1 and
        List.len(Workspace.list_presets(ws)) == 0 and
        List.len(Workspace.recent_entries(ws)) == 0 and
        !Workspace.has_comparison(ws) and
        !Workspace.can_undo(ws) and
        !Workspace.can_redo(ws) and
        Workspace.to_graph_records(ws, "calc") == ""
}

# Oracle: preset CRUD preserves unique names, trims outer ASCII whitespace, updates duplicates
# in place without reordering, refuses blank names, and deletes cleanly.
expect {
    ws0 = Workspace.initial(8)
    blank_rejected =
        Workspace.save_preset(ws0, "", "1+1", "2") == Err(EmptyPresetName) and
        Workspace.save_preset(ws0, "   \t\n ", "1+1", "2") == Err(EmptyPresetName)
    missing_rejected =
        Workspace.load_preset(ws0, "missing") == Err(PresetNotFound) and
        Workspace.delete_preset(ws0, "missing") == Err(PresetNotFound)
    flow_ok = match Workspace.save_preset(ws0, " alpha ", "1+1", "2") {
        Err(_) => Bool.False
        Ok(ws1) => match Workspace.save_preset(ws1, "beta", "2+2", "4") {
            Err(_) => Bool.False
            Ok(ws2) => match Workspace.save_preset(ws2, "alpha", "10+5", "15") {
                Err(_) => Bool.False
                Ok(ws3) => {
                    presets = Workspace.list_presets(ws3)
                    in_place_update =
                        List.len(presets) == 2 and
                        (List.get(presets, 0) ?? { name: "", input: "", summary: "" }) == { name: "alpha", input: "10+5", summary: "15" } and
                        (List.get(presets, 1) ?? { name: "", input: "", summary: "" }) == { name: "beta", input: "2+2", summary: "4" }
                    load_and_delete = match Workspace.load_preset(ws3, " alpha ") {
                        Err(_) => Bool.False
                        Ok(loaded) =>
                            loaded.active == { input: "10+5", summary: "15" } and
                            Workspace.can_undo(loaded) and
                            !Workspace.can_redo(loaded) and
                            match Workspace.delete_preset(loaded, "alpha") {
                                Err(_) => Bool.False
                                Ok(deleted) =>
                                    List.len(Workspace.list_presets(deleted)) == 1 and
                                    Workspace.load_preset(deleted, "alpha") == Err(PresetNotFound) and
                                    Workspace.delete_preset(deleted, "alpha") == Err(PresetNotFound)
                            }
                    }
                    in_place_update and load_and_delete
                }
            }
        }
    }
    blank_rejected and missing_rejected and flow_ok
}

# Oracle (property): recording N entries into a ring buffer of cap C always preserves
# len <= C, monotonic seq numbers, newest-first order in recent_entries, and exact eviction.
record_n : Workspace.State, U64, U64 -> Bool
record_n = |ws, current, total| {
    if current > total {
        expected_len = if total < ws.history_cap { total } else { ws.history_cap }
        recent = Workspace.recent_entries(ws)
        order_ok = check_descending_seq(recent, total)
        List.len(recent) == expected_len and
            ws.next_seq == total + 1 and
            order_ok
    } else {
        label = "step-${U64.to_str(current)}"
        next = Workspace.record_entry(ws, label, U64.to_str(current), "ok")
        recent = Workspace.recent_entries(next)
        cap_ok = List.len(recent) <= next.history_cap
        head_ok = match List.get(recent, 0) {
            Ok(top) => top.seq == current and top.label == label
            Err(_) => next.history_cap == 0
        }
        if cap_ok and head_ok {
            record_n(next, current + 1, total)
        } else {
            Bool.False
        }
    }
}

check_descending_seq : List(Workspace.Entry), U64 -> Bool
check_descending_seq = |entries, expected_head|
    List.fold(entries, { ok: Bool.True, expected: expected_head }, |acc, entry| {
        if acc.ok and entry.seq == acc.expected {
            { ok: Bool.True, expected: if acc.expected > 0 { acc.expected - 1 } else { 0 } }
        } else {
            { ok: Bool.False, expected: acc.expected }
        }
    }).ok

expect record_n(Workspace.initial(0), 1, 10)
expect record_n(Workspace.initial(1), 1, 12)
expect record_n(Workspace.initial(3), 1, 25)
expect record_n(Workspace.initial(7), 1, 20)

# Oracle: clear_history empties entries without resetting monotonic seq or pinned slots.
expect {
    ws1 = Workspace.record_entry(Workspace.initial(3), "first", "a", "1")
    ws2 = Workspace.record_entry(ws1, "second", "b", "2")
    entry_a = List.get(Workspace.recent_entries(ws2), 1) ?? { seq: 0, label: "", input: "", summary: "" }
    pinned = Workspace.pin_slot_a(ws2, entry_a)
    cleared = Workspace.clear_history(pinned)
    resumed = Workspace.record_entry(cleared, "third", "c", "3")
    List.len(Workspace.recent_entries(cleared)) == 0 and
        cleared.next_seq == 3 and
        cleared.slot_a == Pinned(entry_a) and
        (List.get(Workspace.recent_entries(resumed), 0) ?? { seq: 0, label: "", input: "", summary: "" }).seq == 3
}

# Oracle: comparison slots A and B are strictly isolated from each other and from history mutations.
expect {
    entry_a : Workspace.Entry
    entry_a = { seq: 10, label: "baseline", input: "x=1", summary: "100" }
    entry_b : Workspace.Entry
    entry_b = { seq: 11, label: "candidate", input: "x=2", summary: "200" }
    entry_a2 : Workspace.Entry
    entry_a2 = { seq: 12, label: "revised", input: "x=3", summary: "300" }
    ws0 = Workspace.initial(2)
    only_a = Workspace.pin_slot_a(ws0, entry_a)
    only_b = Workspace.pin_slot_b(ws0, entry_b)
    both = Workspace.pin_slot_b(only_a, entry_b)
    updated_a = Workspace.pin_slot_a(both, entry_a2)
    cleared = Workspace.clear_slots(updated_a)
    !Workspace.has_comparison(ws0) and
        !Workspace.has_comparison(only_a) and
        only_a.slot_b == Empty and
        !Workspace.has_comparison(only_b) and
        only_b.slot_a == Empty and
        Workspace.has_comparison(both) and
        updated_a.slot_a == Pinned(entry_a2) and
        updated_a.slot_b == Pinned(entry_b) and
        !Workspace.has_comparison(cleared) and
        cleared.slot_a == Empty and
        cleared.slot_b == Empty
}

# Oracle: undo/redo restores exact snapshots, rejects empty stacks, respects undo_cap,
# and clears the redo stack on any new commit.
expect {
    ws0 = Workspace.with_caps({ input: "s0", summary: "0" }, 4, 2)
    empty_errs =
        Workspace.undo(ws0) == Err(NothingToUndo) and
        Workspace.redo(ws0) == Err(NothingToRedo)
    ws1 = Workspace.commit(ws0, { input: "s1", summary: "1" })
    ws2 = Workspace.commit(ws1, { input: "s2", summary: "2" })
    ws3 = Workspace.commit(ws2, { input: "s3", summary: "3" })
    cap_ok = List.len(ws3.undo_stack) == 2
    branch_ok = match Workspace.undo(ws3) {
        Err(_) => Bool.False
        Ok(u1) =>
            u1.active == { input: "s2", summary: "2" } and
            Workspace.can_undo(u1) and
            Workspace.can_redo(u1) and
            match Workspace.undo(u1) {
                Err(_) => Bool.False
                Ok(u2) =>
                    u2.active == { input: "s1", summary: "1" } and
                    !Workspace.can_undo(u2) and
                    Workspace.undo(u2) == Err(NothingToUndo) and
                    match Workspace.redo(u2) {
                        Err(_) => Bool.False
                        Ok(r1) => {
                            forked = Workspace.commit(r1, { input: "s2b", summary: "2b" })
                            r1.active == { input: "s2", summary: "2" } and
                                Workspace.can_redo(r1) and
                                forked.active == { input: "s2b", summary: "2b" } and
                                !Workspace.can_redo(forked) and
                                Workspace.redo(forked) == Err(NothingToRedo) and
                                match Workspace.undo(forked) {
                                    Ok(back) => back.active == { input: "s2", summary: "2" }
                                    Err(_) => Bool.False
                                }
                        }
                    }
            }
    }
    empty_errs and cap_ok and branch_ok
}

# Oracle: undo_cap == 0 never stores undo frames and never errors on commit.
expect {
    ws0 = Workspace.with_caps({ input: "a", summary: "1" }, 4, 0)
    ws1 = Workspace.commit(ws0, { input: "b", summary: "2" })
    ws1.active == { input: "b", summary: "2" } and
        !Workspace.can_undo(ws1) and
        Workspace.undo(ws1) == Err(NothingToUndo)
}

# Oracle: JSON and CSV escaping helpers handle quotes, commas, newlines, CR, tabs,
# backslashes, and ASCII control bytes without leaving raw delimiters unescaped.
expect {
    Workspace.escape_json("a\"b\\c\nd\re\tf") == "a\\\"b\\\\c\\nd\\re\\tf" and
        Workspace.quote_json("hi\n\"there\"") == "\"hi\\n\\\"there\\\"\"" and
        Workspace.escape_csv("plain") == "plain" and
        Workspace.escape_csv("a,b") == "\"a,b\"" and
        Workspace.escape_csv("a\"b") == "\"a\"\"b\"" and
        Workspace.escape_csv("line1\nline2") == "\"line1\nline2\"" and
        Workspace.escape_csv("cr\rhere") == "\"cr\rhere\"" and
        Workspace.escape_markdown_cell("a|b\\c\nd\re") == "a\\|b\\\\c<br>de"
}

# Oracle: control byte < 0x20 encodes as lowercase \u00xx in JSON.
expect {
    ctrl = match Str.from_utf8([1, 27]) {
        Ok(s) => s
        Err(_) => ""
    }
    Workspace.escape_json(ctrl) == "\\u0001\\u001b"
}

# Oracle: exporters (CSV, Markdown, JSON, ID-graph triples) safely encode special
# characters and keep graph triple lines strictly 3 tab-separated single-line fields.
expect {
    ws0 = Workspace.with_caps({ input: "x, \"y\"\nz", summary: "a|b\\c" }, 4, 4)
    ws1 = match Workspace.save_preset(ws0, "Q1 \"base\"", "1,2\\3", "line1\nline2") {
        Ok(w) => w
        Err(_) => ws0
    }
    ws2 = Workspace.record_entry(ws1, "older", "old", "0")
    ws3 = Workspace.record_entry(ws2, "latest\t\"run\"", "val\\1", "ok, done")
    entry_a = List.get(Workspace.recent_entries(ws3), 0) ?? { seq: 0, label: "", input: "", summary: "" }
    entry_b = List.get(Workspace.recent_entries(ws3), 1) ?? { seq: 0, label: "", input: "", summary: "" }
    ws4 = Workspace.pin_slot_b(Workspace.pin_slot_a(ws3, entry_a), entry_b)

    csv = Workspace.to_csv(ws4)
    md = Workspace.to_markdown(ws4)
    json = Workspace.to_json(ws4)
    graph = Workspace.to_graph_records(ws4, "unit conv")

    csv_ok =
        Str.contains(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "\"x, \"\"y\"\"\nz\"") and
        Str.contains(csv, "\"Q1 \"\"base\"\"\"") and
        Str.contains(csv, "\"line1\nline2\"")

    md_ok =
        Str.contains(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.contains(md, "## Comparison") and
        Str.contains(md, "## History") and
        Str.contains(md, "a\\|b\\\\c") and
        Str.contains(md, "line1<br>line2")

    json_ok =
        Str.contains(json, "\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(json, "\"input\":\"x, \\\"y\\\"\\nz\"") and
        Str.contains(json, "\"name\":\"Q1 \\\"base\\\"\"") and
        Str.contains(json, "\"label\":\"latest\\t\\\"run\\\"\"") and
        Str.contains(json, "\"slot_a\":{\"seq\":2") and
        Str.contains(json, "\"slot_b\":{\"seq\":1")

    lines = split_lines(graph)
    graph_ok =
        List.len(lines) == 11 and
        List.all(lines, |line| count_byte(line, 9) == 2 and count_byte(line, 13) == 0) and
        Str.contains(graph, "id.utility/v1:unit%20conv:preset:Q1%20%22base%22\ttype\t\"preset\"") and
        Str.contains(graph, "id.utility/v1:unit%20conv:entry:2\tlabel\t\"latest\\t\\\"run\\\"\"") and
        !Str.contains(graph, "id.utility/v1:unit%20conv:entry:1")

    csv_ok and md_ok and json_ok and graph_ok
}

# Oracle (property): distinct preset names that differ only in punctuation/whitespace
# produce distinct percent-encoded graph subjects (no collision).
expect {
    ws0 = Workspace.initial(2)
    res = match Workspace.save_preset(ws0, "a b", "1", "x") {
        Err(_) => ""
        Ok(ws1) => match Workspace.save_preset(ws1, "a_b", "2", "y") {
            Err(_) => ""
            Ok(ws2) => Workspace.to_graph_records(ws2, "tool")
        }
    }
    Str.contains(res, "preset:a%20b\tname\t\"a b\"") and
        Str.contains(res, "preset:a_b\tname\t\"a_b\"")
}

count_byte : Str, U8 -> U64
count_byte = |text, target|
    List.fold(Str.to_utf8(text), 0, |acc, b| if b == target { acc + 1 } else { acc })

split_lines : Str -> List(Str)
split_lines = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) == 0 {
        []
    } else {
        acc = List.fold(bytes, { lines: [], cur: [] }, |st, b| {
            if b == 10 {
                line = match Str.from_utf8(st.cur) {
                    Ok(s) => s
                    Err(_) => ""
                }
                { lines: List.append(st.lines, line), cur: [] }
            } else {
                { lines: st.lines, cur: List.append(st.cur, b) }
            }
        })
        tail = match Str.from_utf8(acc.cur) {
            Ok(s) => s
            Err(_) => ""
        }
        List.append(acc.lines, tail)
    }
}

# Independently enumerate the visible sequence window after repeated writes.
# Clearing history must preserve the sequence even if no entries are retained.
expect {
    List.all([0, 1, 2, 3, 4, 5], |cap|
        List.all([0, 1, 2, 3, 4, 5, 6, 7, 8], |count| {
            timeline : List(U64)
            timeline = [1, 2, 3, 4, 5, 6, 7, 8]
            written = List.fold(List.keep_if(timeline, |seq| seq <= count), Workspace.initial(cap), |ws, seq|
                Workspace.record_entry(ws, U64.to_str(seq), "in", "out"))
            newest_first : List(U64)
            newest_first = [8, 7, 6, 5, 4, 3, 2, 1]
            expected = List.keep_if(newest_first, |seq| if seq <= count { count - seq < cap } else { Bool.False })
            actual = List.map(Workspace.recent_entries(written), |entry| entry.seq)
            cleared = Workspace.clear_history(written)
            resumed = Workspace.record_entry(cleared, "after", "in", "out")
            expected_resumed = if cap == 0 { [] } else { [count + 1] }
            actual == expected and
                cleared.next_seq == count + 1 and
                Workspace.recent_entries(cleared) == [] and
                List.map(Workspace.recent_entries(resumed), |entry| entry.seq) == expected_resumed and
                resumed.next_seq == count + 2
        }))
}

# Loading a preset branches the active timeline but must not rewind
# the preset list, run history, comparison slots or sequence counter.
expect {
    initial = Workspace.with_caps({ input: "base", summary: "0" }, 2, 2)
    entered = Workspace.commit(initial, { input: "later", summary: "1" })
    recorded = Workspace.record_entry(entered, "run", "later", "1")
    recent = Workspace.recent_entries(recorded)
    match (Workspace.undo(recorded), List.get(recent, 0)) {
        (Ok(before), Ok(entry)) => {
            pinned = Workspace.pin_slot_a(before, entry)
            match Workspace.save_preset(pinned, "picked", "choice", "2") {
                Ok(with_preset) => match Workspace.load_preset(with_preset, "picked") {
                    Ok(loaded) => match Workspace.undo(loaded) {
                        Ok(back) =>
                            Workspace.can_redo(with_preset)
                                and !Workspace.can_redo(loaded)
                                and loaded.active == { input: "choice", summary: "2" }
                                and back.active == initial.active
                                and Workspace.list_presets(back) == Workspace.list_presets(with_preset)
                                and Workspace.recent_entries(back) == recent
                                and back.slot_a == Pinned(entry)
                                and back.slot_b == Empty
                                and back.next_seq == recorded.next_seq
                        Err(_) => Bool.False
                    }
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
        }
        _ => Bool.False
    }
}

# Calculator adapters need one successful action to update the active snapshot
# and record the exact same result, even when history retention is disabled.
expect {
    initial : Workspace.Snapshot
    initial = { input: "before", summary: "1" }
    result : Workspace.Snapshot
    result = { input: "2 + 3", summary: "5" }
    List.all([0.U64, 1, 4], |cap| {
        ws = Workspace.with_caps(initial, cap, 1)
        finished = Workspace.finish_calculation(ws, "addition", result)
        expected = if cap == 0 { [] } else { [{ seq: 1.U64, label: "addition", input: "2 + 3", summary: "5" }] }
        finished.active == result and finished.next_seq == 2
            and Workspace.recent_entries(finished) == expected
            and match Workspace.undo(finished) {
                Ok(back) => back.active == initial and Workspace.recent_entries(back) == expected
                Err(_) => Bool.False
            }
    })
}

# Percent escapes written by a caller stay distinct from actual separators
# and UTF-8 labels, with the human-facing names preserved as JSON values.
expect {
    ws = Workspace.initial(1)
    match Workspace.save_preset(ws, "café", "2", "ok") {
        Ok(first) => match Workspace.save_preset(first, "caf%C3%A9", "3", "also ok") {
            Ok(both) => {
                plain = Workspace.to_graph_records(both, "app:a")
                escaped = Workspace.to_graph_records(both, "app%3Aa")
                Str.contains(plain, "id.utility/v1:app%3Aa:preset:caf%C3%A9\tname\t\"café\"")
                    and Str.contains(plain, "id.utility/v1:app%3Aa:preset:caf%25C3%25A9\tname\t\"caf%C3%A9\"")
                    and Str.contains(escaped, "id.utility/v1:app%253Aa:preset:caf%C3%A9\tapp_id\t\"app%3Aa\"")
                    and !Str.contains(escaped, "id.utility/v1:app%3Aa:")
                    and List.len(split_lines(plain)) == 10
                    and List.len(split_lines(escaped)) == 10
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}

# Oracle: inspection helpers, seq lookup, slot swapping, and undo/redo depths.
expect {
    ws0 = Workspace.initial(2)
    empty_ok =
        !Workspace.has_preset(ws0, "alpha")
            and Workspace.preset_count(ws0) == 0
            and Workspace.history_count(ws0) == 0
            and Workspace.latest_entry(ws0) == Err(EmptyHistory)
            and Workspace.find_entry(ws0, 1) == Err(HistoryEntryNotFound)
            and Workspace.undo_depth(ws0) == 0
            and Workspace.redo_depth(ws0) == 0
    ws1 = Workspace.finish_calculation(ws0, "first", { input: "1+1", summary: "2" })
    ws2 = Workspace.finish_calculation(ws1, "second", { input: "2+2", summary: "4" })
    ws3 = Workspace.finish_calculation(ws2, "third", { input: "3+3", summary: "6" })
    history_ok =
        Workspace.history_count(ws3) == 2
            and Workspace.latest_entry(ws3) == Ok({ seq: 3, label: "third", input: "3+3", summary: "6" })
            and Workspace.find_entry(ws3, 2) == Ok({ seq: 2, label: "second", input: "2+2", summary: "4" })
            and Workspace.find_entry(ws3, 1) == Err(HistoryEntryNotFound)
            and Workspace.undo_depth(ws3) == 3
            and Workspace.redo_depth(ws3) == 0
    depth_ok = match Workspace.undo(ws3) {
        Ok(undone) => Workspace.undo_depth(undone) == 2 and Workspace.redo_depth(undone) == 1
        Err(_) => Bool.False
    }
    slots_ok = match Workspace.pin_recent(ws3, SlotA, 2) {
        Ok(a_pinned) => match Workspace.pin_recent(a_pinned, SlotB, 3) {
            Ok(both) => {
                swapped = Workspace.swap_slots(both)
                restored = Workspace.swap_slots(swapped)
                swapped.slot_a == both.slot_b
                    and swapped.slot_b == both.slot_a
                    and restored.slot_a == both.slot_a
                    and restored.slot_b == both.slot_b
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    preset_ok = match Workspace.save_preset(ws3, "  calc  ", "9*9", "81") {
        Ok(saved) =>
            Workspace.has_preset(saved, "calc")
                and Workspace.has_preset(saved, "  calc	")
                and !Workspace.has_preset(saved, "other")
                and Workspace.preset_count(saved) == 1
        Err(_) => Bool.False
    }
    empty_ok and history_ok and depth_ok and slots_ok and preset_ok
}

## encode_lines and decode_lines round-trip a full workspace, including text
## with tabs, newlines and percent signs, and refuse broken saves.
expect {
    base = Workspace.initial(Workspace.default_history_cap)
    ws1 = Workspace.record_entry(base, "a\tb", "50% of\n2", "1")
    ws2 = match Workspace.save_preset(ws1, "p", "x", "y") {
        Ok(saved) => saved
        Err(_) => ws1
    }
    text = Workspace.encode_lines("set 50%\tnow", ws2)
    round = match Workspace.decode_lines(text, base) {
        Ok(back) => back.command == "set 50%\tnow" and back.state == ws2
        Err(_) => Bool.False
    }
    starts = Str.starts_with(text, "ws1\nstate\tset 50%25%09now\n")
    no_state = Workspace.decode_lines("ws1\ncaps\t10\t10\t1\nactive\t\t", base) == Err(BadSnapshot)
    twice = Workspace.decode_lines("${text}\nstate\tagain", base) == Err(BadSnapshot)
    zero_seq = Workspace.decode_lines("ws1\nstate\t\ncaps\t10\t10\t0\nactive\t\t", base) == Err(BadSnapshot)
    bad_escape = Workspace.decode_lines("ws1\nstate\t%zz\ncaps\t10\t10\t1\nactive\t\t", base) == Err(BadSnapshot)
    round and starts and no_state and twice and zero_seq and bad_escape
}

## WorkspaceCommands works on any model with workspace, ok, message and
## extra_lines, and leaves the model's other fields alone.
expect {
    base = Workspace.initial(Workspace.default_history_cap)
    model = { workspace: base, ok: Bool.False, message: "", extra_lines: [], input: "12 m" }
    empty_history = WorkspaceCommands.history(model, ["history"])
    with_entry = { ..model, workspace: Workspace.record_entry(base, "fence", "12 m", "7 posts") }
    one = WorkspaceCommands.history(with_entry, ["history"])
    cleared = WorkspaceCommands.history(with_entry, ["history", "clear"])
    bad_export = WorkspaceCommands.export(model, ["export", "pdf"], "demo")
    csv = WorkspaceCommands.export(model, ["export", "csv"], "demo")
    graph = WorkspaceCommands.export(model, ["export", "graph"], "demo")
    no_undo = WorkspaceCommands.undo(model, ["undo"], |m, ws, msg| { ..m, workspace: ws, ok: Bool.True, message: msg })
    presets = WorkspaceCommands.presets(model, ["presets"])
    empty_history.ok and empty_history.extra_lines == ["No history entries."] and empty_history.input == "12 m"
        and one.extra_lines == ["#1 12 m -> 7 posts"] and one.message == "1 history entry(ies), newest first."
        and Workspace.history_count(cleared.workspace) == 0 and cleared.message == "Cleared history."
        and !bad_export.ok and bad_export.message == "Use export csv, export md, export json, or export graph."
        and csv.ok and csv.message == "Exported workspace as CSV." and !List.is_empty(csv.extra_lines)
        and graph.ok and graph.message == "Exported workspace as ID-graph records."
        and !no_undo.ok and no_undo.message == "Nothing to undo."
        and presets.extra_lines == ["No saved presets."]
}

## undo hands the restored workspace and its message to the app's own step.
expect {
    base = Workspace.initial(Workspace.default_history_cap)
    ws = Workspace.commit(base, { input: "3 m", summary: "2 posts" })
    model = { workspace: ws, ok: Bool.False, message: "", extra_lines: [] }
    restore = |m, next, msg| { ..m, workspace: next, ok: Bool.True, message: msg }
    undone = WorkspaceCommands.undo(model, ["undo"], restore)
    redone = WorkspaceCommands.redo(undone, ["redo"], restore)
    usage = WorkspaceCommands.redo(model, ["redo", "now"], restore)
    undone.ok and undone.message == "Undid to empty state."
        and redone.ok and redone.message == "Redid to 3 m."
        and !usage.ok and usage.message == "Use redo with no arguments."
}

expect {
    base = Workspace.initial(Workspace.default_history_cap)
    done = Workspace.finish_calculation(base, "fence", { input: "12 m", summary: "7 posts" })
    Workspace.is_pristine(base)
        and !Workspace.is_pristine(done)
        and !Workspace.is_pristine(Workspace.initial(5))
        and Workspace.is_single_calculation(done, "12 m")
        and !Workspace.is_single_calculation(done, "13 m")
        and !Workspace.is_single_calculation(base, "")
}

## preset saves, loads through the app's own step, and deletes by name.
expect {
    base = Workspace.initial(Workspace.default_history_cap)
    model = { workspace: base, ok: Bool.False, message: "", extra_lines: [] }
    restore = |m, next, msg| { ..m, workspace: next, ok: Bool.True, message: msg }
    nothing = WorkspaceCommands.preset(model, ["preset", "save", "a"], "", "", restore)
    saved = WorkspaceCommands.preset(model, ["preset", "save", "back", "yard"], "12 m", "7 posts", restore)
    loaded = WorkspaceCommands.preset(saved, ["preset", "load", "back", "yard"], "", "", restore)
    missing = WorkspaceCommands.preset(saved, ["preset", "del", "front"], "", "", restore)
    gone = WorkspaceCommands.preset(saved, ["preset", "del", "back", "yard"], "", "", restore)
    usage = WorkspaceCommands.preset(model, ["preset", "load"], "", "", restore)
    other = WorkspaceCommands.preset(model, ["preset", "rename"], "", "", restore)
    !nothing.ok and nothing.message == "Run a calculation before saving a preset."
        and saved.ok and saved.message == "Saved preset back yard."
        and loaded.ok and loaded.message == "Loaded preset back yard."
        and !missing.ok and missing.message == "Preset not found: front."
        and gone.ok and List.is_empty(Workspace.list_presets(gone.workspace))
        and usage.message == "Usage: preset load <name>"
        and other.message == "Use preset save <name>, preset load <name>, preset del <name>, or presets."
}

LineModel : { workspace : Workspace.State, ok : Bool, message : Str, input : Str }

line_snapshot : LineModel -> Str
line_snapshot = |m| m.input

line_summary : LineModel -> Str
line_summary = |m| "sum ${m.input}"

line_active : LineModel -> Try(Workspace.Entry, [NoActive])
line_active = |m| match List.first(Workspace.recent_entries(m.workspace)) {
    Ok(e) => Ok(e)
    Err(_) => Err(NoActive)
}

line_replay : LineModel, Str -> Try(LineModel, [BadState])
line_replay = |m, input| if input == "bad" { Err(BadState) } else { Ok({ ..m, input }) }

line_compare : LineModel -> LineModel
line_compare = |m| { ..m, ok: Bool.True, message: "compared" }

line_hooks = { snapshot: line_snapshot, summary: line_summary, active: line_active, replay: line_replay, compare: line_compare }

line_run : LineModel, List(Str) -> LineModel
line_run = |m, words| match WorkspaceLine.apply(m, words, "demo", line_hooks) {
    Handled(next) => next
    NotWorkspace => { ..m, message: "not workspace" }
}

## WorkspaceLine answers in one message line and replays loaded presets.
expect {
    base = { workspace: Workspace.initial(Workspace.default_history_cap), ok: Bool.False, message: "", input: "" }
    empty = line_run(base, ["preset", "save", "x"])
    saved = line_run({ ..base, input: "3 kg" }, ["preset", "save", "x"])
    cleared = { ..saved, input: "" }
    loaded = line_run(cleared, ["preset", "load", "x"])
    listed = line_run(saved, ["presets"])
    compared = line_run(base, ["compare"])
    other = line_run(base, ["scale", "2"])
    no_pin = line_run(base, ["pin", "a"])
    !empty.ok and empty.message == "Run a calculation before saving a preset."
        and saved.ok and saved.message == "Saved preset \"x\"."
        and loaded.ok and loaded.input == "3 kg" and loaded.message == "Loaded preset \"x\"."
        and listed.message == "Presets (1): x (sum 3 kg)"
        and compared.message == "compared"
        and other.message == "not workspace"
        and !no_pin.ok
}

ModesModel : { workspace : Workspace.State, mode : [Main, Presets, History, Compare, Export([Csv, Md, Json, Graph])], ok : Bool, message : Str }

modes_preset : ModesModel, List(Str) -> ModesModel
modes_preset = |m, _words| { ..m, ok: Bool.True, message: "preset hook" }

modes_restore : ModesModel, Workspace.State, Str -> ModesModel
modes_restore = |m, ws, msg| { ..m, workspace: ws, ok: Bool.True, message: msg }

modes_presets_message : Workspace.State -> Str
modes_presets_message = |_ws| "presets hook"

modes_run : ModesModel, List(Str) -> ModesModel
modes_run = |m, words| WorkspaceModes.apply(m, words, { preset: modes_preset, pin: modes_preset, restore: modes_restore, presets_message: modes_presets_message }) ?? { ..m, message: "not workspace" }

## WorkspaceModes sets the view mode and hands app-specific steps to hooks.
expect {
    base = { workspace: Workspace.commit(Workspace.initial(Workspace.default_history_cap), { input: "3 kWh", summary: "$1" }), mode: Main, ok: Bool.False, message: "" }
    hist = modes_run(base, ["history"])
    csv = modes_run(base, ["export", "csv"])
    bad = modes_run(base, ["export", "pdf"])
    undone = modes_run(base, ["undo"])
    listed = modes_run(base, ["presets"])
    cmp = modes_run(base, ["compare"])
    other = modes_run(base, ["plan"])
    hist.mode == History and hist.ok
        and csv.mode == Export(Csv) and csv.message == "CSV export ready."
        and !bad.ok and undone.message == "Undid to empty state."
        and listed.mode == Presets and listed.message == "presets hook"
        and cmp.mode == Compare and cmp.message == "Pin both slots with pin a and pin b to compare."
        and other.message == "not workspace"
        and WorkspaceModes.active_entry(Workspace.initial(10)) == Err(NoActive)
}

## pin stores the current calculation; compare lists the slots.
expect {
    base = Workspace.initial(Workspace.default_history_cap)
    model = { workspace: Workspace.record_entry(base, "fence", "12 m", "7 posts"), ok: Bool.False, message: "", extra_lines: [] }
    none = WorkspaceCommands.pin(model, ["pin", "a"], "", "")
    bad = WorkspaceCommands.pin(model, ["pin", "c"], "12 m", "7 posts")
    a = WorkspaceCommands.pin(model, ["pin", "a"], "12 m", "7 posts")
    half = WorkspaceCommands.compare(a, ["compare"])
    b = WorkspaceCommands.pin(a, ["pin", "b"], "3 m", "2 posts")
    both = WorkspaceCommands.compare(b, ["compare"])
    !none.ok and none.message == "Run a calculation before pinning a slot." and bad.message == "Use pin a or pin b."
        and a.message == "Pinned current calculation to slot A." and half.extra_lines == ["Slot A: #1 12 m -> 7 posts", "Slot B: (empty)"]
        and both.extra_lines == ["Slot A: #1 12 m -> 7 posts", "Slot B: #0 3 m -> 2 posts", "Comparison: Different inputs"]
        and Workspace.current_entry(model.workspace, "12 m", "x").seq == 1
}

## pin_history also pins a history entry by number and clears both slots.
expect {
    base = Workspace.initial(Workspace.default_history_cap)
    model = { workspace: Workspace.record_entry(base, "fence", "12 m", "7 posts"), ok: Bool.False, message: "", extra_lines: [], note: "kept" }
    entry_of = |current| Workspace.current_entry(model.workspace, current, "7 posts")
    by_seq = WorkspaceCommands.pin_history(model, ["pin", "b", "1"], "", entry_of)
    missing = WorkspaceCommands.pin_history(model, ["pin", "a", "9"], "", entry_of)
    zero = WorkspaceCommands.pin_history(model, ["pin", "a", "0"], "", entry_of)
    none = WorkspaceCommands.pin_history(model, ["pin", "a"], "", entry_of)
    now = WorkspaceCommands.pin_history(model, ["pin", "a"], "12 m", entry_of)
    cleared = WorkspaceCommands.pin_history(now, ["pin", "clear"], "", entry_of)
    bad = WorkspaceCommands.pin_history(model, ["pin", "c"], "12 m", entry_of)
    by_seq.ok and by_seq.message == "Pinned #1 to slot B." and by_seq.note == "kept"
        and !missing.ok and missing.message == "History entry #9 not found."
        and zero.message == "Enter a positive history sequence number after pin a."
        and none.message == "Run a calculation before pinning a slot."
        and now.message == "Pinned current calculation to slot A."
        and WorkspaceCommands.compare(cleared, ["compare"]).extra_lines == ["Slot A: (empty)", "Slot B: (empty)"]
        and cleared.message == "Cleared comparison slots A and B."
        and bad.message == "Use pin a, pin b, pin a <seq>, pin b <seq>, or pin clear."
}

ViewModel : { workspace : Workspace.State, workspace_view : [Calc, Lines(List(Str))], ok : Bool, message : Str, input : Str }

view_snapshot : ViewModel -> Str
view_snapshot = |m| m.input

view_summary : ViewModel -> Str
view_summary = |m| "= ${m.input}"

view_entry : ViewModel, Str -> Workspace.Entry
view_entry = |m, input| Workspace.current_entry(m.workspace, input, view_summary(m))

view_restore : ViewModel, Workspace.State, Str, Str -> ViewModel
view_restore = |m, ws, input, msg| { ..m, workspace: ws, input, ok: Bool.True, message: msg }

view_run : ViewModel, List(Str) -> ViewModel
view_run = |m, words| match WorkspaceView.apply(m, words, { app_id: "demo", snapshot: view_snapshot, summary: view_summary, entry: view_entry, restore: view_restore }) {
    Handled(next) => next
    NotWorkspace => { ..m, message: "not workspace" }
}

## WorkspaceView shows answers in workspace_view and restores through the app.
expect {
    base = { workspace: Workspace.initial(Workspace.default_history_cap), workspace_view: Calc, ok: Bool.True, message: "", input: "4 km" }
    saved = view_run(base, ["preset", "save", "walk"])
    listed = view_run(saved, ["presets"])
    loaded = view_run({ ..saved, input: "" }, ["preset", "load", "walk"])
    pinned = view_run(base, ["pin", "a"])
    cmp = view_run(pinned, ["compare"])
    other = view_run(base, ["go"])
    saved.message == "Saved preset \"walk\"." and saved.workspace_view == Calc
        and listed.workspace_view == Lines(["walk: 4 km (= 4 km)"])
        and loaded.input == "4 km" and loaded.message == "Loaded preset \"walk\"."
        and cmp.workspace_view == Lines(["Slot A: 4 km -> = 4 km", "Slot B: (empty)"])
        and other.message == "not workspace"
}

## WorkspaceModes.preset and pin use the app's own first step in their messages.
expect {
    base = { workspace: Workspace.initial(Workspace.default_history_cap), mode: Main, ok: Bool.False, message: "" }
    early = WorkspaceModes.preset(base, ["preset", "save", "a"], "Run a rent calculation", modes_restore)
    nopin = WorkspaceModes.pin(base, ["pin", "a"], "Run a rent calculation")
    ws = Workspace.commit(base.workspace, { input: "1200", summary: "ok" })
    saved = WorkspaceModes.preset({ ..base, workspace: ws }, ["preset", "save", "flat"], "Run a rent calculation", modes_restore)
    loaded = WorkspaceModes.preset(saved, ["preset", "load", "flat"], "Run a rent calculation", modes_restore)
    pinned = WorkspaceModes.pin({ ..base, workspace: ws }, ["pin", "b"], "Run a rent calculation")
    early.message == "Run a rent calculation before saving a preset."
        and nopin.message == "Run a rent calculation before pinning slot a."
        and saved.message == "Saved preset 'flat'." and saved.mode == Presets
        and loaded.message == "Loaded preset 'flat'." and pinned.message == "Pinned slot B: 1200"
}

## WorkspaceModes.preset_with answers an unknown subcommand with the app's usage line.
expect {
    base = { workspace: Workspace.initial(Workspace.default_history_cap), mode: Main, ok: Bool.False, message: "" }
    odd = WorkspaceModes.preset_with(base, ["preset", "rename"], "Run a plan", modes_restore, "Usage: preset save|load|del <name> | preset defaults")
    plain = WorkspaceModes.preset(base, ["preset", "rename"], "Run a plan", modes_restore)
    odd.message == "Usage: preset save|load|del <name> | preset defaults"
        and plain.message == "Usage: preset save <name> | preset load <name> | preset del <name>"
        and !odd.ok
}

## Direct single-line helpers agree with the existing dispatcher, with
## caller-defined history rows and unchanged failure/restore state.
expect {
    base = { workspace: Workspace.initial(Workspace.default_history_cap), ok: Bool.False, message: "", input: "" }
    first = { ..base, workspace: Workspace.finish_calculation(base.workspace, "one", { input: "a", summary: "first" }), input: "a" }
    second = { ..first, workspace: Workspace.finish_calculation(first.workspace, "two", { input: "b", summary: "second" }), input: "b" }
    history = WorkspaceLine.history_with_row(second, ["history"], |e| e.summary)
    cleared = WorkspaceLine.history_with_row(second, ["history", "clear"], |e| e.summary)
    bad_history = WorkspaceLine.history_with_row(second, ["history", "bad"], |e| e.summary)
    undone = WorkspaceLine.undo(second, ["undo"], line_replay)
    redone = WorkspaceLine.redo(undone, ["redo"], line_replay)
    history.message == "History (newest first): second; first"
        and cleared.message == "History cleared." and List.is_empty(Workspace.recent_entries(cleared.workspace))
        and !bad_history.ok and bad_history.workspace == second.workspace
        and undone == line_run(second, ["undo"]) and undone.input == "a"
        and redone == line_run(undone, ["redo"]) and redone.input == "b"
        and WorkspaceLine.export(second, ["export", "json"], "demo") == line_run(second, ["export", "json"])
        and WorkspaceLine.export(second, ["export", "pdf"], "demo") == line_run(second, ["export", "pdf"])
}

expect {
    base = Workspace.initial(Workspace.default_history_cap)
    one = Workspace.save_preset(base, "first", "one", "summary") ?? base
    two = Workspace.save_preset(one, "second", "two", "summary") ?? one
    WorkspaceModes.presets_message(base, "No presets saved.") == "No presets saved."
    and WorkspaceModes.presets_message(base, "Try defaults.") == "Try defaults."
    and WorkspaceModes.presets_message(one, "ignored") == "Showing 1 saved preset(s)."
    and WorkspaceModes.presets_message(two, "ignored") == "Showing 2 saved preset(s)."
}

## Direct and dispatched undo/redo use the same restore, arity and state.
expect {
    base = { workspace: Workspace.initial(8), mode: History, ok: Bool.True, message: "before" }
    one = { ..base, workspace: Workspace.commit(base.workspace, { input: "first", summary: "1" }) }
    two = { ..one, workspace: Workspace.commit(one.workspace, { input: "second", summary: "2" }) }
    undone = WorkspaceModes.undo(two, ["undo"], modes_restore)
    empty = WorkspaceModes.undo(one, ["undo"], modes_restore)
    redone = WorkspaceModes.redo(undone, ["redo"], modes_restore)
    bad = WorkspaceModes.undo(two, ["undo", "extra"], modes_restore)
    nope = WorkspaceModes.redo(two, ["redo"], modes_restore)
    absent = WorkspaceModes.undo(base, ["undo"], modes_restore)
    undone == modes_run(two, ["undo"]) and undone.ok and undone.mode == History
        and undone.message == "Undid to: first" and undone.workspace.active.input == "first"
        and empty.message == "Undid to empty state." and empty.workspace.active.input == ""
        and redone == modes_run(undone, ["redo"]) and redone.message == "Redid to: second"
        and redone.workspace.active.input == "second"
        and bad == { ..two, ok: Bool.False, message: "Usage: undo" }
        and nope == { ..two, ok: Bool.False, message: "Nothing to redo." }
        and absent == { ..base, ok: Bool.False, message: "Nothing to undo." }
}

## Direct named preset functions retain generic results and custom missing hint.
expect {
    base = { workspace: Workspace.initial(8), ok: Bool.False, message: "", input: "3 kg" }
    saved = WorkspaceLine.save_named(base, "x", base.input, line_summary(base))
    loaded = WorkspaceLine.load_named({ ..saved, input: "" }, "x", line_replay, "missing custom")
    deleted = WorkspaceLine.delete_named(saved, "x")
    missing = WorkspaceLine.load_named(base, "x", line_replay, "missing custom")
    bad = WorkspaceLine.save_named(base, "bad", "bad", "bad")
    refused = WorkspaceLine.load_named(bad, "bad", line_replay, "missing custom")
    saved == line_run(base, ["preset", "save", "x"])
        and loaded == line_run({ ..saved, input: "" }, ["preset", "load", "x"])
        and deleted == line_run(saved, ["preset", "del", "x"])
        and missing == { ..base, ok: Bool.False, message: "missing custom" }
        and refused == { ..bad, ok: Bool.False, message: "Preset \"bad\" contains invalid input." }
}

## Direct preset rows share the generic empty, populated and usage results.
expect {
    base = { workspace: Workspace.initial(8), ok: Bool.False, message: "", input: "3 kg" }
    saved = WorkspaceLine.save_named(base, "Recipe", base.input, line_summary(base))
    WorkspaceLine.presets(base, ["presets"]) == line_run(base, ["presets"])
        and WorkspaceLine.presets(saved, ["presets"]).message == "Presets (1): Recipe (sum 3 kg)"
        and WorkspaceLine.presets(saved, ["presets", "extra"]) == line_run(saved, ["presets", "extra"])
}
