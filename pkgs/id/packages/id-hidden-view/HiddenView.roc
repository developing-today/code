## Redact private seat values before handing a view to display or wire code.
## Redacted values expose length only. This is not authentication: a trusted
## caller must bind the viewer seat, and must not serialize the original model.
HiddenView := {}.{
    Hand(a) : [Visible(List(a)), Redacted(U64)]

    ## Poker/Bridge-style visibility; only the viewer can see their own hand.
    own_only : U64, List(List(a)) -> List(Hand(a))
    own_only = |viewer, hands| project(viewer, hands, Bool.True)

    ## Hanabi-style visibility; a seated viewer sees every hand except theirs.
    others_only : U64, List(List(a)) -> List(Hand(a))
    others_only = |viewer, hands| project(viewer, hands, Bool.False)

    ## Spectator/archive default. Public hand counts are intentionally retained.
    concealed : List(List(a)) -> List(Hand(a))
    concealed = |hands| List.map(hands, |hand| Redacted(List.len(hand)))

    project : U64, List(List(a)), Bool -> List(Hand(a))
    project = |viewer, hands, reveal_own| {
        if viewer >= List.len(hands) {
            concealed(hands)
        } else {
            initial = { seat: 0.U64, result: [] }
            final = List.fold(hands, initial, |acc, hand| {
                visible = (acc.seat == viewer) == reveal_own
                row = if visible { Visible(hand) } else { Redacted(List.len(hand)) }
                { seat: acc.seat + 1, result: List.append(acc.result, row) }
            })
            final.result
        }
    }
}
