import lib.Ui
import lib.Line
import lib.RocJson

## Project a small results panel into semantic UI, plain text and JSON records.
Panel := {}.{
    Data : { app_id : Str, title : Str, lines : List(Str), message : Str, ok : Bool }
    Action : { id : Str, action : Str, label : Str }

    ## A general action list supports app-specific flows beyond example/reset.
    render : Data, List(Action) -> Str
    render = |data, actions| {
        body = List.concat([Ui.heading(1, data.title)], List.map(data.lines, |line| Ui.text(line)))
        root = Ui.document([Ui.page(data.title, List.append(body, Ui.text(data.message)))])
        Ui.render_json(Ui.doc(data.title, root, actions))
    }

    standard : Data, Str -> Str
    standard = |data, example_label| render(data, [
        Ui.action("example", "example", example_label),
        Ui.action("reset", "reset", "Start over"),
    ])

    text : Data -> Str
    text = |data| Line.format_lines(List.concat([data.title], List.append(data.lines, data.message)))

    ## Keep the existing records schema and the empty-object encoding fallback.
    records : Data -> Str
    records = |data| match RocJson.encode(RocJson.Object([
        { key: "app_id", value: RocJson.String(data.app_id) },
        { key: "message", value: RocJson.String(data.message) },
        { key: "ok", value: RocJson.Bool(data.ok) },
        { key: "lines", value: RocJson.Array(List.map(data.lines, |line| RocJson.String(line))) },
    ])) {
        Ok(json) => json
        Err(_) => "{}"
    }
}
