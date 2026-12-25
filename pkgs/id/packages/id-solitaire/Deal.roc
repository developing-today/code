## Deterministic opening deal for the starter single-writer witness (#19636).
## Card IDs are suit followed by rank (for example CA, D10, SQ).
Deal := {}.{
    Column := { face_down : List(Str), face_up : Str }.{}
    Opening := { tableau : List(Column), stock : List(Str) }.{}
    Failure := [BadSize(U64), UnknownCard(Str), DuplicateCard(Str)].{}

    open : List(Str) -> Try(Opening, Failure)
    open = |cards| {
        size = List.len(cards)
        if size != 52 {
            Err(Failure.BadSize(size))
        } else {
            match validate(cards) {
                Err(failure) => Err(failure)
                Ok(_) => Ok({
                    tableau: List.map(columns, |index| deal_column(cards, index)),
                    stock: List.drop_first(cards, 28),
                })
            }
        }
    }
}

standard_cards : List(Str)
standard_cards = [
    "CA", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

validate : List(Str) -> Try(List(Str), Deal.Failure)
validate = |cards| List.fold(cards, Ok([]), |state, card|
    match state {
        Err(failure) => Err(failure)
        Ok(seen) =>
            if !List.any(standard_cards, |known| known == card) {
                Err(Deal.Failure.UnknownCard(card))
            } else if List.any(seen, |previous| previous == card) {
                Err(Deal.Failure.DuplicateCard(card))
            } else {
                Ok(List.append(seen, card))
            }
    })

columns : List(U64)
columns = [0, 1, 2, 3, 4, 5, 6]

# The seven passes have lengths 7, 6, 5, 4, 3, 2, 1.
pass_starts : List(U64)
pass_starts = [0, 7, 13, 18, 22, 25, 27]

deal_column : List(Str), U64 -> Deal.Column
deal_column = |cards, column| {
    pile = List.fold_with_index(List.take_first(pass_starts, column + 1), [], |acc, start, pass|
        # Called only with a validated 52-card deal and columns 0 through 6.
        List.append(acc, List.get(cards, start + column - pass) ?? ""))
    { face_down: List.drop_last(pile, 1), face_up: List.last(pile) ?? "" }
}

expect match Deal.open(standard_cards) {
    Err(_) => Bool.False
    Ok(opening) =>
        List.map(opening.tableau, |column| column.face_up) == ["CA", "C8", "DA", "D6", "D10", "DK", "H2"] and
        List.map(opening.tableau, |column| List.len(column.face_down)) == [0, 1, 2, 3, 4, 5, 6] and
        List.map(opening.tableau, |column| column.face_down) ==
            [[], ["C2"], ["C3", "C9"], ["C4", "C10", "D2"], ["C5", "CJ", "D3", "D7"],
                ["C6", "CQ", "D4", "D8", "DJ"], ["C7", "CK", "D5", "D9", "DQ", "HA"]] and
        List.len(opening.stock) == 24 and List.first(opening.stock) == Ok("H3") and List.last(opening.stock) == Ok("SK")
}

expect match Deal.open(List.drop_last(standard_cards, 1)) {
    Err(Deal.Failure.BadSize(51)) => Bool.True
    _ => Bool.False
}

expect match Deal.open(List.append(List.drop_last(standard_cards, 1), "CA")) {
    Err(Deal.Failure.DuplicateCard("CA")) => Bool.True
    _ => Bool.False
}

expect match Deal.open(List.append(List.drop_last(standard_cards, 1), "S1")) {
    Err(Deal.Failure.UnknownCard("S1")) => Bool.True
    _ => Bool.False
}
