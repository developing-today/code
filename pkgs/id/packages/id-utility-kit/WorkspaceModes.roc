## The workspace commands of utility apps that switch a view `mode` as they
## answer: `presets`, `history`, `compare`, `undo`, `redo` and `export`
## set `mode` to `Presets`, `History`, `Compare` or `Export(Csv | Md | Json |
## Graph)` and say in `message` what is ready. Apps that list rows use
## `WorkspaceCommands`; apps that answer in one line use `WorkspaceLine`.
##
## The functions need a model with `workspace`, `mode`, `ok` and `message`
## fields; the app's `Mode` must include the tags above.
import Workspace

WorkspaceModes := {}.{
    ## All mode-family preset lists share a count message. The caller only
    ## supplies the empty hint so featured-default apps keep their guidance.
    presets_message : Workspace.State, Str -> Str
    presets_message = |workspace, empty_hint| {
        count = List.len(Workspace.list_presets(workspace))
        if count == 0 { empty_hint } else { "Showing ${count.to_str()} saved preset(s)." }
    }

    ## Every workspace command, or `Err(NotWorkspace)`. `hooks` holds the
    ## app's `preset(model, words)` and `pin(model, words)` handlers, its
    ## `restore(model, workspace, message)` step for undo and redo, and its
    ## `presets_message(workspace)`.
    apply = |model, words, hooks| match word(words, 0) {
        "preset" => Ok((hooks.preset)(model, words))
        "presets" =>
            if List.len(words) == 1 {
                Ok({ ..model, mode: Presets, ok: Bool.True, message: (hooks.presets_message)(model.workspace) })
            } else {
                Ok({ ..model, ok: Bool.False, message: "Usage: presets" })
            }
        "history" => Ok(history(model, words))
        "pin" => Ok((hooks.pin)(model, words))
        "compare" =>
            if List.len(words) == 1 {
                Ok({ ..model, mode: Compare, ok: Bool.True, message: compare_message(model.workspace) })
            } else {
                Ok({ ..model, ok: Bool.False, message: "Usage: compare" })
            }
        "undo" => Ok(undo(model, words, hooks.restore))
        "redo" => Ok(redo(model, words, hooks.restore))
        "export" => Ok(export(model, words))
        _ => Err(NotWorkspace)
    }

    ## Direct undo for apps which also own special view commands.
    undo = |model, words, restore| {
        if List.len(words) == 1 {
            match Workspace.undo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to undo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        restore(model, ws, "Undid to empty state.")
                    } else {
                        restore(model, ws, "Undid to: ${ws.active.input}")
                    }
            }
        } else {
            { ..model, ok: Bool.False, message: "Usage: undo" }
        }
    }

    ## Direct redo for apps which also own special view commands.
    redo = |model, words, restore| {
        if List.len(words) == 1 {
            match Workspace.redo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to redo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        restore(model, ws, "Redid to empty state.")
                    } else {
                        restore(model, ws, "Redid to: ${ws.active.input}")
                    }
            }
        } else {
            { ..model, ok: Bool.False, message: "Usage: redo" }
        }
    }

    ## `preset save|load|del <name>`. `first` says what to do before saving,
    ## as in "Run a rent calculation", and `restore(model, workspace, message)`
    ## re-runs a loaded preset.
    preset = |model, words, first, restore| preset_with(model, words, first, restore, "Usage: preset save <name> | preset load <name> | preset del <name>")

    ## `preset` with the app's own usage line for an unknown subcommand.
    preset_with = |model, words, first, restore, usage| {
        name = Str.join_with(List.drop_first(words, 2), " ")
        match word(words, 1) {
            "save" =>
                if Str.is_empty(model.workspace.active.input) {
                    { ..model, ok: Bool.False, message: "${first} before saving a preset." }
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
                        Ok(ws) => restore(model, ws, "Loaded preset '${Str.trim(name)}'.")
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
            _ => { ..model, ok: Bool.False, message: usage }
        }
    }

    ## Seed domain-provided featured presets in their original order.
    seed_defaults = |workspace, defaults, format, summary| List.fold(defaults, workspace, |acc, pair| {
        (name, params) = pair
        match Workspace.save_preset(acc, name, format(params), summary(params)) {
            Ok(next) => next
            Err(_) => acc
        }
    })

    ## Featured defaults use the same mode and arity across calculator apps.
    preset_with_defaults = |model, words, first, restore, seed, loaded_message| {
        if word(words, 1) == "defaults" {
            if List.len(words) == 2 {
                { ..model, workspace: seed(model.workspace), mode: Presets, ok: Bool.True, message: loaded_message }
            } else {
                { ..model, ok: Bool.False, message: "Usage: preset defaults" }
            }
        } else {
            preset_with(model, words, first, restore, "Usage: preset save|load|del <name> | preset defaults")
        }
    }

    ## `pin a` or `pin b`, with `first` as for `preset`.
    pin = |model, words, first| {
        slot = word(words, 1)
        if List.len(words) != 2 or (slot != "a" and slot != "b") {
            { ..model, ok: Bool.False, message: "Usage: pin a | pin b" }
        } else {
            match active_entry(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "${first} before pinning slot ${slot}." }
                Ok(entry) =>
                    if slot == "a" {
                        { ..model, workspace: Workspace.pin_slot_a(model.workspace, entry), ok: Bool.True, message: "Pinned slot A: ${entry.input}" }
                    } else {
                        { ..model, workspace: Workspace.pin_slot_b(model.workspace, entry), ok: Bool.True, message: "Pinned slot B: ${entry.input}" }
                    }
            }
        }
    }

    ## `pin a [seq]` or `pin b [seq]`, preserving the tool's sequence parser.
    pin_sequenced = |model, words, first, parse_seq, invalid| {
        slot = word(words, 1)
        count = List.len(words)
        if (count != 2 and count != 3) or (slot != "a" and slot != "b") {
            { ..model, ok: Bool.False, message: "Usage: pin a [seq] | pin b [seq]" }
        } else if count == 3 {
            seq = parse_seq(word(words, 2))
            if seq == invalid or seq == 0 {
                { ..model, ok: Bool.False, message: "Enter a positive history sequence number." }
            } else {
                side = if slot == "a" { SlotA } else { SlotB }
                match Workspace.pin_recent(model.workspace, side, seq) {
                    Err(_) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
                    Ok(ws) => { ..model, workspace: ws, ok: Bool.True, message: "Pinned #${seq.to_str()} to slot ${if slot == "a" { "A" } else { "B" }}." }
                }
            }
        } else {
            pin(model, words, first)
        }
    }

    ## `history` and `history clear`.
    history = |model, words| {
        if List.len(words) == 1 {
            { ..model, mode: History, ok: Bool.True, message: history_message(model.workspace) }
        } else if List.len(words) == 2 and word(words, 1) == "clear" {
            { ..model, workspace: Workspace.clear_history(model.workspace), mode: History, ok: Bool.True, message: "History cleared. Saved presets and pinned slots are kept." }
        } else {
            { ..model, ok: Bool.False, message: "Usage: history | history clear" }
        }
    }

    ## `export csv|md|json|graph`, which selects the export view.
    export = |model, words| {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
        } else {
            match word(words, 1) {
                "csv" => { ..model, mode: Export(Csv), ok: Bool.True, message: "CSV export ready." }
                "md" => { ..model, mode: Export(Md), ok: Bool.True, message: "Markdown export ready." }
                "json" => { ..model, mode: Export(Json), ok: Bool.True, message: "JSON export ready (id.utility-workspace/v1)." }
                "graph" => { ..model, mode: Export(Graph), ok: Bool.True, message: "ID-graph triple export ready." }
                _ => { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
            }
        }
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

    ## The entry `pin` stores: the latest history entry when it is the active
    ## input, or the active input itself.
    active_entry : Workspace.State -> Try(Workspace.Entry, [NoActive])
    active_entry = |ws| {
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
}

word : List(Str), U64 -> Str
word = |words, index| List.get(words, index) ?? ""
