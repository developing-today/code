import lib.RocJson
import lib.RocCap
import lib.Line

## Platform-agnostic Lounge app: presence, chat.say greetings with full UTF-8
## preservation, time.tick -> time.now polling, and total JSON snapshot/restore.

Model : {
    joins : U64,
    denied : U64,
    cap : RocCap,
    last_now : Str,
}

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
        init,
        update: |model, line| update(model, 1, line),
        view: |model| Line.sanitize(view(model)),
    }
}

init : U64 -> Model
init = |_seed| { joins: 0, denied: 0, cap: RocCap.empty, last_now: "" }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    match RocJson.decode(ev) {
        Err(_) => model
        Ok(event) => {
            cap = string_field(event, "cap")
            event_name = string_field(event, "event")
            if cap == "players" and event_name == "joined" {
                name = Line.sanitize(string_field(field(event, "participant"), "name"))
                issued = RocCap.issue(model.cap, "chat.say")
                request = RocCap.chat_request(issued.id, Str.concat("Welcome, ", Str.concat(name, "!")))
                {
                    joins: model.joins + 1,
                    denied: model.denied,
                    cap: RocCap.attach(issued.session, issued.id, request),
                    last_now: model.last_now,
                }
            } else if cap == "time.tick" {
                issued = RocCap.issue(model.cap, "time.now")
                request = RocCap.now_request(issued.id)
                {
                    joins: model.joins,
                    denied: model.denied,
                    cap: RocCap.attach(issued.session, issued.id, request),
                    last_now: model.last_now,
                }
            } else if cap == "result" {
                id = string_field(event, "id")
                answered = RocCap.answered(model.cap, id)
                ok = bool_field(event, "ok")
                if answered == "chat.say" {
                    denied = if ok { model.denied } else { model.denied + 1 }
                    {
                        joins: model.joins,
                        denied: denied,
                        cap: RocCap.done(model.cap, id),
                        last_now: model.last_now,
                    }
                } else if answered == "time.now" {
                    last_now = if ok { number_field(field(event, "value"), "now") } else { model.last_now }
                    {
                        joins: model.joins,
                        denied: model.denied,
                        cap: RocCap.done(model.cap, id),
                        last_now: last_now,
                    }
                } else {
                    model
                }
            } else {
                model
            }
        }
    }
}

view : Model -> Str
view = |model|
    "lounge joins=${model.joins.to_str()} denied=${model.denied.to_str()} last=${model.last_now}"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "joins", value: RocJson.Number(model.joins.to_str()) },
        { key: "denied", value: RocJson.Number(model.denied.to_str()) },
        { key: "last_now", value: RocJson.Number(num_of(model.last_now).to_str()) },
    ]),
)

wants : Model -> Str
wants = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        {
            key: "subscribe",
            value: RocJson.Array([
                RocJson.String("players"),
                RocJson.String("time.tick:5000"),
            ]),
        },
        { key: "requests", value: RocJson.Array(RocCap.requests(model.cap)) },
    ]),
)

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "joins", value: RocJson.Number(model.joins.to_str()) },
        { key: "denied", value: RocJson.Number(model.denied.to_str()) },
        { key: "counter", value: RocJson.Number(RocCap.counter(model.cap).to_str()) },
        { key: "last_now", value: RocJson.String(model.last_now) },
        { key: "requests", value: RocJson.Array(RocCap.requests(model.cap)) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        joins = num_of(number_field(doc, "joins"))
        denied = num_of(number_field(doc, "denied"))
        counter = num_of(number_field(doc, "counter"))
        last_now = Line.sanitize(string_field(doc, "last_now"))
        reqs = match RocJson.as_array(field(doc, "requests")) {
            Ok(items) => items
            Err(_) => []
        }
        {
            joins,
            denied,
            cap: RocCap.from_pending(counter, reqs),
            last_now,
        }
    }
}

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "lounge attempted to encode an invalid JSON value"
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field = |value, key| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

number_field = |value, key| match RocJson.as_number(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

bool_field = |value, key| match RocJson.as_bool(field(value, key)) {
    Ok(boolean) => boolean
    Err(_) => Bool.False
}

num_of = |text| match U64.from_str(text) {
    Ok(value) => value
    Err(_) => 0
}

expect view(init(0)) == "lounge joins=0 denied=0 last="
expect {
    m1 = update(init(0), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice-Café-東京-🚀\"}}")
    m1.joins == 1 and Str.contains(wants(m1), "Alice-Café-東京-🚀")
}
expect {
    m1 = update(init(0), 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice\"}}")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"r0\",\"ok\":true}")
    m3 = update(m2, 0, "{\"cap\":\"time.tick\",\"now\":5000,\"interval\":5000}")
    m4 = update(m3, 0, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true,\"value\":{\"now\":5000}}")
    view(m4) == "lounge joins=1 denied=0 last=5000" and view(restore(snapshot(m4))) == view(m4)
}
expect view(restore("{{bad")) == "lounge joins=0 denied=0 last="
