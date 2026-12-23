import Runs

## Replayable six-colour refill for empty cells in row-major order.
Refill := {}.{
    Fill := { tiles : List(U8), next_seed : U64, filled : U64 }.{}

    ## Occupied cells do not change or consume draws. Empty cells are
    ## replaced with values 1–6; new matches may result. This is game RNG,
    ## not suitable for anything security-sensitive.
    fill : Runs.Bounds, List(U8), U64 -> Try(Fill, Runs.Failure)
    fill = |bounds, tiles, seed| {
        if bounds.columns == 0 or bounds.columns > 8 or bounds.rows == 0 or bounds.rows > 8 {
            Err(Runs.Failure.InvalidBounds)
        } else if List.len(tiles) != bounds.columns * bounds.rows {
            Err(Runs.Failure.InvalidTiles)
        } else {
            start : Fill
            start = { tiles: [], next_seed: seed, filled: 0 }
            all = List.fold(tiles, start, |acc, tile| {
                if tile != 0 { { ..acc, tiles: List.append(acc.tiles, tile) } }
                else {
                    normalized = acc.next_seed % 2147483647
                    state = if normalized == 0 { 1 } else { normalized }
                    next = (state * 48271) % 2147483647
                    colour = U64.to_u8_wrap(1 + (next - 1) % 6)
                    { tiles: List.append(acc.tiles, colour), next_seed: next, filled: acc.filled + 1 }
                }
            })
            Ok(all)
        }
    }
}
