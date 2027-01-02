## The workspace commands of utility apps that answer in one `message` line:
## `presets`, `preset save|load|del <name>`, `history`, `pin a|b`,
## `compare`, `undo`, `redo` and `export csv|md|json|graph`. Apps that list
## rows in `extra_lines` use `WorkspaceCommands` instead.
##
## `apply` takes any model with `workspace`, `ok` and `message` fields and
## the app's hooks:
##
## - `snapshot(model)`: the current input, empty when there is none.
## - `summary(model)`: the current result in a few words.
## - `active(model)`: the current entry, or `Err(NoActive)`.
## - `replay(model, input)`: re-run the app on a saved input, or
##   `Err(BadState)`.
## - `compare(model)`: the app's comparison of slots A and B.
##
## It returns `Handled(model)`, or `NotWorkspace` for any other command.
import Workspace

WorkspaceLine := {}.{
    ## Active-entry pinning for single-line tools with an automatic slot.
    ## The caller normalizes the argument and chooses its own output wording.
    pin_auto = |workspace, count, slot, active| {
        if count == 2 and slot == "clear" {
            Cleared(Workspace.clear_slots(workspace))
        } else if count > 2 or (count == 2 and slot != "a" and slot != "b") {
            BadArguments
        } else {
            match active {
                Err(NoActive) => MissingActive
                Ok(entry) => {
                    auto_a = match workspace.slot_a {
                        Empty => Bool.True
                        Pinned(_) => Bool.False
                    }
                    if slot == "a" or (count == 1 and auto_a) {
                        Placed(Workspace.pin_slot_a(workspace, entry), "A", entry)
                    } else {
                        Placed(Workspace.pin_slot_b(workspace, entry), "B", entry)
                    }
                }
            }
        }
    }

    ## Single-line history with caller-selected row rendering; identical command semantics.
    history_with_row = |model, words, row| {
        if List.len(words) == 1 {
            recent = Workspace.recent_entries(model.workspace)
            msg = if List.is_empty(recent) {
                "History is empty."
            } else {
                rows = List.map(recent, row)
                "History (newest first): ${Str.join_with(rows, "; ")}"
            }
            { ..model, ok: Bool.True, message: msg }
        } else if List.len(words) == 2 and word(words, 1) == "clear" {
            { ..model, workspace: Workspace.clear_history(model.workspace), ok: Bool.True, message: "History cleared." }
        } else {
            { ..model, ok: Bool.False, message: "Use history or history clear." }
        }
    }

    undo = |model, words, replay| undo_with_label(model, words, replay, |_restored, active| active)

    ## Replay through the same workspace transition, but let an app display
    ## its decoded domain text instead of the storage command envelope.
    undo_with_label = |model, words, replay, label| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use undo with no arguments." }
        } else {
            match Workspace.undo(model.workspace) {
                Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
                Ok(next_ws) => match replay({ ..model, workspace: next_ws }, next_ws.active.input) {
                    Ok(restored) => {
                        msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${label(restored, next_ws.active.input)}." }
                        { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                    }
                    Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore previous state." }
                }
            }
        }
    }

    redo = |model, words, replay| redo_with_label(model, words, replay, |_restored, active| active)

    ## Replay through the same workspace transition, but let an app display
    ## its decoded domain text instead of the storage command envelope.
    redo_with_label = |model, words, replay, label| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use redo with no arguments." }
        } else {
            match Workspace.redo(model.workspace) {
                Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
                Ok(next_ws) => match replay({ ..model, workspace: next_ws }, next_ws.active.input) {
                    Ok(restored) => {
                        msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${label(restored, next_ws.active.input)}." }
                        { ..restored, workspace: next_ws, ok: Bool.True, message: msg }
                    }
                    Err(BadState) => { ..model, ok: Bool.False, message: "Could not restore next state." }
                }
            }
        }
    }

    export = |model, words, app_id| {
        fmt = word(words, 1)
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

    ## Storage result shared with tools that also have built-in presets.
    ## Callers perform their own domain-empty check before saving.
    save_named = |model, name, input, summary| match Workspace.save_preset(model.workspace, name, input, summary) {
        Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." }
        Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." }
    }

    ## Replay the exact saved input and retain the original model on failure.
    ## Built-in selectors choose a different missing-name hint.
    load_named = |model, name, replay, missing| match Workspace.load_preset(model.workspace, name) {
        Err(PresetNotFound) => { ..model, ok: Bool.False, message: missing }
        Ok(next_ws) => match replay({ ..model, workspace: next_ws }, next_ws.active.input) {
            Ok(loaded) => { ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${name}\"." }
            Err(BadState) => { ..model, ok: Bool.False, message: "Preset \"${name}\" contains invalid input." }
        }
    }

    delete_named = |model, name| {
        if name == "" {
            { ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset \"${name}\" not found." }
                Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
            }
        }
    }

    presets = |model, words| {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Use presets with no arguments." }
        } else {
            items = Workspace.list_presets(model.workspace)
            msg = if List.is_empty(items) {
                "No presets saved yet. Try preset save <name>."
            } else {
                formatted = List.map(items, |p| "${p.name} (${p.summary})")
                "Presets (${List.len(items).to_str()}): ${Str.join_with(formatted, "; ")}"
            }
            { ..model, ok: Bool.True, message: msg }
        }
    }

    apply = |model, words, app_id, hooks| {
        cmd = word(words, 0)
        if cmd == "presets" {
            Handled(presets(model, words))
        } else if cmd == "preset" {
            sub = word(words, 1)
            name = Str.join_with(List.drop_first(words, 2), " ")
            if sub == "save" {
                input = (hooks.snapshot)(model)
                if input == "" {
                    Handled({ ..model, ok: Bool.False, message: "Run a calculation before saving a preset." })
                } else {
                    Handled(save_named(model, name, input, (hooks.summary)(model)))
                }
            } else if sub == "load" {
                if name == "" {
                    Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." })
                } else {
                    Handled(load_named(model, name, hooks.replay, "Preset \"${name}\" not found."))
                }
            } else if sub == "del" {
                Handled(delete_named(model, name))
            } else {
                Handled({ ..model, ok: Bool.False, message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." })
            }
        } else if cmd == "history" {
            Handled(history_with_row(model, words, |e| "#${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"))
        } else if cmd == "pin" {
            slot = word(words, 1)
            if List.len(words) != 2 or (slot != "a" and slot != "b") {
                Handled({ ..model, ok: Bool.False, message: "Use pin a or pin b." })
            } else {
                match (hooks.active)(model) {
                    Err(NoActive) => Handled({ ..model, ok: Bool.False, message: "Run a calculation before pinning a slot." })
                    Ok(entry) => {
                        if slot == "a" {
                            next_ws = Workspace.pin_slot_a(model.workspace, entry)
                            Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.input} (${entry.summary})." })
                        } else {
                            next_ws = Workspace.pin_slot_b(model.workspace, entry)
                            Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.input} (${entry.summary})." })
                        }
                    }
                }
            }
        } else if cmd == "compare" and List.len(words) == 1 {
            Handled((hooks.compare)(model))
        } else if cmd == "undo" {
            Handled(undo(model, words, hooks.replay))
        } else if cmd == "redo" {
            Handled(redo(model, words, hooks.replay))
        } else if cmd == "export" {
            Handled(export(model, words, app_id))
        } else {
            NotWorkspace
        }
    }
}

word : List(Str), U64 -> Str
word = |words, index| List.get(words, index) ?? ""
