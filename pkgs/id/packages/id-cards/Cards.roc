import rng.Rng

## A standard 52-card deck as the numbers 0-51. Suit is card / 13 in the order
## spades, hearts, diamonds, clubs; rank is card % 13 + 1 (ace low). Apps with
## their own suit order may keep their own names and still use the shuffles,
## which only permute the numbers.
Cards := {}.{
    ## Shuffled cards and the generator state after the last step, so a caller
    ## can keep drawing from the same stream.
    Shuffled : { state : U64, deck : List(U64) }

    ## Every card once, in order 0-51.
    fresh_deck : List(U64)
    fresh_deck = count_up(52)

    suit : U64 -> U64
    suit = |card| card / 13

    rank : U64 -> U64
    rank = |card| card % 13 + 1

    is_red : U64 -> Bool
    is_red = |card| card / 13 == 1 or card / 13 == 2

    ## Two letters: rank (A, 2-9, T, J, Q, K) then suit (S, H, D, C). Numbers
    ## past 51 read as "??" rather than as a real card.
    text : U64 -> Str
    text = |card| if card > 51 { "??" } else { "${letter(rank_letters, card % 13)}${letter(suit_letters, card / 13)}" }

    ## Fisher-Yates from position 51 down to 1: each step advances the shared
    ## xorshift stream once and swaps position i with next % (i + 1). Pass a
    ## state from `Rng.initialize(seed)` for a fresh game. This is Patience's
    ## deal, kept exactly for replay.
    shuffle : U64 -> Shuffled
    shuffle = |state| List.fold(
        List.map(count_up(51), |k| 51 - k),
        { state, deck: count_up(52) },
        |acc, i| {
            next = Rng.step(acc.state)
            { state: next, deck: swap(acc.deck, i, next % (i + 1)) }
        },
    )

    ## Same ordered deal used by Orchard Eights and Crest Tricks.
    ## Seed zero is the fixed teaching deal. Other seeds advance the
    ## legacy offset RNG for each descending position, including zero.
    ## Only the order changes, not the caller's card representation.
    midway_teaching_shuffle : List(U64), U64 -> List(U64)
    midway_teaching_shuffle = |cards, seed| if seed == 0 { cards } else { midway_offset_shuffle(cards, seed) }

    ## The same descending +31 stream without a teaching-seed exception.
    ## Euchre's zero seed is shuffled as usual, including the last draw.
    midway_offset_shuffle : List(U64), U64 -> List(U64)
    midway_offset_shuffle = |cards, seed| {
        order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
        dealt = List.fold(order, { deck: cards, state: seed }, |prev, i| {
            next = Rng.midway_card_step(prev.state)
            { deck: swap(prev.deck, i, next % (i + 1)), state: next }
        })
        dealt.deck
    }

    ## Midway's balanced Park-Miller descending shuffle. Advance even at
    ## index zero (one possible position), returning the final stream state
    ## for later deals. Preserve the legacy sampler's zero-state fallback.
    park_miller_shuffle : List(U64), U64 -> Shuffled
    park_miller_shuffle = |cards, state| {
        order = List.map_with_index(cards, |_v, i| List.len(cards) - 1 - i)
        List.fold(order, { deck: cards, state }, |prev, i| {
            pick = Rng.park_miller_sample(prev.state, i + 1)
            { deck: swap(prev.deck, i, pick.index), state: pick.rng }
        })
    }

    ## Draw without replacement 52 times: each draw advances the stream once
    ## and takes card (next / 1024) % remaining from what is left. This is the
    ## Hearts, Spades and Bridge deal; those apps mix their seed and hand
    ## number and step once before passing the state here.
    draw_shuffle : U64 -> Shuffled
    draw_shuffle = |state| draw_order(count_up(52), state)

    ## The same draw without replacement over any list of card numbers, such
    ## as a 32-card Skat deck or a doubled Pinochle deck: one step per card,
    ## each taking (next / 1024) % remaining from what is left.
    draw_order : List(U64), U64 -> Shuffled
    draw_order = |cards, state| {
        done = List.fold(cards, { left: cards, out: [], state }, |acc, _| {
            next = Rng.step(acc.state)
            pick = (next / 1024) % List.len(acc.left)
            card = List.get(acc.left, pick) ?? 0
            rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
            { left: rest, out: List.append(acc.out, card), state: next }
        })
        { state: done.state, deck: done.out }
    }

    ## Round-robin deal: card k goes to seat k % seats. Zero seats deals nothing.
    deal_round : List(U64), U64 -> List(List(U64))
    deal_round = |deck, seats|
        if seats == 0 {
            []
        } else {
            List.map(count_up(seats), |seat| keep_index(deck, |k| k % seats == seat))
        }

    ## Consecutive piles of the given sizes, then whatever is left as the
    ## last pile. Short decks give short piles; nothing is invented.
    deal_piles : List(U64), List(U64) -> List(List(U64))
    deal_piles = |deck, sizes| {
        done = List.fold(sizes, { from: 0, piles: [] }, |acc, size|
            { from: acc.from + size, piles: List.append(acc.piles, List.sublist(deck, { start: acc.from, len: size })) })
        List.append(done.piles, List.drop_first(deck, done.from))
    }

    ## A card written as two letters from an app's own alphabets: `card % 13`
    ## picks the rank from `ranks` and `card / 13` the suit from `suits`, and a
    ## letter that is not there reads as `?`. Apps with ace-high or other suit
    ## orders pass their own alphabets, such as "23456789TJQKA" and "CDSH".
    name_in : U64, List(U8), List(U8) -> Str
    name_in = |card, ranks, suits| Str.from_utf8_lossy([List.get(ranks, card % 13) ?? 63, List.get(suits, card / 13) ?? 63])

    ## Read a card written with `name_in`'s alphabets, in either case, with
    ## `10` accepted for the rank letter `T`.
    parse_in : Str, List(U8), List(U8) -> Try(U64, [NotACard])
    parse_in = |written, ranks, suits| {
        bytes = List.map(Str.to_utf8(written), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
        len = List.len(bytes)
        rank_bytes = List.take_first(bytes, if len > 0 { len - 1 } else { 0 })
        st = position(suits, List.last(bytes) ?? 0)
        rk = if rank_bytes == [49, 48] { position(ranks, 84) } else if List.len(rank_bytes) == 1 { position(ranks, List.first(rank_bytes) ?? 0) } else { 13 }
        if st < 4 and rk < 13 { Ok(st * 13 + rk) } else { Err(NotACard) }
    }

    ## True when `deck` is exactly the standard 52 cards, each once, in
    ## any order. Apps validating a restored or received deck use this
    ## instead of re-deriving the permutation check (#26157).
    is_standard_deck : List(U64) -> Bool
    is_standard_deck = |deck|
        List.len(deck) == 52 and List.all(fresh_deck, |card| List.len(List.keep_if(deck, |other| other == card)) == 1)

    ## Cut the deck at `at`: the top `at` cards move to the bottom,
    ## preserving order. A cut past the end (or of an empty deck) is the
    ## deck unchanged; nothing is invented or dropped.
    cut : List(U64), U64 -> List(U64)
    cut = |deck, at|
        if at >= List.len(deck) {
            deck
        } else {
            List.concat(List.drop_first(deck, at), List.take_first(deck, at))
        }

    ## Take up to `count` cards off the top: `{ drawn, rest }` partitions
    ## the deck, and a short deck draws short rather than inventing cards.
    draw_top : List(U64), U64 -> { drawn : List(U64), rest : List(U64) }
    draw_top = |deck, count| { drawn: List.take_first(deck, count), rest: List.drop_first(deck, count) }

    ## Burn up to `count` cards off the top before dealing (poker-style):
    ## `{ burned, rest }` partitions the deck, short decks burn short.
    burn : List(U64), U64 -> { burned : List(U64), rest : List(U64) }
    burn = |deck, count| { burned: List.take_first(deck, count), rest: List.drop_first(deck, count) }

    ## Sort a hand suit-major then rank-ascending. The 0-51 encoding is
    ## already suit * 13 + (rank - 1), so numeric order is display order;
    ## cards past 51 sort after the standard deck, nothing is dropped.
    sort_hand : List(U64) -> List(U64)
    sort_hand = |hand|
        List.fold(hand, [], |sorted, card|
            List.concat(
                List.append(List.keep_if(sorted, |other| other <= card), card),
                List.keep_if(sorted, |other| other > card),
            ))

    ## Cards of one suit (0-3) in a hand, in hand order. A suit past 3
    ## matches only nonstandard cards encoding that suit number.
    cards_of_suit : List(U64), U64 -> List(U64)
    cards_of_suit = |hand, wanted| List.keep_if(hand, |card| suit(card) == wanted)

    ## What one viewer may see of every hand: their own cards and only a count
    ## for everyone else. A viewer past the last seat sees no cards at all.
    project : List(List(U64)), U64 -> List({ seat : U64, count : U64, cards : List(U64) })
    project = |hands, viewer|
        List.map_with_index(hands, |hand, seat|
            { seat, count: List.len(hand), cards: if seat == viewer { hand } else { [] } })
}

rank_letters : List(Str)
rank_letters = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"]

suit_letters : List(Str)
suit_letters = ["S", "H", "D", "C"]

letter : List(Str), U64 -> Str
letter = |letters, index| List.get(letters, index) ?? "?"

count_up : U64 -> List(U64)
count_up = |n| List.map_with_index(List.repeat(0.U8, n), |_z, i| i)

keep_index : List(U64), (U64 -> Bool) -> List(U64)
keep_index = |items, wanted|
    List.fold_with_index(items, [], |acc, item, k| if wanted(k) { List.append(acc, item) } else { acc })

swap : List(U64), U64, U64 -> List(U64)
swap = |cards, i, j| {
    a = List.get(cards, i) ?? 0
    b = List.get(cards, j) ?? 0
    when_set(when_set(cards, i, b), j, a)
}

when_set : List(U64), U64, U64 -> List(U64)
when_set = |cards, index, value|
    match List.set(cards, index, value) {
        Ok(updated) => updated
        Err(_) => cards
    }

position : List(U8), U8 -> U64
position = |letters, b| {
    n = List.len(letters)
    List.fold(List.map_with_index(letters, |x, i| { x, i }), n, |found, e| if found == n and e.x == b { e.i } else { found })
}
