## The text commands that utility apps built on `Workspace` share: `export`,
## `history`, `preset`, `presets`, `pin`, `compare`, `undo` and `redo`, with one wording for each outcome.
##
## Each function takes the app's own model and returns it updated. The model
## only needs the fields these commands touch: `workspace : Workspace.State`,
## `ok : Bool`, `message : Str` and `extra_lines : List(Str)`; any other
## fields pass through unchanged. The functions carry no type annotations so
## that Roc infers them for any model with those fields.
import Workspace

WorkspaceCommands := {}.{
    ## `export csv`, `export md`, `export json` or `export graph`: the
    ## exported text goes into `extra_lines`, one line per entry.
    export = |model, words, app_id| {
        usage = { ..model, ok: Bool.False, extra_lines: [], message: "Use export csv, export md, export json, or export graph." }
        if List.len(words) != 2 {
            usage
        } else {
            match word(words, 1) {
                "csv" => { ..model, ok: Bool.True, extra_lines: Str.split_on(Workspace.to_csv(model.workspace), "\n"), message: "Exported workspace as CSV." }
                "md" => { ..model, ok: Bool.True, extra_lines: Str.split_on(Workspace.to_markdown(model.workspace), "\n"), message: "Exported workspace as Markdown." }
                "json" => { ..model, ok: Bool.True, extra_lines: Str.split_on(Workspace.to_json(model.workspace), "\n"), message: "Exported workspace as JSON." }
                "graph" => {
                    out = Workspace.to_graph_records(model.workspace, app_id)
                    rows = if out == "" { ["(no graph records)"] } else { Str.split_on(out, "\n") }
                    { ..model, ok: Bool.True, extra_lines: rows, message: "Exported workspace as ID-graph records." }
                }
                _ => usage
            }
        }
    }

    ## `history` lists recent calculations newest first; `history clear`
    ## empties the list.
    history = |model, words| history_with_empty_hint(model, words, "Run a calculation to record history.")

    ## Same command, with an app-specific hint when the list is empty.
    history_with_empty_hint = |model, words, empty_hint| {
        if List.len(words) == 1 {
            recent = Workspace.recent_entries(model.workspace)
            if List.is_empty(recent) {
                { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: empty_hint }
            } else {
                rows = List.map(recent, |e| "#${U64.to_str(e.seq)} ${e.input} -> ${e.summary}")
                { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(recent))} history entry(ies), newest first." }
            }
        } else if List.len(words) == 2 and word(words, 1) == "clear" {
            { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, extra_lines: [], message: "Cleared history." }
        } else {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use history or history clear." }
        }
    }

    ## `presets` lists the saved presets.
    presets = |model, words| presets_with_empty_hint(model, words, "Use preset save <name> to save the current calculation.")

    ## Same command, with an app-specific hint when the list is empty.
    presets_with_empty_hint = |model, words, empty_hint| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use presets with no arguments." }
        } else {
            saved = Workspace.list_presets(model.workspace)
            if List.is_empty(saved) {
                { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: empty_hint }
            } else {
                rows = List.map(saved, |p| "${p.name}: ${p.input} -> ${p.summary}")
                { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(saved))} saved preset(s)." }
            }
        }
    }

    ## `preset save <name>`, `preset load <name>` and `preset del <name>`.
    ## `current` and `summary` are the calculation to save, `current` empty
    ## when there is none; `restore` is the app's step that re-runs the
    ## loaded input, as for `undo`.
    preset = |model, words, current, summary, restore| preset_with_empty_hint(model, words, current, summary, restore, "Run a calculation before saving a preset.")

    ## A domain can keep its established empty-calculation message.
    preset_with_empty_hint = |model, words, current, summary, restore, empty_hint| {
        sub = word(words, 1)
        name = Str.join_with(List.drop_first(words, 2), " ")
        if sub == "save" {
            if current == "" {
                { ..model, ok: Bool.False, extra_lines: [], message: empty_hint }
            } else {
                match Workspace.save_preset(model.workspace, name, current, summary) {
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
                    Ok(workspace) => restore(model, workspace, "Loaded preset ${Str.trim(name)}.")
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

    ## `pin a` or `pin b` stores the current calculation, `current` and
    ## `summary`, in that slot; `current` is empty when there is none.
    pin = |model, words, current, summary| {
        slot = word(words, 1)
        if List.len(words) != 2 or (slot != "a" and slot != "b") {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a or pin b." }
        } else if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }
        } else {
            entry = Workspace.current_entry(model.workspace, current, summary)
            if slot == "a" {
                workspace = Workspace.pin_slot_a(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }
            } else {
                workspace = Workspace.pin_slot_b(model.workspace, entry)
                { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }
            }
        }
    }

    ## `pin a` or `pin b` pins the current calculation, `pin a <seq>` or
    ## `pin b <seq>` pins history entry `seq`, and `pin clear` empties both
    ## slots. `current` is the current calculation's save, empty when there
    ## is none, and `entry_of(current)` is the entry to pin for it.
    pin_history = |model, words, current, entry_of| {
        slot = word(words, 1)
        if List.len(words) == 2 and slot == "clear" {
            { ..model, workspace: Workspace.clear_slots(model.workspace), ok: Bool.True, extra_lines: [], message: "Cleared comparison slots A and B." }
        } else if List.len(words) == 3 and (slot == "a" or slot == "b") {
            seq = sequence(word(words, 2))
            label = if slot == "a" { "A" } else { "B" }
            if seq == 0 {
                { ..model, ok: Bool.False, extra_lines: [], message: "Enter a positive history sequence number after pin ${slot}." }
            } else {
                match Workspace.pin_recent(model.workspace, if slot == "a" { SlotA } else { SlotB }, seq) {
                    Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "History entry #${seq.to_str()} not found." }
                    Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Pinned #${seq.to_str()} to slot ${label}." }
                }
            }
        } else if List.len(words) != 2 or (slot != "a" and slot != "b") {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use pin a, pin b, pin a <seq>, pin b <seq>, or pin clear." }
        } else if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a calculation before pinning a slot." }
        } else if slot == "a" {
            { ..model, workspace: Workspace.pin_slot_a(model.workspace, entry_of(current)), ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot A." }
        } else {
            { ..model, workspace: Workspace.pin_slot_b(model.workspace, entry_of(current)), ok: Bool.True, extra_lines: [], message: "Pinned current calculation to slot B." }
        }
    }

    ## `compare` lists both slots, and whether they hold the same input once
    ## both are pinned.
    compare = |model, words| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use compare with no arguments." }
        } else {
            ws = model.workspace
            row_a = Workspace.format_slot("A", ws.slot_a)
            row_b = Workspace.format_slot("B", ws.slot_b)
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

    ## `undo`. `restore(model, workspace, message)` is the app's step that
    ## re-runs its calculation for the restored input.
    undo = |model, words, restore| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use undo with no arguments." }
        } else {
            match Workspace.undo(model.workspace) {
                Err(NothingToUndo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to undo." }
                Ok(workspace) => restore(model, workspace, if workspace.active.input == "" { "Undid to empty state." } else { "Undid to ${workspace.active.input}." })
            }
        }
    }

    ## `redo`, the mirror of `undo`.
    redo = |model, words, restore| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Use redo with no arguments." }
        } else {
            match Workspace.redo(model.workspace) {
                Err(NothingToRedo) => { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to redo." }
                Ok(workspace) => restore(model, workspace, if workspace.active.input == "" { "Redid to empty state." } else { "Redid to ${workspace.active.input}." })
            }
        }
    }
}

## A history sequence number of one to six digits, or 0 for anything else.
sequence : Str -> U64
sequence = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 6 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        0
    } else {
        List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
    }
}

word : List(Str), U64 -> Str
word = |words, index| List.get(words, index) ?? ""
