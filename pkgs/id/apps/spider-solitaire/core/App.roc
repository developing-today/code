import lib.RocNum
import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel
import hidden.HiddenView
import primitives.Cohort

## spider-solitaire: Spider solitaire with two decks.
##
## Pure and deterministic: each game's 104 cards are shuffled from its seed,
## never from a clock, so the same seed and commands give the same game on
## every platform.
##
## - One-suit games use eight sets of spades, two-suit games four sets each
##   of hearts and spades, and four-suit games two full decks.
## - 54 cards go to ten piles, six in the first four and five in the rest,
##   with only the top card of each face up. The other 50 wait in the stock.
## - Any card can go on a card one rank higher, whatever its suit, and any
##   card or run can go on an empty pile. Only a run of one suit in order
##   moves as a group.
## - A full run of one suit from king down to ace is taken off the table.
##   When a move leaves a face-down card on top, it turns face up.
## - `deal` puts one card from the stock face up on every pile, once no
##   pile is empty.
## - The game is won when all eight runs are off the table, and lost by
##   conceding; a board with no useful move and no deal is declared
##   stuck. The score starts at 500, loses 1 for every move or deal and
##   gains 100 for every finished run. Hints (5 per game, 10 points) and
##   undos (3 per game, 5 points, never refunding) are capped and costly;
##   what the score cannot pay becomes debt settled from the next game.
##   `next` after a win escalates the suits, after a loss eases them,
##   and the session record survives every reset.
## - Face-down cards and the stock are hidden: the view and the records show
##   only how many there are, and never the seed that would reveal them.

Model : {
    seed : U64,
    suits : U64,
    piles : List(List(U64)),
    down : List(U64),
    stock : List(U64),
    done : List(U64),
    moves : U64,
    score : U64,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    prev : Str,
    hints : U64,
    debt : U64,
    undos : U64,
    over : U64,
    wins : U64,
    losses : U64,
    difficulty : Str,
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

no_card : U64
no_card = 52

pile_count : U64
pile_count = 10

start_score : U64
start_score = 500

max_journal : U64
max_journal = 200

max_hints : U64
max_hints = 5

hint_cost : U64
hint_cost = 10

max_undos : U64
max_undos = 3

undo_cost : U64
undo_cost = 5

init : U64 -> Model
init = |seed| new_game(norm_seed(seed), 1)

## Seeds live in 1 to 1000000006, so every accepted seed survives a save.
norm_seed : U64 -> U64
norm_seed = |seed| {
    r = seed % 1000000007
    if r == 0 { 1 } else { r }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -------------------------------------------------------------------

## The suits in play: spades; hearts and spades; or all four.
suit_set : U64 -> List(U64)
suit_set = |suits| if suits == 1 { [3] } else if suits == 2 { [2, 3] } else { [0, 1, 2, 3] }

## The 104 cards of a game with this many suits, in order.
full_deck : U64 -> List(U64)
full_deck = |suits| {
    kinds = suit_set(suits)
    one = List.fold(kinds, [], |acc, s| List.concat(acc, List.map(RocList.indices(13), |r| s * 13 + r)))
    List.fold(RocList.indices(8 / List.len(kinds)), [], |acc, _| List.concat(acc, one))
}

shuffled : U64, U64 -> List(U64)
shuffled = |seed, suits| {
    cards = full_deck(suits)
    start = { left: cards, out: [], rng: Rng.step(seed * 2654435761 + suits * 40503 + 17) }
    mixed = List.fold(cards, start, |acc, _| {
        roll = Rng.step(acc.rng)
        n = List.len(acc.left)
        pick = (roll / 1024) % n
        card = at(acc.left, pick)
        rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
        { left: rest, out: List.append(acc.out, card), rng: roll }
    })
    mixed.out
}

## Six cards to each of the first four piles and five to the rest, top card
## face up; the other 50 make the stock.
new_game : U64, U64 -> Model
new_game = |seed, suits| {
    cards = shuffled(seed, suits)
    piles = List.map(RocList.indices(pile_count), |i| {
        start = if i < 4 { i * 6 } else { 24 + (i - 4) * 5 }
        size = if i < 4 { 6 } else { 5 }
        List.sublist(cards, { start: start, len: size })
    })
    fresh = { difficulty: "normal",
        seed: seed,
        suits: suits,
        piles: piles,
        down: List.map(piles, |p| List.len(p) - 1),
        stock: List.drop_first(cards, 54),
        done: [],
        moves: 0,
        score: start_score,
        journal: [],
        steps: 0,
        last_msg: "",
        prev: "",
        hints: 0,
        debt: 0,
        undos: 0,
        over: 0,
        wins: 0,
        losses: 0,
    }
    logged = log(fresh, "new game, ${suits_word(suits)}")
    { ..logged, last_msg: "NEW game, ${suits_word(suits)}" }
}

suits_word : U64 -> Str
suits_word = |suits| if suits == 1 { "1 suit" } else { "${U64.to_str(suits)} suits" }

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
        if next.score > m.score and m.difficulty != "normal" {
            delta = next.score - m.score
            { ..next, score: m.score + Cohort.difficulty_score_bonus(delta, m.difficulty) }
        } else {
            next
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    cmd = Line.parse_line(canonical(raw))
    command = alias(cmd.command)
    limit = if command == "move" { 3 } else if command == "new" { 2 } else { 0 }
    known = List.contains(["move", "deal", "hint", "undo", "concede", "next", "new", "restart", "help", "quit"], command)
    result = if command == "" {
        model
    } else if !known {
        { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(command)}" }
    } else if List.len(cmd.args) > limit {
        takes = if limit == 0 { "no arguments" } else { "at most ${U64.to_str(limit)} arguments" }
        { ..model, last_msg: "ERROR: extra_words ${command} takes ${takes}" }
    } else {
        match command {
            "move" => handle_move(model, cmd.args)
            "deal" => handle_deal(model)
            "hint" => handle_hint(model)
            "undo" => handle_undo(model)
            "concede" => handle_concede(model)
            "next" => handle_next(model)
            "new" => handle_new(model, cmd.args)
            "restart" => restarted(model)
            "help" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE spider-solitaire" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(command)}" }
        }
    }
    # A refused command consumes nothing, not even a step.
    if command == "" or Str.starts_with(result.last_msg, "ERROR") { result } else { { ..result, steps: result.steps + 1 } }
}

## Input is canonicalised before parsing: case is folded, tabs become
## spaces, and runs of whitespace collapse to one space.
canonical : Str -> Str
canonical = |raw| {
    lowered = List.fold(RocList.indices(26), Str.replace_each(raw, "\t", " "), |acc, i| Str.replace_each(acc, at_str(["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z"], i), at_str(["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z"], i)))
    Str.join_with(List.keep_if(Str.split_on(lowered, " "), |w| w != ""), " ")
}

alias : Str -> Str
alias = |command|
    if command == "m" { "move" }
    else if command == "d" { "deal" }
    else if command == "u" { "undo" }
    else if command == "resign" or command == "giveup" { "concede" }
    else if command == "?" { "help" }
    else { command }

help_text : Str
help_text = "COMMANDS: move <from> <to> [count] (m) | deal (d) | hint (-10, 5 per game) | undo (-5, 3 per game, u) | concede | next after a win (suits escalate) or a loss (suits ease) | new [seed] [suits 1|2|4] | restart same seed and suits | help | quit. Piles are 1 to 10. Example: move 3 7, move 2 5 4. The Buttons row lists the commands that work right now, word for word."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { norm_seed(model.seed + 1) } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    suits = if List.len(args) >= 2 { RocText.digits_u64_or(arg(args, 1), 12, 0) } else { model.suits }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if suits != 1 and suits != 2 and suits != 4 {
        { ..model, last_msg: "ERROR: invalid_suits 1, 2 or 4" }
    } else {
        # Re-dealing the identical setup is a restart in disguise: the
        # hint and undo budgets stay spent.
        start_game(norm_seed(seed), suits, abandoning(model), norm_seed(seed) == model.seed and suits == model.suits)
    }
}

## Leaving a started game by `new` or `restart` counts as a loss on the
## session record, which no reset wipes.
abandoning : Model -> Model
abandoning = |model| if model.over == 0 and model.moves > 0 { { ..model, losses: model.losses + 1 } } else { model }

## A fresh deal that carries the session: wins and losses always, any
## unpaid debt is taken out of the starting score, and the hint/undo
## budgets only refill for a genuinely different deal.
start_game : U64, U64, Model, Bool -> Model
start_game = |seed, suits, from, keep_counters| {
    fresh = new_game(seed, suits)
    paid = RocNum.min_u64(from.debt, fresh.score)
    {
        ..fresh,
        score: fresh.score - paid,
        debt: from.debt - paid,
        wins: from.wins,
        losses: from.losses,
        hints: if keep_counters { from.hints } else { 0 },
        undos: if keep_counters { from.undos } else { 0 },
        last_msg: if paid > 0 { "${fresh.last_msg}; debt ${U64.to_str(paid)} paid from score" } else { fresh.last_msg },
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = start_game(model.seed, model.suits, abandoning(model), Bool.True)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

escalated : U64 -> U64
escalated = |suits| if suits == 1 { 2 } else { 4 }

eased : U64 -> U64
eased = |suits| if suits == 4 { 2 } else { 1 }

## `next` is the way onward from a finished game: a win escalates the
## suits, a loss eases them, and the seed always advances.
handle_next : Model -> Model
handle_next = |model|
    if model.over == 1 or won(model) {
        start_game(norm_seed(model.seed + 1), escalated(model.suits), model, Bool.False)
    } else if model.over == 2 {
        start_game(norm_seed(model.seed + 1), eased(model.suits), model, Bool.False)
    } else {
        { ..model, last_msg: "ERROR: next_after_win_or_loss" }
    }

## Charge points: what the score cannot pay becomes debt, so a cost is
## never free at score 0. Debt is settled from the next game's score.
charge : Model, U64 -> Model
charge = |model, amount| {
    paid = RocNum.min_u64(model.score, amount)
    { ..model, score: model.score - paid, debt: model.debt + (amount - paid) }
}

## `move 3 7` moves the run from pile 3 that fits on pile 7; `move 2 5 4`
## moves exactly four cards.
handle_move : Model, List(Str) -> Model
handle_move = |model, args| {
    from = RocText.digits_u64_or(arg(args, 0), 12, 0)
    to = RocText.digits_u64_or(arg(args, 1), 12, 0)
    count_text = arg(args, 2)
    count = if count_text == "" { 0 } else { RocText.digits_u64_or(count_text, 12, 999) }
    if arg(args, 0) == "" or arg(args, 1) == "" {
        { ..model, last_msg: "ERROR: usage move <from> <to> [count]" }
    } else if from == 0 or from > pile_count {
        { ..model, last_msg: "ERROR: unknown_pile ${Line.format_line(arg(args, 0))}" }
    } else if to == 0 or to > pile_count {
        { ..model, last_msg: "ERROR: unknown_pile ${Line.format_line(arg(args, 1))}" }
    } else if (count == 0 and count_text != "") or count > 13 {
        { ..model, last_msg: "ERROR: invalid_count" }
    } else {
        refusal = move_refusal(model, from - 1, to - 1, count)
        if refusal != "" {
            { ..model, last_msg: "ERROR: ${refusal}" }
        } else {
            place(model, from - 1, to - 1, move_count(model, from - 1, to - 1, count))
        }
    }
}

## Why a move is refused, or "" when it is legal.
move_refusal : Model, U64, U64, U64 -> Str
move_refusal = |model, from, to, count| {
    src = list_at(model.piles, from)
    dest = list_at(model.piles, to)
    run_n = movable(model, from)
    n = move_count(model, from, to, count)
    base = if n == 0 or n > List.len(src) { no_card } else { at(src, List.len(src) - n) }
    target = List.last(dest) ?? no_card
    if won(model) or model.over == 1 {
        "game_won"
    } else if model.over == 2 {
        "game_lost"
    } else if from == to {
        "same_pile ${U64.to_str(from + 1)}"
    } else if List.is_empty(src) {
        "empty pile ${U64.to_str(from + 1)}"
    } else if count > run_n {
        "not_a_run ${U64.to_str(count)} cards from pile ${U64.to_str(from + 1)}"
    } else if List.is_empty(dest) {
        ""
    } else if n == 0 {
        "does_not_fit ${card_name(List.last(src) ?? no_card)} on ${card_name(target)}"
    } else if rank(base) + 1 != rank(target) {
        "does_not_fit ${card_name(base)} on ${card_name(target)}"
    } else {
        ""
    }
}

## How many cards a move carries: the count given, or onto an empty pile the
## whole run, or the part of the run that fits the card it lands on; 0 when
## none fits.
move_count : Model, U64, U64, U64 -> U64
move_count = |model, from, to, count| {
    if count > 0 {
        count
    } else {
        src = list_at(model.piles, from)
        top = List.last(src) ?? no_card
        run_n = movable(model, from)
        match List.last(list_at(model.piles, to)) {
            Ok(target) => if rank(target) > rank(top) and rank(target) - rank(top) <= run_n { rank(target) - rank(top) } else { 0 }
            Err(_) => run_n
        }
    }
}

## The cards at the top of a pile, all face up, that form one run of one
## suit in order and so can move together.
movable : Model, U64 -> U64
movable = |model, i| {
    pile = list_at(model.piles, i)
    len = List.len(pile)
    up = len - RocNum.min_u64(at(model.down, i), len)
    if up == 0 {
        0
    } else {
        counted = List.fold(RocList.indices(up - 1), { len: 1, open: Bool.True }, |acc, k| {
            if acc.open and follows(at(pile, len - 1 - k), at(pile, len - 2 - k)) {
                { len: acc.len + 1, open: Bool.True }
            } else {
                { len: acc.len, open: Bool.False }
            }
        })
        counted.len
    }
}

## `card` lies on `below` in a run of one suit.
follows : U64, U64 -> Bool
follows = |card, below| suit(card) == suit(below) and rank(below) == rank(card) + 1

## Make a legal move of `n` cards, then take off a finished run.
place : Model, U64, U64, U64 -> Model
place = |m, from, to, n| place_inner({ ..m, prev: snapshot({ ..m, prev: "" }) }, from, to, n)

place_inner : Model, U64, U64, U64 -> Model
place_inner = |model, from, to, n| {
    src = list_at(model.piles, from)
    keep = List.len(src) - n
    moving = List.drop_first(src, keep)
    lifted = { ..model, piles: RocList.replace_at(model.piles, from, List.take_first(src, keep)) }
    dropped = { ..lifted, piles: RocList.replace_at(lifted.piles, to, List.concat(list_at(lifted.piles, to), moving)) }
    turned = turn_up(dropped, from)
    counted = { ..charge(turned, 1), moves: turned.moves + 1 }
    logged = log(counted, "${U64.to_str(counted.moves)}. ${deck_text(moving)} from pile ${U64.to_str(from + 1)} to pile ${U64.to_str(to + 1)}")
    finished(collect(logged, to), "MOVED ${deck_text(moving)} to pile ${U64.to_str(to + 1)}")
}

## Turn up the top card of a pile when no face-up card is left on it.
turn_up : Model, U64 -> Model
turn_up = |model, i| {
    len = List.len(list_at(model.piles, i))
    d = at(model.down, i)
    if len == 0 {
        { ..model, down: RocList.replace_at(model.down, i, 0) }
    } else if d >= len {
        { ..model, down: RocList.replace_at(model.down, i, len - 1) }
    } else {
        model
    }
}

## Take a finished run, king down to ace of one suit, off the top of a pile.
collect : Model, U64 -> Model
collect = |model, i| {
    pile = list_at(model.piles, i)
    len = List.len(pile)
    top = List.last(pile) ?? no_card
    if top != no_card and rank(top) == 0 and movable(model, i) >= 13 {
        cleared = { ..model, piles: RocList.replace_at(model.piles, i, List.take_first(pile, len - 13)), done: List.append(model.done, suit(top)), score: model.score + 100 }
        turned = turn_up(cleared, i)
        log(turned, "run of ${suit_word(suit(top))} finished from pile ${U64.to_str(i + 1)}, ${U64.to_str(List.len(turned.done))} of 8")
    } else {
        model
    }
}

## The message after a move or deal, or the win once all eight runs are
## off. Winning settles the record and clears the undo snapshot, so a
## finished game can never be taken back.
finished : Model, Str -> Model
finished = |model, msg| {
    if won(model) and model.over == 0 {
        settled = { ..model, over: 1, wins: model.wins + 1, prev: "" }
        logged = log(settled, "won with score ${U64.to_str(model.score)}, grade ${grade(settled)}")
        { ..logged, last_msg: "WON with score ${U64.to_str(model.score)} in ${U64.to_str(model.moves)} moves, grade ${grade(settled)}; next deals ${U64.to_str(escalated(model.suits))} suits" }
    } else if stuck(model) {
        { ..model, last_msg: "${msg} STUCK: no useful moves and no deal - undo or concede" }
    } else {
        { ..model, last_msg: msg }
    }
}

## A move that changes the position: it lands on a card, uncovers a
## face-down card, or splits a run onto an empty pile. Shuffling a whole
## face-up pile onto an empty pile is legal but never progress.
useful_move : Model, U64, U64 -> Bool
useful_move = |model, from, to|
    move_refusal(model, from, to, 0) == ""
    and (!(List.is_empty(list_at(model.piles, to))) or at(model.down, from) > 0 or move_count(model, from, to, 0) < List.len(list_at(model.piles, from)))

any_useful : Model -> Bool
any_useful = |model| List.any(RocList.indices(pile_count), |from| List.any(RocList.indices(pile_count), |to| useful_move(model, from, to)))

deal_possible : Model -> Bool
deal_possible = |model| model.over == 0 and !(List.is_empty(model.stock)) and !(List.any(model.piles, List.is_empty))

stuck : Model -> Bool
stuck = |model| model.over == 0 and !won(model) and !any_useful(model) and !deal_possible(model)

## Live grade from the score less any debt: the score already carries
## +100 per finished run, so the grade climbs as runs come off and
## slips with every move, hint and undo. A loss is F.
grade : Model -> Str
grade = |model| {
    effective = if model.score > model.debt { model.score - model.debt } else { 0 }
    if model.over == 2 { "F" }
    else if effective >= 900 { "S" }
    else if effective >= 750 { "A" }
    else if effective >= 600 { "B" }
    else if effective >= 450 { "C" }
    else if effective >= 300 { "D" }
    else { "F" }
}

## Deal one card from the stock face up onto every pile.
handle_deal : Model -> Model
handle_deal = |model| {
    if won(model) or model.over == 1 {
        { ..model, last_msg: "ERROR: game_won" }
    } else if model.over == 2 {
        { ..model, last_msg: "ERROR: game_lost" }
    } else if List.is_empty(model.stock) {
        { ..model, last_msg: "ERROR: stock_empty" }
    } else if List.any(model.piles, List.is_empty) {
        { ..model, last_msg: "ERROR: fill_empty_piles_first" }
    } else {
        dealt = charge({
            ..model,
            piles: List.map_with_index(model.piles, |p, i| List.append(p, at(model.stock, i))),
            stock: List.drop_first(model.stock, pile_count),
            moves: model.moves + 1,
            prev: snapshot({ ..model, prev: "" }),
        }, 1)
        logged = log(dealt, "${U64.to_str(dealt.moves)}. dealt ten cards, ${U64.to_str(deals_left(dealt))} deals left")
        swept = List.fold(RocList.indices(pile_count), logged, |m, i| collect(m, i))
        finished(swept, "DEALT ten cards, ${U64.to_str(deals_left(swept))} deals left")
    }
}

## Hint names a useful move for 10 points, at most five per game; it
## moves nothing. Being told there is no useful move is information too,
## so that answer costs the same. Only face-up cards inform a hint.
handle_hint : Model -> Model
handle_hint = |model| {
    if won(model) or model.over == 1 {
        { ..model, last_msg: "ERROR: game_won" }
    } else if model.over == 2 {
        { ..model, last_msg: "ERROR: game_lost" }
    } else if model.hints >= max_hints {
        { ..model, last_msg: "ERROR: hint_limit ${U64.to_str(max_hints)} per game" }
    } else {
        pairs = List.join_map(RocList.indices(pile_count), |from| List.map(RocList.indices(pile_count), |to| { from: from, to: to }))
        useful = List.keep_if(pairs, |p| useful_move(model, p.from, p.to))
        paid = { ..charge(model, hint_cost), hints: model.hints + 1 }
        left = U64.to_str(max_hints - paid.hints)
        match List.first(useful) {
            Ok(p) => { ..paid, last_msg: "HINT move ${U64.to_str(p.from + 1)} ${U64.to_str(p.to + 1)} (-${U64.to_str(hint_cost)} pts, ${left} hints left)" }
            Err(_) => { ..paid, last_msg: if deal_possible(model) { "HINT no useful moves: deal (-${U64.to_str(hint_cost)} pts, ${left} hints left)" } else { "HINT stuck: concede or undo (-${U64.to_str(hint_cost)} pts, ${left} hints left)" } }
        }
    }
}

## Undo takes back the last move or deal, at most three times per game
## for 5 points. It never refunds: the score after an undo is at most
## the score before it, less the undo cost, so hint and move costs
## already paid stay paid. A finished game cannot be undone.
handle_undo : Model -> Model
handle_undo = |model|
    if won(model) or model.over == 1 {
        { ..model, last_msg: "ERROR: game_won" }
    } else if model.over == 2 {
        { ..model, last_msg: "ERROR: game_lost" }
    } else if model.undos >= max_undos {
        { ..model, last_msg: "ERROR: undo_limit ${U64.to_str(max_undos)} per game" }
    } else if model.prev == "" {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        restored = restore(model.prev)
        if restored.seed != model.seed or restored.suits != model.suits or restored.prev != "" or restored.over != 0 {
            { ..model, last_msg: "ERROR: nothing_to_undo" }
        } else {
            base = { ..restored, score: RocNum.min_u64(restored.score, model.score), debt: if restored.debt > model.debt { restored.debt } else { model.debt } }
            paid = charge(base, undo_cost)
            { ..paid, prev: "", hints: if restored.hints > model.hints { restored.hints } else { model.hints }, undos: model.undos + 1, wins: model.wins, losses: model.losses, steps: model.steps, last_msg: "UNDO (-${U64.to_str(undo_cost)} pts, ${U64.to_str(max_undos - model.undos - 1)} undos left)" }
        }
    }

## Conceding settles the game as a loss; `next` then eases the suits.
handle_concede : Model -> Model
handle_concede = |model|
    if model.over != 0 or won(model) {
        { ..model, last_msg: "ERROR: game_over" }
    } else {
        settled = { ..model, over: 2, losses: model.losses + 1, prev: "" }
        logged = log(settled, "conceded with ${U64.to_str(List.len(model.done))} of 8 runs")
        { ..logged, last_msg: "LOST conceded with ${U64.to_str(List.len(model.done))} of 8 runs, score ${U64.to_str(model.score)}, grade F; next deals ${U64.to_str(eased(model.suits))} suits" }
    }

won : Model -> Bool
won = |model| List.len(model.done) >= 8

deals_left : Model -> U64
deals_left = |model| List.len(model.stock) / pile_count

suit_word : U64 -> Str
suit_word = |s| at_str(["clubs", "diamonds", "hearts", "spades"], s)

# --- Views ---------------------------------------------------------------------

## Derive the complete local table projection before formatting either
## records or the display. A malformed down-count vector reveals no face.
pile_slots : Model -> List(List(HiddenView.Slot(U64)))
pile_slots = |model| {
    valid = List.len(model.piles) == pile_count and List.len(model.down) == pile_count and
        List.all(RocList.indices(pile_count), |i| down_fits(List.len(list_at(model.piles, i)), at(model.down, i)))
    if valid {
        flags = List.map_with_index(model.piles, |pile, i| List.map(RocList.indices(List.len(pile)), |position| position >= at(model.down, i)))
        HiddenView.by_card_visibility(0, flags, model.piles)
    } else {
        HiddenView.all_face_down(model.piles)
    }
}

pile_text : List(HiddenView.Slot(U64)) -> Str
pile_text = |slots| {
    if List.is_empty(slots) {
        "(empty)"
    } else {
        Str.join_with(List.map(slots, |slot| match slot { FaceUp(card) => card_name(card) FaceDown => "##" }), " ")
    }
}

## The commands that work right now, word for word: the default-controls
## deck, the text box and the Quake terminal all drive these labels.
buttons : Model -> List(Str)
buttons = |model|
    if model.over != 0 or won(model) {
        ["next", "restart", "new", "help", "quit"]
    } else {
        List.concat(
            List.concat(
                List.concat(if deal_possible(model) { ["deal"] } else { [] }, if model.hints < max_hints { ["hint"] } else { [] }),
                if model.prev != "" and model.undos < max_undos { ["undo"] } else { [] },
            ),
            ["concede", "restart", "new", "help", "quit"],
        )
    }

button_desc : Str -> Str
button_desc = |b|
    if b == "deal" { "Deal from the stock" }
    else if b == "hint" { "Hint (-${U64.to_str(hint_cost)}, ${U64.to_str(max_hints)} per game)" }
    else if b == "undo" { "Undo last move (-${U64.to_str(undo_cost)}, ${U64.to_str(max_undos)} per game)" }
    else if b == "concede" { "Concede this game" }
    else if b == "next" { "Next game: a win escalates the suits, a loss eases them" }
    else if b == "restart" { "Restart the same seed and suits" }
    else if b == "new" { "New game" }
    else if b == "help" { "Help" }
    else { "Quit" }

down_total : Model -> U64
down_total = |model| List.fold(model.down, 0, |acc, d| acc + d)

danger_line : Model -> Str
danger_line = |model|
    if won(model) or model.over == 1 {
        "DANGER: none, game won; next escalates to ${U64.to_str(escalated(model.suits))} suits"
    } else if model.over == 2 {
        "DANGER: game lost; next eases to ${U64.to_str(eased(model.suits))} suits"
    } else if stuck(model) {
        "DANGER: STUCK, no useful moves and no deal; undo, concede, restart or new"
    } else if List.any(model.piles, List.is_empty) and !(List.is_empty(model.stock)) {
        "DANGER: an empty pile blocks deal; fill it before dealing, ${U64.to_str(down_total(model))} cards still face down"
    } else if List.is_empty(model.stock) {
        "DANGER: stock empty, no more deals; ${U64.to_str(down_total(model))} cards still face down"
    } else if model.debt > 0 {
        "DANGER: debt ${U64.to_str(model.debt)} is settled from the next game's score; ${U64.to_str(max_hints - RocNum.min_u64(model.hints, max_hints))} hints and ${U64.to_str(max_undos - RocNum.min_u64(model.undos, max_undos))} undos left"
    } else {
        "DANGER: ${U64.to_str(down_total(model))} cards face down, ${U64.to_str(deals_left(model))} deals left; ${U64.to_str(max_hints - RocNum.min_u64(model.hints, max_hints))} hints and ${U64.to_str(max_undos - RocNum.min_u64(model.undos, max_undos))} undos left"
    }

projection : Model -> List(Str)
projection = |model| {
    finished_runs = if List.is_empty(model.done) { "none" } else { Str.join_with(List.map(model.done, suit_word), ", ") }
    debt_text = if model.debt > 0 { " debt: ${U64.to_str(model.debt)}" } else { "" }
    head = [
        "GOAL: finish all 8 runs, king down to ace in one suit; grade S at 900, A at 750, B at 600, C at 450, D at 300, else F",
        danger_line(model),
        "stock: ${U64.to_str(deals_left(model))} deals left",
        "finished runs: ${U64.to_str(List.len(model.done))} of 8 (${finished_runs})",
        "score: ${U64.to_str(model.score)}${debt_text} grade: ${grade(model)} record: ${U64.to_str(model.wins)}W-${U64.to_str(model.losses)}L",
    ]
    slots = pile_slots(model)
    table_lines = List.map(RocList.indices(pile_count), |i| "${U64.to_str(i + 1)}: ${pile_text(List.get(slots, i) ?? [])}")
    List.concat(List.concat(head, table_lines), ["Buttons: ${Str.join_with(buttons(model), " | ")}"])
}

status_line : Model -> Str
status_line = |model| {
    state = if won(model) or model.over == 1 { "won" } else if model.over == 2 { "lost" } else if stuck(model) { "stuck" } else { "playing" }
    debt_text = if model.debt > 0 { " debt=${U64.to_str(model.debt)}" } else { "" }
    "SPIDER suits=${U64.to_str(model.suits)} moves=${U64.to_str(model.moves)} score=${U64.to_str(model.score)}${debt_text} grade=${grade(model)} runs=${U64.to_str(List.len(model.done))}/8 deals_left=${U64.to_str(deals_left(model))} hints=${U64.to_str(model.hints)}/${U64.to_str(max_hints)} undos=${U64.to_str(model.undos)}/${U64.to_str(max_undos)} record=${U64.to_str(model.wins)}W-${U64.to_str(model.losses)}L ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Spider Solitaire", [
            Ui.heading(1, "Spider Solitaire, ${suits_word(model.suits)}"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("spider-solitaire", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Spider Solitaire", root, List.map(buttons(model), |b| Ui.action(b, b, button_desc(b)))))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records show only what the player can see: face-down cards as `##`, the
## stock as a count, and no seed.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    slots = pile_slots(model)
    RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("spider-solitaire") },
    { key: "suits", value: num(model.suits) },
    { key: "piles", value: RocJson.Array(List.map(RocList.indices(pile_count), |i| RocJson.String(pile_text(List.get(slots, i) ?? [])))) },
    { key: "deals_left", value: num(deals_left(model)) },
    { key: "finished_runs", value: RocJson.Array(List.map(model.done, |s| RocJson.String(suit_word(s)))) },
    { key: "moves", value: num(model.moves) },
    { key: "score", value: num(model.score) },
    { key: "debt", value: num(model.debt) },
    { key: "grade", value: RocJson.String(grade(model)) },
    { key: "won", value: RocJson.Bool(won(model) or model.over == 1) },
    { key: "lost", value: RocJson.Bool(model.over == 2) },
    { key: "stuck", value: RocJson.Bool(stuck(model)) },
    { key: "wins", value: num(model.wins) },
    { key: "losses", value: num(model.losses) },
    { key: "buttons", value: RocJson.from_strings(buttons(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "hints", value: num(model.hints) },
    { key: "undos", value: num(model.undos) },
    { key: "can_undo", value: RocJson.Bool(model.over == 0 and model.prev != "" and model.undos < max_undos) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("spider-solitaire") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if won(model) or model.over == 1 { U64.to_str(model.score) } else if model.over == 2 { "lost" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(List.len(model.done))} of 8 runs finished, score ${U64.to_str(model.score)}, grade ${grade(model)}, record ${U64.to_str(model.wins)}W-${U64.to_str(model.losses)}L") },
        ]),
    },
]), "{}")
}

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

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
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("SPIDER1") },
    { key: "seed", value: num(model.seed) },
    { key: "suits", value: num(model.suits) },
    { key: "piles", value: RocJson.Array(List.map(model.piles, |p| RocJson.String(deck_text(p)))) },
    { key: "down", value: RocJson.Array(List.map(model.down, num)) },
    { key: "stock", value: RocJson.String(deck_text(model.stock)) },
    { key: "done", value: RocJson.Array(List.map(model.done, num)) },
    { key: "moves", value: num(model.moves) },
    { key: "score", value: num(model.score) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "prev", value: RocJson.String(model.prev) },
    { key: "hints", value: num(model.hints) },
    { key: "debt", value: num(model.debt) },
    { key: "undos", value: num(model.undos) },
    { key: "over", value: num(model.over) },
    { key: "wins", value: num(model.wins) },
    { key: "losses", value: num(model.losses) },
]), "{}")

## A restore refuses any table whose cards, counting the finished runs, are
## not exactly the 104 cards of its game. The score cannot exceed what
## the finished runs could have earned, the counters are bounded, the
## over flag must agree with the table, and the nested undo snapshot
## must itself be a valid, earlier table of the same game. Fields added
## after SPIDER1 shipped are additive: a legacy snapshot without them
## restores with debt, undos and record at zero and the over flag
## derived from the finished runs.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| restore_checked(raw).model

restore_checked : Str -> { ok : Bool, model : Model }
restore_checked = |raw| match RocJson.decode(raw) {
    Err(_) => { ok: Bool.False, model: init(0) }
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "SPIDER1" {
            { ok: Bool.False, model: init(0) }
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            suits = RocJson.get_u64_or(obj, "suits", 0)
            pile_texts = RocJson.get_strings_or(obj, "piles", [])
            stock_text = RocJson.get_string_or(obj, "stock", "")
            piles = List.map(pile_texts, cards_in)
            stock = cards_in(stock_text)
            down = List.map(RocJson.get_array_or(obj, "down", []), json_num)
            done = List.map(RocJson.get_array_or(obj, "done", []), json_num)
            score = RocJson.get_u64_or(obj, "score", 99999)
            moves = RocJson.get_u64_or(obj, "moves", 0)
            steps = RocJson.get_u64_or(obj, "steps", 0)
            hints = RocJson.get_u64_or(obj, "hints", 0)
            debt = RocJson.get_u64_or(obj, "debt", 0)
            undos = RocJson.get_u64_or(obj, "undos", 0)
            wins = RocJson.get_u64_or(obj, "wins", 0)
            losses = RocJson.get_u64_or(obj, "losses", 0)
            prev = RocJson.get_string_or(obj, "prev", "")
            over_raw = RocJson.get_u64_or(obj, "over", 99)
            over = if over_raw == 99 { if List.len(done) >= 8 { 1 } else { 0 } } else { over_raw }
            words_ok = List.all(List.append(pile_texts, stock_text), |t| word_count(t) == List.len(cards_in(t)))
            shape_ok = seed > 0 and seed < 1000000007 and (suits == 1 or suits == 2 or suits == 4) and List.len(piles) == pile_count and List.len(down) == pile_count and List.len(stock) % pile_count == 0 and List.len(stock) <= 50 and List.len(done) <= 8 and score <= start_score + 100 * List.len(done)
            bounds_ok = moves <= 1000000 and steps <= 1000000 and hints <= 100000 and debt <= 100000 and undos <= max_undos and wins <= 100000 and losses <= 100000
            over_ok = over <= 2 and ((over == 1 and List.len(done) >= 8) or (over != 1 and List.len(done) < 8))
            down_ok = List.all(RocList.indices(pile_count), |i| down_fits(List.len(list_at(piles, i)), at(down, i)))
            done_ok = List.all(done, |s| List.contains(suit_set(suits), s))
            held = List.concat(List.concat(List.fold(piles, [], List.concat), stock), List.fold(done, [], |acc, s| List.concat(acc, List.map(RocList.indices(13), |r| s * 13 + r))))
            cards_ok = same_cards(held, full_deck(suits))
            prev_check = if prev == "" { { ok: Bool.True, model: init(0) } } else { restore_checked(prev) }
            pm = prev_check.model
            prev_ok = prev == "" or (prev_check.ok and pm.prev == "" and pm.seed == seed and pm.suits == suits and pm.over == 0 and pm.moves + 1 == moves and List.len(pm.done) <= List.len(done) and pm.hints <= hints and pm.undos <= undos and pm.debt <= debt and pm.wins <= wins and pm.losses <= losses and pm.steps < steps and List.len(Str.to_utf8(prev)) <= 100000)
            if !shape_ok or !bounds_ok or !over_ok or !words_ok or !down_ok or !done_ok or !cards_ok or !prev_ok {
                { ok: Bool.False, model: init(0) }
            } else {
                {
                    ok: Bool.True,
                    model: {
                        seed: seed,
                        suits: suits,
                        piles: piles,
                        down: down,
                        stock: stock,
                        done: done,
                        moves: moves,
                        score: score,
                        journal: Panel.journal_read(obj, max_journal),
                        steps: steps,
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY spider-solitaire")),
                        prev: prev,
                        hints: hints,
                        debt: debt,
                        undos: undos,
                        over: over,
                        wins: wins,
                        losses: losses,
                        difficulty: "normal",
                    },
                }
            }
        }
}

## A pile of `len` cards with `d` face down keeps its top card face up.
down_fits : U64, U64 -> Bool
down_fits = |len, d| d < len or (len == 0 and d == 0)

word_count : Str -> U64
word_count = |text| List.len(List.keep_if(Str.split_on(text, " "), |w| w != ""))

## The two lists hold the same cards, each as many times.
same_cards : List(U64), List(U64) -> Bool
same_cards = |a, b| List.len(a) == List.len(b) and List.all(RocList.indices(52), |v| count_of(a, v) == count_of(b, v))

count_of : List(U64), U64 -> U64
count_of = |cards, v| List.len(List.keep_if(cards, |c| c == v))

at_str : List(Str), U64 -> Str
at_str = |list, idx| List.get(list, idx) ?? ""

# --- Cards ---------------------------------------------------------------------

## A card is `suit * 13 + rank`: suits clubs, diamonds, hearts and spades,
## and ranks ace (low) to king.
suit : U64 -> U64
suit = |card| card / 13

rank : U64 -> U64
rank = |card| card % 13

rank_chars : List(U8)
rank_chars = Str.to_utf8("A23456789TJQK")

suit_chars : List(U8)
suit_chars = Str.to_utf8("CDHS")

card_name : U64 -> Str
card_name = |card| if card >= 52 { "none" } else { Cards.name_in(card, rank_chars, suit_chars) }

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

## `QS`, `10h`, `ah`: a rank then a suit, either case. 52 when it is not one.
parse_card : Str -> U64
parse_card = |text| Cards.parse_in(text, rank_chars, suit_chars) ?? no_card

## The cards named in `text`, skipping anything that is not a card.
cards_in : Str -> List(U64)
cards_in = |text| List.keep_if(List.map(List.keep_if(Str.split_on(text, " "), |w| w != ""), parse_card), |c| c < 52)

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if List.contains(acc, c) { acc } else { List.append(acc, c) }))

# --- Small helpers -------------------------------------------------------------

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

zeros : List(U64)
zeros = List.map(RocList.indices(pile_count), |_| 0)

## A four-suit table with the given piles, face-down counts and stock.
table : List(Str), List(U64), Str -> Model
table = |piles, down, stock| {
    start = init(1)
    {
        ..start,
        suits: 4,
        piles: List.map(RocList.indices(pile_count), |i| cards_in(at_str(piles, i))),
        down: List.map(RocList.indices(pile_count), |i| at(down, i)),
        stock: cards_in(stock),
    }
}

## The model without its message and step count.
quiet : Model -> Model
quiet = |model| { ..model, last_msg: "", steps: 0 }

## Every card of the game: the piles, the stock and the finished runs.
all_cards : Model -> List(U64)
all_cards = |model| List.concat(List.concat(List.fold(model.piles, [], List.concat), model.stock), List.fold(model.done, [], |acc, s| List.concat(acc, List.map(RocList.indices(13), |r| s * 13 + r))))

## A random player: a deal now and then, otherwise a random move.
wander : Model, U64, U64 -> Model
wander = |model, rng, n| {
    if n == 0 {
        model
    } else {
        r = Rng.step(rng)
        line = if r % 9 == 0 { "deal" } else { "move ${U64.to_str((r / 7) % 10 + 1)} ${U64.to_str((r / 131) % 10 + 1)}" }
        wander(run(model, [line]), r, n - 1)
    }
}

run12 : Str
run12 = "KS QS JS TS 9S 8S 7S 6S 5S 4S 3S 2S"

# The deal: six cards in each of the first four piles and five in the
# rest, only the top card face up, and the other 50 in the stock.
expect {
    m = init(7)
    List.map(m.piles, List.len) == [6, 6, 6, 6, 5, 5, 5, 5, 5, 5]
    and m.down == [5, 5, 5, 5, 4, 4, 4, 4, 4, 4]
    and List.len(m.stock) == 50
    and List.all(all_cards(m), |c| suit(c) == 3)
    and same_cards(all_cards(m), full_deck(1))
    and init(7) == m
    and init(8).piles != m.piles
    and run(m, ["new 7 1"]).piles == m.piles
    and run(m, ["new"]).seed == 8
}

# Two-suit games use four sets each of hearts and spades, four-suit games
# two full decks.
expect {
    two = run(init(7), ["new 9 2"])
    four = run(init(7), ["new 9 4"])
    same_cards(all_cards(two), full_deck(2))
    and same_cards(all_cards(four), full_deck(4))
    and count_of(full_deck(2), 2 * 13) == 4
    and count_of(full_deck(2), 0) == 0
    and count_of(full_deck(4), 0) == 2
    and four.suits == 4
    and run(init(7), ["new 9 3"]).last_msg == "ERROR: invalid_suits 1, 2 or 4"
}

# Moves: a card onto one a rank higher of any suit, which turns up the card
# below it; a run of one suit onto an empty pile; part of a run by count.
expect {
    m = table(["9H 5C", "6D", "7S 6S", "", "7H 6S", "KC", "KC", "KC", "KC", "KC"], [1], "")
    a = run(m, ["move 1 2"])
    b = run(m, ["move 3 4"])
    c = run(m, ["move 3 4 1"])
    list_at(a.piles, 1) == cards_in("6D 5C")
    and list_at(a.piles, 0) == cards_in("9H")
    and at(a.down, 0) == 0
    and a.score == 499
    and a.moves == 1
    and a.last_msg == "MOVED 5C to pile 2"
    and list_at(b.piles, 3) == cards_in("7S 6S")
    and List.is_empty(list_at(b.piles, 2))
    and list_at(c.piles, 3) == cards_in("6S")
    and list_at(c.piles, 2) == cards_in("7S")
}

# Illegal moves are refused with a reason and change nothing else.
expect {
    m = table(["9H 5C", "6D", "7S 6S", "", "7H 6S", "KC", "KC", "KC", "KC", "KC"], [1], "")
    stocked = { ..m, stock: cards_in("AC 2C 3C 4C 5C 6C 7C 8C 9C TC") }
    same = |r, before, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(before)
    same(run(m, ["move 5 4 2"]), m, "not_a_run 2 cards from pile 5")
    and same(run(m, ["move 1 4 2"]), m, "not_a_run 2 cards from pile 1")
    and same(run(m, ["move 1 6"]), m, "does_not_fit 5C on KC")
    and same(run(m, ["move 3 2"]), m, "does_not_fit 6S on 6D")
    and same(run(m, ["move 3 2 2"]), m, "does_not_fit 7S on 6D")
    and same(run(m, ["move 4 1"]), m, "empty pile 4")
    and same(run(m, ["move 2 2"]), m, "same_pile 2")
    and same(run(m, ["move 11 1"]), m, "unknown_pile 11")
    and same(run(m, ["move 1"]), m, "usage move <from> <to> [count]")
    and same(run(m, ["move 1 2 x"]), m, "invalid_count")
    and same(run(m, ["deal"]), m, "stock_empty")
    and same(run(stocked, ["deal"]), stocked, "fill_empty_piles_first")
    and same(run(m, ["new 0"]), m, "invalid_seed")
    and same(run(m, ["shuffle"]), m, "unknown_command shuffle")
}

# A deal puts one card from the stock face up on every pile.
expect {
    d0 = table(["KC", "KC", "KC", "KC", "KC", "KC", "KC", "KC", "KC", "KC"], zeros, "AC 2C 3C 4C 5C 6C 7C 8C 9C TC AD 2D 3D 4D 5D 6D 7D 8D 9D TD")
    dealt = run(d0, ["deal"])
    List.all(dealt.piles, |p| List.len(p) == 2)
    and list_at(dealt.piles, 0) == cards_in("KC AC")
    and dealt.stock == cards_in("AD 2D 3D 4D 5D 6D 7D 8D 9D TD")
    and dealt.down == zeros
    and dealt.score == 499
    and dealt.last_msg == "DEALT ten cards, 1 deals left"
}

# A full run of one suit comes off the table, by a move or by a deal, and
# turns up the card under it; the eighth run wins.
expect {
    kings = ["KH", "KH", "KH", "KH", "KH", "KH", "KH", "KH"]
    one = run(table(List.concat(["5D ${run12}", "AS"], kings), [1], ""), ["move 2 1"])
    dealt = run(table(List.concat([run12, "KH"], kings), zeros, "AS KH KH KH KH KH KH KH KH KH"), ["deal"])
    nearly = table(List.concat([run12, "AS"], kings), zeros, "")
    w = run({ ..nearly, done: [3, 3, 3, 3, 3, 3, 3] }, ["move 2 1"])
    one.done == [3]
    and list_at(one.piles, 0) == cards_in("5D")
    and at(one.down, 0) == 0
    and one.score == 599
    and one.last_msg == "MOVED AS to pile 1 STUCK: no useful moves and no deal - undo or concede"
    and List.any(one.journal, |l| Str.contains(l, "run of spades finished from pile 1, 1 of 8"))
    and dealt.done == [3]
    and List.is_empty(list_at(dealt.piles, 0))
    and won(w)
    and w.over == 1
    and w.wins == 1
    and w.last_msg == "WON with score 599 in 1 moves, grade C; next deals 4 suits"
    and run(w, ["move 3 4"]).last_msg == "ERROR: game_won"
    and run(w, ["deal"]).last_msg == "ERROR: game_won"
    and Str.contains(records(w), "\"outcome\":\"599\"")
}

# Face-down cards and the stock are hidden: changing them changes no view
# and no record, and the records never carry the seed.
expect {
    m = run(init(7), ["new 7 4"])
    first = list_at(m.piles, 0)
    hidden = at(first, 0)
    swapped = { ..m, piles: RocList.replace_at(m.piles, 0, RocList.replace_at(first, 0, at(m.stock, 0))), stock: RocList.replace_at(m.stock, 0, hidden) }
    reordered = { ..m, stock: List.concat(List.drop_first(m.stock, 1), List.take_first(m.stock, 1)) }
    records(swapped) == records(m)
    and records(reordered) == records(m)
    and view(swapped) == view(m)
    and stdio_view(swapped) == stdio_view(m)
    and Str.contains(records(m), "## ## ## ## ##")
    and !Str.contains(records(m), "seed")
}

# Snapshots round-trip at every step of a scripted game, and a restored game
# goes on exactly as the uninterrupted one.
expect {
    start = run(init(11), ["new 11 2"])
    script = ["move 1 2", "move 3 4", "deal", "move 5 6", "move 7 8", "deal", "move 2 9", "move 10 1", "deal"]
    finish = run(start, script)
    List.all(RocList.indices(List.len(script) + 1), |k| {
        s = run(start, List.take_first(script, k))
        restore(snapshot(s)) == s
    })
    and run(restore(snapshot(run(start, List.take_first(script, 4)))), List.drop_first(script, 4)) == finish
}

# Random play keeps every card in the game exactly once, and a restore
# refuses a table that is not the game's cards.
expect {
    played = wander(run(init(3), ["new 3 2"]), 5, 400)
    bent = { ..played, stock: RocList.replace_at(played.stock, 0, (at(played.stock, 0) + 1) % 52) }
    same_cards(all_cards(played), full_deck(2))
    and played.moves > 0
    and restore(snapshot(played)) == played
    and restore(snapshot({ ..played, down: RocList.replace_at(played.down, 0, 99) })) == init(0)
    and (List.is_empty(played.stock) or restore(snapshot(bent)) == init(0))
    and restore("junk") == init(0)
}

## Arcade pass: hint names a legal move at a score cost, undo restores the
## table for 5 points without refunding the deal, next only after a
## finished game, snapshot round-trips prev/hints.
expect {
    m = update(init(0), 1, "hint")
    Str.starts_with(m.last_msg, "HINT ") and m.hints == 1 and m.score == 490 and restore(snapshot(m)) == m
}
expect {
    moved = update(init(0), 1, "deal")
    undone = update(moved, 1, "undo")
    moved.moves == 1 and undone.moves == 0 and undone.score == 494 and undone.undos == 1 and List.len(undone.stock) == 50 and update(init(0), 1, "next").last_msg == "ERROR: next_after_win_or_loss" and restore(snapshot(moved)) == moved
}

# Input is canonicalised (case, whitespace, aliases) and extra words are
# refused loudly, consuming nothing, not even a step.
expect {
    m = init(7)
    t = table(["9H 5C", "6D", "7S 6S", "", "7H 6S", "KC", "KC", "KC", "KC", "KC"], [1], "")
    dealt = run(m, ["  DEAL  "])
    extra = run(m, ["deal now"])
    dealt.moves == 1
    and run(t, ["  MoVe   1   2 "]).last_msg == "MOVED 5C to pile 2"
    and run(t, ["m 1 2"]).last_msg == "MOVED 5C to pile 2"
    and extra.last_msg == "ERROR: extra_words deal takes no arguments"
    and extra.steps == m.steps
    and quiet(extra) == quiet(m)
    and run(m, ["move 1 2 3 4"]).last_msg == "ERROR: extra_words move takes at most 3 arguments"
    and run(m, ["new 7 1 9"]).last_msg == "ERROR: extra_words new takes at most 2 arguments"
}

# Hints are capped at five per game and never free: at score 0 the cost
# becomes debt, which a restart settles from the fresh score while the
# spent hint budget stays spent on the same deal.
expect {
    capped = run(init(0), ["hint", "hint", "hint", "hint", "hint", "hint"])
    broke = run({ ..init(7), score: 0 }, ["hint"])
    restarted_broke = run(broke, ["restart"])
    capped.hints == 5
    and capped.score == 450
    and capped.last_msg == "ERROR: hint_limit 5 per game"
    and broke.hints == 1
    and broke.score == 0
    and broke.debt == 10
    and restarted_broke.seed == 7
    and restarted_broke.suits == 1
    and restarted_broke.score == 490
    and restarted_broke.debt == 0
    and restarted_broke.hints == 1
}

# Undo is capped at three per game, costs 5, and never refunds a hint
# bought after the move it takes back.
expect {
    hinted = run(init(0), ["deal", "hint", "undo"])
    capped = run(init(0), ["deal", "undo", "deal", "undo", "deal", "undo", "deal", "undo"])
    hinted.moves == 0
    and hinted.hints == 1
    and hinted.undos == 1
    and hinted.score == 484
    and List.len(hinted.stock) == 50
    and capped.undos == 3
    and capped.moves == 1
    and capped.score == 481
    and capped.last_msg == "ERROR: undo_limit 3 per game"
}

# A win escalates the suits on `next`, settles the record, and cannot be
# undone; the win is played to completion from a near-win table.
expect {
    kings = ["KH", "KH", "KH", "KH", "KH", "KH", "KH", "KH"]
    nearly = { ..table(List.concat([run12, "AS"], kings), zeros, ""), suits: 1, done: [3, 3, 3, 3, 3, 3, 3] }
    w = run(nearly, ["move 2 1"])
    onward = run(w, ["next"])
    w.over == 1
    and w.wins == 1
    and run(w, ["undo"]).last_msg == "ERROR: game_won"
    and run(w, ["hint"]).last_msg == "ERROR: game_won"
    and run(w, ["concede"]).last_msg == "ERROR: game_over"
    and onward.seed == 2
    and onward.suits == 2
    and onward.wins == 1
    and onward.over == 0
    and Str.contains(view(w), "Buttons: next | restart | new | help | quit")
}

# A stuck board says so, a hint there still costs, and conceding loses
# the game: no undo or move resurrects it, and `next` eases the suits.
expect {
    stuck_table = table(["KC", "KC", "KC", "KC", "KC", "KC", "KC", "KC", "KC", "KC"], zeros, "")
    hinted = run(stuck_table, ["hint"])
    lost = run(run(init(7), ["new 9 4"]), ["concede"])
    onward = run(lost, ["next"])
    stuck(stuck_table)
    and Str.contains(stdio_view(stuck_table), "DANGER: STUCK")
    and Str.contains(stdio_view(stuck_table), "Buttons: hint | concede | restart | new | help | quit")
    and hinted.hints == 1
    and hinted.score == 490
    and Str.starts_with(hinted.last_msg, "HINT stuck")
    and lost.over == 2
    and lost.losses == 1
    and grade(lost) == "F"
    and run(lost, ["undo"]).last_msg == "ERROR: game_lost"
    and run(lost, ["move 1 2"]).last_msg == "ERROR: game_lost"
    and run(lost, ["deal"]).last_msg == "ERROR: game_lost"
    and onward.seed == 10
    and onward.suits == 2
    and onward.losses == 1
    and Str.contains(records(lost), "\"outcome\":\"lost\"")
}

# Reset preserves the setup and the record: restarting or abandoning a
# started game counts a loss, and `new` keeps the suits unless told.
expect {
    started = run(init(7), ["new 9 2", "deal"])
    restarted_game = run(started, ["restart"])
    abandoned = run(started, ["new"])
    restarted_game.seed == 9
    and restarted_game.suits == 2
    and restarted_game.moves == 0
    and restarted_game.losses == 1
    and abandoned.seed == 10
    and abandoned.suits == 2
    and abandoned.losses == 1
}

# The view declares its goal, danger, grade and a verbatim Buttons row
# whose labels are exactly the commands that work in that state.
expect {
    fresh = init(7)
    dealt = run(fresh, ["deal"])
    Str.contains(view(fresh), "GOAL: finish all 8 runs")
    and Str.contains(view(fresh), "DANGER:")
    and Str.contains(view(fresh), "grade: C")
    and Str.contains(view(fresh), "Buttons: deal | hint | concede | restart | new | help | quit")
    and Str.contains(stdio_view(dealt), "Buttons: deal | hint | undo | concede | restart | new | help | quit")
    and grade(fresh) == "C"
}

# A legacy SPIDER1 snapshot without the additive fields still restores,
# while forged snapshots are bounded or refused: an unearned score, a
# junk undo snapshot, an over flag the table contradicts, and an
# impossible hint count.
expect {
    pile = "${run12} AS"
    legacy = |score| "{\"v\":\"SPIDER1\",\"seed\":7,\"suits\":1,\"piles\":[\"${pile}\",\"${pile}\",\"${pile}\",\"${pile}\",\"${pile}\",\"${pile}\",\"${pile}\",\"${pile}\",\"\",\"\"],\"down\":[0,0,0,0,0,0,0,0,0,0],\"stock\":\"\",\"done\":[],\"moves\":0,\"score\":${U64.to_str(score)},\"journal\":[],\"steps\":0,\"last_msg\":\"READY\",\"prev\":\"\",\"hints\":0}"
    restored = restore(legacy(500))
    dealt = run(init(7), ["deal"])
    restored.seed == 7
    and restored.suits == 1
    and restored.over == 0
    and restored.debt == 0
    and restored.wins == 0
    and List.len(list_at(restored.piles, 0)) == 13
    and restore(legacy(1300)) == init(0)
    and restore(snapshot({ ..dealt, prev: "junk" })) == init(0)
    and restore(snapshot({ ..init(7), over: 1 })) == init(0)
    and restore(snapshot({ ..init(7), hints: 999999 })) == init(0)
    and restore(snapshot({ ..init(7), undos: 9 })) == init(0)
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}


# Projection protects every exposed face when the shape is invalid, and
# distinguishes a legitimate changed upcard without revealing downcards.
expect {
    m = run(init(7), ["new 7 4"])
    first = list_at(m.piles, 0)
    top = List.last(first) ?? 0
    changed = { ..m, piles: RocList.replace_at(m.piles, 0, List.append(List.take_first(first, List.len(first) - 1), (top + 1) % 52)) }
    short = { ..m, down: List.take_first(m.down, 9) }
    bad = { ..m, down: RocList.replace_at(m.down, 0, 999) }
    slots = pile_slots(m)
    HiddenView.count_face_up(List.get(slots, 0) ?? []) == 1
        and pile_slots(changed) != slots
        and List.all(pile_slots(short), |row| HiddenView.count_face_up(row) == 0)
        and List.all(pile_slots(bad), |row| HiddenView.count_face_up(row) == 0)
}
