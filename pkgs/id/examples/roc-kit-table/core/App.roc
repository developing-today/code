import lib.RocJson
import lib.RocList
import lib.RocText
import cards.Cards
import hash.Blake3
import kit.Panel
import rng.Rng

## High Trick: the starter for a seated card game with hidden hands.
##
## Four seats, `n`, `e`, `s` and `w`, are each dealt five cards from one
## seeded shuffle. The seat to play leads or follows suit when it can, the
## highest card of the suit led takes the trick (aces high), and its seat
## leads next. After five tricks the seat with the most tricks wins, the
## earlier seat winning a tie.
##
## - Every view is a projection for one viewer, chosen with `as`. A seat
##   sees only its own hand, a spectator sees none, and records carry no
##   hidden card.
## - The deal publishes the BLAKE3 digest of the shuffled deck. When the hand ends
##   the journal reveals the deck and checks it against that commitment.
## - The save is the seed, the viewer and the cards played, restored by
##   replaying them, so the same commands give the same game everywhere.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    deck : List(U64),
    commit : Str,
    hands : List(List(U64)),
    turn : U64,
    trick : List(Play),
    won : List(U64),
    plays : List(U64),
    phase : Str,
    viewer : Str,
    journal : List(Str),
    last_msg : Str,
}

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

title : Str
title = "High Trick"

app_id : Str
app_id = "high-trick"

seat_names : List(Str)
seat_names = ["n", "e", "s", "w"]

hand_size : U64
hand_size = 5

max_journal : U64
max_journal = 200

help_text : Str
help_text = "Commands: play <card> (like play AS), cpu plays for the seat to move, as <n|e|s|w|spectator> changes the viewer, new [seed], reset, help."

init : U64 -> Model
init = |seed| deal(seed, "n")

wants : Model -> Str
wants = |_model| "{}"

## ---- seats and cards ------------------------------------------------------

seat_name : U64 -> Str
seat_name = |seat| List.get(seat_names, seat) ?? "spectator"

## The seat a viewer name stands for, or 4 for a spectator.
seat_index : Str -> U64
seat_index = |name| List.fold(RocList.indices(4), 4, |found, seat| if found == 4 and seat_name(seat) == name { seat } else { found })

## Aces rank above kings when tricks are compared.
strength : U64 -> U64
strength = |card| if Cards.rank(card) == 1 { 14 } else { Cards.rank(card) }

cards_text : List(U64) -> Str
cards_text = |cards| Str.join_with(List.map(cards, Cards.text), " ")

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat| List.get(model.hands, seat) ?? []

commitment_of : List(U64) -> Str
commitment_of = |deck| Blake3.hash_bytes(Str.to_utf8("high trick deck ${cards_text(deck)}"))

## ---- the deal and the play -------------------------------------------------

## A fresh hand from `seed`: the deck order, its commitment and five cards
## to each seat. `n` leads.
deal : U64, Str -> Model
deal = |seed, viewer| {
    deck = Cards.draw_shuffle(Rng.step(seed % 1000000007 * 2654435761 + 17)).deck
    hands = List.map(RocList.indices(4), |seat| Cards.sort_hand(List.sublist(deck, { start: seat * hand_size, len: hand_size })))
    commit = commitment_of(deck)
    {
        seed,
        deck,
        commit,
        hands,
        turn: 0,
        trick: [],
        won: [0, 0, 0, 0],
        plays: [],
        phase: "play",
        viewer,
        journal: Panel.journal_append([], "deal ${seed.to_str()}: deck commitment ${commit}", max_journal),
        last_msg: "New deal. n leads. Enter help for commands.",
    }
}

## The cards `seat` may play now: any card when it leads, otherwise the
## cards of the suit led, or any card when it has none of that suit.
legal_cards : Model, U64 -> List(U64)
legal_cards = |model, seat| {
    hand = hand_of(model, seat)
    match List.first(model.trick) {
        Ok(lead) => {
            same = List.keep_if(hand, |card| Cards.suit(card) == Cards.suit(lead.card))
            if List.is_empty(same) { hand } else { same }
        }
        Err(_) => hand
    }
}

## The seat to move plays `card`, if it may.
play_card : Model, U64 -> Model
play_card = |model, card| {
    seat = model.turn
    if model.phase != "play" {
        { ..model, last_msg: "The hand is over. Enter new to deal again." }
    } else if !List.contains(legal_cards(model, seat), card) {
        { ..model, last_msg: "${seat_name(seat)} cannot play ${Cards.text(card)} now." }
    } else {
        played = {
            ..model,
            hands: RocList.replace_at(model.hands, seat, List.drop_if(hand_of(model, seat), |held| held == card)),
            trick: List.append(model.trick, { seat, card }),
            plays: List.append(model.plays, card),
            turn: (seat + 1) % 4,
            journal: Panel.journal_append(model.journal, "${seat_name(seat)} plays ${Cards.text(card)}", max_journal),
            last_msg: "${seat_name(seat)} played ${Cards.text(card)}.",
        }
        if List.len(played.trick) == 4 { finish_trick(played) } else { played }
    }
}

## The highest card of the suit led takes the trick, and its seat leads.
finish_trick : Model -> Model
finish_trick = |model| {
    lead_suit = match List.first(model.trick) {
        Ok(lead) => Cards.suit(lead.card)
        Err(_) => 0
    }
    best = List.fold(model.trick, { seat: 4, card: 0 }, |acc, entry|
        if Cards.suit(entry.card) != lead_suit {
            acc
        } else if acc.seat == 4 or strength(entry.card) > strength(acc.card) {
            entry
        } else {
            acc
        })
    taker = best.seat
    taken = {
        ..model,
        trick: [],
        won: RocList.replace_at(model.won, taker, (List.get(model.won, taker) ?? 0) + 1),
        turn: taker,
        journal: Panel.journal_append(model.journal, "trick to ${seat_name(taker)}", max_journal),
        last_msg: "${seat_name(taker)} takes the trick.",
    }
    if List.all(taken.hands, List.is_empty) { end_hand(taken) } else { taken }
}

## The seat with the most tricks, the earlier seat winning a tie.
top_seat : Model -> U64
top_seat = |model| List.fold(RocList.indices(4), 0, |best, seat| if (List.get(model.won, seat) ?? 0) > (List.get(model.won, best) ?? 0) { seat } else { best })

## Reveal the deck, check it against the commitment and name the winner.
end_hand : Model -> Model
end_hand = |model| {
    winner = top_seat(model)
    check = if commitment_of(model.deck) == model.commit { "deck matches the commitment" } else { "deck does NOT match the commitment" }
    revealed = Panel.journal_append(Panel.journal_append(model.journal, "deck: ${cards_text(model.deck)}", max_journal), check, max_journal)
    {
        ..model,
        phase: "done",
        journal: Panel.journal_append(revealed, "${seat_name(winner)} wins with ${(List.get(model.won, winner) ?? 0).to_str()} tricks", max_journal),
        last_msg: "${seat_name(winner)} wins the hand. Enter new to deal again.",
    }
}

## ---- commands ---------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    parts = RocText.split_first_word(RocText.lowercase(Str.trim(raw)))
    arg = Str.trim(parts.rest)
    when_word = parts.first
    if when_word == "help" {
        { ..model, last_msg: help_text }
    } else if when_word == "as" {
        if seat_index(arg) < 4 or arg == "spectator" { { ..model, viewer: arg, last_msg: "Viewing as ${arg}." } } else { { ..model, last_msg: "Choose n, e, s, w or spectator." } }
    } else if when_word == "play" {
        play_named(model, arg)
    } else if when_word == "cpu" {
        match List.first(legal_cards(model, model.turn)) {
            Ok(card) => play_card(model, card)
            Err(_) => { ..model, last_msg: "Nothing to play. Enter new to deal again." }
        }
    } else if when_word == "new" {
        deal(if arg == "" { model.seed + 1 } else { RocText.digits_u64_or(arg, 9, model.seed + 1) }, model.viewer)
    } else if when_word == "reset" {
        deal(model.seed, model.viewer)
    } else {
        { ..model, last_msg: "Unknown command. ${help_text}" }
    }
}

## `play <card>` acts for the viewer's own seat, and only on its turn.
play_named : Model, Str -> Model
play_named = |model, written| {
    seat = seat_index(model.viewer)
    named = List.keep_if(hand_of(model, seat), |card| RocText.lowercase(Cards.text(card)) == written)
    if seat >= 4 {
        { ..model, last_msg: "A spectator cannot play. Enter as n, e, s or w." }
    } else if model.turn != seat {
        { ..model, last_msg: "It is ${seat_name(model.turn)}'s turn. Enter as ${seat_name(model.turn)} to play for that seat." }
    } else {
        match List.first(named) {
            Ok(card) => play_card(model, card)
            Err(_) => { ..model, last_msg: "${model.viewer} does not hold ${written}." }
        }
    }
}

## ---- views ------------------------------------------------------------------

## The table as `viewer` sees it: its own hand, then what every seat sees.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    seat = seat_index(viewer)
    per_seat = |values| Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${(List.get(values, s) ?? 0).to_str()}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |entry| "${seat_name(entry.seat)} ${Cards.text(entry.card)}"), ", ") }
    public = [
        "cards held: ${per_seat(List.map(model.hands, List.len))}",
        "tricks won: ${per_seat(model.won)}",
        "trick: ${trick}",
        "[Cpu] [Help]",
    ]
    if seat >= 4 {
        public
    } else {
        own = ["your hand: ${cards_text(hand_of(model, seat))}"]
        prompt = if model.phase == "play" and model.turn == seat { ["your turn, legal: ${cards_text(legal_cards(model, seat))}"] } else { [] }
        List.concat(List.concat(own, prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| "${title} viewer=${model.viewer} turn=${seat_name(model.turn)} phase=${model.phase} seed=${model.seed.to_str()}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| Panel.seated_table({ title, app_id, viewer: model.viewer, message: model.last_msg, table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

## ---- records, snapshot and restore ------------------------------------------

## Only public facts: counts, tricks, the open trick, the commitment and the
## journal, whose deck reveal comes after the hand ends.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String(app_id) },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "held", value: RocJson.Array(List.map(model.hands, |hand| RocJson.Number(List.len(hand).to_str()))) },
    { key: "tricks", value: RocJson.Array(List.map(model.won, |count| RocJson.Number(count.to_str()))) },
    { key: "trick", value: RocJson.from_strings(List.map(model.trick, |entry| "${seat_name(entry.seat)} ${Cards.text(entry.card)}")) },
    { key: "winner", value: RocJson.String(if model.phase == "done" { seat_name(top_seat(model)) } else { "" }) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
]), "{}")

## `HT1 <seed> <viewer> <card> <card> ...`: replaying the cards rebuilds the
## whole game, journal included.
snapshot : Model -> Str
snapshot = |model| Str.join_with(List.concat(["HT1", model.seed.to_str(), model.viewer], List.map(model.plays, Cards.text)), " ")

## Replay a save, or deal seed 0 when it is not one this app wrote.
restore : Str -> Model
restore = |text| {
    words = List.drop_if(Str.split_on(Str.trim(text), " "), |word| word == "")
    seed = RocText.digits_u64_or(List.get(words, 1) ?? "", 9, 0)
    viewer = List.get(words, 2) ?? "n"
    if List.first(words) != Ok("HT1") or List.len(words) < 3 or (seat_index(viewer) >= 4 and viewer != "spectator") {
        init(0)
    } else {
        List.fold(List.drop_first(words, 3), deal(seed, viewer), |model, written|
            match List.first(List.keep_if(hand_of(model, model.turn), |card| Cards.text(card) == written)) {
                Ok(card) => play_card(model, card)
                Err(_) => model
            })
    }
}

## ---- tests ----------------------------------------------------------------

cpu_moves : Model, U64 -> Model
cpu_moves = |model, count| List.fold(RocList.indices(count), model, |m, _step| update(m, 0, "cpu"))

# The deal gives each seat five distinct cards and publishes a commitment.
expect {
    g = init(7)
    held = List.join(g.hands)
    List.len(held) == 20 and List.len(Set.to_list(Set.from_list(held))) == 20 and g.commit != ""
}

# A seat sees its own hand and no other seat's.
expect {
    g = init(7)
    own = cards_text(hand_of(g, 0))
    other = Cards.text(List.first(hand_of(g, 1)) ?? 0)
    out = stdio_view(g)
    Str.contains(out, "your hand: ${own}") and !Str.contains(out, other)
}

# A spectator sees no hand, and records carry no hidden card.
expect {
    g = update(init(7), 0, "as spectator")
    hidden = Cards.text(List.first(hand_of(g, 2)) ?? 0)
    !Str.contains(stdio_view(g), "your hand") and !Str.contains(records(g), "\"${hidden}\"")
}

# Only the seat to move plays, and only a card it holds.
expect {
    g = init(7)
    other_card = Cards.text(List.first(hand_of(g, 1)) ?? 0)
    as_e = update(g, 0, "as e")
    refused = update(as_e, 0, "play ${other_card}")
    refused.hands == g.hands and Str.contains(refused.last_msg, "n's turn")
}

# Twenty plays finish the hand: five tricks, a winner and a checked deck.
expect {
    done = cpu_moves(init(7), 20)
    total = List.fold(done.won, 0, |sum, count| sum + count)
    done.phase == "done" and total == 5 and List.contains(done.journal, "deck matches the commitment")
}

# A save restores the same game, mid-hand or finished.
expect {
    mid = cpu_moves(init(11), 7)
    done = cpu_moves(init(11), 20)
    restore(snapshot(mid)) == mid and restore(snapshot(done)) == done and restore("nope") == init(0)
}
