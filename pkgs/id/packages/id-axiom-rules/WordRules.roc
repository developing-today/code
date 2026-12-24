## Positive noun IS property rules read rightward or downward.
WordRules := {}.{
    Bounds := { columns : U64, rows : U64 }.{}
    Noun := [Avatar, Crate, Gate, Wall].{}
    Property := [Controlled, Pushable, Solid, Goal].{}
    Token := [Blank, Is, Subject(Noun), Trait(Property)].{}
    Axis := [Across, Down].{}
    Occurrence := { noun : Noun, property : Property, origin : U64, axis : Axis }.{}
    Failure := [InvalidBounds, InvalidTiles].{}

    ## Boards are row-major and bounded to 16x16. Scan origins in
    ## row-major order, across before down. Repeated text has more than
    ## one occurrence so a caller can highlight each written rule.
    scan : Bounds, List(Token) -> Try(List(Occurrence), Failure)
    scan = |bounds, tiles| {
        if bounds.columns == 0 or bounds.columns > 16 or bounds.rows == 0 or bounds.rows > 16 {
            Err(Failure.InvalidBounds)
        } else if List.len(tiles) != bounds.columns * bounds.rows {
            Err(Failure.InvalidTiles)
        } else {
            indices = List.map_with_index(tiles, |_, index| index)
            all = List.fold(indices, [], |acc, i| {
                across = if i % bounds.columns + 2 < bounds.columns {
                    append_at(tiles, i, 1, Axis.Across, acc)
                } else { acc }
                if i / bounds.columns + 2 < bounds.rows {
                    append_at(tiles, i, bounds.columns, Axis.Down, across)
                } else { across }
            })
            Ok(all)
        }
    }
}

append_at : List(WordRules.Token), U64, U64, WordRules.Axis, List(WordRules.Occurrence) -> List(WordRules.Occurrence)
append_at = |tiles, i, step, axis, acc| {
    start = List.get(tiles, i) ?? WordRules.Token.Blank
    link = List.get(tiles, i + step) ?? WordRules.Token.Blank
    end = List.get(tiles, i + 2 * step) ?? WordRules.Token.Blank
    match (start, link, end) {
        (WordRules.Token.Subject(noun), WordRules.Token.Is, WordRules.Token.Trait(property)) => {
            found : WordRules.Occurrence
            found = { noun, property, origin: i, axis }
            List.append(acc, found)
        }
        _ => acc
    }
}
