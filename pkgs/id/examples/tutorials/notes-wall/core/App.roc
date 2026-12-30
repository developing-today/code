## Tutorial core implementing both the 8-function ABI v1 program record
## (`App.program`: `init`, `update`, `view`, `layout`, `records`, `wants`,
## `snapshot`, `restore` for `../../../roc-world/ABI.md` via `../program/main.roc`
## and `../../../roc-web-wasm/ABI.md` via `../web/main.roc`, with non-trapping
## `restore` fallback) and the 3-function `App.stdio_program` adapter for
## `../../../roc-stdio/platform.roc` via `../stdio/main.roc` (exposed by `main.roc`).
import lib.Ui
import lib.Line
import lib.RocJson

## Notes wall — the App development tutorial app.
##
## One pure Roc package, three thin platform shims (`program/` for roc-world
## and the protocol shells, `web/` for roc-web-wasm, `stdio/` for roc-stdio).
## The same `update` drives every platform; only the view lowering differs.
##
## Commands (line protocol, shared by every platform):
## - `add <text>`   pin a note (sanitized, max 8 notes, oldest dropped)
## - `clear`        remove every note
## - `export`       offer the current notes to a local download UI

Model : {
    notes : List(Str),
    steps : U64,
    exports : U64,
    last_msg : Str,
}

max_notes : U64
max_notes = 8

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

init : U64 -> Model
init = |_seed| { notes: [], steps: 0, exports: 0, last_msg: "READY notes-wall notes=0" }

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "add" => add_note(model, rest_after_command(cmd.raw))
        "clear" => { notes: [], steps: model.steps + 1, exports: model.exports, last_msg: "CLEARED notes=0" }
        "export" => {
            exports = model.exports + 1
            last_msg = if List.is_empty(model.notes) {
                "EXPORT: No notes to export."
            } else {
                "EXPORT: Choose Download notes.json in Launchpad. Other hosts show notes inline only."
            }
            { notes: model.notes, steps: model.steps + 1, exports, last_msg }
        }
        "" => model
        other => { notes: model.notes, steps: model.steps + 1, exports: model.exports, last_msg: "UNKNOWN ${Line.sanitize(other)}" }
    }
}

add_note : Model, Str -> Model
add_note = |model, text| {
    clean = Line.format_line(text)
    if Str.is_empty(clean) {
        { notes: model.notes, steps: model.steps + 1, exports: model.exports, last_msg: "EMPTY note ignored" }
    } else {
        appended = List.append(model.notes, clean)
        len = List.len(appended)
        notes = if len > max_notes { List.drop_first(appended, len - max_notes) } else { appended }
        { notes, steps: model.steps + 1, exports: model.exports, last_msg: "ADDED notes=${List.len(notes).to_str()}" }
    }
}

## Text after the first space of the raw line (the command word removed).
rest_after_command : Str -> Str
rest_after_command = |raw| {
    bytes = Str.to_utf8(raw)
    rest = drop_through_space(bytes, 0, List.len(bytes))
    match Str.from_utf8(rest) {
        Ok(s) => s
        Err(_) => ""
    }
}

drop_through_space : List(U8), U64, U64 -> List(U8)
drop_through_space = |bytes, idx, len| {
    if idx >= len {
        []
    } else {
        b = match List.get(bytes, idx) {
            Ok(v) => v
            Err(_) => 0
        }
        if b == 32 { List.drop_first(bytes, idx + 1) } else { drop_through_space(bytes, idx + 1, len) }
    }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    count = List.len(model.notes)
    items = if List.is_empty(model.notes) {
        [Ui.item_text("(no notes yet)")]
    } else {
        List.map(model.notes, |n| Ui.item_text(n))
    }
    root = Ui.document([
        Ui.page("Notes wall", [
            Ui.heading(1, "Notes wall"),
            Ui.text("Pinned notes: ${count.to_str()}"),
            Ui.list("ordered", items),
            Ui.text("Status: ${model.last_msg}"),
        ]),
    ])
    Ui.render_json(
        Ui.doc("Notes wall", root, [
            Ui.action("add", "add hello", "Add a note"),
            Ui.action("clear", "clear", "Clear notes"),
            Ui.action("export", "export", "Export notes"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "NOTES count=${List.len(model.notes).to_str()} exports=${model.exports.to_str()}"
    lines = List.map_with_index(model.notes, |n, i| "${(i + 1).to_str()}. ${n}")
    Line.format_lines(List.concat(List.concat([header], lines), [model.last_msg]))
}

records : Model -> Str
records = |model| encode_or_empty(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("notes-wall") },
        { key: "export_ready", value: RocJson.Bool(Str.starts_with(model.last_msg, "EXPORT:") and !List.is_empty(model.notes)) },
        { key: "count", value: RocJson.Number(List.len(model.notes).to_str()) },
        { key: "exports", value: RocJson.Number(model.exports.to_str()) },
        { key: "notes", value: RocJson.Array(List.map(model.notes, |n| RocJson.String(n))) },
    ]),
)

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "exports", value: RocJson.Number(model.exports.to_str()) },
        { key: "notes", value: RocJson.Array(List.map(model.notes, |n| RocJson.String(n))) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        raw_notes = match RocJson.get(doc, "notes") {
            Ok(v) => match RocJson.as_array(v) {
                Ok(items) => items
                Err(_) => []
            }
            Err(_) => []
        }
        strings = List.fold(raw_notes, [], |acc, v| match RocJson.as_string(v) {
            Ok(s) => List.append(acc, Line.format_line(s))
            Err(_) => acc
        })
        notes = List.take_last(strings, max_notes)
        { notes, steps: num_field(doc, "steps"), exports: num_field(doc, "exports"), last_msg: "RESTORED notes=${List.len(notes).to_str()}" }
    }
}

num_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(t) => match U64.from_str(t) {
            Ok(n) => n
            Err(_) => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => "{}"
}

expect init(0).notes == []
expect {
    m = update(update(init(0), 1, "add buy milk"), 1, "add call Ada")
    m.notes == ["buy milk", "call Ada"] and m.last_msg == "ADDED notes=2"
}
expect update(update(init(0), 1, "add x"), 1, "clear").notes == []
expect update(init(0), 1, "add    ").last_msg == "EMPTY note ignored"
expect {
    m = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], init(0), |acc, i| update(acc, 1, "add n${U64.to_str(i)}"))
    m.notes == ["n3", "n4", "n5", "n6", "n7", "n8", "n9", "n10"]
}
expect Str.contains(view(update(init(0), 1, "add hello wall")), "hello wall")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect {
    m = update(update(update(init(0), 1, "add a"), 1, "add b"), 1, "export")
    r = restore(snapshot(m))
    r.notes == m.notes and r.exports == 1 and r.steps == m.steps
}
expect restore("{{bad").notes == []
expect !Line.has_escape(stdio_view(update(init(0), 1, "add \u(001b)[31mred")))
expect update(init(0), 1, "export").last_msg == "EXPORT: No notes to export."
