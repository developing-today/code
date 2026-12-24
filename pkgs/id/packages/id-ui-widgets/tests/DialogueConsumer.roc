import widgets.Dialogue

DialogueConsumer := {}.{}

prompt = "What brings you to the harbor?"

choices : List(Dialogue.Choice)
choices = [
    { id: "trade", label: "Trade", availability: Dialogue.Availability.Enabled },
    { id: "charter", label: "Charter passage", availability: Dialogue.Availability.Disabled("Requires a permit") },
    { id: "leave", label: "Leave", availability: Dialogue.Availability.Enabled },
]

expect match (Dialogue.project(prompt, choices, "trade", Dialogue.Cursor.Next),
    Dialogue.project(prompt, choices, "leave", Dialogue.Cursor.Next),
    Dialogue.project(prompt, choices, "trade", Dialogue.Cursor.Previous)) {
    (Ok(next), Ok(wrap), Ok(back)) => match (next.focus, wrap.focus, back.focus) {
        (Dialogue.Focus.On("leave"), Dialogue.Focus.On("trade"), Dialogue.Focus.On("leave")) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Dialogue.project(prompt, choices, "charter", Dialogue.Cursor.Previous),
    Dialogue.project(prompt, choices, "gone", Dialogue.Cursor.Next)) {
    (Ok(stale), Ok(missing)) => match (stale.focus, missing.focus) {
        (Dialogue.Focus.On("trade"), Dialogue.Focus.On("trade")) =>
            List.len(stale.choices) == 3 and stale.prompt == prompt
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Dialogue.project(prompt, [], "", Dialogue.Cursor.Stay),
    Dialogue.project(prompt, [{ id: "locked", label: "Locked", availability: Dialogue.Availability.Disabled("Need a key") }],
        "locked", Dialogue.Cursor.Stay)) {
    (Ok(empty), Ok(blocked)) => match (empty.focus, blocked.focus) {
        (Dialogue.Focus.None, Dialogue.Focus.None) => List.len(blocked.choices) == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Dialogue.choose(prompt, choices, "trade"), Dialogue.choose(prompt, choices, "charter"),
    Dialogue.choose(prompt, choices, "missing")) {
    (Ok("trade"), Err(Dialogue.Failure.Unavailable), Err(Dialogue.Failure.Unavailable)) => Bool.True
    _ => Bool.False
}

expect {
    row : Dialogue.Choice
    row = { id: "a", label: "A", availability: Dialogue.Availability.Enabled }
    match (Dialogue.project(" ", choices, "", Dialogue.Cursor.Stay),
        Dialogue.project(prompt, List.repeat(row, 13), "", Dialogue.Cursor.Stay),
        Dialogue.project(prompt, [row, { ..row, label: "B" }], "", Dialogue.Cursor.Stay),
        Dialogue.choose(prompt, [{ ..row, availability: Dialogue.Availability.Disabled(" ") }], "a")) {
        (Err(Dialogue.Failure.BadPrompt), Err(Dialogue.Failure.TooManyChoices),
            Err(Dialogue.Failure.DuplicateId), Err(Dialogue.Failure.BadChoice)) => Bool.True
        _ => Bool.False
    }
}

expect {
    stale = List.map(choices, |choice| if choice.id == "trade" {
        { ..choice, availability: Dialogue.Availability.Disabled("Shop closed") }
    } else { choice })
    match (Dialogue.choose(prompt, stale, "trade"), Dialogue.project(prompt, stale, "trade", Dialogue.Cursor.Stay)) {
        (Err(Dialogue.Failure.Unavailable), Ok(panel)) => match panel.focus {
            Dialogue.Focus.On("leave") => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match (
    Dialogue.choose_row(prompt, choices, 1, "trade"),
    Dialogue.choose_row(prompt, choices, 2, "charter"),
    Dialogue.choose_row(prompt, choices, 3, "leave"),
    Dialogue.choose_row(prompt, choices, 0, "trade"),
    Dialogue.choose_row(prompt, choices, 18446744073709551615, "leave"),
) {
    (Ok("trade"), Err(Dialogue.Failure.Unavailable), Ok("leave"), Err(Dialogue.Failure.Unavailable),
        Err(Dialogue.Failure.Unavailable)) => Bool.True
    _ => Bool.False
}

expect {
    fresh : List(Dialogue.Choice)
    fresh = [{ id: "new", label: "New", availability: Dialogue.Availability.Enabled },
        { id: "trade", label: "Trade", availability: Dialogue.Availability.Enabled }]
    match (Dialogue.choose_row(prompt, fresh, 1, "trade"), Dialogue.choose_row(prompt, fresh, 2, "trade"),
        Dialogue.choose_row(" ", fresh, 1, "new")) {
        (Err(Dialogue.Failure.Unavailable), Ok("trade"), Err(Dialogue.Failure.BadPrompt)) => Bool.True
        _ => Bool.False
    }
}

expect {
    focus_rows = [
        { id: "locked", label: "Locked", availability: Dialogue.Availability.Disabled("Needs a key") },
        { id: "ask", label: "Ask", availability: Dialogue.Availability.Enabled },
        { id: "leave", label: "Leave", availability: Dialogue.Availability.Enabled },
    ]
    match (
        Dialogue.project("Speak", focus_rows, "", Dialogue.Cursor.Stay),
        Dialogue.project("Speak", focus_rows, "ask", Dialogue.Cursor.Next),
        Dialogue.project("Speak", [], "", Dialogue.Cursor.Stay),
    ) {
        (Ok(first), Ok(next), Ok(empty)) => match (
            Dialogue.focused_row(first), Dialogue.focused_row(next), Dialogue.focused_row(empty),
        ) {
            (Ok(2), Ok(3), Err(NoFocus)) => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
}

## Moving focus on refresh does not activate a stale displayed row.
expect {
    first : Dialogue.Choice
    first = { id: "ask", label: "Ask", availability: Dialogue.Availability.Enabled }
    second : Dialogue.Choice
    second = { id: "leave", label: "Leave", availability: Dialogue.Availability.Enabled }
    displayed = [first, second]
    fresh = [{ ..first, availability: Dialogue.Availability.Disabled("Unavailable now") }, second]
    match (
        Dialogue.project("Speak", displayed, "ask", Dialogue.Cursor.Stay),
        Dialogue.project("Speak", fresh, "ask", Dialogue.Cursor.Stay),
        Dialogue.choose_row("Speak", fresh, 1, "ask"),
        Dialogue.choose_row("Speak", fresh, 2, "leave"),
    ) {
        (Ok(before), Ok(after), Err(Dialogue.Failure.Unavailable), Ok("leave")) =>
            match (Dialogue.focused_row(before), Dialogue.focused_row(after)) {
                (Ok(1), Ok(2)) => Bool.True
                _ => Bool.False
            }
        _ => Bool.False
    }
}
