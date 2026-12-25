import PieceCells

## Deterministic, non-security game generator with one of each piece per bag.
Bag := {}.{
    Draw := { pieces : List(PieceCells.Kind), next_seed : U64 }.{}

    ## Normalize the input into the positive Park–Miller state range.
    ## Chaining next_seed continues the same sequence across bag boundaries.
    draw : U64 -> Draw
    draw = |seed| {
        normalized = seed % 2147483647
        start = if normalized == 0 { 1 } else { normalized }
        shuffle(start, [PieceCells.Kind.I, PieceCells.Kind.J, PieceCells.Kind.L,
            PieceCells.Kind.O, PieceCells.Kind.S, PieceCells.Kind.T, PieceCells.Kind.Z], [])
    }
}

shuffle : U64, List(PieceCells.Kind), List(PieceCells.Kind) -> Bag.Draw
shuffle = |seed, remaining, pieces| {
    count = List.len(remaining)
    if count == 0 { { pieces, next_seed: seed } }
    else {
        choice = choose(seed, count)
        match List.get(remaining, choice.index) {
            Err(_) => { pieces, next_seed: seed }
            Ok(piece) => {
                indices = List.map_with_index(remaining, |_, index| index)
                keep = List.keep_if(indices, |i| i != choice.index)
                rest = List.map(keep, |i| List.get(remaining, i) ?? piece)
                shuffle(choice.seed, rest, List.append(pieces, piece))
            }
        }
    }
}

choose : U64, U64 -> { index : U64, seed : U64 }
choose = |seed, count| {
    next = (seed * 48271) % 2147483647
    sample = next - 1
    limit = 2147483646 - 2147483646 % count
    if sample >= limit { choose(next, count) }
    else { { index: sample % count, seed: next } }
}
