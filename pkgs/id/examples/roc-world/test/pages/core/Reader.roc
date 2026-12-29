## A typed two-at-a-time page consumer for the native and web conformance tests.
## Only a host event for the current request advances the cursor.
import lib.RocJson
import lib.RocCap

Model : { ref : Str, query : Str, index : U64, cursor : RocJson, items : List(RocJson), done : Bool }

Reader := {}.{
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
}

init : U64 -> Model
init = |_seed| { ref: "", query: "", index: 0, cursor: RocJson.Null, items: [], done: Bool.True }

field : RocJson, Str -> RocJson
field = |doc, key| match RocJson.get(doc, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

encode : RocJson -> Str
encode = |doc| match RocJson.encode(doc) {
    Ok(text) => text
    Err(_) => "{}"
}

request_id : Model -> Str
request_id = |model| Str.concat("p", model.index.to_str())

wants : Model -> Str
wants = |model| if model.done { "{}" } else {
    args = RocJson.Object([
        { key: "ref", value: RocJson.String(model.ref) },
        { key: "query", value: RocJson.String(model.query) },
        { key: "limit", value: RocJson.Number("2") },
        { key: "cursor", value: model.cursor },
    ])
    req = RocJson.Object([
        { key: "cap", value: RocJson.String("graph.get") },
        { key: "id", value: RocJson.String(request_id(model)) },
        { key: "args", value: args },
    ])
    encode(RocJson.Object([{ key: "requests", value: RocJson.Array([req]) }]))
}

update : Model, U64, Str -> Model
update = |model, pid, text| {
    if pid != 0 {
        match RocJson.decode(text) {
            Ok(doc) => {
                ref = RocCap.string_field(doc, "ref")
                query = RocCap.string_field(doc, "query")
                if ref == "" or query == "" { model } else {
                    { ref, query, index: 0, cursor: RocJson.Null, items: [], done: Bool.False }
                }
            }
            Err(_) => model
        }
    } else {
        reply = RocCap.parse_result(text)
        if model.done or !reply.is_result or !reply.ok or reply.id != request_id(model) { model }
        else {
            cursor = field(reply.value, "cursor")
            more = RocCap.string_field(cursor, "position") != ""
            items = List.concat(model.items, RocCap.list_field(reply.value, "items"))
            { ref: model.ref, query: model.query, index: model.index + 1, cursor, items, done: !more or model.index >= 15 }
        }
    }
}

view : Model -> Str
view = |model| encode(RocJson.Array(model.items))

layout : Model, U64, U64 -> Str
layout = |_model, _w, _h| ""

records : Model -> Str
records = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "ref", value: RocJson.String(model.ref) },
    { key: "query", value: RocJson.String(model.query) },
    { key: "index", value: RocJson.Number(model.index.to_str()) },
    { key: "cursor", value: model.cursor },
    { key: "items", value: RocJson.Array(model.items) },
    { key: "done", value: RocJson.Bool(model.done) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        ref: RocCap.string_field(doc, "ref"),
        query: RocCap.string_field(doc, "query"),
        index: RocJson.get_u64_or(doc, "index", 0),
        cursor: field(doc, "cursor"),
        items: RocCap.list_field(doc, "items"),
        done: RocJson.get_bool_or(doc, "done", Bool.True),
    }
    Err(_) => init(0)
}
