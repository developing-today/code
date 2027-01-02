import lib.RocJson
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort
import hidden.HiddenView

# Canasta for four players in two partnerships (p1 and p3 against p2 and p4),
# dealt from a seeded double deck with four jokers. Players draw or take the
# discard pile, meld cards of one rank with deuces and jokers as wild cards,
# build canastas of seven, and go out. Red threes are laid down by themselves,
# black threes block the pile, and the first team past 5000 wins.

Command : [
    Reset,
    NewGame,
    NextHand,
    Draw,
    Pickup(List(Str)),
    Meld(List(List(Str))),
    Discard(Str),
    View(Str),
    Hint,
    Invalid,
]

Meld : { rank : U64, cards : List(U64) }

Model : {
    seed : U64,
    game : U64,
    hand : U64,
    deck : List(U64),
    next : U64,
    dealer : U64,
    hands : List(List(U64)),
    pile : List(U64),
    melds : List(List(Meld)),
    red3 : List(U64),
    turn : U64,
    phase : Str,
    went : U64,
    scores : List(I64),
    viewer : Str,
    winner : U64,
    last : Str,
    message : Str,
    history : List(Str),
    difficulty : Str,
}

Game := {}.{
    State : Model
    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## Seat number standing for nobody: no one went out, no team has won.
nobody : U64
nobody = 9

## Stands for no card at all: the stock ran out. Every card is below 108.
no_card : U64
no_card = 999

target : I64
target = 5000

seats : List(Str)
seats = ["p1", "p2", "p3", "p4"]

team_names : List(Str)
team_names = ["A", "B"]

rank_names : List(Str)
rank_names = ["", "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"]

suit_names : List(Str)
suit_names = ["C", "D", "H", "S", "K"]

help_line : Str
help_line = "[Draw] [Hint] [Next] [New] [Reset] draw, pickup [cards], meld 7H 7S 7C / 2C KH KD, discard 9C, hint, next, as p1-p4|turn|spectator, new, reset"

# --- cards ------------------------------------------------------------------------

## Cards 0-103 are two 52-card decks, clubs, diamonds, hearts, spades, ace
## to king; 104-107 are the jokers.
is_joker : U64 -> Bool
is_joker = |c| c >= 104

rank : U64 -> U64
rank = |c| if is_joker(c) { 0 } else { (c % 52) % 13 + 1 }

suit : U64 -> U64
suit = |c| if is_joker(c) { 4 } else { (c % 52) / 13 }

is_wild : U64 -> Bool
is_wild = |c| is_joker(c) or rank(c) == 2

is_red3 : U64 -> Bool
is_red3 = |c| rank(c) == 3 and (suit(c) == 1 or suit(c) == 2)

is_black3 : U64 -> Bool
is_black3 = |c| rank(c) == 3 and (suit(c) == 0 or suit(c) == 3)

is_natural : U64 -> Bool
is_natural = |c| !is_wild(c) and rank(c) != 3

value : U64 -> I64
value = |c| {
    r = rank(c)
    if is_joker(c) {
        50
    } else if r == 2 or r == 1 {
        20
    } else if r >= 8 {
        10
    } else if is_red3(c) {
        100
    } else {
        5
    }
}

card_name : U64 -> Str
card_name = |c| if is_joker(c) { "JK" } else { "${name_at(rank_names, rank(c))}${name_at(suit_names, suit(c))}" }

name_at : List(Str), U64 -> Str
name_at = |names, i| List.get(names, i) ?? ""

## Sort order inside a hand: threes, four to king, aces, deuces, jokers.
rank_pos : U64 -> U64
rank_pos = |c| {
    r = rank(c)
    if is_joker(c) {
        13
    } else if r == 3 {
        0
    } else if r == 1 {
        11
    } else if r == 2 {
        12
    } else {
        r - 3
    }
}

sort_key : U64 -> U64
sort_key = |c| if is_joker(c) { 104 + (c - 104) } else { rank_pos(c) * 8 + suit(c) * 2 + c / 52 }

insert : List(U64), U64 -> List(U64)
insert = |held, c| {
    k = sort_key(c)
    List.concat(List.append(List.keep_if(held, |h| sort_key(h) < k), c), List.keep_if(held, |h| sort_key(h) > k))
}

total : List(U64) -> I64
total = |cards| List.fold(cards, 0, |s, c| s + value(c))

team : U64 -> U64
team = |s| s % 2

plural : U64, Str -> Str
plural = |n, one| if n == 1 { "1 ${one}" } else { "${n.to_str()} ${one}s" }

minimum : I64 -> I64
minimum = |score| if score < 0 { 15 } else if score < 1500 { 50 } else if score < 3000 { 90 } else { 120 }

seq : U64 -> List(U64)
seq = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

hand_of : Model, U64 -> List(U64)
hand_of = |model, s| List.get(model.hands, s) ?? []

melds_of : Model, U64 -> List(Meld)
melds_of = |model, t| List.get(model.melds, t) ?? []

score_of : Model, U64 -> I64
score_of = |model, t| List.get(model.scores, t) ?? 0

red3_of : Model, U64 -> U64
red3_of = |model, t| List.get(model.red3, t) ?? 0

# --- dealing -------------------------------------------------------------------------

init : U64 -> Model
init = |seed| new_game(seed, seed)

new_game : U64, U64 -> Model
new_game = |seed, game| deal({
    seed: seed,
    game: game,
    hand: 1,
    deck: [],
    next: 0,
    dealer: 0,
    hands: [],
    pile: [],
    melds: [[], []],
    red3: [0, 0],
    turn: 0,
    phase: "draw",
    went: nobody,
    scores: [0, 0],
    viewer: "turn",
    winner: nobody,
    last: "",
    message: "",
    history: [],
    difficulty: "normal",
})

## The double deck in the order it is dealt for this hand.
shuffled : U64, U64 -> List(U64)
shuffled = |game, hand| {
    start = { left: seq(108), out: [], rng: U64.bitwise_xor(U64.bitwise_xor(game, 1442695040888963407), hand) }
    mixed = List.fold(seq(108), start, |acc, _| {
        roll = Rng.step(acc.rng)
        chosen = roll % List.len(acc.left)
        card = List.get(acc.left, chosen) ?? 0
        { left: List.concat(List.take_first(acc.left, chosen), List.drop_first(acc.left, chosen + 1)), out: List.append(acc.out, card), rng: roll }
    })
    mixed.out
}

## Eleven cards each from the dealer's left; red threes are laid down and
## replaced, then the upcard is turned, more while it is wild or a red three.
deal : Model -> Model
deal = |model| {
    deck = shuffled(model.game, model.hand)
    dealer = (model.hand + 2) % 4
    first = (dealer + 1) % 4
    dealt = List.fold(seq(44), [[], [], [], []], |acc, k| {
        s = (first + k) % 4
        RocList.replace_at(acc, s, insert(List.get(acc, s) ?? [], List.get(deck, k) ?? 0))
    })
    laid = List.fold(seq(4), { hands: dealt, red3: [0, 0], next: 44 }, |acc, k| replace_reds(acc, deck, (first + k) % 4))
    upturned = turn_up(deck, [List.get(deck, laid.next) ?? 0], laid.next + 1)
    {
        ..model,
        deck: deck,
        next: upturned.next,
        dealer: dealer,
        hands: laid.hands,
        pile: upturned.pile,
        melds: [[], []],
        red3: laid.red3,
        turn: first,
        phase: "draw",
        went: nobody,
        message: "Hand ${model.hand.to_str()} dealt by ${name_at(seats, dealer)}; ${name_at(seats, first)} to draw.",
    }
}

replace_reds : { hands : List(List(U64)), red3 : List(U64), next : U64 }, List(U64), U64 -> { hands : List(List(U64)), red3 : List(U64), next : U64 }
replace_reds = |acc, deck, s| {
    held = List.get(acc.hands, s) ?? []
    reds = List.keep_if(held, is_red3)
    match List.first(reds) {
        Ok(red) => {
            kept = List.keep_if(held, |c| c != red)
            refilled = insert(kept, List.get(deck, acc.next) ?? 0)
            t = team(s)
            replace_reds({ hands: RocList.replace_at(acc.hands, s, refilled), red3: RocList.replace_at(acc.red3, t, (List.get(acc.red3, t) ?? 0) + 1), next: acc.next + 1 }, deck, s)
        }
        Err(_) => acc
    }
}

turn_up : List(U64), List(U64), U64 -> { pile : List(U64), next : U64 }
turn_up = |deck, pile, next| {
    top = List.last(pile) ?? 0
    if is_wild(top) or is_red3(top) {
        turn_up(deck, List.append(pile, List.get(deck, next) ?? 0), next + 1)
    } else {
        { pile: pile, next: next }
    }
}

# --- scoring -------------------------------------------------------------------------

meld_wilds : List(U64) -> U64
meld_wilds = |cards| List.count_if(cards, is_wild)

is_canasta : Meld -> Bool
is_canasta = |x| List.len(x.cards) >= 7

has_canasta : List(Meld) -> Bool
has_canasta = |ms| List.any(ms, is_canasta)

## One team's points for the hand: melded cards, canasta bonuses, red
## threes (a penalty when the team melded nothing), going out, and the
## cards still held by both partners taken away.
hand_score : Model, U64 -> I64
hand_score = |model, t| {
    ms = melds_of(model, t)
    melded = List.fold(ms, 0, |s, x| s + total(x.cards))
    bonus = List.fold(ms, 0, |s, x| {
        extra = if !is_canasta(x) { 0 } else if meld_wilds(x.cards) == 0 { 500 } else { 300 }
        s + extra
    })
    reds = red3_of(model, t)
    red_points = if reds == 4 { 800 } else { reds.to_i64_wrap() * 100 }
    red_total = if List.len(ms) > 0 { red_points } else { 0 - red_points }
    out = if model.went != nobody and team(model.went) == t { 100 } else { 0 }
    left = total(hand_of(model, t)) + total(hand_of(model, t + 2))
    melded + bonus + red_total + out - left
}

end_hand : Model, Str -> Model
end_hand = |model, how| {
    a = hand_score(model, 0)
    b = hand_score(model, 1)
    sa = score_of(model, 0) + a
    sb = score_of(model, 1) + b
    last = "Hand ${model.hand.to_str()}: team A ${a.to_str()}, team B ${b.to_str()}."
    done = (sa >= target or sb >= target) and sa != sb
    winner = if !done { nobody } else if sa > sb { 0 } else { 1 }
    tail = if !done {
        " Type next to deal."
    } else if winner == 0 {
        " Team A wins ${sa.to_str()} to ${sb.to_str()}."
    } else {
        " Team B wins ${sb.to_str()} to ${sa.to_str()}."
    }
    phase = if done { "done" } else { "over" }
    { ..model, scores: [sa, sb], last: last, winner: winner, phase: phase, message: "${how} ${last}${tail}" }
}

# --- commands ------------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        # Illegal or unknown moves used to be silent. Say so, and record the
        # canonical command so snapshot replay reproduces the same message.
        noted = { ..model, message: "That move is not legal now. Type hint for a suggestion." }
        { ..noted, history: List.append(model.history, canonical(command)) }
    } else {
        match command {
            Reset => next
            _ => { ..next, history: List.append(model.history, canonical(command)) }
        }
    }
}

## The named cards taken out of a hand, or ok false when one is missing.
pick_cards : List(U64), List(Str) -> { cards : List(U64), left : List(U64), ok : Bool }
pick_cards = |held, names| List.fold(names, { cards: [], left: held, ok: Bool.True }, |acc, n| {
    match List.first(List.keep_if(acc.left, |c| card_name(c) == n)) {
        Ok(c) => { cards: List.append(acc.cards, c), left: List.keep_if(acc.left, |h| h != c), ok: acc.ok }
        Err(_) => { ..acc, ok: Bool.False }
    }
})

## The team's melds with one group added: a new meld of three or more cards
## with at least two natural cards and at most three wild ones, cards added
## to the team's meld of that rank, or a meld of black threes.
add_group : List(Meld), List(U64), U64 -> { ok : Bool, melds : List(Meld) }
add_group = |ms, cards, wanted| {
    naturals = List.keep_if(cards, is_natural)
    blacks = List.count_if(cards, is_black3)
    if blacks > 0 {
        if blacks != List.len(cards) or List.len(cards) < 3 or wanted != 0 or List.any(ms, |x| x.rank == 3) {
            { ok: Bool.False, melds: ms }
        } else {
            { ok: Bool.True, melds: List.append(ms, { rank: 3, cards: cards }) }
        }
    } else {
        ranks = List.fold(naturals, [], |acc, c| if List.contains(acc, rank(c)) { acc } else { List.append(acc, rank(c)) })
        first_rank = List.first(ranks) ?? 0
        if List.len(ranks) > 1 or (wanted != 0 and List.len(ranks) > 0 and first_rank != wanted) {
            { ok: Bool.False, melds: ms }
        } else {
            r = if List.len(ranks) > 0 { first_rank } else { wanted }
            if r == 0 {
                { ok: Bool.False, melds: ms }
            } else if List.any(ms, |x| x.rank == r) {
                merged = List.map(ms, |x| if x.rank == r { { rank: r, cards: List.concat(x.cards, cards) } } else { x })
                { ok: !List.any(merged, |x| x.rank == r and meld_wilds(x.cards) > 3), melds: merged }
            } else if List.len(cards) < 3 or List.len(naturals) < 2 or meld_wilds(cards) > 3 {
                { ok: Bool.False, melds: ms }
            } else {
                { ok: Bool.True, melds: List.append(ms, { rank: r, cards: cards }) }
            }
        }
    }
}

## Stores a turn's new hand and melds; an emptied hand goes out.
after_meld : Model, List(U64), List(Meld), Bool, Str -> Model
after_meld = |model, held, ms, black, msg| {
    seat = model.turn
    if List.len(held) < 2 and !has_canasta(ms) {
        model
    } else if black and List.len(held) > 1 {
        model
    } else {
        stored = { ..model, hands: RocList.replace_at(model.hands, seat, held), melds: RocList.replace_at(model.melds, team(seat), ms), message: msg }
        if List.len(held) == 0 { end_hand({ ..stored, went: seat }, "${name_at(seats, seat)} went out.") } else { stored }
    }
}

viewer_seat : Model -> U64
viewer_seat = |model| if model.viewer == "turn" { model.turn } else { List.fold(seq(4), nobody, |found, s| if name_at(seats, s) == model.viewer { s } else { found }) }

## Only a complete four-seat table may expose a private hand projection.
projected_hands : Model -> List(HiddenView.Hand(U64))
projected_hands = |model| {
    viewer = viewer_seat(model)
    if List.len(model.hands) == 4 and viewer < 4 {
        HiddenView.own_only(viewer, model.hands)
    } else {
        HiddenView.concealed(model.hands)
    }
}


apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => init(model.seed)
    NewGame => new_game(model.seed, Rng.step(model.game))
    View(who) => if who == model.viewer { model } else { { ..model, viewer: who, message: "Viewing as ${who}." } }
    NextHand => if model.phase == "over" { deal({ ..model, hand: model.hand + 1 }) } else { model }
    Invalid => model
    Hint => { ..model, message: hint_text(model) }
    _ => if model.viewer != "turn" and viewer_seat(model) != model.turn { model } else { play(model, command) }
}

play : Model, Command -> Model
play = |model, command| {
    seat = model.turn
    t = team(seat)
    me = name_at(seats, seat)
    match command {
        Draw => if model.phase != "draw" { model } else { draw(model) }
        Pickup(names) => if model.phase != "draw" { model } else { pickup(model, names) }
        Meld(groups) => if model.phase != "play" { model } else { meld(model, groups) }
        Discard(n) =>
            if model.phase != "play" {
                model
            } else {
                got = pick_cards(hand_of(model, seat), [n])
                card = List.first(got.cards) ?? 0
                if !got.ok or (List.len(got.left) == 0 and !has_canasta(melds_of(model, t))) {
                    model
                } else {
                    stored = { ..model, hands: RocList.replace_at(model.hands, seat, got.left), pile: List.append(model.pile, card) }
                    if List.len(got.left) == 0 {
                        end_hand({ ..stored, went: seat }, "${me} discarded ${card_name(card)} and went out.")
                    } else {
                        { ..stored, turn: (seat + 1) % 4, phase: "draw", message: "${me} discarded ${card_name(card)}." }
                    }
                }
            }
        _ => model
    }
}

## Takes the top card of the stock, laying down any red threes drawn.
draw : Model -> Model
draw = |model| {
    seat = model.turn
    t = team(seat)
    if model.next >= 108 {
        end_hand(model, "The stock ran out.")
    } else {
        drawn = draw_from(model.deck, model.next, 0)
        held = if drawn.card == no_card { hand_of(model, seat) } else { insert(hand_of(model, seat), drawn.card) }
        me = name_at(seats, seat)
        msg = if drawn.reds > 0 { "${me} drew from the stock and laid down ${plural(drawn.reds, "red three")}." } else { "${me} drew from the stock." }
        {
            ..model,
            next: drawn.next,
            red3: RocList.replace_at(model.red3, t, red3_of(model, t) + drawn.reds),
            hands: RocList.replace_at(model.hands, seat, held),
            phase: "play",
            message: msg,
        }
    }
}

draw_from : List(U64), U64, U64 -> { card : U64, next : U64, reds : U64 }
draw_from = |deck, next, reds| {
    if next >= 108 {
        { card: no_card, next: next, reds: reds }
    } else {
        c = List.get(deck, next) ?? 0
        if is_red3(c) { draw_from(deck, next + 1, reds + 1) } else { { card: c, next: next + 1, reds: reds } }
    }
}

## Takes the whole discard pile, melding its top card with cards from the
## hand: two natural cards of its rank when the pile is frozen, one natural
## and anything else when it is not, or none when the team already has that
## meld.
pickup : Model, List(Str) -> Model
pickup = |model, names| {
    seat = model.turn
    t = team(seat)
    top = List.last(model.pile) ?? 0
    got = pick_cards(hand_of(model, seat), names)
    cs = got.cards
    ms = melds_of(model, t)
    nat = List.count_if(cs, is_natural)
    frozen = List.any(model.pile, is_wild) or List.len(ms) == 0
    existing = List.any(ms, |x| x.rank == rank(top))
    fits = List.all(cs, |c| is_wild(c) or (is_natural(c) and rank(c) == rank(top)))
    enough = if List.len(cs) == 0 { !frozen and existing } else if frozen { nat >= 2 } else { nat >= 1 and List.len(cs) >= 2 }
    opening_ok = List.len(ms) > 0 or total(List.prepend(cs, top)) >= minimum(score_of(model, t))
    if List.len(model.pile) == 0 or !is_natural(top) or !got.ok or !fits or !enough or !opening_ok {
        model
    } else {
        added = add_group(ms, List.prepend(cs, top), 0)
        if !added.ok {
            model
        } else {
            next_melds = added.melds
            rest = List.drop_last(model.pile, 1)
            reds = List.count_if(rest, is_red3)
            held = List.fold(rest, got.left, |acc, c| if is_red3(c) { acc } else { insert(acc, c) })
            taken = { ..model, pile: [], red3: RocList.replace_at(model.red3, t, red3_of(model, t) + reds), phase: "play" }
            after_meld(taken, held, next_melds, Bool.False, "${name_at(seats, seat)} picked up the pile of ${plural(List.len(model.pile), "card")} with ${card_name(top)}.")
        }
    }
}

is_card_token : Str -> Bool
is_card_token = |token| token == "JK" or List.contains(Str.to_utf8("CDHS"), List.last(Str.to_utf8(token)) ?? 0)

## Lays down groups separated by slashes. A rank alone in a group, such as
## `7 2C`, adds the cards to the team's meld of that rank.
meld : Model, List(List(Str)) -> Model
meld = |model, groups| {
    seat = model.turn
    t = team(seat)
    start = { held: hand_of(model, seat), ms: melds_of(model, t), sum: 0, count: 0, black: Bool.False, ok: Bool.True }
    done = List.fold(groups, start, |acc, g| {
        if !acc.ok {
            acc
        } else {
            wanted = List.map(List.keep_if(g, |token| !is_card_token(token)), |token| rank_number(token))
            got = pick_cards(acc.held, List.keep_if(g, is_card_token))
            if List.len(wanted) > 1 or !got.ok or List.len(got.cards) == 0 {
                { ..acc, ok: Bool.False }
            } else {
                added = add_group(acc.ms, got.cards, List.first(wanted) ?? 0)
                black = acc.black or List.any(got.cards, is_black3)
                if added.ok {
                    { held: got.left, ms: added.melds, sum: acc.sum + total(got.cards), count: acc.count + List.len(got.cards), black: black, ok: Bool.True }
                } else {
                    { ..acc, ok: Bool.False }
                }
            }
        }
    })
    opening_ok = List.len(melds_of(model, t)) > 0 or done.sum >= minimum(score_of(model, t))
    if !done.ok or !opening_ok {
        model
    } else {
        after_meld(model, done.held, done.ms, done.black, "${name_at(seats, seat)} melded ${plural(done.count, "card")}.")
    }
}


## A plain suggestion for the seat to move: take a pile you can meld onto,
## meld a natural triple, else shed the cheapest non-wild card.
hint_text : Model -> Str
hint_text = |model| {
    if model.phase == "over" {
        "Hint: type next to deal the next hand."
    } else if model.phase == "done" {
        "Hint: type new for another game."
    } else if List.len(model.hands) != 4 or model.turn >= 4 or viewer_seat(model) != model.turn {
        "Hint: wait for your turn."
    } else {
        hint_for_active(model)
    }
}

hint_for_active : Model -> Str
hint_for_active = |model| {
    seat = model.turn
    held = hand_of(model, seat)
    naturals = List.keep_if(held, is_natural)
    triple = List.fold(seq(14), 0, |found, r|
        if found == 0 and r > 3 and List.count_if(naturals, |c| rank(c) == r) >= 3 { r } else { found })
    cheapest = List.fold(held, no_card, |best, c|
        if is_wild(c) { best } else if best == no_card or value(c) < value(best) { c } else { best })
    if model.phase == "draw" {
        top = List.last(model.pile) ?? no_card
        mates = if top == no_card { 0 } else { List.count_if(naturals, |c| rank(c) == rank(top)) }
        if is_natural(top) and mates >= 2 {
            "Hint: pickup the pile with your ${name_at(rank_names, rank(top))}s."
        } else {
            "Hint: draw from the stock."
        }
    } else if triple != 0 {
        cards = Str.join_with(List.map(List.take_first(List.keep_if(naturals, |c| rank(c) == triple), 3), card_name), " ")
        "Hint: meld ${cards}."
    } else if cheapest != no_card {
        "Hint: discard ${card_name(cheapest)}, your cheapest non-wild card."
    } else {
        "Hint: discard a wild card only if you must."
    }
}

canonical : Command -> Str
canonical = |command| match command {
    Reset => "reset"
    NewGame => "new"
    NextHand => "next"
    Draw => "draw"
    Pickup(names) => Str.join_with(List.prepend(names, "pickup"), " ")
    Meld(groups) => "meld ${Str.join_with(List.map(groups, |g| Str.join_with(g, " ")), " / ")}"
    Discard(n) => "discard ${n}"
    View(who) => "as ${who}"
    Hint => "hint"
    Invalid => "invalid"
}

rank_word : Str -> U64
rank_word = |w| {
    found = List.fold(seq(14), 0, |acc, r| if acc == 0 and r != 2 and r != 0 and lower_ascii(name_at(rank_names, r)) == w { r } else { acc })
    if found != 0 { found } else if w == "t" { 10 } else { 0 }
}

rank_number : Str -> U64
rank_number = |token| rank_word(lower_ascii(token))

## A card such as 7h, 10s, th or jk, as its upper-case name, or "".
card_word : Str -> Str
card_word = |w| {
    bytes = Str.to_utf8(w)
    n = List.len(bytes)
    s = List.last(bytes) ?? 0
    rank_part = bytes_to_str(List.take_first(bytes, if n > 0 { n - 1 } else { 0 }), "")
    r = if rank_part == "2" { 2 } else { rank_word(rank_part) }
    suit_index = List.fold(seq(4), nobody, |acc, i| if acc == nobody and (List.get(Str.to_utf8("cdhs"), i) ?? 0) == s { i } else { acc })
    if w == "jk" or w == "joker" {
        "JK"
    } else if n < 2 or r == 0 or suit_index == nobody {
        ""
    } else {
        "${name_at(rank_names, r)}${name_at(suit_names, suit_index)}"
    }
}

spaced_slashes : Str -> Str
spaced_slashes = |text| bytes_to_str(List.fold(Str.to_utf8(text), [], |acc, b| if b == 47 { List.concat(acc, [32, 47, 32]) } else { List.append(acc, b) }), "")

parse_command : Str -> Command
parse_command = |raw| {
    if List.len(Str.to_utf8(raw)) > 200 {
        Invalid
    } else {
        words = List.keep_if(Str.split_on(spaced_slashes(lower_ascii(raw)), " "), |w| w != "")
        head = List.first(words) ?? ""
        rest = List.drop_first(words, 1)
        n = List.len(rest)
        cards = List.map(rest, card_word)
        if n == 0 and head == "draw" {
            Draw
        } else if n == 0 and head == "next" {
            NextHand
        } else if n == 0 and head == "new" {
            NewGame
        } else if n == 0 and head == "reset" {
            Reset
        } else if n == 0 and head == "hint" {
            Hint
        } else if head == "as" and n == 1 and List.contains(["p1", "p2", "p3", "p4", "turn", "spectator"], List.first(rest) ?? "") {
            View(List.first(rest) ?? "")
        } else if head == "discard" and n == 1 and (List.first(cards) ?? "") != "" {
            Discard(List.first(cards) ?? "")
        } else if head == "pickup" and n <= 12 and List.all(cards, |c| c != "") {
            Pickup(cards)
        } else if head == "meld" and n > 0 {
            parse_groups(rest)
        } else {
            Invalid
        }
    }
}

parse_groups : List(Str) -> Command
parse_groups = |tokens| {
    parsed = List.fold(tokens, { groups: [[]], ok: Bool.True }, |acc, token| {
        c = card_word(token)
        r = rank_word(token)
        current = List.last(acc.groups) ?? []
        if token == "/" {
            { ..acc, groups: List.append(acc.groups, []) }
        } else if c != "" {
            { ..acc, groups: RocList.replace_at(acc.groups, List.len(acc.groups) - 1, List.append(current, c)) }
        } else if r != 0 {
            { ..acc, groups: RocList.replace_at(acc.groups, List.len(acc.groups) - 1, List.append(current, name_at(rank_names, r))) }
        } else {
            { ..acc, ok: Bool.False }
        }
    })
    if parsed.ok and List.all(parsed.groups, |g| List.len(g) > 0) { Meld(parsed.groups) } else { Invalid }
}

# --- views and records ---------------------------------------------------------------

meld_text : Meld -> Str
meld_text = |x| {
    tag = if !is_canasta(x) { "" } else if meld_wilds(x.cards) == 0 { " natural canasta" } else { " mixed canasta" }
    "${name_at(rank_names, x.rank)}: ${Str.join_with(List.map(x.cards, card_name), " ")}${tag}"
}

team_line : Model, U64 -> Str
team_line = |model, t| {
    ms = melds_of(model, t)
    shown = if List.len(ms) == 0 { "no melds" } else { Str.join_with(List.map(ms, meld_text), " | ") }
    score = score_of(model, t)
    "Team ${name_at(team_names, t)} (${name_at(seats, t)}+${name_at(seats, t + 2)}) ${score.to_str()} · red threes ${red3_of(model, t).to_str()} · need ${minimum(score).to_str()} · ${shown}"
}

pile_top : Model -> Str
pile_top = |model| match List.last(model.pile) { Ok(c) => card_name(c) Err(_) => "" }

view : Model -> Str
view = |model| {
    state =
        if model.phase == "draw" {
            "${name_at(seats, model.turn)} to draw"
        } else if model.phase == "play" {
            "${name_at(seats, model.turn)} to meld or discard"
        } else if model.phase == "over" {
            "hand over"
        } else {
            "team ${name_at(team_names, model.winner)} won"
        }
    top = if List.len(model.pile) == 0 { "empty" } else { pile_top(model) }
    frozen = if List.any(model.pile, is_wild) { " (frozen)" } else { "" }
    v = viewer_seat(model)
    projection = projected_hands(model)
    selected = List.get(projection, v) ?? Redacted(0)
    held = Str.join_with(List.map(HiddenView.visible_cards(selected), card_name), " ")
    shown_hand = if !HiddenView.is_visible(selected) { "Hand: hidden for spectators" } else if held == "" { "Hand ${name_at(seats, v)}: empty" } else { "Hand ${name_at(seats, v)}: ${held}" }
    counts = Str.join_with(List.map(seq(4), |s| "${name_at(seats, s)} ${HiddenView.hand_len(List.get(projection, s) ?? Redacted(0)).to_str()}"), " ")
    Str.join_with([
        "CANASTA  seed=${model.seed.to_str()}  hand ${model.hand.to_str()}  dealer ${name_at(seats, model.dealer)}  ${state}",
        team_line(model, 0),
        team_line(model, 1),
        "Stock ${(108 - model.next).to_str()} · Pile ${List.len(model.pile).to_str()} · top ${top}${frozen} · Cards ${counts}",
        shown_hand,
        model.message,
        help_line,
    ], "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

phase_number : Str -> U64
phase_number = |phase| if phase == "draw" { 0 } else if phase == "play" { 1 } else if phase == "over" { 2 } else { 3 }

plus_one : U64 -> U64
plus_one = |s| if s == nobody { 0 } else { s + 1 }

## A deterministic digest of the whole table, hands included.
hash : Model -> U64
hash = |model| {
    head = [model.hand, model.dealer, model.next, model.turn, phase_number(model.phase), plus_one(model.went), plus_one(model.winner)]
    hands = List.fold(model.hands, [], |acc, h| List.append(List.concat(acc, h), 200))
    melds = List.fold(model.melds, [], |acc, ms| List.append(List.fold(ms, acc, |a, x| List.concat(List.append(a, x.rank + 400), x.cards)), 500))
    tail = List.concat(model.red3, List.map(model.scores, |s| s.to_u64_wrap()))
    words = List.concat(List.concat(List.concat(List.concat(head, hands), List.append(model.pile, 300)), melds), tail)
    List.fold(words, Rng.step(U64.bitwise_xor(model.game, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w)))
}

json_numbers : List(U64) -> RocJson
json_numbers = |items| RocJson.Array(List.map(items, |item| RocJson.Number(item.to_str())))

summary : Model -> Str
summary = |model| "Team A ${score_of(model, 0).to_str()}, team B ${score_of(model, 1).to_str()} after ${plural(model.hand, "hand")}"

## Public records: melds, counts, the pile's top and the scores. No card in
## any hand appears here.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"scores\":[", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| {
    outcome = if model.phase == "done" { "finished" } else { "in_progress" }
    winner = if model.winner == nobody { RocJson.Null } else { RocJson.String(name_at(team_names, model.winner)) }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("canasta") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "game", value: RocJson.String(model.game.to_str()) },
        { key: "hand", value: RocJson.Number(model.hand.to_str()) },
        { key: "dealer", value: RocJson.String(name_at(seats, model.dealer)) },
        { key: "turn", value: RocJson.String(name_at(seats, model.turn)) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "viewer", value: RocJson.String(model.viewer) },
        { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(s.to_str()))) },
        { key: "red_threes", value: json_numbers(model.red3) },
        { key: "melds", value: RocJson.Array(List.map(model.melds, |ms| RocJson.from_strings(List.map(ms, meld_text)))) },
        { key: "hand_sizes", value: json_numbers(List.map(model.hands, List.len)) },
        { key: "stock", value: RocJson.Number((108 - model.next).to_str()) },
        { key: "pile_size", value: RocJson.Number(List.len(model.pile).to_str()) },
        { key: "pile_top", value: RocJson.String(pile_top(model)) },
        { key: "frozen", value: RocJson.Bool(List.any(model.pile, is_wild)) },
        { key: "last_hand", value: RocJson.String(model.last) },
        { key: "winner", value: winner },
        { key: "message", value: RocJson.String(model.message) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("canasta") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.from_strings(seats) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String(summary(model)) },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| HistorySave.write(model.seed, model.history, hash(model))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)

# --- small helpers -------------------------------------------------------------------

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, steps| List.fold(steps, init(seed), |m, step| update(m, 0, step))

line_at : Model, U64 -> Str
line_at = |model, i| List.get(Str.split_on(view(model), "\n"), i) ?? ""

## The first thirty moves of seed 0 as the reference player made them.
opening : List(Str)
opening = List.take_first(hand_one, 30)

## List.set reports an index out of range; every index here is in range.

expect {
    m = init(0)
    hash(m) == 3418560664827801772 and pile_top(m) == "3S" and m.red3 == [1, 0] and List.map(m.hands, List.len) == [11, 11, 11, 11] and m.next == 46
}

expect line_at(init(0), 4) == "Hand p1: 4C 4C 4D 8C 9H QC QD KC KS AD JK"

expect line_at(init(0), 0) == "CANASTA  seed=0  hand 1  dealer p4  p1 to draw"

expect line_at(init(7), 4) == "Hand p1: 5D 5S 7C 8S 9S 10D QH QH KC 2C 2H"

expect hash(init(7)) == 15170833169377583501

expect {
    m = run(0, opening)
    hash(m) == 7592385740606897714 and List.len(m.history) == 30 and List.map(melds_of(m, 1), meld_text) == ["9: 9C 9H 9S 9S", "J: JC JD JH JS JH 2S JK mixed canasta", "7: 7C 7D 7S"]
}

expect {
    m = run(0, hand_one)
    m.phase == "over" and m.scores == [-550, 2705] and hash(m) == 4514148913595146212 and m.message == "p2 discarded 3C and went out. Hand 1: team A -550, team B 2705. Type next to deal."
}

expect {
    m = run(0, List.append(hand_one, "next"))
    m.hand == 2 and hash(m) == 15419443671715240867 and m.message == "Hand 2 dealt by p1; p2 to draw."
}

expect {
    m = run(0, ["new"])
    m.game == 8748534153485358512 and hash(m) == 7225216651130663924 and m.history == ["new"]
}

expect {
    m = run(0, ["draw", "discard 4C", "draw", "discard 4S", "draw", "discard 3S", "draw", "MELD 9c 9h 9s/jc jd jh"])
    latest = List.last(m.history) ?? ""
    latest == "meld 9C 9H 9S / JC JD JH"
}

expect {
    m = init(0)
    bad = ["", "pickup", "pickup 4C 4C", "discard 4C", "meld 4C 4C 4D", "next", "as turn", "draw now", "as p5", "discard", "pickup ZZ", "fly", "meld /", "meld 4C /", "meld 2C", Str.repeat("x", 201)]
    List.all(bad, |step| {
        after = update(m, 0, step)
        after.hands == m.hands and after.turn == m.turn and after.phase == m.phase and
            Str.contains(after.message, "not legal") and restore(snapshot(after)) == after
    })
}

expect {
    m = run(0, ["as p2"])
    Str.contains(update(m, 0, "draw").message, "not legal") and update(m, 0, "draw").hands == m.hands and line_at(m, 4) == "Hand p2: 4S 5H 5S 7C 7D 9S 10D JS QH 2S JK" and line_at(run(0, ["as spectator"]), 4) == "Hand: hidden for spectators"
}

expect {
    m = run(0, opening)
    restore(snapshot(m)) == m and restore("{}") == init(0)
}

hand_one : List(Str)
hand_one = [
    "draw", "discard 4C", "draw", "discard 4S", "draw", "discard 3S", "draw", "meld 9C 9H 9S / JC JD JH",
    "discard 3C", "draw", "discard 4D", "draw", "meld 9S / JS", "discard 5S", "draw", "discard 5C",
    "draw", "meld JH", "discard 7C", "draw", "discard 4C", "draw", "meld 7C 7D 7S", "meld J 2S",
    "meld J JK", "discard 5H", "draw", "discard 4D", "draw", "discard 4H", "draw", "discard 4S",
    "draw", "discard 5C", "draw", "discard 6H", "draw", "discard 5D", "draw", "discard 10C",
    "pickup 10D 10H", "meld 4C 4C 4D 4D 4H 4S 4S / 5C 5C 5D 5H 5S / 7C", "discard 3C", "draw", "discard 6C", "draw", "meld 10S", "meld 5 JK",
    "discard 6S", "draw", "discard QC", "pickup QH QS", "meld 6C 6H 6S", "discard 3C", "draw", "discard 6C",
    "pickup", "meld QD", "discard 3C", "draw", "discard QD", "pickup", "discard 3C", "draw",
    "discard 6D", "pickup", "discard 3C", "draw", "discard QH", "pickup", "discard 3C", "draw",
    "discard 5D", "pickup", "discard 3C", "draw", "discard JC", "pickup", "discard 3C", "draw",
    "discard 6H", "pickup", "discard 3C", "draw", "discard 5H", "pickup", "discard 3C", "draw",
    "discard 6D", "pickup", "discard 3C", "draw", "discard 7S", "pickup", "discard 3C", "draw",
    "discard 7H", "pickup", "discard 3C", "draw", "discard JS", "pickup", "discard 3C", "draw",
    "discard 5S", "pickup", "discard 3C", "draw", "discard 8C", "draw", "discard 3S", "draw",
    "discard 8D", "draw", "discard KD", "draw", "discard KC", "draw", "discard 3S", "draw",
    "discard 9D", "pickup", "meld 8C 8D 8H", "discard 3C", "draw", "discard 7D", "pickup", "meld 8D 8S",
    "discard 3C",
]

# Lane RL: hint suggests a move, buttons are shown, replay keeps the hint.
expect {
    m = update(init(0), 0, "hint")
    Str.starts_with(m.message, "Hint:") and Str.contains(view(m), "[Draw] [Hint] [Next] [New] [Reset]") and
        restore(snapshot(m)) == m
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"scores\":[100,20]}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"scores\":[150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"scores\":[100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"scores\":[75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}

## A hint may inspect a hand only for the active viewer. Public history and
## full-table replay digest retain their existing format; this is not auth.
expect {
    active = run(0, ["draw"])
    spectator = update(active, 0, "as spectator")
    other = update(active, 0, "as p2")
    denied = update(spectator, 0, "hint")
    denied_other = update(other, 0, "hint")
    changed = { ..spectator, hands: RocList.replace_at(spectator.hands, active.turn, List.map(hand_of(spectator, active.turn), |card| (card + 1) % 108)) }
    hinted = update(active, 0, "hint")
    denied.message == "Hint: wait for your turn." and
        denied_other.message == denied.message and
        denied.hands == spectator.hands and denied_other.hands == other.hands and
        update(changed, 0, "hint").message == denied.message and
        line_at(changed, 4) == "Hand: hidden for spectators" and
        line_at(spectator, 4) == line_at(changed, 4) and
        restore(snapshot(denied)) == denied and
        Str.starts_with(hinted.message, "Hint:") and hinted.message != denied.message and
        restore(snapshot(hinted)) == hinted
}

expect {
    good = init(0)
    short = { ..good, hands: List.take_first(good.hands, 3) }
    long = { ..good, hands: List.append(good.hands, [0]) }
    invalid_turn = { ..long, turn: 4 }
    List.all([short, long, invalid_turn], |m|
        line_at(m, 4) == "Hand: hidden for spectators" and
        update(m, 0, "hint").message == "Hint: wait for your turn.")
}
