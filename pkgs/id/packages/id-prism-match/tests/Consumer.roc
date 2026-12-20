import prism.Runs
import prism.Turn
import prism.Cascade
import prism.Refill
import prism.Round
import prism.Hint
import prism.Shuffle
import prism.Checkpoint

Consumer := {}.{}

is_match : U64, U64, List(U8), List(U64) -> Bool
is_match = |columns, rows, tiles, expected| match Runs.matched({ columns, rows }, tiles) {
    Ok(found) => found == expected
    Err(_) => Bool.False
}

expect is_match(5, 1, [2, 2, 2, 2, 3], [0, 1, 2, 3])
expect is_match(2, 4, [1, 0, 1, 2, 1, 2, 3, 2], [0, 2, 3, 4, 5, 7])
expect is_match(3, 3, [0, 4, 0, 4, 4, 4, 0, 4, 0], [1, 3, 4, 5, 7])
expect is_match(3, 2, [0, 1, 1, 1, 0, 0], [])
expect is_match(3, 3, [2, 0, 0, 0, 2, 0, 0, 0, 2], [])
expect is_match(8, 1, [0, 0, 0, 0, 3, 0, 3, 3], [])
expect match Runs.matched({ columns: 18446744073709551615, rows: 7 }, []) {
    Err(Runs.Failure.InvalidBounds) => Bool.True
    _ => Bool.False
}
expect match Runs.matched({ columns: 2, rows: 2 }, [1, 2, 3]) {
    Err(Runs.Failure.InvalidTiles) => Bool.True
    _ => Bool.False
}

expect match Runs.clear_and_drop({ columns: 3, rows: 4 }, [1, 0, 2, 3, 4, 5, 6, 0, 7, 9, 9, 9]) {
    Ok(step) => step.cleared == [9, 10, 11] and step.tiles == [0, 0, 0, 1, 0, 2, 3, 0, 5, 6, 4, 7]
    Err(_) => Bool.False
}

expect match Runs.clear_and_drop({ columns: 3, rows: 3 }, [0, 4, 0, 4, 4, 4, 0, 4, 0]) {
    Ok(step) => step.cleared == [1, 3, 4, 5, 7] and step.tiles == List.repeat(0.U8, 9)
    Err(_) => Bool.False
}

expect {
    unchanged : List(U8)
    unchanged = [1, 2, 0, 0]
    match Runs.clear_and_drop({ columns: 2, rows: 2 }, unchanged) {
        Ok(step) => List.len(step.cleared) == 0 and step.tiles == unchanged
        Err(_) => Bool.False
    }
}

expect match Runs.clear_and_drop({ columns: 2, rows: 2 }, [1, 2, 3]) {
    Err(Runs.Failure.InvalidTiles) => Bool.True
    _ => Bool.False
}

expect match Turn.swap({ columns: 3, rows: 2 }, [1, 2, 1, 3, 1, 4], 1, 4) {
    Ok(step) => step.cleared == [0, 1, 2] and step.tiles == [0, 0, 0, 3, 2, 4]
    Err(_) => Bool.False
}

expect match Turn.swap({ columns: 2, rows: 3 }, [1, 3, 2, 1, 1, 4], 3, 2) {
    Ok(step) => step.cleared == [0, 2, 4] and step.tiles == [0, 3, 0, 2, 0, 4]
    Err(_) => Bool.False
}

expect {
    bounds : Runs.Bounds
    bounds = { columns: 3, rows: 2 }
    tiles : List(U8)
    tiles = [1, 2, 1, 3, 1, 4]
    match (Turn.swap(bounds, tiles, 0, 3), Turn.swap(bounds, tiles, 2, 3),
        Turn.swap(bounds, tiles, 1, 1), Turn.swap(bounds, tiles, 0, 6)) {
        (Err(Turn.Failure.NoMatch), Err(Turn.Failure.NotAdjacent),
         Err(Turn.Failure.NotAdjacent), Err(Turn.Failure.Outside)) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Turn.swap({ columns: 3, rows: 2 }, [0, 2, 1, 3, 1, 4], 0, 1),
    Turn.swap({ columns: 3, rows: 2 }, [1, 1, 1, 3, 2, 4], 0, 1),
    Turn.swap({ columns: 0, rows: 1 }, [], 0, 1),
) {
    (Err(Turn.Failure.EmptyTile), Err(Turn.Failure.PendingMatches),
     Err(Turn.Failure.InvalidBoard(Runs.Failure.InvalidBounds))) => Bool.True
    _ => Bool.False
}

expect match Cascade.settle({ columns: 3, rows: 4 }, [5, 0, 6, 2, 7, 0, 0, 2, 2, 9, 9, 9]) {
    Ok(done) => done.waves == [[9, 10, 11], [9, 10, 11]] and done.tiles == [0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 7, 6]
    Err(_) => Bool.False
}

expect match Cascade.settle({ columns: 2, rows: 2 }, [2, 0, 0, 3]) {
    Ok(done) => List.len(done.waves) == 0 and done.tiles == [2, 0, 0, 3]
    Err(_) => Bool.False
}

expect match Cascade.swap({ columns: 3, rows: 2 }, [1, 2, 1, 3, 1, 4], 1, 4) {
    Ok(done) => done.waves == [[0, 1, 2]] and done.tiles == [0, 0, 0, 3, 2, 4]
    Err(_) => Bool.False
}

expect match (Cascade.settle({ columns: 8, rows: 8 }, [1]), Cascade.swap({ columns: 3, rows: 2 }, [1, 2, 1, 3, 1, 4], 0, 3)) {
    (Err(Runs.Failure.InvalidTiles), Err(Turn.Failure.NoMatch)) => Bool.True
    _ => Bool.False
}

expect match Refill.fill({ columns: 3, rows: 2 }, [0, 9, 0, 7, 0, 8], 0) {
    Ok(result) => result.tiles == [1, 9, 6, 7, 6, 8] and result.filled == 3 and result.next_seed == 1291394886
    Err(_) => Bool.False
}

expect match Refill.fill({ columns: 3, rows: 1 }, [5, 7, 9], 18_446_744_073_709_551_615) {
    Ok(result) => result.tiles == [5, 7, 9] and result.filled == 0 and result.next_seed == 18_446_744_073_709_551_615
    Err(_) => Bool.False
}

expect match (Refill.fill({ columns: 2, rows: 1 }, [0, 0], 0), Refill.fill({ columns: 1, rows: 1 }, [0], 0)) {
    (Ok(together), Ok(first)) => match Refill.fill({ columns: 1, rows: 1 }, [0], first.next_seed) {
        Ok(second) => together.tiles == List.concat(first.tiles, second.tiles) and together.next_seed == second.next_seed
        Err(_) => Bool.False
    }
    _ => Bool.False
}

expect match (Refill.fill({ columns: 9, rows: 1 }, [], 0), Refill.fill({ columns: 2, rows: 2 }, [0, 1], 0)) {
    (Err(Runs.Failure.InvalidBounds), Err(Runs.Failure.InvalidTiles)) => Bool.True
    _ => Bool.False
}

expect {
    bounds : Runs.Bounds
    bounds = { columns: 3, rows: 2 }
    tiles : List(U8)
    tiles = [1, 1, 1, 2, 3, 4]
    match (Round.resolve(bounds, tiles, 23, 1), Round.resolve(bounds, tiles, 23, 2)) {
        (Ok(first), Ok(full)) => match Round.resolve(bounds, first.tiles, first.seed, 1) {
            Ok(resumed) => first.pending and first.tiles == [5, 5, 5, 2, 3, 4] and
                first.waves == [[0, 1, 2]] and !resumed.pending and !full.pending and
                full.tiles == [3, 1, 3, 2, 3, 4] and full.tiles == resumed.tiles and
                full.seed == resumed.seed and full.waves == List.concat(first.waves, resumed.waves)
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

expect match Round.play({ columns: 3, rows: 2 }, [1, 2, 1, 3, 1, 4], 0, 1, 1, 4) {
    Ok(result) => result.waves == [[0, 1, 2]] and result.seed == 1291394886 and
        result.tiles == [1, 6, 6, 3, 2, 4] and !result.pending
    Err(_) => Bool.False
}

expect {
    bounds : Runs.Bounds
    bounds = { columns: 3, rows: 2 }
    tiles : List(U8)
    tiles = [1, 2, 1, 3, 1, 4]
    match (Round.resolve(bounds, tiles, 0, 1), Round.resolve(bounds, tiles, 0, 0),
        Round.resolve(bounds, tiles, 0, 17), Round.play(bounds, tiles, 0, 1, 0, 3)) {
        (Ok(unchanged), Err(Round.Failure.BadBudget), Err(Round.Failure.BadBudget), Err(Round.Failure.BadSwap(Turn.Failure.NoMatch))) =>
            unchanged.seed == 0 and unchanged.tiles == tiles and !unchanged.pending and List.len(unchanged.waves) == 0
        _ => Bool.False
    }
}

expect match Hint.first({ columns: 3, rows: 2 }, [1, 2, 1, 3, 1, 4]) {
    Ok(Hint.Choice.Found(move)) => move.from_cell == 1 and move.to_cell == 4
    _ => Bool.False
}

expect match (
    Hint.first({ columns: 2, rows: 2 }, [1, 2, 3, 4]),
    Hint.first({ columns: 3, rows: 1 }, [1, 1, 1]),
    Hint.first({ columns: 0, rows: 2 }, []),
) {
    (Ok(Hint.Choice.NoMove), Err(Hint.Failure.PendingMatches), Err(Hint.Failure.BadBoard(Runs.Failure.InvalidBounds))) => Bool.True
    _ => Bool.False
}

expect {
    bounds : Runs.Bounds
    bounds = { columns: 3, rows: 3 }
    dead : List(U8)
    dead = [1, 2, 3, 3, 1, 2, 2, 3, 1]
    match (Hint.first(bounds, dead), Shuffle.recover(bounds, dead, 0, 1)) {
        (Ok(Hint.Choice.NoMove), Ok(result)) => match Hint.first(bounds, result.tiles) {
            Ok(Hint.Choice.Found(_)) =>
                result.tiles == [3, 2, 2, 1, 3, 3, 2, 1, 1] and result.seed == 564586691 and result.attempts == 1
                and List.all([1.U8, 2, 3], |tile| List.len(List.keep_if(result.tiles, |one| one == tile)) == 3)
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    playable : List(U8)
    playable = [1, 2, 1, 3, 1, 4]
    seed : U64
    seed = 18446744073709551615
    match Shuffle.recover({ columns: 3, rows: 2 }, playable, seed, 16) {
        Ok(result) => result.tiles == playable and result.seed == seed and result.attempts == 0
        Err(_) => Bool.False
    }
}

expect match (
    Shuffle.recover({ columns: 2, rows: 2 }, [1, 2, 3, 4], 0, 3),
    Shuffle.recover({ columns: 2, rows: 2 }, [1, 2, 0, 4], 0, 1),
    Shuffle.recover({ columns: 3, rows: 1 }, [1, 1, 1], 0, 1),
    Shuffle.recover({ columns: 2, rows: 2 }, [1, 2, 3, 4], 0, 0),
) {
    (Err(Shuffle.Failure.Exhausted), Err(Shuffle.Failure.NotFull),
        Err(Shuffle.Failure.BadBoard(Hint.Failure.PendingMatches)), Err(Shuffle.Failure.BadBudget)) => Bool.True
    _ => Bool.False
}

settled_token : Str
settled_token = "PM1:0:18446744073709551615:2:0:123456345612561234123456345612561234"

expect match Checkpoint.decode(settled_token) {
    Ok(state) => {
        state.cleared == 2 and state.start_seed == 0 and state.seed == 18446744073709551615 and !state.pending and
        (match Checkpoint.encode(state) {
            Ok(saved) => saved == settled_token
            Err(_) => Bool.False
        })
    }
    Err(_) => Bool.False
}

expect match (Checkpoint.decode("PM1:0:0:3:1:111111111111111111111111111111111111"),
    Checkpoint.decode("PM1:0:0:3:0:111111111111111111111111111111111111"),
    Checkpoint.decode("PM1:0:0:3:1:123456345612561234123456345612561234")) {
    (Ok(state), Err(Checkpoint.Failure.BadBoard), Err(Checkpoint.Failure.BadBoard)) => state.pending
    _ => Bool.False
}

expect match (Checkpoint.decode("PM1:00:0:0:0:123456345612561234123456345612561234"),
    Checkpoint.decode("PM1:0:18446744073709551616:0:0:123456345612561234123456345612561234"),
    Checkpoint.decode("PM2:0:0:0:0:123456345612561234123456345612561234"),
    Checkpoint.decode("PM1:0:0:0:0:123456345612561234123456345612561230")) {
    (Err(Checkpoint.Failure.BadFormat), Err(Checkpoint.Failure.BadFormat),
        Err(Checkpoint.Failure.BadFormat), Err(Checkpoint.Failure.BadBoard)) => Bool.True
    _ => Bool.False
}
