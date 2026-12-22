import lib.Ui
import lib.Line
import lib.RocJson

## Project a small results panel into semantic UI, plain text and JSON records.
Panel := {}.{
    Data : { app_id : Str, title : Str, lines : List(Str), message : Str, ok : Bool }
    Action : { id : Str, action : Str, label : Str }
    Entry : { label : Str, verb : Str, submit : Str, limit : U64, value : Str }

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

    ## Construct a non-error panel state with shared defaults across hosts.
    ok_data : Str, Str, List(Str), Str -> Data
    ok_data = |app_id, title, lines, message| {
        app_id,
        title,
        lines,
        message,
        ok: Bool.True,
    }

    ## Construct an error panel state while preserving any previous result lines.
    error_data : Str, Str, List(Str), Str -> Data
    error_data = |app_id, title, lines, message| {
        app_id,
        title,
        lines,
        message,
        ok: Bool.False,
    }

    ## Report whether the panel is in a non-error state.
    is_ok : Data -> Bool
    is_ok = |data| data.ok

    ## Report whether the panel carries any result lines.
    has_results : Data -> Bool
    has_results = |data| !List.is_empty(data.lines)

    ## Count the result lines currently carried by the panel.
    line_count : Data -> U64
    line_count = |data| List.len(data.lines)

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

    ## Keep the existing records schema and the empty-object encoding fallback.
    records : Data -> Str
    records = |data| encode_records(data, ReadOnly)

    ## Provide a dedicated input for a single text field. The limit applies
    ## to UTF-8 bytes of the value. The app validates every submitted command.
    editable_records : Data, Entry -> Str
    editable_records = |data, entry| encode_records(data, Editable(entry))
}

encode_records : Panel.Data, [ReadOnly, Editable(Panel.Entry)] -> Str
encode_records = |data, mode| {
    fields = [
        { key: "app_id", value: RocJson.String(data.app_id) },
        { key: "message", value: RocJson.String(data.message) },
        { key: "ok", value: RocJson.Bool(data.ok) },
        { key: "lines", value: RocJson.Array(List.map(data.lines, |line| RocJson.String(line))) },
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

expect {
    d = Panel.ok_data("calc", "Calculator", ["2 + 2 = 4"], "Ready")
    Panel.is_ok(d) == Bool.True and Panel.has_results(d) == Bool.True and Panel.line_count(d) == 1
}
expect {
    d = Panel.error_data("calc", "Calculator", [], "Invalid input")
    Panel.is_ok(d) == Bool.False and Panel.has_results(d) == Bool.False and Panel.line_count(d) == 0
}
expect {
    d = Panel.ok_data("calc", "Calculator", ["4"], "Done")
    Panel.text(d) == "Calculator\n4\nDone"
}
expect {
    d = Panel.error_data("calc", "Calculator", ["4"], "Bad op")
    Panel.text(d) == "Calculator\nError: Bad op\nPrevious result\n4"
}
