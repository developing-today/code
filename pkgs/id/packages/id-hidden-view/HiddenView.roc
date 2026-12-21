## Redact private seat values before handing a view to display or wire code.
## Redacted values expose length only. This is not authentication: a trusted
## caller must bind the viewer seat, and must not serialize the original model.
Hand(a) : [Visible(List(a)), Redacted(U64)]
Slot(a) : [FaceUp(a), FaceDown]

HiddenView := {}.{
    ## Poker/Bridge-style visibility; only the viewer can see their own hand.
    own_only : U64, List(List(a)) -> List(Hand(a))
    own_only = |viewer, hands| project(viewer, hands, Bool.True)

    ## Hanabi-style visibility; a seated viewer sees every hand except theirs.
    others_only : U64, List(List(a)) -> List(Hand(a))
    others_only = |viewer, hands| project(viewer, hands, Bool.False)

    ## Spectator/archive default. Public hand counts are intentionally retained.
    concealed : List(List(a)) -> List(Hand(a))
    concealed = |hands| List.map(hands, |hand| Redacted(List.len(hand)))

    ## Trusted game policy supplies one visibility flag per hand in seat order.
    ## An invalid viewer or incomplete/overlong policy reveals no hand values.
    by_visibility : U64, List(Bool), List(List(a)) -> List(Hand(a))
    by_visibility = |viewer, visible_seats, hands| {
        if viewer >= List.len(hands) or List.len(visible_seats) != List.len(hands) {
            concealed(hands)
        } else {
            initial = { seat: 0.U64, result: [] }
            final = List.fold(hands, initial, |acc, hand| {
                row = match List.get(visible_seats, acc.seat) {
                    Ok(Bool.True) => Visible(hand)
                    _ => Redacted(List.len(hand))
                }
                { seat: acc.seat + 1, result: List.append(acc.result, row) }
            })
            final.result
        }
    }

    ## Trusted per-card visibility. Preserve seat/card order, but conceal all
    ## values if even one mask is malformed; partial policy never reveals a face.
    by_card_visibility : U64, List(List(Bool)), List(List(a)) -> List(List(Slot(a)))
    by_card_visibility = |viewer, visibility, hands| {
        valid = viewer < List.len(hands) and List.len(visibility) == List.len(hands) and
            List.fold_with_index(hands, Bool.True, |ok, hand, seat| {
                flags = List.get(visibility, seat) ?? []
                ok and List.len(flags) == List.len(hand)
            })
        if !valid {
            all_face_down(hands)
        } else {
            List.fold_with_index(hands, [], |result, hand, seat| {
                flags = List.get(visibility, seat) ?? []
                row = List.fold_with_index(hand, [], |slots, card, position| {
                    slot = if (List.get(flags, position) ?? Bool.False) { FaceUp(card) } else { FaceDown }
                    List.append(slots, slot)
                })
                List.append(result, row)
            })
        }
    }

    ## Spectator/archive default for card-level views: every slot is FaceDown.
    all_face_down : List(List(a)) -> List(List(Slot(a)))
    all_face_down = |hands| List.map(hands, |hand| List.map(hand, |_| FaceDown))

    ## Public card count of a projected hand, whether visible or redacted.
    hand_len : Hand(a) -> U64
    hand_len = |hand| match hand {
        Visible(cards) => List.len(cards)
        Redacted(count) => count
    }

    ## True when a projected hand exposes its card values.
    is_visible : Hand(a) -> Bool
    is_visible = |hand| match hand {
        Visible(_) => Bool.True
        Redacted(_) => Bool.False
    }

    ## Return the visible cards of a projected hand, or an empty list if redacted.
    visible_cards : Hand(a) -> List(a)
    visible_cards = |hand| match hand {
        Visible(cards) => cards
        Redacted(_) => []
    }

    ## Extract FaceUp card values in order from a seat's projected slots.
    visible_slots : List(Slot(a)) -> List(a)
    visible_slots = |slots| List.fold(slots, [], |acc, slot| match slot {
        FaceUp(card) => List.append(acc, card)
        FaceDown => acc
    })

    ## Count FaceUp slots in a seat's projected card list.
    count_face_up : List(Slot(a)) -> U64
    count_face_up = |slots| List.fold(slots, 0.U64, |acc, slot| match slot {
        FaceUp(_) => acc + 1
        FaceDown => acc
    })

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
