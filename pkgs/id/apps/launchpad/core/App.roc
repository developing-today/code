import lib.Ui
import lib.Line
import lib.RocJson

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

## Titles are presentation only. Two publishers may use the same title.
Entry : { key : Str, name : Str, slot : U64 }
Model : { rows : List(Entry), cursor : U64, pending : Str, launching : Bool }

init : U64 -> Model
init = |_seed| restore("")

## Remember a preference only. The host must repopulate the catalog before
## the restored selection can be launched.
restore : Str -> Model
restore = |key| { rows: [], cursor: 0, pending: key, launching: Bool.False }

snapshot : Model -> Str
snapshot = |m| match List.get(m.rows, m.cursor) {
    Ok(row) => row.key
    Err(_) => ""
}

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String("launchpad") },
    { key: "selected", value: RocJson.String(snapshot(m)) },
    { key: "launch", value: RocJson.String(if m.launching { snapshot(m) } else { "" }) },
])) {
    Ok(text) => text
    Err(_) => "{}"
}

move_to : Model, U64 -> Model
move_to = |m, slot| { ..m, cursor: slot, pending: "" }

add : Model, Str, Str -> Model
add = |m, key, name| {
    if key == "" or Line.sanitize(key) != key or List.any(m.rows, |r| r.key == key) {
        m
    } else {
        slot = List.len(m.rows)
        row = { key, name: Line.sanitize(name), slot }
        added = { ..m, rows: List.append(m.rows, row) }
        if m.pending == key { move_to(added, slot) } else { added }
    }
}

remove : Model, Str -> Model
remove = |m, key| {
    if key == "" {
        m
    } else {
        match List.find_first(m.rows, |r| r.key == key) {
            Err(_) => m
            Ok(target) => {
                kept = List.keep_if(m.rows, |r| r.key != key)
                reindexed = List.map_with_index(kept, |r, slot| { ..r, slot })
                new_len = List.len(reindexed)
                next_cursor = if new_len == 0 {
                    0
                } else if target.slot < m.cursor {
                    m.cursor - 1
                } else if m.cursor >= new_len {
                    new_len - 1
                } else {
                    m.cursor
                }
                next_pending = if m.pending == key { "" } else { m.pending }
                { ..m, rows: reindexed, cursor: next_cursor, pending: next_pending }
            }
        }
    }
}

rename : Model, Str, Str -> Model
rename = |m, key, name| {
    if key == "" {
        m
    } else {
        clean_name = Line.sanitize(name)
        rows = List.map(m.rows, |r| if r.key == key { { ..r, name: clean_name } } else { r })
        { ..m, rows }
    }
}

arg : List(Str), U64 -> Str
arg = |parts, index| List.get(parts, index) ?? ""

update : Model, U64, Str -> Model
update = |old, _pid, raw| {
    m = { ..old, launching: Bool.False }
    count = List.len(m.rows)
    if raw == "clear" {
        init(0)
    } else if List.len(Str.to_utf8(raw)) > 4096 {
        m
    } else if Str.starts_with(raw, "add\t") {
        parts = Str.split_on(raw, "\t")
        if List.len(parts) == 3 { add(m, arg(parts, 1), arg(parts, 2)) } else { m }
    } else if Str.starts_with(raw, "remove\t") {
        parts = Str.split_on(raw, "\t")
        if List.len(parts) == 2 { remove(m, arg(parts, 1)) } else { m }
    } else if Str.starts_with(raw, "rename\t") {
        parts = Str.split_on(raw, "\t")
        if List.len(parts) == 3 { rename(m, arg(parts, 1), arg(parts, 2)) } else { m }
    } else if count == 0 {
        m
    } else if raw == "next" or raw == "j" {
        move_to(m, (m.cursor + 1) % count)
    } else if raw == "prev" or raw == "k" {
        move_to(m, (m.cursor + count - 1) % count)
    } else if raw == "home" or raw == "g" {
        move_to(m, 0)
    } else if raw == "end" or raw == "G" {
        move_to(m, count - 1)
    } else if raw == "launch" {
        { ..m, launching: Bool.True, pending: "" }
    } else if Str.starts_with(raw, "select\t") {
        fields = Str.split_on(raw, "\t")
        key = arg(fields, 1)
        match List.find_first(m.rows, |r| r.key == key and List.len(fields) == 2) {
            Ok(row) => move_to(m, row.slot)
            Err(_) => m
        }
    } else {
        m
    }
}

lines : Model -> List(Str)
lines = |m| {
    if List.is_empty(m.rows) {
        ["No listings. Send add, an ID and a title separated by tabs."]
    } else {
        rows = List.map(m.rows, |r| {
            marker = if r.slot == m.cursor { "> " } else { "  " }
            "${marker}${r.name}  [${r.key}]"
        })
        prompt = if m.launching { "Launch requested: ${snapshot(m)}" } else { "prev / next / launch" }
        List.append(rows, prompt)
    }
}

stdio_view : Model -> Str
stdio_view = |m| Line.format_lines(List.prepend(lines(m), "ID Launchpad"))

view : Model -> Str
view = |m| layout(m, 80, 24)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| {
    body = List.concat([Ui.heading(1, "ID Launchpad")], List.map(lines(m), |line| Ui.text(line)))
    root = Ui.document([Ui.page("Catalog", body)])
    Ui.render_json(Ui.doc("ID Launchpad", root, [
        Ui.action("prev", "prev", "Previous"),
        Ui.action("next", "next", "Next"),
        Ui.action("launch", "launch", "Launch"),
    ]))
}

## Oracle: stable ID within a circular list, independent of duplicate titles.
pair : Model -> Model
pair = |m| update(update(m, 1, "add\ta\tSketch"), 1, "add\tb\tSketch")

expect snapshot(pair(init(0))) == "a"
expect snapshot(update(pair(init(0)), 1, "prev")) == "b"
expect snapshot(update(pair(init(0)), 1, "end")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "end"), 1, "home")) == "a"
expect snapshot(update(pair(init(0)), 1, "G")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "G"), 1, "g")) == "a"
expect snapshot(update(pair(init(0)), 1, "select\tb")) == "b"
expect snapshot(update(pair(init(0)), 1, "clear")) == ""
expect snapshot(pair(restore("b"))) == "b"
expect snapshot(update(restore("b"), 1, "launch")) == ""
expect Str.contains(stdio_view(pair(init(0))), "> Sketch")
expect Str.contains(view(pair(init(0))), "ID Launchpad")
expect snapshot(update(update(pair(init(0)), 1, "select\tb"), 1, "remove\ta")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "select\tb"), 1, "remove\tb")) == "a"
expect snapshot(update(update(pair(init(0)), 1, "remove\ta"), 1, "remove\tb")) == ""
expect Str.contains(stdio_view(update(pair(init(0)), 1, "rename\ta\tCanvas")), "> Canvas")
