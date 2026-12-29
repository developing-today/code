## Check a row-major 4x4 or 9x9 Cage Sudoku board without a host.
Grid := {}.{
    Cage := { target : U64, cells : List(U64) }.{}
    Progress := [Incomplete, Complete].{}
    Failure := [UnsupportedSize, BadBoard, BadCage(U64), BadPartition, Duplicate(U64), CageConflict(U64)].{}

    ## Zero means blank. Every cell belongs to exactly one distinct-digit cage.
    check : U64, List(Cage), List(U8) -> Try(Progress, Failure)
    check = |side, cages, board| {
        block = if side == 4 { 2 } else if side == 9 { 3 } else { 0 }
        size = if block == 0 { 0 } else { side * side }
        if block == 0 { Err(Failure.UnsupportedSize) }
        else if List.len(board) != size or List.any(board, |digit| U8.to_u64(digit) > side) { Err(Failure.BadBoard) }
        else {
            indices = List.map_with_index(board, |_, index| index)
            match partition(side, size, cages, indices) {
                Err(reason) => Err(reason)
                Ok(_) => match check_units(side, block, board, indices) {
                    Err(reason) => Err(reason)
                    Ok(_) => match check_cages(side, cages, board) {
                        Err(reason) => Err(reason)
                        Ok(_) => Ok(if List.any(board, |digit| digit == 0) { Progress.Incomplete } else { Progress.Complete })
                    }
                }
            }
        }
    }

    CandidateFailure := [InvalidInput(Failure), Outside, Occupied].{}

    ## Try at most one digit per value into the selected blank. Return
    ## only substitutions consistent with the existing checker, in order.
    candidates : U64, List(Cage), List(U8), U64 -> Try(List(U8), CandidateFailure)
    candidates = |side, cages, board, cell| match check(side, cages, board) {
        Err(reason) => Err(CandidateFailure.InvalidInput(reason))
        Ok(_) => match List.get(board, cell) {
            Err(_) => Err(CandidateFailure.Outside)
            Ok(current) => if current != 0 { Err(CandidateFailure.Occupied) }
                else {
                    digits = digit_values(side)
                    block = if side == 4 { 2 } else { 3 }
                    peer_values = List.keep_if(List.map_with_index(board, |digit, index|
                        if same_unit(side, block, cell, index) { digit } else { 0 }), |digit| digit != 0)
                    match List.first(List.keep_if(cages, |cage| List.any(cage.cells, |index| index == cell))) {
                        Err(_) => Err(CandidateFailure.InvalidInput(Failure.BadPartition))
                        Ok(cage) => Ok(List.keep_if(List.map(digits, U64.to_u8_wrap), |digit| {
                            if List.any(peer_values, |placed| placed == digit) { Bool.False }
                            else {
                                values = List.map(cage.cells, |index|
                                    if index == cell { U8.to_u64(digit) } else { U8.to_u64(List.get(board, index) ?? 0) })
                                cage_feasible(side, digits, cage.target, values)
                            }
                        }))
                    }
                }
        }
    }
}

partition : U64, U64, List(Grid.Cage), List(U64) -> Try({}, Grid.Failure)
partition = |side, size, cages, indices| {
    count = List.len(cages)
    if count == 0 or count > size { Err(Grid.Failure.BadPartition) }
    else {
        indexed = List.map_with_index(cages, |cage, i| { cage, i })
        covered = List.fold(indexed, Ok([]), |acc, entry| match acc {
            Err(reason) => Err(reason)
            Ok(cells) => {
                n = List.len(entry.cage.cells)
                if n == 0 or n > side or List.any(entry.cage.cells, |cell| cell >= size) { Err(Grid.Failure.BadCage(entry.i)) }
                else {
                    low = n * (n + 1) / 2
                    high = n * (2 * side - n + 1) / 2
                    if entry.cage.target < low or entry.cage.target > high { Err(Grid.Failure.BadCage(entry.i)) }
                    else { Ok(List.concat(cells, entry.cage.cells)) }
                }
            }
        })
        match covered {
            Err(reason) => Err(reason)
            Ok(cells) => {
                if List.len(cells) == size and
                    List.all(indices, |index| List.len(List.keep_if(cells, |cell| cell == index)) == 1) {
                    Ok({})
                } else { Err(Grid.Failure.BadPartition) }
            }
        }
    }
}

check_units : U64, U64, List(U8), List(U64) -> Try({}, Grid.Failure)
check_units = |side, block, board, indices| {
    List.fold(indices, Ok({}), |acc, index| match acc {
        Err(reason) => Err(reason)
        Ok(_) => {
            digit = List.get(board, index) ?? 0
            if digit != 0 and List.any(List.take_first(indices, index), |earlier|
                same_unit(side, block, index, earlier) and (List.get(board, earlier) ?? 0) == digit) {
                Err(Grid.Failure.Duplicate(index))
            } else { Ok({}) }
        }
    })
}

same_unit : U64, U64, U64, U64 -> Bool
same_unit = |side, block, a, b| {
    ra = a / side
    rb = b / side
    ca = a - ra * side
    cb = b - rb * side
    ra == rb or ca == cb or (ra / block == rb / block and ca / block == cb / block)
}

digit_values : U64 -> List(U64)
digit_values = |side| List.map_with_index(List.repeat(0.U64, side), |_, i| i + 1)

cage_feasible : U64, List(U64), U64, List(U64) -> Bool
cage_feasible = |side, digits, target, values| {
    used = List.keep_if(values, |digit| digit != 0)
    available = List.keep_if(digits, |digit| !List.any(used, |placed| placed == digit))
    missing = List.len(values) - List.len(used)
    sum = total(used)
    low = sum + total(List.take_first(available, missing))
    high = sum + total(List.take_last(available, missing))
    List.len(used) + List.len(available) == side and target >= low and target <= high
}

check_cages : U64, List(Grid.Cage), List(U8) -> Try({}, Grid.Failure)
check_cages = |side, cages, board| {
    digits = digit_values(side)
    indexed = List.map_with_index(cages, |cage, i| { cage, i })
    List.fold(indexed, Ok({}), |acc, entry| match acc {
        Err(reason) => Err(reason)
        Ok(_) => {
            values = List.map(entry.cage.cells, |cell| U8.to_u64(List.get(board, cell) ?? 0))
            if cage_feasible(side, digits, entry.cage.target, values) { Ok({}) }
            else { Err(Grid.Failure.CageConflict(entry.i)) }
        }
    })
}

total : List(U64) -> U64
total = |values| List.fold(values, 0.U64, |sum, n| sum + n)
