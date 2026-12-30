import widgets.CharacterCard

CharacterConsumer := {}.{}

blank_draft : CharacterCard.Draft
blank_draft = { name: "  ", archetype: CharacterCard.Choice.Unpicked, appearance: CharacterCard.Choice.Unpicked }

expect match CharacterCard.project(blank_draft) {
    Ok(card) => match (card.draft.archetype, card.draft.appearance, card.missing) {
        (CharacterCard.Choice.Unpicked, CharacterCard.Choice.Unpicked,
            [CharacterCard.Field.Name, CharacterCard.Field.Archetype, CharacterCard.Field.Appearance]) =>
            !card.ready and card.draft.name == blank_draft.name
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match (CharacterCard.project({ ..blank_draft, name: "Renée", archetype: CharacterCard.Choice.Picked("Explorer") }),
    CharacterCard.project({ name: "Renée", archetype: CharacterCard.Choice.Picked("Explorer"), appearance: CharacterCard.Choice.Picked("Olive") })) {
    (Ok(partial), Ok(complete)) => match partial.missing {
        [CharacterCard.Field.Appearance] => !partial.ready and complete.ready
            and List.is_empty(complete.missing) and complete.draft.name == "Renée"
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    exact = Str.join_with(List.repeat("é", 40), "")
    long = Str.join_with(List.repeat("é", 41), "")
    match (CharacterCard.project({ ..blank_draft, name: exact }),
        CharacterCard.project({ ..blank_draft, name: long }),
        CharacterCard.project({ ..blank_draft, archetype: CharacterCard.Choice.Picked("  ") }),
        CharacterCard.project({ ..blank_draft, appearance: CharacterCard.Choice.Picked("Line\nbreak") })) {
        (Ok(_), Err(CharacterCard.Failure.BadName), Err(CharacterCard.Failure.BadArchetype), Err(CharacterCard.Failure.BadAppearance)) => Bool.True
        _ => Bool.False
    }
}

# The cap is in UTF-8 bytes, not the number of characters. Both choices
# accept exactly 96 bytes and reject an additional three-byte character.
expect {
    exact_choice = Str.join_with(List.repeat("界", 32), "")
    long_choice = Str.join_with(List.repeat("界", 33), "")
    filled : CharacterCard.Draft
    filled = { name: "Mina", archetype: CharacterCard.Choice.Picked(exact_choice), appearance: CharacterCard.Choice.Picked(exact_choice) }
    match (
        CharacterCard.project(filled),
        CharacterCard.project({ ..filled, archetype: CharacterCard.Choice.Picked(long_choice) }),
        CharacterCard.project({ ..filled, appearance: CharacterCard.Choice.Picked(long_choice) }),
    ) {
        (Ok(card), Err(CharacterCard.Failure.BadArchetype), Err(CharacterCard.Failure.BadAppearance)) =>
            card.ready and List.is_empty(card.missing)
        _ => Bool.False
    }
}
