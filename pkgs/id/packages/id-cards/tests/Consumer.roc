import cards.Cards
import rng.Rng

Consumer := {}.{}

## Every number 0-51 exactly once, and nothing else.
is_full_deck : List(U64) -> Bool
is_full_deck = |deck|
    List.len(deck) == 52 and List.all(Cards.fresh_deck, |card| List.len(List.keep_if(deck, |other| other == card)) == 1)

flatten : List(List(U64)) -> List(U64)
flatten = |piles| List.fold(piles, [], |acc, pile| List.concat(acc, pile))

# A fresh deck is 52 unique cards in order, thirteen of each suit.
expect is_full_deck(Cards.fresh_deck)
expect List.first(Cards.fresh_deck) == Ok(0) and List.last(Cards.fresh_deck) == Ok(51)
expect List.all([0, 1, 2, 3], |s| List.len(List.keep_if(Cards.fresh_deck, |c| Cards.suit(c) == s)) == 13)
expect List.map([0, 12, 13, 26, 51, 52], Cards.text) == ["AS", "KS", "AH", "AD", "KC", "??"]
expect Cards.rank(0) == 1 and Cards.rank(51) == 13 and Cards.is_red(13) and Cards.is_red(38) and !Cards.is_red(0) and !Cards.is_red(39)

# Patience's Fisher-Yates deal, pinned from the app's own stream: seed 3 puts
# TC 8D 6C 4D 2C 7C 5C face up on the seven columns.
expect Cards.shuffle(Rng.initialize(3)) == {
    state: 1693522808042311663,
    deck: [48, 47, 33, 51, 21, 44, 36, 9, 20, 29, 5, 14, 17, 32, 40, 6, 37, 7, 2, 0, 45, 25, 46, 34, 11, 4, 15, 43, 28, 42, 41, 10, 26, 1, 35, 39, 22, 16, 8, 50, 27, 19, 12, 31, 30, 24, 13, 49, 38, 23, 18, 3],
}
expect Cards.shuffle(Rng.initialize(0)).deck == [39, 1, 31, 20, 12, 41, 44, 9, 50, 13, 25, 36, 27, 32, 10, 28, 11, 2, 38, 18, 42, 24, 26, 29, 21, 17, 14, 46, 34, 43, 19, 49, 48, 33, 15, 47, 51, 45, 3, 37, 5, 4, 6, 7, 22, 16, 8, 30, 40, 35, 0, 23]

# Bridge's draw-without-replacement deal for seed 17, hand 1.
expect Cards.draw_shuffle(Rng.step(17 * 2654435761 + 40503 + 11)) == {
    state: 726702737529601138,
    deck: [36, 43, 33, 34, 41, 21, 37, 22, 26, 44, 19, 47, 7, 20, 9, 23, 4, 12, 0, 3, 49, 2, 40, 32, 25, 46, 17, 28, 51, 15, 11, 38, 13, 42, 16, 31, 39, 35, 48, 5, 50, 24, 45, 18, 29, 30, 14, 8, 1, 6, 27, 10],
}

# Both shuffles are deterministic permutations for many seeds, and the two
# shuffles differ for the same state.
expect {
    seeds = [0, 1, 2, 3, 17, 41, 1000000007, 18446744073709551615.U64]
    List.all(seeds, |seed| {
        a = Cards.shuffle(Rng.initialize(seed))
        b = Cards.draw_shuffle(Rng.initialize(seed))
        is_full_deck(a.deck) and is_full_deck(b.deck)
        and a == Cards.shuffle(Rng.initialize(seed)) and b == Cards.draw_shuffle(Rng.initialize(seed))
        and a.deck != b.deck
    })
}

# Different seeds give different decks.
expect Cards.shuffle(1).deck != Cards.shuffle(2).deck and Cards.draw_shuffle(1).deck != Cards.draw_shuffle(2).deck

# The returned state continues the same stream: shuffling 51 steps leaves the
# state 51 steps on, and a draw shuffle 52 steps on.
expect {
    after = |state, n| List.fold(List.repeat(0.U8, n), state, |s, _| Rng.step(s))
    Cards.shuffle(5).state == after(5, 51) and Cards.draw_shuffle(5).state == after(5, 52)
}

# Dealing partitions the deck: every card lands in exactly one hand.
expect {
    deck = Cards.shuffle(Rng.initialize(9)).deck
    hands = Cards.deal_round(deck, 4)
    List.len(hands) == 4 and List.all(hands, |h| List.len(h) == 13) and is_full_deck(flatten(hands))
}
expect Cards.deal_round([5, 6, 7, 8, 9], 2) == [[5, 7, 9], [6, 8]] and Cards.deal_round([1, 2], 0) == []

expect {
    deck = Cards.shuffle(Rng.initialize(3)).deck
    piles = Cards.deal_piles(deck, [1, 2, 3, 4, 5, 6, 7])
    List.len(piles) == 8
    and List.map(piles, List.len) == [1, 2, 3, 4, 5, 6, 7, 24]
    and is_full_deck(flatten(piles))
    and List.map(List.take_first(piles, 7), |p| List.last(p) ?? 99) == [48, 33, 44, 29, 40, 45, 43]
}
expect Cards.deal_piles([1, 2, 3], [2, 5]) == [[1, 2], [3], []]

# A viewer sees only their own hand; others are counts. An outside viewer sees none.
expect {
    hands = [[1, 2], [3], [4, 5, 6]]
    Cards.project(hands, 1) == [{ seat: 0, count: 2, cards: [] }, { seat: 1, count: 1, cards: [3] }, { seat: 2, count: 3, cards: [] }]
    and List.all(Cards.project(hands, 9), |row| row.cards == [])
}

## draw_order over the 52 numbers is draw_shuffle; over a short deck it is a
## permutation of that deck and nothing else.
expect {
    skat = List.map_with_index(List.repeat(0, 32), |_z, i| i)
    out = Cards.draw_order(skat, 99).deck
    Cards.draw_order(Cards.fresh_deck, 42) == Cards.draw_shuffle(42)
        and List.len(out) == 32
        and List.all(skat, |c| List.contains(out, c))
        and Cards.draw_order([], 5) == { state: 5, deck: [] }
}

## name_in and parse_in round-trip every card in an ace-high alphabet and
## take 10 for T in either case.
expect {
    ranks = Str.to_utf8("23456789TJQKA")
    suits = Str.to_utf8("CDSH")
    round = List.all(Cards.fresh_deck, |c| Cards.parse_in(Cards.name_in(c, ranks, suits), ranks, suits) == Ok(c))
    round
        and Cards.name_in(12, ranks, suits) == "AC"
        and Cards.parse_in("10h", ranks, suits) == Ok(3 * 13 + 8)
        and Cards.parse_in("1H", ranks, suits) == Err(NotACard)
        and Cards.parse_in("", ranks, suits) == Err(NotACard)
        and Cards.name_in(52, ranks, suits) == "2?"
}

## is_standard_deck, cut, and draw_top (#26157): permutation validation,
## order-preserving rotation, and short-safe top draws that partition.
expect Cards.is_standard_deck(Cards.fresh_deck)
    and Cards.is_standard_deck(Cards.shuffle(Rng.initialize(7)).deck)
    and !Cards.is_standard_deck(List.drop_first(Cards.fresh_deck, 1))
    and !Cards.is_standard_deck(List.append(List.drop_first(Cards.fresh_deck, 1), 51))
    and !Cards.is_standard_deck([])
expect Cards.cut([1, 2, 3, 4], 2) == [3, 4, 1, 2]
    and Cards.cut([1, 2, 3], 0) == [1, 2, 3]
    and Cards.cut([1, 2, 3], 3) == [1, 2, 3]
    and Cards.cut([1, 2, 3], 99) == [1, 2, 3]
    and Cards.cut([], 2) == []
    and is_full_deck(Cards.cut(Cards.shuffle(Rng.initialize(4)).deck, 17))
expect Cards.draw_top([5, 6, 7], 2) == { drawn: [5, 6], rest: [7] }
    and Cards.draw_top([5, 6], 9) == { drawn: [5, 6], rest: [] }
    and Cards.draw_top([5, 6], 0) == { drawn: [], rest: [5, 6] }

## burn, sort_hand, and cards_of_suit (#26157).
expect Cards.burn([5, 6, 7], 1) == { burned: [5], rest: [6, 7] }
    and Cards.burn([5], 9) == { burned: [5], rest: [] }
    and Cards.burn([5, 6], 0) == { burned: [], rest: [5, 6] }
expect Cards.sort_hand([51, 0, 13, 1, 26]) == [0, 1, 13, 26, 51]
    and Cards.sort_hand([]) == []
    and Cards.sort_hand(Cards.shuffle(Rng.initialize(11)).deck) == Cards.fresh_deck
    and Cards.sort_hand([52, 3, 3]) == [3, 3, 52]
expect Cards.cards_of_suit([0, 13, 1, 26, 51], 0) == [0, 1]
    and Cards.cards_of_suit(Cards.fresh_deck, 3) == List.drop_first(Cards.fresh_deck, 39)
    and Cards.cards_of_suit([0, 1], 9) == []

# Exact pre-extraction vectors from both Midway games, including fixed seed zero.
expect Cards.midway_teaching_shuffle([], 7) == []
expect Cards.midway_teaching_shuffle([42], 7) == [42]
expect Cards.midway_teaching_shuffle([8, 13, 18, 23, 33, 9, 14, 19, 21, 35, 4, 5, 6, 7, 10, 11, 12, 15, 16, 17, 20, 22, 32, 34], 0) == [8, 13, 18, 23, 33, 9, 14, 19, 21, 35, 4, 5, 6, 7, 10, 11, 12, 15, 16, 17, 20, 22, 32, 34]
expect Cards.midway_teaching_shuffle([8, 13, 18, 23, 33, 9, 14, 19, 21, 35, 4, 5, 6, 7, 10, 11, 12, 15, 16, 17, 20, 22, 32, 34], 1) == [12, 14, 4, 22, 35, 20, 32, 7, 16, 18, 23, 9, 21, 8, 6, 17, 11, 13, 33, 15, 5, 19, 34, 10]
expect Cards.midway_teaching_shuffle([8, 13, 18, 23, 33, 9, 14, 19, 21, 35, 4, 5, 6, 7, 10, 11, 12, 15, 16, 17, 20, 22, 32, 34], 63) == [35, 22, 10, 23, 32, 16, 33, 9, 21, 14, 34, 15, 13, 19, 6, 5, 7, 20, 8, 17, 11, 4, 18, 12]
expect Cards.midway_teaching_shuffle([56, 54, 51, 57, 48, 53, 59, 46, 52, 58, 47, 49, 44, 45, 55, 50], 0) == [56, 54, 51, 57, 48, 53, 59, 46, 52, 58, 47, 49, 44, 45, 55, 50]
expect Cards.midway_teaching_shuffle([56, 54, 51, 57, 48, 53, 59, 46, 52, 58, 47, 49, 44, 45, 55, 50], 1) == [57, 48, 51, 44, 59, 56, 47, 54, 53, 50, 52, 45, 46, 58, 49, 55]
expect Cards.midway_teaching_shuffle([56, 54, 51, 57, 48, 53, 59, 46, 52, 58, 47, 49, 44, 45, 55, 50], 63) == [54, 45, 50, 47, 59, 44, 48, 52, 57, 46, 53, 49, 55, 51, 58, 56]

# Exact legacy balanced Park-Miller shuffle vectors, including stream state.
expect Cards.park_miller_shuffle([1, 2, 3, 4], 17) == { deck: [1, 4, 2, 3], state: 337996124 }
expect Cards.park_miller_shuffle([1, 2, 3, 4], 0) == { deck: [2, 3, 4, 1], state: 0 }
expect Cards.park_miller_shuffle([7, 7, 8, 8], 2147483646) == { deck: [7, 8, 7, 8], state: 232763010 }
expect Cards.park_miller_shuffle([], 17) == { deck: [], state: 17 }
expect Cards.park_miller_shuffle([9], 17) == { deck: [9], state: 820607 }
expect Cards.park_miller_shuffle([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], 1) == { deck: [13, 4, 12, 8, 11, 5, 9, 3, 10, 7, 1, 6, 2], state: 1250328747 }
expect Cards.is_standard_deck(Cards.park_miller_shuffle(Cards.fresh_deck, 17).deck)

# Same legacy offset stream, but seed zero is a real shuffle for Euchre.
euchre_deck = List.map_with_index(List.repeat("", 24), |_, i| i + 4)
expect Cards.midway_offset_shuffle(euchre_deck, 0) == [21, 6, 20, 4, 27, 25, 8, 15, 17, 26, 16, 13, 5, 9, 24, 18, 19, 23, 14, 7, 12, 22, 10, 11]
expect Cards.midway_offset_shuffle(euchre_deck, 1) == [20, 10, 14, 25, 13, 24, 26, 17, 22, 6, 7, 9, 12, 4, 16, 23, 19, 5, 8, 21, 15, 11, 27, 18]
expect Cards.midway_offset_shuffle(euchre_deck, 63) == [13, 25, 18, 7, 26, 22, 8, 9, 12, 10, 27, 21, 5, 11, 16, 15, 17, 24, 4, 23, 19, 14, 6, 20]
expect Cards.midway_teaching_shuffle(euchre_deck, 0) == euchre_deck
expect Cards.draw_order([0, 0, 1, 1, 2, 2, 3], 0).deck == [0, 1, 2, 2, 0, 3, 1]
expect Cards.draw_order([0, 0, 1, 1, 2, 2, 3], 42).deck == [0, 0, 3, 1, 2, 1, 2]
