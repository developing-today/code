import Replay

## A deterministic local score derived only from a verified drop replay.
Score := {}.{
    Summary := { points : U64, lines : U64, turns : U64 }.{}
    Breakdown := { summary : Summary, drop_points : U64, clear_points : U64,
        singles : U64, doubles : U64, triples : U64, quads : U64, best_clear_streak : U64 }.{}

    ## Two points per hard-drop row, plus 100/300/500/800 for one through
    ## four simultaneous clears. No level multiplier or hidden credits.
    evaluate : U64, List(Replay.Move) -> Try(Summary, Replay.Failure)
    evaluate = |seed, moves| match audit(seed, moves) {
        Err(reason) => Err(reason)
        Ok(result) => Ok(result.summary)
    }

    ## Replay from the fixed initial state. Streak counts consecutive
    ## accepted drops with a clear and resets on a non-clearing drop.
    audit : U64, List(Replay.Move) -> Try(Breakdown, Replay.Failure)
    audit = |seed, moves| match Replay.play(seed, moves) {
        Err(reason) => Err(reason)
        Ok(proof) => {
            initial : Breakdown
            initial = { summary: { points: 0, lines: 0, turns: 0 }, drop_points: 0, clear_points: 0,
                singles: 0, doubles: 0, triples: 0, quads: 0, best_clear_streak: 0 }
            final = List.fold(proof.turns, { detail: initial, streak: 0.U64 }, |state, turn| {
                before = state.detail
                lines = List.len(turn.cleared)
                award = match lines {
                    1 => 100
                    2 => 300
                    3 => 500
                    4 => 800
                    _ => 0
                }
                drop = turn.distance * 2
                streak = if lines == 0 { 0 } else { state.streak + 1 }
                detail : Breakdown
                detail = {
                    summary: { points: before.summary.points + drop + award, lines: before.summary.lines + lines,
                        turns: before.summary.turns + 1 },
                    drop_points: before.drop_points + drop,
                    clear_points: before.clear_points + award,
                    singles: before.singles + (if lines == 1 { 1 } else { 0 }),
                    doubles: before.doubles + (if lines == 2 { 1 } else { 0 }),
                    triples: before.triples + (if lines == 3 { 1 } else { 0 }),
                    quads: before.quads + (if lines == 4 { 1 } else { 0 }),
                    best_clear_streak: if streak > before.best_clear_streak { streak } else { before.best_clear_streak },
                }
                { detail, streak }
            })
            Ok(final.detail)
        }
    }
}
