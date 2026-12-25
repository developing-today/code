import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel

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
## - The game is won when all eight runs are off the table. The score
##   starts at 500, loses 1 for every move or deal and gains 100 for every
##   finished run.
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
    fresh = {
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
    }
    logged = log(fresh, "new game, ${suits_word(suits)}")
    { ..logged, last_msg: "NEW game, ${suits_word(suits)}" }
}

suits_word : U64 -> Str
suits_word = |suits| if suits == 1 { "1 suit" } else { "${U64.to_str(suits)} suits" }

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "move" => handle_move(model, cmd.args)
        "m" => handle_move(model, cmd.args)
        "deal" => handle_deal(model)
        "new" => handle_new(model, cmd.args)
        "restart" => restarted(model)
        "hint" => handle_hint(model)
        "next" => handle_next(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE spider-solitaire" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: move <from> <to> [count] | deal | hint | next | new [seed] [suits 1|2|4] | restart | quit. Piles are 1 to 10. Example: move 3 7, move 2 5 4."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { norm_seed(model.seed + 1) } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    suits = if List.len(args) >= 2 { RocText.digits_u64_or(arg(args, 1), 12, 0) } else { model.suits }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if suits != 1 and suits != 2 and suits != 4 {
        { ..model, last_msg: "ERROR: invalid_suits 1, 2 or 4" }
    } else {
        new_game(norm_seed(seed), suits)
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = new_game(model.seed, model.suits)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

## A legal move as "from to count", preferring one that turns a card up,
## then a same-suit landing, then any landing; "" when none exists.
hint_move : Model -> Str
hint_move = |model| {
    options = List.fold(RocList.indices(pile_count), [], |acc, from| List.fold(RocList.indices(pile_count), acc, |acc2, to| {
        n = move_count(model, from, to, 0)
        if from == to or n == 0 or move_refusal(model, from, to, 0) != "" {
            acc2
        } else {
            src = list_at(model.piles, from)
            reveals = List.len(src) - n == at(model.down, from) and at(model.down, from) > 0
            base = at(src, List.len(src) - n)
            target = List.last(list_at(model.piles, to)) ?? no_card
            same_suit = target != no_card and suit(base) == suit(target)
            rank_score = if reveals { 3 } else if same_suit { 2 } else if target == no_card { 0 } else { 1 }
            List.append(acc2, { text: "move ${U64.to_str(from + 1)} ${U64.to_str(to + 1)} ${U64.to_str(n)}", rank_score: rank_score })
        }
    }))
    best = List.fold(options, { text: "", rank_score: 0 }, |acc, o| if acc.text == "" or o.rank_score > acc.rank_score { o } else { acc })
    best.text
}

handle_hint : Model -> Model
handle_hint = |model| {
    hint = hint_move(model)
    if won(model) {
        { ..model, last_msg: "HINT won: next escalates suits" }
    } else if hint != "" {
        { ..model, last_msg: "HINT ${hint}" }
    } else if !List.is_empty(model.stock) and !List.any(model.piles, List.is_empty) {
        { ..model, last_msg: "HINT deal (no move open)" }
    } else {
        { ..model, last_msg: "HINT no moves left: restart or next" }
    }
}

## Next game: after a win suits escalate 1 -> 2 -> 4; otherwise a fresh
## seed at the same suits.
handle_next : Model -> Model
handle_next = |model| {
    suits = if won(model) and model.suits == 1 { 2 } else if won(model) and model.suits == 2 { 4 } else { model.suits }
    fresh = new_game(norm_seed(model.seed + 1), suits)
    { ..fresh, steps: model.steps, last_msg: "NEXT ${fresh.last_msg}" }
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
    if won(model) {
        "game_won"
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
    up = len - min_u64(at(model.down, i), len)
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
place = |model, from, to, n| {
    src = list_at(model.piles, from)
    keep = List.len(src) - n
    moving = List.drop_first(src, keep)
    lifted = { ..model, piles: RocList.replace_at(model.piles, from, List.take_first(src, keep)) }
    dropped = { ..lifted, piles: RocList.replace_at(lifted.piles, to, List.concat(list_at(lifted.piles, to), moving)) }
    turned = turn_up(dropped, from)
    counted = { ..turned, moves: turned.moves + 1, score: if turned.score > 0 { turned.score - 1 } else { 0 } }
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

## The message after a move or deal, or the win once all eight runs are off.
finished : Model, Str -> Model
finished = |model, msg| {
    if won(model) {
        logged = log(model, "won with score ${U64.to_str(model.score)}")
        { ..logged, last_msg: "WON with score ${U64.to_str(model.score)} in ${U64.to_str(model.moves)} moves" }
    } else {
        { ..model, last_msg: msg }
    }
}

## Deal one card from the stock face up onto every pile.
handle_deal : Model -> Model
handle_deal = |model| {
    if won(model) {
        { ..model, last_msg: "ERROR: game_won" }
    } else if List.is_empty(model.stock) {
        { ..model, last_msg: "ERROR: stock_empty" }
    } else if List.any(model.piles, List.is_empty) {
        { ..model, last_msg: "ERROR: fill_empty_piles_first" }
    } else {
        dealt = {
            ..model,
            piles: List.map_with_index(model.piles, |p, i| List.append(p, at(model.stock, i))),
            stock: List.drop_first(model.stock, pile_count),
            moves: model.moves + 1,
            score: if model.score > 0 { model.score - 1 } else { 0 },
        }
        logged = log(dealt, "${U64.to_str(dealt.moves)}. dealt ten cards, ${U64.to_str(deals_left(dealt))} deals left")
        swept = List.fold(RocList.indices(pile_count), logged, |m, i| collect(m, i))
        finished(swept, "DEALT ten cards, ${U64.to_str(deals_left(swept))} deals left")
    }
}

won : Model -> Bool
won = |model| List.len(model.done) >= 8

deals_left : Model -> U64
deals_left = |model| List.len(model.stock) / pile_count

suit_word : U64 -> Str
suit_word = |s| at_str(["clubs", "diamonds", "hearts", "spades"], s)

# --- Views ---------------------------------------------------------------------

## A pile as the player sees it: `##` for each face-down card.
pile_text : Model, U64 -> Str
pile_text = |model, i| {
    pile = list_at(model.piles, i)
    d = min_u64(at(model.down, i), List.len(pile))
    if List.is_empty(pile) {
        "(empty)"
    } else {
        Str.join_with(List.concat(List.map(RocList.indices(d), |_| "##"), List.map(List.drop_first(pile, d), card_name)), " ")
    }
}

projection : Model -> List(Str)
projection = |model| {
    finished_runs = if List.is_empty(model.done) { "none" } else { Str.join_with(List.map(model.done, suit_word), ", ") }
    head = [
        "stock: ${U64.to_str(deals_left(model))} deals left",
        "finished runs: ${U64.to_str(List.len(model.done))} of 8 (${finished_runs})",
        "score: ${U64.to_str(model.score)}",
        "goal: 8 runs; win then next escalates 1->2->4 suits${if !won(model) and hint_move(model) == "" { " DANGER no moves open" } else { "" }}",
        "[Hint] [Deal] [Next] [Restart]",
    ]
    List.concat(head, List.map(RocList.indices(pile_count), |i| "${U64.to_str(i + 1)}: ${pile_text(model, i)}"))
}

status_line : Model -> Str
status_line = |model| {
    state = if won(model) { "won" } else { "playing" }
    "SPIDER suits=${U64.to_str(model.suits)} moves=${U64.to_str(model.moves)} score=${U64.to_str(model.score)} runs=${U64.to_str(List.len(model.done))}/8 deals_left=${U64.to_str(deals_left(model))} ${state}"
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
    Ui.render_json(Ui.doc("Spider Solitaire", root, [
        Ui.action("deal", "deal", "Deal from the stock"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Next game"),
        Ui.action("new", "new", "New game"),
        Ui.action("restart", "restart", "Restart game"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records show only what the player can see: face-down cards as `##`, the
## stock as a count, and no seed.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("spider-solitaire") },
    { key: "suits", value: num(model.suits) },
    { key: "piles", value: RocJson.Array(List.map(RocList.indices(pile_count), |i| RocJson.String(pile_text(model, i)))) },
    { key: "deals_left", value: num(deals_left(model)) },
    { key: "finished_runs", value: RocJson.Array(List.map(model.done, |s| RocJson.String(suit_word(s)))) },
    { key: "moves", value: num(model.moves) },
    { key: "score", value: num(model.score) },
    { key: "won", value: RocJson.Bool(won(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("spider-solitaire") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if won(model) { U64.to_str(model.score) } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(List.len(model.done))} of 8 runs finished, score ${U64.to_str(model.score)}") },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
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
]), "{}")

## A restore refuses any table whose cards, counting the finished runs, are
## not exactly the 104 cards of its game.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "SPIDER1" {
            init(0)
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
            words_ok = List.all(List.append(pile_texts, stock_text), |t| word_count(t) == List.len(cards_in(t)))
            shape_ok = seed > 0 and seed < 1000000007 and (suits == 1 or suits == 2 or suits == 4) and List.len(piles) == pile_count and List.len(down) == pile_count and List.len(stock) % pile_count == 0 and List.len(stock) <= 50 and List.len(done) <= 8 and score <= start_score + 800
            down_ok = List.all(RocList.indices(pile_count), |i| down_fits(List.len(list_at(piles, i)), at(down, i)))
            done_ok = List.all(done, |s| holds(suit_set(suits), s))
            held = List.concat(List.concat(List.fold(piles, [], List.concat), stock), List.fold(done, [], |acc, s| List.concat(acc, List.map(RocList.indices(13), |r| s * 13 + r))))
            cards_ok = same_cards(held, full_deck(suits))
            if !shape_ok or !words_ok or !down_ok or !done_ok or !cards_ok {
                init(0)
            } else {
                {
                    seed: seed,
                    suits: suits,
                    piles: piles,
                    down: down,
                    stock: stock,
                    done: done,
                    moves: RocJson.get_u64_or(obj, "moves", 0),
                    score: score,
                    journal: Panel.journal_read(obj, max_journal),
                    steps: RocJson.get_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY spider-solitaire")),
                }
            }
        }
}

## A pile of `len` cards with `d` face down keeps its top card face up.
down_fits : U64, U64 -> Bool
down_fits = |len, d| d < len or (len == 0 and d == 0)

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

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
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if holds(acc, c) { acc } else { List.append(acc, c) }))

# --- Small helpers -------------------------------------------------------------

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

holds : List(U64), U64 -> Bool
holds = |list, card| List.any(list, |x| x == card)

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
    and one.last_msg == "MOVED AS to pile 1"
    and List.any(one.journal, |l| Str.contains(l, "run of spades finished from pile 1, 1 of 8"))
    and dealt.done == [3]
    and List.is_empty(list_at(dealt.piles, 0))
    and won(w)
    and w.last_msg == "WON with score 599 in 1 moves"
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

# Hint/next/buttons (lane SK): hint names a legal move or says none, a win
# escalates suits on next, buttons are declared in the projection.
expect {
    g = init(11)
    hinted = update(g, 1, "hint")
    hint = hint_move(g)
    moved = if hint == "" { g } else { update(g, 1, hint) }
    won_game = { ..g, done: [0, 0, 0, 0, 0, 0, 0, 0] }
    nxt = update(won_game, 1, "next")
    Str.starts_with(hinted.last_msg, "HINT ")
    and hinted.piles == g.piles
    and (hint == "" or moved.moves == g.moves + 1)
    and nxt.suits == 2 and Str.starts_with(nxt.last_msg, "NEXT ")
    and Str.contains(Str.join_with(projection(g), "\n"), "[Hint] [Deal] [Next]")
}
