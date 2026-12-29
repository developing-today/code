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
        { key: "history", value: RocJson.from_strings(history) },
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

    ## A save with one line of text kept beside it under `key`, such as the
    ## notice a refused command left. Replay cannot rebuild text that was
    ## never taped, so without it a world host that restores the save would
    ## publish different records (#32066).
    with_note : Str, Str, Str -> Str
    with_note = |save, key, note| RocJson.with_field(save, key, RocJson.String(note))

    ## Put back the note `with_note` kept. `restored` is the game the save
    ## replayed to, `note_of` and `set_note` read and replace its note, and
    ## `save_of` writes a game back out. The note is kept only when the text
    ## is exactly the save of the noted game, so a refused or edited save
    ## stays as `restored` left it, and a save from before notes existed
    ## keeps the replayed note.
    keep_note = |text, key, restored, note_of, set_note, save_of| {
        noted = set_note(restored, RocJson.string_field_or(text, key, note_of(restored)))
        if save_of(noted) == text { noted } else { restored }
    }

    ## A save with a list of lines kept beside it under `key`, such as the
    ## audio cues of the last frame, for the same reason as `with_note`.
    with_list : Str, Str, List(Str) -> Str
    with_list = |save, key, lines| RocJson.with_field(save, key, RocJson.from_strings(lines))

    ## Put back the lines `with_list` kept, under the same rule as
    ## `keep_note`: only a text that is exactly the save of the listed game
    ## keeps them, and an older save keeps the replayed lines.
    keep_list = |text, key, restored, lines_of, set_lines, save_of| {
        kept = match RocJson.decode(text) {
            Ok(doc) => RocJson.get_strings_or(doc, key, lines_of(restored))
            Err(_) => lines_of(restored)
        }
        listed = set_lines(restored, kept)
        if save_of(listed) == text { listed } else { restored }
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
