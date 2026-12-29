import lib.Ui
import lib.Line
import lib.RocJson

## Project a small results panel into semantic UI, plain text and JSON records.
Panel := {}.{
    Data : { app_id : Str, title : Str, lines : List(Str), message : Str, ok : Bool }
    Action : { id : Str, action : Str, label : Str }
    Entry : { label : Str, verb : Str, submit : Str, limit : U64, value : Str }

    ## The terminal view of a table or board game: its status line, each
    ## table row indented by two spaces, then the last message.
    table_text : Str, List(Str), Str -> Str
    table_text = |status, rows, message| Line.format_lines(List.append(List.prepend(List.map(rows, |row| "  ${row}"), status), message))

    ## A table game's journal with `line` added, made safe for one terminal
    ## line by `Line.format_line`, keeping only the last `limit` entries.
    journal_append : List(Str), Str, U64 -> List(Str)
    journal_append = |journal, line, limit| List.take_last(List.append(journal, Line.format_line(line)), limit)

    ## The journal saved under `"journal"` in `doc`, each entry made safe the
    ## same way and only the last `limit` kept, or [] when there is none.
    journal_read : RocJson, U64 -> List(Str)
    journal_read = |doc, limit| List.take_last(List.map(RocJson.get_strings_or(doc, "journal", []), Line.format_line), limit)

    ## The view of a seated table game as one viewer sees it: a heading,
    ## the last message, the table rows, the last 12 journal lines and a
    ## status bar with the viewport size (80x24 when a size is 0), with
    ## New match and Help actions.
    seated_table : { title : Str, app_id : Str, viewer : Str, message : Str, table : List(Str), journal : List(Str), status : Str, width : U64, height : U64 } -> Str
    seated_table = |t| {
        w = if t.width == 0 { 80 } else { t.width }
        h = if t.height == 0 { 24 } else { t.height }
        n = List.len(t.journal)
        journal = List.map(List.drop_first(t.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
        root = Ui.document([
            Ui.page(t.title, [
                Ui.heading(1, "${t.title} as seen by ${t.viewer}"),
                Ui.alert("info", t.message),
                Ui.panel("Table", [Ui.list("unordered", List.map(t.table, Ui.item_text))]),
                Ui.panel("Journal", [Ui.list("ordered", journal)]),
                Ui.status_bar_text(t.app_id, "${t.status} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
            ]),
        ])
        Ui.render_json(Ui.doc(t.title, root, [
            Ui.action("new", "new 1", "New match"),
            Ui.action("help", "help", "Help"),
        ]))
    }

    ## A general action list supports app-specific flows beyond example/reset.
    render : Data, List(Action) -> Str
    render = |data, actions| {
        rows = List.map(data.lines, |line| Ui.text(line))
        body = if data.ok {
            List.append(rows, Ui.text(data.message))
        } else if List.is_empty(rows) {
            [Ui.alert("error", data.message)]
        } else {
            List.concat([Ui.alert("error", data.message), Ui.heading(2, "Previous result")], rows)
        }
        # The host renders the page title as the heading.
        root = Ui.document([Ui.page(data.title, body)])
        Ui.render_json(Ui.doc(data.title, root, actions))
    }

    standard : Data, Str -> Str
    standard = |data, example_label| render(data, standard_actions(example_label))

    ## Render the standard example/reset actions followed by app-specific actions
    ## so every host (Android, web, desktop, CLI) keeps consistent primary controls.
    with_actions : Data, Str, List(Action) -> Str
    with_actions = |data, example_label, extra| render(data, List.concat(standard_actions(example_label), extra))

    ## Report whether the panel carries any result lines.
    has_results : Data -> Bool
    has_results = |data| !List.is_empty(data.lines)

    ## Report whether the panel is currently displaying an error state.
    is_error : Data -> Bool
    is_error = |data| !data.ok

    ## Return the number of result lines carried by the panel.
    line_count : Data -> U64
    line_count = |data| List.len(data.lines)

    ## Construct a successful panel data payload with ok set to True.
    ok_data : Str, Str, List(Str), Str -> Data
    ok_data = |app_id, title, lines, message| { app_id, title, lines, message, ok: Bool.True }

    ## Construct an error panel data payload with ok set to False.
    error_data : Str, Str, List(Str), Str -> Data
    error_data = |app_id, title, lines, message| { app_id, title, lines, message, ok: Bool.False }

    ## Return a copy of the panel payload with updated result lines.
    with_lines : Data, List(Str) -> Data
    with_lines = |data, lines| { ..data, lines }

    ## Append one result line to the panel payload.
    append_line : Data, Str -> Data
    append_line = |data, line| { ..data, lines: List.append(data.lines, line) }

    ## Return a copy of the panel payload with an updated status or error message.
    with_message : Data, Str -> Data
    with_message = |data, message| { ..data, message }

    ## Clear all result lines from the panel payload while keeping metadata and message.
    clear_lines : Data -> Data
    clear_lines = |data| { ..data, lines: [] }

    ## Initial panels already explain usage. Offer help again after an
    ## attempt, when results or an error have replaced the instructions.
    with_help : Data, Str -> Str
    with_help = |data, example_label| {
        if data.ok and List.is_empty(data.lines) {
            standard(data, example_label)
        } else {
            render(data, List.append(standard_actions(example_label), Ui.action("help", "help", "How to use")))
        }
    }

    text : Data -> Str
    text = |data| {
        if data.ok {
            Line.format_lines(List.concat([data.title], List.append(data.lines, data.message)))
        } else {
            problem = [data.title, Str.concat("Error: ", data.message)]
            if List.is_empty(data.lines) {
                Line.format_lines(problem)
            } else {
                Line.format_lines(List.concat(List.append(problem, "Previous result"), data.lines))
            }
        }
    }

    ## Append the panel's status line to a snapshot body. The world host
    ## trims a journal only when a restored probe publishes the same
    ## records, and Panel records carry `message` and `ok`, so a snapshot
    ## without them can never checkpoint. The status goes on one line after
    ## the body: `1` or `0` for `ok`, then the message with backslashes and
    ## line breaks escaped. Plain text keeps JSON code out of web bundles.
    with_status : Str, Str, Bool -> Str
    with_status = |body, message, ok| {
        flag = if ok { "1 " } else { "0 " }
        escaped = Str.join_with(List.map(Str.split_on(message, "\\"), |piece| Str.join_with(Str.split_on(piece, "\n"), "\\n")), "\\\\")
        Str.concat(Str.concat(Str.concat(body, status_marker), flag), escaped)
    }

    ## Wrap an app's program so its snapshot keeps the status line. The
    ## app's own snapshot and restore stay as they are and become the body;
    ## the model must have `message` and `ok` fields, as Panel apps do.
    ## A restore whose body does not restore exactly keeps the app's own
    ## result, so older and malformed snapshots behave as before.
    keep_status = |program| {
        ..program,
        snapshot: |model| with_status((program.snapshot)(model), model.message, model.ok),
        restore: |snapshot_text| {
            parts = split_status(snapshot_text)
            restored = (program.restore)(parts.body)
            if parts.has_status and (program.snapshot)(restored) == parts.body {
                { ..restored, message: parts.message, ok: parts.ok }
            } else {
                restored
            }
        },
    }

    ## Split a snapshot written by `with_status` into its body and status.
    ## Older snapshots, with no status line, come back whole as the body
    ## with `has_status` false.
    split_status : Str -> { body : Str, has_status : Bool, message : Str, ok : Bool }
    split_status = |snapshot_text| {
        parts = Str.split_on(snapshot_text, status_marker)
        n = List.len(parts)
        whole = { body: snapshot_text, has_status: Bool.False, message: "", ok: Bool.True }
        status = List.last(parts) ?? ""
        flag = Str.starts_with(status, "1 ") or Str.starts_with(status, "0 ")
        if n < 2 or !flag {
            whole
        } else {
            body = Str.join_with(List.take_first(parts, n - 1), status_marker)
            escaped = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(status), 2))
            message = Str.join_with(List.map(Str.split_on(escaped, "\\\\"), |piece| Str.join_with(Str.split_on(piece, "\\n"), "\n")), "\\")
            { body: body, has_status: Bool.True, message: message, ok: Str.starts_with(status, "1 ") }
        }
    }

    ## Keep the existing records schema and the empty-object encoding fallback.
    records : Data -> Str
    records = |data| encode_records(data, ReadOnly)

    ## Provide a dedicated input for a single text field. The limit applies
    ## to UTF-8 bytes of the value. The app validates every submitted command.
    editable_records : Data, Entry -> Str
    editable_records = |data, entry| encode_records(data, Editable(entry))
}

## Separates a snapshot body from the status line `with_status` appends.
status_marker : Str
status_marker = "\n#status "

encode_records : Panel.Data, [ReadOnly, Editable(Panel.Entry)] -> Str
encode_records = |data, mode| {
    fields = [
        { key: "app_id", value: RocJson.String(data.app_id) },
        { key: "message", value: RocJson.String(data.message) },
        { key: "ok", value: RocJson.Bool(data.ok) },
        { key: "lines", value: RocJson.from_strings(data.lines) },
    ]
    payload = match mode {
        ReadOnly => fields
        Editable(entry) => {
            input = RocJson.Object([
                { key: "label", value: RocJson.String(entry.label) },
                { key: "verb", value: RocJson.String(entry.verb) },
                { key: "submit", value: RocJson.String(entry.submit) },
                { key: "limit", value: RocJson.Number(entry.limit.to_str()) },
                { key: "value", value: RocJson.String(entry.value) },
            ])
            List.append(fields, { key: "input", value: input })
        }
    }
    match RocJson.encode(RocJson.Object(payload)) {
        Ok(json) => json
        Err(_) => "{}"
    }
}

standard_actions : Str -> List(Panel.Action)
standard_actions = |label| [
    Ui.action("example", "example", label),
    Ui.action("reset", "reset", "Start over"),
]

# Unit expectations for Panel.ok_data, error_data, is_error, line_count, and has_results.
expect {
    ok_panel = Panel.ok_data("demo", "Demo", ["row 1", "row 2"], "Ready")
    err_panel = Panel.error_data("demo", "Demo", [], "Invalid command")
    Panel.is_error(ok_panel) == Bool.False and
        Panel.is_error(err_panel) == Bool.True and
        Panel.line_count(ok_panel) == 2 and
        Panel.line_count(err_panel) == 0 and
        Panel.has_results(ok_panel) == Bool.True and
        Panel.has_results(err_panel) == Bool.False
}

expect {
    base = Panel.ok_data("demo", "Demo", ["first"], "Ready")
    appended = Panel.append_line(base, "second")
    replaced = Panel.with_lines(appended, ["only"])
    updated = Panel.with_message(replaced, "Updated")
    cleared = Panel.clear_lines(updated)
    Panel.line_count(appended) == 2 and
        Panel.line_count(replaced) == 1 and
        updated.message == "Updated" and
        Panel.line_count(cleared) == 0 and
        !Panel.has_results(cleared) and
        cleared.message == "Updated"
}
