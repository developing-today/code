## Semantic NPC choices, without applying game effects or sending messages.
Dialogue := {}.{
    Availability := [Enabled, Disabled(Str)].{}
    Choice := { id : Str, label : Str, availability : Availability }.{}
    Cursor := [Stay, Next, Previous].{}
    Focus := [None, On(Str)].{}
    Panel := { prompt : Str, choices : List(Choice), focus : Focus }.{}
    Failure := [BadPrompt, TooManyChoices, BadChoice, DuplicateId, Unavailable].{}

    ## Retain disabled choices for display. Focus only enabled choices,
    ## wrapping on navigation. A stale current ID picks the first enabled
    ## choice regardless of direction.
    project : Str, List(Choice), Str, Cursor -> Try(Panel, Failure)
    project = |prompt, choices, current, cursor| match validate(prompt, choices) {
        Err(reason) => Err(reason)
        Ok(_) => {
            enabled = List.keep_if(choices, |choice| is_enabled(choice))
            size = List.len(enabled)
            focus = if size == 0 { Focus.None }
                else {
                    indices = List.map_with_index(enabled, |choice, index| { choice, index })
                    found = List.fold_until(indices, size, |_, row|
                        if row.choice.id == current { Break(row.index) } else { Continue(size) })
                    index = if found == size { 0 }
                        else { match cursor {
                            Cursor.Stay => found
                            Cursor.Next => (found + 1) % size
                            Cursor.Previous => (found + size - 1) % size
                        } }
                    match List.get(enabled, index) {
                        Ok(choice) => Focus.On(choice.id)
                        Err(_) => Focus.None
                    }
                }
            Ok({ prompt, choices, focus })
        }
    }

    ## Validate the fresh input at activation, not a previous projection.
    ## Identifies a choice; the game still decides and applies its effects.
    choose : Str, List(Choice), Str -> Try(Str, Failure)
    choose = |prompt, choices, id| match validate(prompt, choices) {
        Err(reason) => Err(reason)
        Ok(_) => {
            if List.any(choices, |choice| choice.id == id and is_enabled(choice)) { Ok(id) }
            else { Err(Failure.Unavailable) }
        }
    }
}

is_enabled : Dialogue.Choice -> Bool
is_enabled = |choice| match choice.availability {
    Dialogue.Availability.Enabled => Bool.True
    _ => Bool.False
}

text_ok : Str, U64 -> Bool
text_ok = |raw, limit| List.len(Str.to_utf8(raw)) <= limit and Str.trim(raw) != ""

validate : Str, List(Dialogue.Choice) -> Try({}, Dialogue.Failure)
validate = |prompt, choices| {
    if !text_ok(prompt, 512) { Err(Dialogue.Failure.BadPrompt) }
    else if List.len(choices) > 12 { Err(Dialogue.Failure.TooManyChoices) }
    else if List.any(choices, |choice| !text_ok(choice.id, 48) or !text_ok(choice.label, 160) or
        (match choice.availability {
            Dialogue.Availability.Enabled => Bool.False
            Dialogue.Availability.Disabled(reason) => !text_ok(reason, 160)
        })) { Err(Dialogue.Failure.BadChoice) }
    else {
        seen = List.fold(choices, Dict.empty(), |ids, choice| Dict.insert(ids, choice.id, Bool.True))
        if Dict.len(seen) != List.len(choices) { Err(Dialogue.Failure.DuplicateId) }
        else { Ok({}) }
    }
}
