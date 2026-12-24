## Pure workspace state for standalone utilities and tools:
## named presets, bounded history ring buffer, A/B comparison slots,
## undo/redo over active input/summary state, and safe exporters.
Workspace := {}.{
    Snapshot : {
        input : Str,
        summary : Str,
    }

    Preset : {
        name : Str,
        input : Str,
        summary : Str,
    }

    Entry : {
        seq : U64,
        label : Str,
        input : Str,
        summary : Str,
    }

    Slot : [Empty, Pinned(Entry)]

    State : {
        active : Snapshot,
        presets : List(Preset),
        history : List(Entry),
        history_cap : U64,
        next_seq : U64,
        slot_a : Slot,
        slot_b : Slot,
        undo_stack : List(Snapshot),
        redo_stack : List(Snapshot),
        undo_cap : U64,
    }

    default_history_cap : U64
    default_history_cap = 32

    default_undo_cap : U64
    default_undo_cap = 64

    ## Create an empty workspace with the given history ring-buffer capacity
    ## and default undo stack capacity.
    initial : U64 -> State
    initial = |history_cap|
        with_caps({ input: "", summary: "" }, history_cap, default_undo_cap)

    ## Create a workspace with explicit initial active snapshot and bounded
    ## capacities for history entries and undo frames.
    with_caps : Snapshot, U64, U64 -> State
    with_caps = |active, history_cap, undo_cap| {
        active,
        presets: [],
        history: [],
        history_cap,
        next_seq: 1,
        slot_a: Empty,
        slot_b: Empty,
        undo_stack: [],
        redo_stack: [],
        undo_cap,
    }

    ## Save a named preset. Trims outer ASCII whitespace from the name, rejects
    ## empty/blank names, and updates existing presets in place on duplicate name.
    save_preset : State, Str, Str, Str -> Try(State, [EmptyPresetName])
    save_preset = |ws, raw_name, input, summary| {
        name = trim_ascii_ws(raw_name)
        if Str.count_utf8_bytes(name) == 0 {
            Err(EmptyPresetName)
        } else {
            preset : Preset
            preset = { name, input, summary }
            updated = List.fold(ws.presets, { list: [], replaced: Bool.False }, |acc, existing| {
                if existing.name == name {
                    { list: List.append(acc.list, preset), replaced: Bool.True }
                } else {
                    { list: List.append(acc.list, existing), replaced: acc.replaced }
                }
            })
            next_presets = if updated.replaced {
                updated.list
            } else {
                List.append(updated.list, preset)
            }
            Ok({ ..ws, presets: next_presets })
        }
    }

    ## Load a saved preset into the active snapshot via commit (making it undoable
    ## and clearing the redo stack).
    load_preset : State, Str -> Try(State, [PresetNotFound])
    load_preset = |ws, raw_name| {
        name = trim_ascii_ws(raw_name)
        match find_preset(ws.presets, name) {
            Err(_) => Err(PresetNotFound)
            Ok(preset) => Ok(commit(ws, { input: preset.input, summary: preset.summary }))
        }
    }

    ## Delete a saved preset by name. Fails if no preset matches.
    delete_preset : State, Str -> Try(State, [PresetNotFound])
    delete_preset = |ws, raw_name| {
        name = trim_ascii_ws(raw_name)
        res = List.fold(ws.presets, { list: [], removed: Bool.False }, |acc, existing| {
            if existing.name == name {
                { list: acc.list, removed: Bool.True }
            } else {
                { list: List.append(acc.list, existing), removed: acc.removed }
            }
        })
        if res.removed {
            Ok({ ..ws, presets: res.list })
        } else {
            Err(PresetNotFound)
        }
    }

    ## Return all saved presets in insertion order (updates stay in place).
    list_presets : State -> List(Preset)
    list_presets = |ws| ws.presets

    ## Return Bool.True when a preset with the trimmed name exists.
    has_preset : State, Str -> Bool
    has_preset = |ws, raw_name| {
        name = trim_ascii_ws(raw_name)
        match find_preset(ws.presets, name) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }

    ## Return the number of saved presets.
    preset_count : State -> U64
    preset_count = |ws| List.len(ws.presets)

    ## Append a calculation entry to the bounded history ring buffer, evicting
    ## the oldest entries when capacity is exceeded. Monotonic seq always advances.
    record_entry : State, Str, Str, Str -> State
    record_entry = |ws, label, input, summary| {
        entry : Entry
        entry = { seq: ws.next_seq, label, input, summary }
        next_history = append_bounded(ws.history, entry, ws.history_cap)
        { ..ws, history: next_history, next_seq: ws.next_seq + 1 }
    }

    ## Commit and record the same successful calculation snapshot.
    ## A render or rejected calculation should leave the workspace unchanged.
    finish_calculation : State, Str, Snapshot -> State
    finish_calculation = |ws, label, next|
        record_entry(commit(ws, next), label, next.input, next.summary)

    ## Return history entries newest-first.
    recent_entries : State -> List(Entry)
    recent_entries = |ws| reverse_list(ws.history)

    ## Return the number of retained history entries.
    history_count : State -> U64
    history_count = |ws| List.len(ws.history)

    ## Return the most recently recorded history entry without reversing the list.
    latest_entry : State -> Try(Entry, [EmptyHistory])
    latest_entry = |ws| match last_item(ws.history) {
        Ok(entry) => Ok(entry)
        Err(_) => Err(EmptyHistory)
    }

    ## Look up a retained history entry by its stable sequence number.
    find_entry : State, U64 -> Try(Entry, [HistoryEntryNotFound])
    find_entry = |ws, seq|
        List.fold(ws.history, Err(HistoryEntryNotFound), |prior, entry|
            if entry.seq == seq { Ok(entry) } else { prior })

    ## Clear recorded history entries without resetting monotonic sequence numbers
    ## or modifying pinned comparison slots.
    clear_history : State -> State
    clear_history = |ws| { ..ws, history: [] }

    ## Pin an entry snapshot to comparison slot A without touching slot B.
    pin_slot_a : State, Entry -> State
    pin_slot_a = |ws, entry| { ..ws, slot_a: Pinned(entry) }

    ## Pin an entry snapshot to comparison slot B without touching slot A.
    pin_slot_b : State, Entry -> State
    pin_slot_b = |ws, entry| { ..ws, slot_b: Pinned(entry) }

    ## Pin retained history by stable sequence, independent of list position.
    ## Missing, cleared or evicted entries do not change either slot.
    pin_recent : State, [SlotA, SlotB], U64 -> Try(State, [HistoryEntryNotFound])
    pin_recent = |ws, side, seq| match find_entry(ws, seq) {
        Err(_) => Err(HistoryEntryNotFound)
        Ok(entry) => match side {
            SlotA => Ok(pin_slot_a(ws, entry))
            SlotB => Ok(pin_slot_b(ws, entry))
        }
    }

    ## Swap comparison slots A and B in place.
    swap_slots : State -> State
    swap_slots = |ws| { ..ws, slot_a: ws.slot_b, slot_b: ws.slot_a }

    ## Clear both comparison slots A and B.
    clear_slots : State -> State
    clear_slots = |ws| { ..ws, slot_a: Empty, slot_b: Empty }

    ## True when both comparison slots A and B hold pinned entries.
    ## The entry to pin for the current input: the latest history entry when
    ## it holds that input, or a fresh one labelled with the input.
    current_entry : State, Str, Str -> Entry
    current_entry = |ws, current, summary| {
        recent = recent_entries(ws)
        match List.get(recent, 0) {
            Ok(latest) if latest.input == current => latest
            _ => { seq: 0, label: current, input: current, summary }
        }
    }

    ## A pinned slot as one line: `Slot A: (empty)`, or the entry's number,
    ## input and summary.
    format_slot : Str, Slot -> Str
    format_slot = |label, slot| match slot {
        Empty => "Slot ${label}: (empty)"
        Pinned(e) => "Slot ${label}: #${U64.to_str(e.seq)} ${e.input} -> ${e.summary}"
    }

    has_comparison : State -> Bool
    has_comparison = |ws| match (ws.slot_a, ws.slot_b) {
        (Pinned(_), Pinned(_)) => Bool.True
        _ => Bool.False
    }

    ## Commit a new active snapshot, pushing the previous active snapshot onto
    ## the bounded undo stack and clearing the redo stack.
    commit : State, Snapshot -> State
    commit = |ws, next_active| {
        next_undo = append_bounded(ws.undo_stack, ws.active, ws.undo_cap)
        { ..ws, active: next_active, undo_stack: next_undo, redo_stack: [] }
    }

    ## Step backward to the most recent snapshot on the undo stack, pushing the
    ## current active snapshot onto the redo stack.
    undo : State -> Try(State, [NothingToUndo])
    undo = |ws| match pop_last(ws.undo_stack) {
        Err(_) => Err(NothingToUndo)
        Ok(popped) => Ok({
            ..ws,
            active: popped.item,
            undo_stack: popped.rest,
            redo_stack: List.append(ws.redo_stack, ws.active),
        })
    }

    ## Step forward to the most recent snapshot on the redo stack, pushing the
    ## current active snapshot back onto the undo stack.
    redo : State -> Try(State, [NothingToRedo])
    redo = |ws| match pop_last(ws.redo_stack) {
        Err(_) => Err(NothingToRedo)
        Ok(popped) => Ok({
            ..ws,
            active: popped.item,
            undo_stack: append_bounded(ws.undo_stack, ws.active, ws.undo_cap),
            redo_stack: popped.rest,
        })
    }

    can_undo : State -> Bool
    can_undo = |ws| List.len(ws.undo_stack) > 0

    can_redo : State -> Bool
    can_redo = |ws| List.len(ws.redo_stack) > 0

    ## Return the number of snapshots currently on the undo stack.
    undo_depth : State -> U64
    undo_depth = |ws| List.len(ws.undo_stack)

    ## Return the number of snapshots currently on the redo stack.
    redo_depth : State -> U64
    redo_depth = |ws| List.len(ws.redo_stack)

    ## Export workspace state (active snapshot, presets, recent history, pinned
    ## comparison slots) as RFC 4180 CSV with safe field escaping.
    to_csv : State -> Str
    to_csv = |ws| {
        header = "kind,seq,name_or_label,input,summary"
        active_row = csv_row(["active", "", "", ws.active.input, ws.active.summary])
        preset_rows = List.map(ws.presets, |p|
            csv_row(["preset", "", p.name, p.input, p.summary]))
        history_rows = List.map(recent_entries(ws), |e|
            csv_row(["history", U64.to_str(e.seq), e.label, e.input, e.summary]))
        slot_a_rows = match ws.slot_a {
            Empty => []
            Pinned(e) => [csv_row(["slot_a", U64.to_str(e.seq), e.label, e.input, e.summary])]
        }
        slot_b_rows = match ws.slot_b {
            Empty => []
            Pinned(e) => [csv_row(["slot_b", U64.to_str(e.seq), e.label, e.input, e.summary])]
        }
        rows = List.concat(
            List.concat([header, active_row], preset_rows),
            List.concat(List.concat(slot_a_rows, slot_b_rows), history_rows),
        )
        Str.join_with(rows, "\n")
    }

    ## Export workspace state as Markdown with table-safe cell escaping.
    to_markdown : State -> Str
    to_markdown = |ws| {
        active_section = [
            "# Workspace",
            "",
            "## Active",
            "| Input | Summary |",
            "| --- | --- |",
            "| ${escape_markdown_cell(ws.active.input)} | ${escape_markdown_cell(ws.active.summary)} |",
        ]
        preset_section = if List.len(ws.presets) == 0 {
            ["", "## Presets", "_None_"]
        } else {
            List.concat(
                ["", "## Presets", "| Name | Input | Summary |", "| --- | --- | --- |"],
                List.map(ws.presets, |p|
                    "| ${escape_markdown_cell(p.name)} | ${escape_markdown_cell(p.input)} | ${escape_markdown_cell(p.summary)} |"),
            )
        }
        slot_rows = List.concat(
            match ws.slot_a {
                Empty => []
                Pinned(e) => ["| A | ${U64.to_str(e.seq)} | ${escape_markdown_cell(e.label)} | ${escape_markdown_cell(e.input)} | ${escape_markdown_cell(e.summary)} |"]
            },
            match ws.slot_b {
                Empty => []
                Pinned(e) => ["| B | ${U64.to_str(e.seq)} | ${escape_markdown_cell(e.label)} | ${escape_markdown_cell(e.input)} | ${escape_markdown_cell(e.summary)} |"]
            },
        )
        comparison_section = if List.len(slot_rows) == 0 {
            []
        } else {
            List.concat(
                ["", "## Comparison", "| Slot | Seq | Label | Input | Summary |", "| --- | --- | --- | --- | --- |"],
                slot_rows,
            )
        }
        recent = recent_entries(ws)
        history_section = if List.len(recent) == 0 {
            ["", "## History", "_None_"]
        } else {
            List.concat(
                ["", "## History", "| Seq | Label | Input | Summary |", "| --- | --- | --- | --- |"],
                List.map(recent, |e|
                    "| ${U64.to_str(e.seq)} | ${escape_markdown_cell(e.label)} | ${escape_markdown_cell(e.input)} | ${escape_markdown_cell(e.summary)} |"),
            )
        }
        all_lines = List.concat(
            List.concat(active_section, preset_section),
            List.concat(comparison_section, history_section),
        )
        Str.join_with(all_lines, "\n")
    }

    ## Export workspace state as canonical JSON (id.utility-workspace/v1).
    to_json : State -> Str
    to_json = |ws| {
        presets_json = "[${Str.join_with(List.map(ws.presets, encode_preset_json), ",")}]"
        history_json = "[${Str.join_with(List.map(ws.history, encode_entry_json), ",")}]"
        undo_json = "[${Str.join_with(List.map(ws.undo_stack, encode_snapshot_json), ",")}]"
        redo_json = "[${Str.join_with(List.map(ws.redo_stack, encode_snapshot_json), ",")}]"
        Str.join_with([
            "{\"schema\":\"id.utility-workspace/v1\"",
            "\"active\":${encode_snapshot_json(ws.active)}",
            "\"presets\":${presets_json}",
            "\"history_cap\":${U64.to_str(ws.history_cap)}",
            "\"next_seq\":${U64.to_str(ws.next_seq)}",
            "\"history\":${history_json}",
            "\"slot_a\":${encode_slot_json(ws.slot_a)}",
            "\"slot_b\":${encode_slot_json(ws.slot_b)}",
            "\"undo_cap\":${U64.to_str(ws.undo_cap)}",
            "\"undo_stack\":${undo_json}",
            "\"redo_stack\":${redo_json}}",
        ], ",")
    }

    ## Emit newline-delimited ID-graph triple lines (subject<TAB>predicate<TAB>json_object)
    ## for all saved presets and the latest recorded history entry (if any).
    ## Subject identifiers are injectively percent-encoded so whitespace or
    ## punctuation in app_id or preset names never splits a line or collides.
    to_graph_records : State, Str -> Str
    to_graph_records = |ws, app_id| {
        encoded_app = encode_id_component(app_id)
        preset_lines = List.fold(ws.presets, [], |acc, p| {
            subject = "id.utility/v1:${encoded_app}:preset:${encode_id_component(p.name)}"
            List.concat(acc, [
                triple_line(subject, "type", quote_json("preset")),
                triple_line(subject, "app_id", quote_json(app_id)),
                triple_line(subject, "name", quote_json(p.name)),
                triple_line(subject, "input", quote_json(p.input)),
                triple_line(subject, "summary", quote_json(p.summary)),
            ])
        })
        latest_lines = match last_item(ws.history) {
            Err(_) => []
            Ok(entry) => {
                subject = "id.utility/v1:${encoded_app}:entry:${U64.to_str(entry.seq)}"
                [
                    triple_line(subject, "type", quote_json("history_entry")),
                    triple_line(subject, "app_id", quote_json(app_id)),
                    triple_line(subject, "seq", quote_json(U64.to_str(entry.seq))),
                    triple_line(subject, "label", quote_json(entry.label)),
                    triple_line(subject, "input", quote_json(entry.input)),
                    triple_line(subject, "summary", quote_json(entry.summary)),
                ]
            }
        }
        Str.join_with(List.concat(preset_lines, latest_lines), "\n")
    }

    ## Escape a string for safe inclusion inside JSON double quotes.
    ## Escapes backslash, quote, LF, CR, TAB, and control bytes < 0x20.
    escape_json : Str -> Str
    escape_json = |text| {
        escaped = List.fold(Str.to_utf8(text), [], |out, b| {
            if b == 34 { List.concat(out, [92, 34]) }
            else if b == 92 { List.concat(out, [92, 92]) }
            else if b == 10 { List.concat(out, [92, 110]) }
            else if b == 13 { List.concat(out, [92, 114]) }
            else if b == 9 { List.concat(out, [92, 116]) }
            else if b < 32 {
                hi = b / 16
                lo = b % 16
                List.concat(out, [92, 117, 48, 48, hex_lower(hi), hex_lower(lo)])
            } else {
                List.append(out, b)
            }
        })
        match Str.from_utf8(escaped) {
            Ok(s) => s
            Err(_) => ""
        }
    }

    ## Return a JSON double-quoted string literal using escape_json.
    quote_json : Str -> Str
    quote_json = |text| "\"${escape_json(text)}\""

    ## Escape a single RFC 4180 CSV field. Wraps in double quotes and doubles
    ## embedded quotes whenever the field contains comma, quote, LF, or CR.
    escape_csv : Str -> Str
    escape_csv = |text| {
        bytes = Str.to_utf8(text)
        needs_quotes = List.any(bytes, |b| b == 44 or b == 34 or b == 10 or b == 13)
        if !needs_quotes {
            text
        } else {
            escaped = List.fold(bytes, [34], |out, b| {
                if b == 34 { List.concat(out, [34, 34]) }
                else { List.append(out, b) }
            })
            match Str.from_utf8(List.append(escaped, 34)) {
                Ok(s) => s
                Err(_) => "\"\""
            }
        }
    }

    ## Escape text for safe rendering inside a Markdown table cell.
    escape_markdown_cell : Str -> Str
    escape_markdown_cell = |text| {
        escaped = List.fold(Str.to_utf8(text), [], |out, b| {
            if b == 124 { List.concat(out, [92, 124]) }
            else if b == 92 { List.concat(out, [92, 92]) }
            else if b == 13 { out }
            else if b == 10 { List.concat(out, [60, 98, 114, 62]) }
            else { List.append(out, b) }
        })
        match Str.from_utf8(escaped) {
            Ok(s) => s
            Err(_) => ""
        }
    }

    ## Whether `ws` is still a fresh `initial(default_history_cap)` workspace:
    ## no input, presets, history, pins, undo or redo, and the default caps.
    ## Apps use it to save only a short legacy form when nothing has happened.
    is_pristine : State -> Bool
    is_pristine = |ws|
        ws.active.input == ""
            and ws.active.summary == ""
            and List.is_empty(ws.presets)
            and List.is_empty(ws.history)
            and ws.next_seq == 1
            and ws.slot_a == Empty
            and ws.slot_b == Empty
            and List.is_empty(ws.undo_stack)
            and List.is_empty(ws.redo_stack)
            and ws.history_cap == default_history_cap
            and ws.undo_cap == default_undo_cap

    ## Whether `ws` holds exactly one finished calculation of `command` and
    ## nothing else, at the default caps.
    is_single_calculation : State, Str -> Bool
    is_single_calculation = |ws, command|
        List.is_empty(ws.presets)
            and ws.slot_a == Empty
            and ws.slot_b == Empty
            and List.is_empty(ws.redo_stack)
            and List.len(ws.history) == 1
            and List.len(ws.undo_stack) == 1
            and ws.next_seq == 2
            and ws.history_cap == default_history_cap
            and ws.undo_cap == default_undo_cap
            and ws.active.input == command

    ## The workspace as a line-oriented save: `ws1`, then one tab-separated
    ## line per record (`state`, `caps`, `active`, then each preset, history
    ## entry, pinned slot, undo and redo snapshot). `command` is the app's own
    ## text for its current input; every text field is escaped so that it fits
    ## on one line.
    encode_lines : Str, State -> Str
    encode_lines = |command, ws| {
        entry_line = |tag, e| "${tag}\t${e.seq.to_str()}\t${line_escape(e.label)}\t${line_escape(e.input)}\t${line_escape(e.summary)}"
        header_lines = [
            "ws1",
            "state\t${line_escape(command)}",
            "caps\t${ws.history_cap.to_str()}\t${ws.undo_cap.to_str()}\t${ws.next_seq.to_str()}",
            "active\t${line_escape(ws.active.input)}\t${line_escape(ws.active.summary)}",
        ]
        presets_lines = List.map(ws.presets, |p| "preset\t${line_escape(p.name)}\t${line_escape(p.input)}\t${line_escape(p.summary)}")
        history_lines = List.map(ws.history, |e| entry_line("history", e))
        slot_a_lines = match ws.slot_a {
            Empty => []
            Pinned(e) => [entry_line("slot_a", e)]
        }
        slot_b_lines = match ws.slot_b {
            Empty => []
            Pinned(e) => [entry_line("slot_b", e)]
        }
        undo_lines = List.map(ws.undo_stack, |snap| "undo\t${line_escape(snap.input)}\t${line_escape(snap.summary)}")
        redo_lines = List.map(ws.redo_stack, |snap| "redo\t${line_escape(snap.input)}\t${line_escape(snap.summary)}")
        Str.join_with(List.join([header_lines, presets_lines, history_lines, slot_a_lines, slot_b_lines, undo_lines, redo_lines]), "\n")
    }

    ## Read a save written by `encode_lines`, starting from `base` for anything
    ## the save leaves out. The `state`, `caps` and `active` lines must each
    ## appear exactly once, the next sequence number must be at least 1, and the
    ## whole text must be at most 64 KiB; anything else is `Err(BadSnapshot)`.
    decode_lines : Str, State -> Try({ command : Str, state : State }, [BadSnapshot])
    decode_lines = |text, base| {
        if Str.count_utf8_bytes(text) > 65536 {
            Err(BadSnapshot)
        } else {
            rows = List.drop_first(Str.split_on(text, "\n"), 1)
            start = { ok: Bool.True, command: "", ws: base, saw_state: Bool.False, saw_caps: Bool.False, saw_active: Bool.False }
            parsed = List.fold(rows, start, |acc, line| if acc.ok { decode_line(acc, Str.split_on(line, "\t")) } else { acc })
            if parsed.ok and parsed.saw_state and parsed.saw_caps and parsed.saw_active {
                Ok({ command: parsed.command, state: parsed.ws })
            } else {
                Err(BadSnapshot)
            }
        }
    }
}

encode_snapshot_json : Workspace.Snapshot -> Str
encode_snapshot_json = |snap|
    "{\"input\":${Workspace.quote_json(snap.input)},\"summary\":${Workspace.quote_json(snap.summary)}}"

encode_preset_json : Workspace.Preset -> Str
encode_preset_json = |p|
    "{\"name\":${Workspace.quote_json(p.name)},\"input\":${Workspace.quote_json(p.input)},\"summary\":${Workspace.quote_json(p.summary)}}"

encode_entry_json : Workspace.Entry -> Str
encode_entry_json = |e|
    "{\"seq\":${U64.to_str(e.seq)},\"label\":${Workspace.quote_json(e.label)},\"input\":${Workspace.quote_json(e.input)},\"summary\":${Workspace.quote_json(e.summary)}}"

encode_slot_json : Workspace.Slot -> Str
encode_slot_json = |slot| match slot {
    Empty => "null"
    Pinned(e) => encode_entry_json(e)
}

csv_row : List(Str) -> Str
csv_row = |cells| Str.join_with(List.map(cells, Workspace.escape_csv), ",")

triple_line : Str, Str, Str -> Str
triple_line = |subject, predicate, obj| "${subject}\t${predicate}\t${obj}"

find_preset : List(Workspace.Preset), Str -> Try(Workspace.Preset, [NotFound])
find_preset = |presets, name|
    List.fold(presets, Err(NotFound), |acc, p| match acc {
        Ok(found) => Ok(found)
        Err(_) => if p.name == name { Ok(p) } else { Err(NotFound) }
    })

append_bounded : List(a), a, U64 -> List(a)
append_bounded = |items, item, cap| {
    if cap == 0 {
        []
    } else {
        appended = List.append(items, item)
        len = List.len(appended)
        if len > cap {
            List.sublist(appended, { start: len - cap, len: cap })
        } else {
            appended
        }
    }
}

pop_last : List(a) -> Try({ item : a, rest : List(a) }, [EmptyList])
pop_last = |items| {
    len = List.len(items)
    if len == 0 {
        Err(EmptyList)
    } else {
        match List.get(items, len - 1) {
            Err(_) => Err(EmptyList)
            Ok(item) => Ok({
                item,
                rest: List.sublist(items, { start: 0, len: len - 1 }),
            })
        }
    }
}

last_item : List(a) -> Try(a, [EmptyList])
last_item = |items| {
    len = List.len(items)
    if len == 0 {
        Err(EmptyList)
    } else {
        match List.get(items, len - 1) {
            Ok(item) => Ok(item)
            Err(_) => Err(EmptyList)
        }
    }
}

reverse_list : List(a) -> List(a)
reverse_list = |items| reverse_step(items, List.len(items), [])

reverse_step : List(a), U64, List(a) -> List(a)
reverse_step = |items, remaining, acc| {
    if remaining == 0 {
        acc
    } else {
        idx = remaining - 1
        next_acc = match List.get(items, idx) {
            Ok(item) => List.append(acc, item)
            Err(_) => acc
        }
        reverse_step(items, idx, next_acc)
    }
}

trim_ascii_ws : Str -> Str
trim_ascii_ws = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    start = scan_ws_left(bytes, 0, len)
    end = scan_ws_right(bytes, len, start)
    if end <= start {
        ""
    } else {
        match Str.from_utf8(List.sublist(bytes, { start, len: end - start })) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

is_ascii_ws : U8 -> Bool
is_ascii_ws = |b| b == 32 or b == 9 or b == 10 or b == 13

scan_ws_left : List(U8), U64, U64 -> U64
scan_ws_left = |bytes, pos, len| {
    if pos >= len {
        len
    } else {
        b = List.get(bytes, pos) ?? 0
        if is_ascii_ws(b) { scan_ws_left(bytes, pos + 1, len) } else { pos }
    }
}

scan_ws_right : List(U8), U64, U64 -> U64
scan_ws_right = |bytes, pos, min_pos| {
    if pos <= min_pos {
        min_pos
    } else {
        b = List.get(bytes, pos - 1) ?? 0
        if is_ascii_ws(b) { scan_ws_right(bytes, pos - 1, min_pos) } else { pos }
    }
}

encode_id_component : Str -> Str
encode_id_component = |text| {
    encoded = List.fold(Str.to_utf8(text), [], |out, b| {
        is_unreserved =
            (b >= 65 and b <= 90) or
            (b >= 97 and b <= 122) or
            (b >= 48 and b <= 57) or
            b == 45 or b == 95 or b == 46
        if is_unreserved {
            List.append(out, b)
        } else {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        }
    })
    match Str.from_utf8(encoded) {
        Ok(s) => s
        Err(_) => ""
    }
}

hex_lower : U8 -> U8
hex_lower = |n| if n < 10 { 48 + n } else { 87 + n }

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

DecodeAcc : { ok : Bool, command : Str, ws : Workspace.State, saw_state : Bool, saw_caps : Bool, saw_active : Bool }

decode_line : DecodeAcc, List(Str) -> DecodeAcc
decode_line = |acc, cols| {
    tag = col(cols, 0)
    n = List.len(cols)
    ws = acc.ws
    fail = { ..acc, ok: Bool.False }
    if tag == "state" and n == 2 and !acc.saw_state {
        match line_unescape(col(cols, 1)) {
            Ok(command) => { ..acc, command, saw_state: Bool.True }
            Err(_) => fail
        }
    } else if tag == "caps" and n == 4 and !acc.saw_caps {
        match (small_u64(col(cols, 1)), small_u64(col(cols, 2)), small_u64(col(cols, 3))) {
            (Ok(history_cap), Ok(undo_cap), Ok(next_seq)) if next_seq >= 1 =>
                { ..acc, ws: { ..ws, history_cap, undo_cap, next_seq }, saw_caps: Bool.True }
            _ => fail
        }
    } else if tag == "active" and n == 3 and !acc.saw_active {
        match (line_unescape(col(cols, 1)), line_unescape(col(cols, 2))) {
            (Ok(input), Ok(summary)) => { ..acc, ws: { ..ws, active: { input, summary } }, saw_active: Bool.True }
            _ => fail
        }
    } else if tag == "preset" and n == 4 {
        match (line_unescape(col(cols, 1)), line_unescape(col(cols, 2)), line_unescape(col(cols, 3))) {
            (Ok(name), Ok(input), Ok(summary)) => { ..acc, ws: { ..ws, presets: List.append(ws.presets, { name, input, summary }) } }
            _ => fail
        }
    } else if (tag == "history" or tag == "slot_a" or tag == "slot_b") and n == 5 {
        match (small_u64(col(cols, 1)), line_unescape(col(cols, 2)), line_unescape(col(cols, 3)), line_unescape(col(cols, 4))) {
            (Ok(seq), Ok(label), Ok(input), Ok(summary)) => {
                entry = { seq, label, input, summary }
                next = if tag == "history" {
                    { ..ws, history: List.append(ws.history, entry) }
                } else if tag == "slot_a" {
                    { ..ws, slot_a: Pinned(entry) }
                } else {
                    { ..ws, slot_b: Pinned(entry) }
                }
                { ..acc, ws: next }
            }
            _ => fail
        }
    } else if (tag == "undo" or tag == "redo") and n == 3 {
        match (line_unescape(col(cols, 1)), line_unescape(col(cols, 2))) {
            (Ok(input), Ok(summary)) => {
                snap = { input, summary }
                next = if tag == "undo" { { ..ws, undo_stack: List.append(ws.undo_stack, snap) } } else { { ..ws, redo_stack: List.append(ws.redo_stack, snap) } }
                { ..acc, ws: next }
            }
            _ => fail
        }
    } else {
        fail
    }
}

col : List(Str), U64 -> Str
col = |cols, index| List.get(cols, index) ?? ""

## One to eighteen ASCII digits.
small_u64 : Str -> Try(U64, [BadUint])
small_u64 = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 18 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(BadUint)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

## `%`, tab, CR, LF and other control bytes as `%XX`, the same escape as
## RocText.escape_line in roc-world, kept here so this package stays
## dependency-free.
line_escape : Str -> Str
line_escape = |text| {
    hex = |n| if n < 10 { 48 + n } else { 55 + n }
    bytes = List.fold(Str.to_utf8(text), [], |out, b| if b == 37 or b < 32 { List.concat(out, [37, hex(b / 16), hex(b % 16)]) } else { List.append(out, b) })
    Str.from_utf8_lossy(bytes)
}

line_unescape : Str -> Try(Str, [BadEncoding])
line_unescape = |text| unescape_from(Str.to_utf8(text), 0, [])

unescape_from : List(U8), U64, List(U8) -> Try(Str, [BadEncoding])
unescape_from = |bytes, pos, out| {
    len = List.len(bytes)
    if pos >= len {
        match Str.from_utf8(out) {
            Ok(s) => Ok(s)
            Err(_) => Err(BadEncoding)
        }
    } else {
        b = List.get(bytes, pos) ?? 0
        if b == 37 {
            hi = nibble(List.get(bytes, pos + 1) ?? 0)
            lo = nibble(List.get(bytes, pos + 2) ?? 0)
            if pos + 2 >= len or hi > 15 or lo > 15 { Err(BadEncoding) } else { unescape_from(bytes, pos + 3, List.append(out, hi * 16 + lo)) }
        } else {
            unescape_from(bytes, pos + 1, List.append(out, b))
        }
    }
}

nibble : U8 -> U8
nibble = |b| if b >= 48 and b <= 57 { b - 48 } else if b >= 65 and b <= 70 { b - 55 } else if b >= 97 and b <= 102 { b - 87 } else { 16 }
