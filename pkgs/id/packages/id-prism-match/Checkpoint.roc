import Runs

## Portable, local-only state for the six-by-six practice game.
Checkpoint := {}.{
    Local := { board : List(U8), seed : U64, start_seed : U64, cleared : U64, pending : Bool }.{}
    Failure := [BadFormat, BadBoard].{}

    encode : Local -> Try(Str, Failure)
    encode = |state| {
        if !valid(state.board, state.pending) { Err(Failure.BadBoard) }
        else {
            tiles = Str.join_with(List.map(state.board, |tile| U64.to_str(U8.to_u64(tile))), "")
            Ok(Str.join_with(["PM1", U64.to_str(state.start_seed), U64.to_str(state.seed),
                U64.to_str(state.cleared), if state.pending { "1" } else { "0" }, tiles], ":"))
        }
    }

    decode : Str -> Try(Local, Failure)
    decode = |text| {
        size = List.len(Str.to_utf8(text))
        if size < 45 or size > 105 { Err(Failure.BadFormat) }
        else { match Str.split_on(text, ":") {
            ["PM1", raw_start, raw_seed, raw_score, flag, raw_tiles] =>
                if flag != "0" and flag != "1" { Err(Failure.BadFormat) }
                else { match (read_number(raw_start), read_number(raw_seed), read_number(raw_score)) {
                    (Ok(start_seed), Ok(seed), Ok(cleared)) => {
                        tiles = Str.to_utf8(raw_tiles)
                        if List.len(tiles) != 36 or List.any(tiles, |digit| digit < 49 or digit > 54) { Err(Failure.BadBoard) }
                        else {
                            board = List.map(tiles, |digit| digit - 48)
                            pending = flag == "1"
                            if valid(board, pending) { Ok({ board, seed, start_seed, cleared, pending }) }
                            else { Err(Failure.BadBoard) }
                        }
                    }
                    _ => Err(Failure.BadFormat)
                } }
            _ => Err(Failure.BadFormat)
        } }
    }
}

valid : List(U8), Bool -> Bool
valid = |board, pending| {
    if List.len(board) != 36 or List.any(board, |tile| tile < 1 or tile > 6) { Bool.False }
    else { match Runs.matched({ columns: 6, rows: 6 }, board) {
        Err(_) => Bool.False
        Ok(cleared) => pending == (List.len(cleared) > 0)
    } }
}

read_number : Str -> Try(U64, [Invalid])
read_number = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 { Err(Invalid) }
    else {
        result = List.fold(bytes, Ok(0.U64), |acc, byte| match acc {
            Err(_) => Err(Invalid)
            Ok(number) => if byte < 48 or byte > 57 { Err(Invalid) }
                else {
                    digit = U8.to_u64(byte - 48)
                    if number > (18446744073709551615 - digit) / 10 { Err(Invalid) }
                    else { Ok(number * 10 + digit) }
                }
        })
        match result {
            Err(_) => Err(Invalid)
            Ok(number) => if U64.to_str(number) == raw { Ok(number) } else { Err(Invalid) }
        }
    }
}
