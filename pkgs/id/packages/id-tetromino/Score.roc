import Replay

## A deterministic local score derived only from a verified drop replay.
Score := {}.{
    Summary := { points : U64, lines : U64, turns : U64 }.{}

    ## Two points per hard-drop row, plus 100/300/500/800 for one through
    ## four simultaneous clears. No level multiplier or hidden credits.
    evaluate : U64, List(Replay.Move) -> Try(Summary, Replay.Failure)
    evaluate = |seed, moves| match Replay.play(seed, moves) {
        Err(reason) => Err(reason)
        Ok(proof) => {
            initial : Summary
            initial = { points: 0, lines: 0, turns: 0 }
            total = List.fold(proof.turns, initial, |sum, turn| {
                lines = List.len(turn.cleared)
                award = match lines {
                    1 => 100
                    2 => 300
                    3 => 500
                    4 => 800
                    _ => 0
                }
                { points: sum.points + turn.distance * 2 + award, lines: sum.lines + lines, turns: sum.turns + 1 }
            })
            Ok(total)
        }
    }
}
