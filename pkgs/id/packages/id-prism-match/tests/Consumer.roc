import prism.Runs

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
