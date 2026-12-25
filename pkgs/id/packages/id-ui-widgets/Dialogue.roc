## Semantic NPC choices, without applying game effects or sending messages.
Dialogue := {}.{
    Availability := [Enabled, Disabled(Str)].{}
    Choice := { id : Str, label : Str, availability : Availability }.{}
    Cursor := [Stay, Next, Previous].{}
    Focus := [None, On(Str)].{}
    Panel := { prompt : Str, choices : List(Choice), focus : Focus }.{}
    Failure := [BadPrompt, TooManyChoices, BadChoice, DuplicateId, Unavailable].{}

    ## Hard upper bound on choices enforced by validate.
    max_choices : U64
    max_choices = 12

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

    ## Resolve a one-based displayed row against the fresh list. Disabled
    ## rows still occupy a number. Refuse stale row-to-ID bindings.
    choose_row : Str, List(Choice), U64, Str -> Try(Str, Failure)
    choose_row = |prompt, choices, row, shown_id| match validate(prompt, choices) {
        Err(reason) => Err(reason)
        Ok(_) => {
            if row == 0 or row > List.len(choices) { Err(Failure.Unavailable) }
            else { match List.get(choices, row - 1) {
                Ok(choice) => if choice.id == shown_id and is_enabled(choice) { Ok(choice.id) }
                    else { Err(Failure.Unavailable) }
                Err(_) => Err(Failure.Unavailable)
            } }
        }
    }

    ## Number of enabled choices in a projected dialogue panel.
    enabled_count : Panel -> U64
    enabled_count = |panel| List.len(List.keep_if(panel.choices, is_enabled))

    ## Number of disabled choices retained for display in a projected panel.
    disabled_count : Panel -> U64
    disabled_count = |panel| List.len(panel.choices) - enabled_count(panel)

    ## Whether at least one choice in the projected panel is enabled.
    has_enabled_choices : Panel -> Bool
    has_enabled_choices = |panel| enabled_count(panel) > 0

    ## Total number of choices (enabled and disabled) retained in a projected panel.
    choice_count : Panel -> U64
    choice_count = |panel| List.len(panel.choices)

    ## Ordered IDs of all enabled choices in a projected panel.
    enabled_ids : Panel -> List(Str)
    enabled_ids = |panel| List.map(List.keep_if(panel.choices, is_enabled), |choice| choice.id)

    ## Extract the currently focused choice ID, or NoFocus when nothing can be focused.
    focused_id : Panel -> Try(Str, [NoFocus])
    focused_id = |panel| match panel.focus {
        Focus.On(id) => Ok(id)
        Focus.None => Err(NoFocus)
    }
    ## One-based displayed position of an enabled focused choice.
    ## Disabled rows occupy a position, just as they do for choose_row.
    focused_row : Panel -> Try(U64, [NoFocus])
    focused_row = |panel| match focused_id(panel) {
        Err(_) => Err(NoFocus)
        Ok(id) => {
            rows = List.map_with_index(panel.choices, |choice, index| { choice, index })
            List.fold_until(rows, Err(NoFocus), |_, row|
                if row.choice.id == id and is_enabled(row.choice) { Break(Ok(row.index + 1)) }
                else { Continue(Err(NoFocus)) })
        }
    }

    ## Report whether the given choice ID is currently focused in the projected panel.
    is_focused : Panel, Str -> Bool
    is_focused = |panel, id| match panel.focus {
        Focus.On(focused) => focused == id
        Focus.None => Bool.False
    }

    ## Find the one-based display row for a choice ID in a projected panel, matching choose_row.
    row_for_id : Panel, Str -> Try(U64, [NotFound])
    row_for_id = |panel, id| {
        indexed = List.map_with_index(panel.choices, |choice, index| { id: choice.id, row: index + 1 })
        match List.find_first(indexed, |entry| entry.id == id) {
            Ok(entry) => Ok(entry.row)
            Err(_) => Err(NotFound)
        }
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
    else if List.len(choices) > Dialogue.max_choices { Err(Dialogue.Failure.TooManyChoices) }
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

expect {
    choices = [
        { id: "ask", label: "Ask", availability: Dialogue.Availability.Enabled },
        { id: "bribe", label: "Bribe", availability: Dialogue.Availability.Disabled("Need coin") },
        { id: "leave", label: "Leave", availability: Dialogue.Availability.Enabled },
    ]
    next = Dialogue.project("Who goes there?", choices, "ask", Dialogue.Cursor.Next) ?? crash "next panel"
    prev = Dialogue.project("Who goes there?", choices, "ask", Dialogue.Cursor.Previous) ?? crash "prev panel"
    stale = Dialogue.project("Who goes there?", choices, "missing", Dialogue.Cursor.Next) ?? crash "stale panel"
    none_enabled = Dialogue.project(
        "Locked",
        [{ id: "open", label: "Open", availability: Dialogue.Availability.Disabled("No key") }],
        "open",
        Dialogue.Cursor.Stay,
    ) ?? crash "disabled panel"
    Dialogue.focused_id(next) == Ok("leave")
        and Dialogue.focused_id(prev) == Ok("leave")
        and Dialogue.focused_id(stale) == Ok("ask")
        and Dialogue.enabled_count(next) == 2
        and Dialogue.disabled_count(next) == 1
        and Dialogue.has_enabled_choices(next)
        and !Dialogue.has_enabled_choices(none_enabled)
        and Dialogue.focused_id(none_enabled) == Err(NoFocus)
        and match Dialogue.choose("Who goes there?", choices, "ask") { Ok("ask") => Bool.True, _ => Bool.False }
        and match Dialogue.choose("Who goes there?", choices, "bribe") { Err(Dialogue.Failure.Unavailable) => Bool.True, _ => Bool.False }
}

# Unit expectations for choice_count, enabled_ids, is_focused, and row_for_id.
expect {
    choices = [
        { id: "ask", label: "Ask", availability: Dialogue.Availability.Enabled },
        { id: "bribe", label: "Bribe", availability: Dialogue.Availability.Disabled("Need coin") },
        { id: "leave", label: "Leave", availability: Dialogue.Availability.Enabled },
    ]
    panel = Dialogue.project("Who goes there?", choices, "ask", Dialogue.Cursor.Next) ?? crash "panel"
    leave_row = Dialogue.row_for_id(panel, "leave") ?? 0
    Dialogue.choice_count(panel) == 3
        and Dialogue.enabled_ids(panel) == ["ask", "leave"]
        and Dialogue.is_focused(panel, "leave")
        and !Dialogue.is_focused(panel, "ask")
        and Dialogue.row_for_id(panel, "ask") == Ok(1)
        and Dialogue.row_for_id(panel, "bribe") == Ok(2)
        and leave_row == 3
        and Dialogue.row_for_id(panel, "missing") == Err(NotFound)
        and match Dialogue.choose_row("Who goes there?", choices, leave_row, "leave") {
            Ok("leave") => Bool.True
            _ => Bool.False
        }
}
