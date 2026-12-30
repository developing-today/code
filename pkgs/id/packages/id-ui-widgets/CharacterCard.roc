# ABI.md drift audit (2026-12-26T23:31:37Z, base `6b9baf186025`, Refs #20792, Refs #20785):
# Audited line-by-line against `pkgs/id/examples/roc-world/ABI.md` and
# `pkgs/id/examples/roc-web-wasm/ABI.md`; pure Roc character-card projection
# module (`CharacterCard.project`) with zero host FFI bindings or ABI drift.

## Pure creation summary: it never creates a character or chooses options.
CharacterCard := {}.{
    Choice := [Unpicked, Picked(Str)].{}
    Field := [Name, Archetype, Appearance].{}
    Draft := { name : Str, archetype : Choice, appearance : Choice }.{}
    Card := { draft : Draft, missing : List(Field), ready : Bool }.{}
    Failure := [BadName, BadArchetype, BadAppearance].{}

    project : Draft -> Try(Card, Failure)
    project = |draft| {
        if !valid_text(draft.name, 80) { Err(Failure.BadName) }
        else if !valid_choice(draft.archetype) { Err(Failure.BadArchetype) }
        else if !valid_choice(draft.appearance) { Err(Failure.BadAppearance) }
        else {
            name_missing = if has_text(draft.name) { [] } else { [Field.Name] }
            archetype_missing = match draft.archetype {
                Choice.Unpicked => [Field.Archetype]
                Choice.Picked(_) => []
            }
            appearance_missing = match draft.appearance {
                Choice.Unpicked => [Field.Appearance]
                Choice.Picked(_) => []
            }
            missing = List.concat(name_missing, List.concat(archetype_missing, appearance_missing))
            Ok({ draft, missing, ready: List.is_empty(missing) })
        }
    }
}

valid_choice : CharacterCard.Choice -> Bool
valid_choice = |choice| match choice {
    CharacterCard.Choice.Unpicked => Bool.True
    CharacterCard.Choice.Picked(label) => valid_text(label, 96) and has_text(label)
}

valid_text : Str, U64 -> Bool
valid_text = |value, cap|
    Str.count_utf8_bytes(value) <= cap
        and List.all(Str.to_utf8(value), |byte| byte >= 32 and byte != 127)

has_text : Str -> Bool
has_text = |value| List.any(Str.to_utf8(value), |byte| byte != 32)
