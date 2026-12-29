## Pure starter app core implementing both the 8-function ABI v1 program record
## (`App.program`: `init`, `update`, `view`, `layout`, `records`, `wants`,
## `snapshot`, `restore` for `../../roc-world/ABI.md` and
## `../../roc-web-wasm/ABI.md`, including non-trapping `restore` fallback and
## UTF-8 byte-length bounds) and the 3-function `App.stdio_program` adapter for
## `../../roc-stdio/platform.roc` (exposed by `main.roc`).
import interaction.Validate
import kit.Commands
import kit.Panel
import kit.RunEnvelope
import runtime.History

## One draft model shared by the semantic and plain-text hosts.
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

Model : { seed : U64, history : History.State, message : Str, ok : Bool }

title = "Draft Pad"
app_id = "draft-pad"
help = "Save one line at a time (120 UTF-8 bytes max). Undo and redo work until you close the app. In a terminal, type set followed by your text, or use undo, redo, example or reset."

init : U64 -> Model
init = |seed| { seed, history: History.start("", 20), message: "Write a line or try the example. In a terminal, enter set Pick up bread.", ok: Bool.True }

wants : Model -> Str
wants = |_model| "{}"

panel : Model -> Panel.Data
panel = |model| {
    text = model.history.current
    draft = if text == "" { "No draft yet." } else { text }
    past = List.len(model.history.past)
    future = List.len(model.history.future)
    {
        app_id, title,
        lines: [draft, "Undo: ${past.to_str()}   Redo: ${future.to_str()}"],
        message: model.message,
        ok: model.ok,
    }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), [
    { id: "undo", action: "undo", label: "Undo edit" },
    { id: "redo", action: "redo", label: "Redo edit" },
    { id: "example", action: "example", label: "Try an example" },
    { id: "help", action: "help", label: "How to use" },
    { id: "reset", action: "reset", label: "Clear draft and history" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| RunEnvelope.starter_records(panel(model), {
    label: "Draft", verb: "set", submit: "Save draft", limit: 120, value: model.history.current,
}, model.seed)

reject : Model, Str -> Model
reject = |model, message| { ..model, ok: Bool.False, message }

## Normalize repeated spaces to a single space, consistently across all hosts.
update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    Multiline => reject(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    TooLong => reject(model, "Command too long. Use at most 160 UTF-8 bytes.")
    Reset => init(model.seed)
    Example => edit(model, "Meet by the clock at noon")
    Submit(words) => {
        verb = Commands.arg(words, 0)
        if verb == "set" {
            edit(model, Str.join_with(List.drop_first(words, 1), " "))
        } else if words == ["undo"] {
            if List.is_empty(model.history.past) { reject(model, "Nothing to undo.") }
            else { { ..model, history: History.undo(model.history), message: "Edit undone.", ok: Bool.True } }
        } else if words == ["redo"] {
            if List.is_empty(model.history.future) { reject(model, "Nothing to redo.") }
            else { { ..model, history: History.redo(model.history), message: "Edit restored.", ok: Bool.True } }
        } else {
            reject(model, "Unknown command. Try set Pick up bread")
        }
    }
}

edit : Model, Str -> Model
edit = |model, text| match Validate.required(text, 120) {
    Err(Blank) => reject(model, "Write some text after set.")
    Err(TooLong) => reject(model, "Draft too long. Use at most 120 UTF-8 bytes.")
    Ok(value) => { ..model, history: History.push(model.history, value), message: "Draft updated.", ok: Bool.True }
}

## Only persist the current draft. Require canonical input, never replay arbitrary commands.
snapshot : Model -> Str
snapshot = |model| {
    text = model.history.current
    if text == "" { "" } else { "set ${text}" }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "set ") {
        parsed = update(init(0), 1, text)
        if parsed.ok and snapshot(parsed) == text {
            { ..parsed, history: History.start(parsed.history.current, 20), message: "Draft restored." }
        } else { init(0) }
    } else { init(0) }
}

## Oracle: host adapters agree, and edits form a bounded linear undo history.
first_edit = update(init(0), 1, "set   Pick up   bread")
second_edit = update(first_edit, 1, "set Buy apples")
undone = update(second_edit, 1, "undo")
expect snapshot(first_edit) == "set Pick up bread"
expect snapshot(undone) == snapshot(first_edit)
expect snapshot(update(undone, 1, "redo")) == snapshot(second_edit)
expect !update(update(undone, 1, "example"), 1, "redo").ok
expect Str.contains(stdio_view(first_edit), "Pick up bread")
expect Str.contains(view(first_edit), "Undo edit")
expect Str.contains(records(first_edit), "Pick up bread")

## Oracle: invalid input leaves the draft intact. Size limits count UTF-8 bytes.
expect !update(first_edit, 1, "set   ").ok
expect !update(first_edit, 1, "undo again").ok
expect !update(first_edit, 1, Str.join_with(List.repeat("x", 161), "")).ok
expect snapshot(update(first_edit, 1, "set")) == snapshot(first_edit)
expect update(first_edit, 1, Str.concat("set ", Str.join_with(List.repeat("é", 60), ""))).ok
expect !update(first_edit, 1, Str.concat("set ", Str.join_with(List.repeat("é", 61), ""))).ok

## Oracle: snapshots round-trip valid content and reset drops both stacks.
expect snapshot(restore(snapshot(second_edit))) == snapshot(second_edit)
expect !update(restore(snapshot(second_edit)), 1, "undo").ok
expect snapshot(restore("example")) == ""
expect snapshot(restore("set  noncanonical")) == ""
expect snapshot(update(undone, 1, "reset")) == ""
expect !update(update(undone, 1, "reset"), 1, "redo").ok

## Oracle: help and rejected multi-line pastes cannot consume undo history.
expect snapshot(update(second_edit, 1, "?")) == snapshot(second_edit)
expect update(first_edit, 1, "help").message == help
expect !update(first_edit, 1, "re\nset").ok
expect snapshot(update(first_edit, 1, "re\nset")) == snapshot(first_edit)
expect snapshot(update(update(second_edit, 1, "help"), 1, "undo")) == snapshot(first_edit)
