import hidden.HiddenView

Consumer := {}.{}

## Unique synthetic values, intentionally all distinct across seats.
hands : List(List(U64))
hands = [[11, 12], [21], [31, 32, 33]]

expect HiddenView.own_only(1, hands) == [Redacted(2), Visible([21]), Redacted(3)]
expect HiddenView.others_only(1, hands) == [Visible([11, 12]), Redacted(1), Visible([31, 32, 33])]
expect HiddenView.concealed(hands) == [Redacted(2), Redacted(1), Redacted(3)]

## Replacing every value in concealed hands cannot affect the observable view.
expect HiddenView.own_only(1, hands) == HiddenView.own_only(1, [[91, 92], [21], [81, 82, 83]])
expect HiddenView.others_only(1, hands) == HiddenView.others_only(1, [[11, 12], [99], [31, 32, 33]])
expect HiddenView.concealed(hands) == HiddenView.concealed([[0, 0], [0], [0, 0, 0]])

## Invalid seats cannot become a special role that reveals every hand.
expect HiddenView.own_only(3, hands) == HiddenView.concealed(hands)
expect HiddenView.others_only(18446744073709551615.U64, hands) == HiddenView.concealed(hands)
expect HiddenView.others_only(0, [[1.U64]]) == [Redacted(1)]
expect HiddenView.own_only(0, [[], [1.U64]]) == [Visible([]), Redacted(1)]
expect HiddenView.others_only(0, List.take_first(hands, 0)) == []

team_mask : List(Bool)
team_mask = [Bool.True, Bool.False, Bool.True]

expect HiddenView.by_visibility(0, team_mask, hands) == [Visible([11, 12]), Redacted(1), Visible([31, 32, 33])]
expect HiddenView.by_visibility(0, team_mask, hands) == HiddenView.by_visibility(0, team_mask, [[11, 12], [99], [31, 32, 33]])
expect HiddenView.by_visibility(3, team_mask, hands) == HiddenView.concealed(hands)
expect HiddenView.by_visibility(0, [Bool.True, Bool.True], hands) == HiddenView.concealed(hands)
expect HiddenView.by_visibility(0, [Bool.True, Bool.True, Bool.True, Bool.True], hands) == HiddenView.concealed(hands)
expect HiddenView.by_visibility(1, [Bool.False, Bool.False, Bool.False], hands) == HiddenView.concealed(hands)

expect HiddenView.by_card_visibility(1, [[Bool.True, Bool.False], [], [Bool.False, Bool.True]],
    [["A", "private-1"], [], ["private-2", "K"]]) ==
    [[FaceUp("A"), FaceDown], [], [FaceDown, FaceUp("K")]]

expect {
    flags = [[Bool.True, Bool.False], [Bool.False]]
    HiddenView.by_card_visibility(0, flags, [["A", "x"], ["y"]]) ==
    HiddenView.by_card_visibility(0, flags, [["A", "changed"], ["also changed"]])
}

expect {
    card_hands = [["A"], [], ["K", "Q"]]
    closed = [[FaceDown], [], [FaceDown, FaceDown]]
    HiddenView.by_card_visibility(0, [[Bool.True], [], [Bool.True]], card_hands) == closed
    and HiddenView.by_card_visibility(4, [[Bool.True], [], [Bool.True, Bool.True]], card_hands) == closed
    and HiddenView.by_card_visibility(0, [[Bool.True], [Bool.True], [Bool.True, Bool.True]], card_hands) == closed
    and HiddenView.by_card_visibility(0, [[Bool.True], []], card_hands) == closed
}
