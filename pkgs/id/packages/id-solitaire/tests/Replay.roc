import sol.Game

Replay := {}.{}

# Seven tableau passes, then the stock. This intentionally easy win proves
# the whole command path; it is not a random or representative deal.
winning_deal : List(Str)
winning_deal = [
    "CA", "C3", "C6", "D3", "HA", "H7", "S7",
    "C2", "C5", "D2", "D7", "H6", "S6",
    "C4", "DA", "D6", "H5", "S5",
    "C7", "D5", "H4", "S4",
    "D4", "H3", "S3",
    "H2", "S2",
    "SA",
    "C8", "C9", "C10", "CJ", "CQ", "CK",
    "D8", "D9", "D10", "DJ", "DQ", "DK",
    "H8", "H9", "H10", "HJ", "HQ", "HK",
    "S8", "S9", "S10", "SJ", "SQ", "SK",
]

tableau : List(Game.Move)
tableau = List.fold_with_index([1, 2, 3, 4, 5, 6, 7], [], |moves, count, column|
    List.concat(moves, List.repeat(Game.Move.TableauToFoundation(column), count)))

stock : List(Game.Move)
stock = List.fold(List.repeat(0, 24), [], |moves, _|
    List.concat(moves, [Game.Move.Draw, Game.Move.WasteToFoundation]))

run : Game.State, List(Game.Move) -> Try(Game.State, Game.Failure)
run = |initial, moves| List.fold(moves, Ok(initial), |state, command|
    match state {
        Err(failure) => Err(failure)
        Ok(position) => Game.play(position, command)
    })

empty_columns : Game.State -> Bool
empty_columns = |state|
    List.len(state.piles) == 7 and List.all(state.piles, |column|
        List.is_empty(column.hidden) and List.is_empty(column.visible))

expect match Game.start(winning_deal) {
    Err(_) => Bool.False
    Ok(initial) => match run(initial, tableau) {
        Err(_) => Bool.False
        Ok(checkpoint) => match run(checkpoint, stock) {
            Err(_) => Bool.False
            Ok(resumed) => match run(initial, List.concat(tableau, stock)) {
                Err(_) => Bool.False
                Ok(uninterrupted) =>
                    empty_columns(checkpoint) and checkpoint.sequence == 28 and !checkpoint.won and
                    checkpoint.foundations == [7, 7, 7, 7] and List.len(checkpoint.supply.stock) == 24 and
                    List.first(checkpoint.supply.stock) == Ok("C8") and List.is_empty(checkpoint.supply.waste) and
                    empty_columns(resumed) and resumed.sequence == 76 and resumed.won and
                    resumed.foundations == [13, 13, 13, 13] and List.is_empty(resumed.supply.stock) and
                    List.is_empty(resumed.supply.waste) and resumed.supply.may_recycle and
                    empty_columns(uninterrupted) and uninterrupted.sequence == resumed.sequence and
                    uninterrupted.won == resumed.won and uninterrupted.foundations == resumed.foundations and
                    uninterrupted.supply.stock == resumed.supply.stock and uninterrupted.supply.waste == resumed.supply.waste and
                    uninterrupted.supply.may_recycle == resumed.supply.may_recycle
            }
        }
    }
}
