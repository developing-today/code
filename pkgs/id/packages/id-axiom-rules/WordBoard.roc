# ABI.md drift audit (2026-12-26): pure Roc library module (`WordBoard`, importing
# `WordRules`); declares no `platform` header, host FFI bindings, or `program`
# record and does not drift from `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`.
import WordRules

## Edit one word tile and immediately derive the current positive rules.
WordBoard := {}.{
    Changed := { tiles : List(WordRules.Token), rules : List(WordRules.Occurrence) }.{}
    Failure := [InvalidBoard(WordRules.Failure), Outside, NotAdjacent, EmptySource, Occupied].{}

    ## Moving words is separate from object movement. Only one adjacent
    ## blank cell accepts a word. A refusal never edits the old list.
    shift : WordRules.Bounds, List(WordRules.Token), U64, U64 -> Try(Changed, Failure)
    shift = |bounds, tiles, source, destination| match WordRules.scan(bounds, tiles) {
        Err(reason) => Err(Failure.InvalidBoard(reason))
        Ok(_) => match (List.get(tiles, source), List.get(tiles, destination)) {
            (Ok(word), Ok(target)) =>
                if !adjacent(bounds.columns, source, destination) { Err(Failure.NotAdjacent) }
                else { match (word, target) {
                    (WordRules.Token.Blank, _) => Err(Failure.EmptySource)
                    (_, WordRules.Token.Blank) => {
                        edited = List.map_with_index(tiles, |tile, i| {
                            if i == source { WordRules.Token.Blank }
                            else if i == destination { word }
                            else { tile }
                        })
                        match WordRules.scan(bounds, edited) {
                            Err(reason) => Err(Failure.InvalidBoard(reason))
                            Ok(rules) => {
                                result : Changed
                                result = { tiles: edited, rules }
                                Ok(result)
                            }
                        }
                    }
                    _ => Err(Failure.Occupied)
                } }
            _ => Err(Failure.Outside)
        }
    }
}

adjacent : U64, U64, U64 -> Bool
adjacent = |width, a, b| {
    lower = if a < b { a } else { b }
    upper = if a < b { b } else { a }
    gap = upper - lower
    gap == width or (gap == 1 and lower / width == upper / width)
}
