import lib.RocJson

## Saves that keep a puzzle's seed, every command it accepted, and a hash of
## where those commands lead: `{"version":1,"seed":7,"history":["bulb A2"],
## "hash":"123"}`. Restoring replays the history from the seed and keeps the
## result only when every command changed the game, the history matches,
## and the replayed game hashes to the saved value.
HistorySave := {}.{
    ## The save text.
    write : U64, List(Str), U64 -> Str
    write = |seed, history, hash| encode(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(seed.to_str()) },
        { key: "history", value: RocJson.Array(List.map(history, |line| RocJson.String(line))) },
        { key: "hash", value: RocJson.String(hash.to_str()) },
    ]))

    ## Replay a save made with `write`, as player 0. `start(seed)` is the
    ## fresh game, `step(model, command)` applies one command, `history_of`
    ## and `hash_of` read the replayed game; anything that does not check out
    ## gives `start(0)`.
    restore = |text, start, step, history_of, hash_of| match RocJson.decode(text) {
        Ok(doc) => {
            fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
            numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
            history = strings_field(doc, "history")
            replay = List.fold(history, { model: start(number_field(doc, "seed")), ok: Bool.True }, |acc, line| {
                next = step(acc.model, line)
                { model: next, ok: acc.ok and next != acc.model }
            })
            rebuilt = replay.model
            valid = fields_valid and numbers_valid and has_array_field(doc, "history") and number_field(doc, "version") == 1 and replay.ok and history_of(rebuilt) == history and hash_of(rebuilt).to_str() == string_field(doc, "hash")
            if valid { rebuilt } else { start(0) }
        }
        Err(_) => start(0)
    }
}

encode : RocJson -> Str
encode = |json| match RocJson.encode(json) {
    Ok(text) => text
    Err(_) => "{}"
}

field : RocJson, Str -> RocJson
field = |json, key| match RocJson.get(json, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

has_field : RocJson, Str -> Bool
has_field = |json, key| match RocJson.get(json, key) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

string_value : RocJson -> Str
string_value = |json| match RocJson.as_string(json) {
    Ok(value) => value
    Err(_) => ""
}

string_field : RocJson, Str -> Str
string_field = |json, key| string_value(field(json, key))

has_numeric_field : RocJson, Str -> Bool
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

has_array_field : RocJson, Str -> Bool
has_array_field = |json, key| match RocJson.as_array(field(json, key)) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

number_field : RocJson, Str -> U64
number_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

strings_field : RocJson, Str -> List(Str)
strings_field = |json, key| match RocJson.as_array(field(json, key)) {
    Ok(values) => List.map(values, string_value)
    Err(_) => []
}
