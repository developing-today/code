import sudoku.Grid

Consumer := {}.{}

cage : U64, List(U64) -> Grid.Cage
cage = |target, cells| { target, cells }

small : List(Grid.Cage)
small = [cage(3, [0, 1]), cage(7, [2, 3]), cage(7, [4, 5]), cage(3, [6, 7]),
    cage(3, [8, 9]), cage(7, [10, 11]), cage(7, [12, 13]), cage(3, [14, 15])]

solved : List(U8)
solved = [1, 2, 3, 4, 3, 4, 1, 2, 2, 1, 4, 3, 4, 3, 2, 1]

spots : List(U64), U8 -> List(U8)
spots = |indices, value| List.map_with_index(List.repeat(0.U8, 16),
    |_, i| if List.any(indices, |index| i == index) { value } else { 0 })

expect match Grid.check(4, small, solved) {
    Ok(Grid.Progress.Complete) => Bool.True
    _ => Bool.False
}

expect match (Grid.check(4, small, spots([], 1)), Grid.check(4, small, spots([0, 6], 1))) {
    (Ok(Grid.Progress.Incomplete), Ok(Grid.Progress.Incomplete)) => Bool.True
    _ => Bool.False
}

expect match Grid.check(4, small, spots([0, 1], 1)) {
    Err(Grid.Failure.Duplicate(1)) => Bool.True
    _ => Bool.False
}

expect match Grid.check(4, small, spots([0, 4], 1)) {
    Err(Grid.Failure.Duplicate(4)) => Bool.True
    _ => Bool.False
}

expect match Grid.check(4, small, spots([0, 5], 1)) {
    Err(Grid.Failure.Duplicate(5)) => Bool.True
    _ => Bool.False
}

expect match Grid.check(4, small, spots([0], 4)) {
    Err(Grid.Failure.CageConflict(0)) => Bool.True
    _ => Bool.False
}

expect {
    indices = List.map_with_index(solved, |_, i| i)
    singles = List.map(List.keep_if(indices, |i| i != 0 and i != 10),
        |i| cage(U8.to_u64(List.get(solved, i) ?? 0), [i]))
    match Grid.check(4, List.prepend(singles, cage(3, [0, 10])), spots([0, 10], 1)) {
        Err(Grid.Failure.CageConflict(0)) => Bool.True
        _ => Bool.False
    }
}

expect match (Grid.check(4, List.take_first(small, 7), solved),
    Grid.check(4, List.prepend(List.drop_first(small, 1), cage(3, [0, 0])), solved)) {
    (Err(Grid.Failure.BadPartition), Err(Grid.Failure.BadPartition)) => Bool.True
    _ => Bool.False
}

expect match (Grid.check(4, List.prepend(List.drop_first(small, 1), cage(2, [0, 1])), solved),
    Grid.check(4, small, spots([0], 5)), Grid.check(18446744073709551615, [], [])) {
    (Err(Grid.Failure.BadCage(0)), Err(Grid.Failure.BadBoard), Err(Grid.Failure.UnsupportedSize)) => Bool.True
    _ => Bool.False
}

expect {
    solution = List.map_with_index(List.repeat(0.U8, 81), |_, i| {
        row = i / 9
        col = i - row * 9
        shift = row * 3 + row / 3 + col
        U64.to_u8_wrap(shift - (shift / 9) * 9 + 1)
    })
    cages = List.map_with_index(solution, |digit, i| cage(U8.to_u64(digit), [i]))
    match Grid.check(9, cages, solution) {
        Ok(Grid.Progress.Complete) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Grid.candidates(4, small, spots([], 1), 0),
    Grid.candidates(4, small, spots([], 1), 2),
    Grid.candidates(4, small, spots([0, 6], 1), 1),
    Grid.candidates(4, small, solved, 0),
    Grid.candidates(4, small, solved, 16),
    Grid.candidates(4, small, spots([0, 1], 1), 5),
) {
    (Ok([1, 2]), Ok([3, 4]), Ok([2]), Err(Grid.CandidateFailure.Occupied),
        Err(Grid.CandidateFailure.Outside),
        Err(Grid.CandidateFailure.InvalidInput(Grid.Failure.Duplicate(1)))) => Bool.True
    _ => Bool.False
}

expect {
    whole_solution = List.map_with_index(List.repeat(0.U8, 81), |_, i| {
        row = i / 9
        col = i % 9
        U64.to_u8_wrap((row * 3 + row / 3 + col) % 9 + 1)
    })
    all_clues = List.map_with_index(whole_solution, |digit, index| cage(U8.to_u64(digit), [index]))
    missing_indices = [0.U64, 8, 20, 40, 72, 80]
    partial_grid = List.map_with_index(whole_solution, |digit, index|
        if List.any(missing_indices, |missing| missing == index) { 0 } else { digit })
    List.all(missing_indices, |index| match (List.get(whole_solution, index), Grid.candidates(9, all_clues, partial_grid, index)) {
        (Ok(expected), Ok([candidate])) => candidate == expected
        _ => Bool.False
    }) and match (Grid.candidates(9, all_clues, partial_grid, 8), Grid.check(9, all_clues, partial_grid)) {
        (Ok([9]), Ok(Grid.Progress.Incomplete)) => Bool.True
        _ => Bool.False
    }
}

expect {
    patterns = [[], [0, 1, 2], [3, 5, 8, 15], [0, 4, 8, 12], [1, 6, 11, 15]]
    every_cell = List.map_with_index(solved, |_, i| i)
    List.all(patterns, |filled| {
        partial = List.map_with_index(solved, |old, index|
            if List.any(filled, |used| used == index) { old } else { 0 })
        List.all(every_cell, |index| {
            if List.any(filled, |used| used == index) { Bool.True }
            else {
                expected = List.keep_if([1.U8, 2, 3, 4], |digit| match Grid.check(4, small,
                    List.map_with_index(partial, |old, current| if current == index { digit } else { old })) {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                })
                match Grid.candidates(4, small, partial, index) {
                    Ok(actual) => actual == expected
                    Err(_) => Bool.False
                }
            }
        })
    })
}
