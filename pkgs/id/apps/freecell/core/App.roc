import lib.Ui
import lib.Line
import lib.RocJson

## freecell: FreeCell solitaire with numbered deals.
##
## Pure and deterministic: deal N is shuffled by the classic numbered-deal
## generator, never from a clock, so deal 1 lays out the same 52 cards on
## every platform and in every other FreeCell program that numbers its deals
## the same way.
##
## - All 52 cards are dealt face up into eight columns, seven cards in the
##   first four and six in the rest. Four free cells hold one card each,
##   and four home piles build each suit up from the ace.
## - A column takes a card one rank lower and of the other colour, and an
##   empty column takes any card. Only the top card of a column or a free
##   cell moves, but a run in order can move as one supermove of up to
##   (free cells + 1) * 2^(empty columns) cards, not counting the column it
##   moves to.
## - `auto` sends home every card that no other card could still need.
## - The deal is won when every home pile reaches its king.
## - Illegal moves are refused with a reason and change nothing.

Model : {
    deal_no : U64,
    columns : List(List(U64)),
    cells : List(U64),
    home : List(U64),
    moves : U64,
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

## Places: columns 0 to 7, free cells 8 to 11, and home 12.
home_place : U64
home_place = 12

no_place : U64
no_place = 99

max_deal : U64
max_deal = 1000000

max_journal : U64
max_journal = 200

init : U64 -> Model
init = |seed| new_deal(norm_deal(seed))

## Deals run from 1 to 1000000; any seed maps onto one of them.
norm_deal : U64 -> U64
norm_deal = |seed| if seed == 0 { 1 } else { (seed - 1) % max_deal + 1 }

new_deal : U64 -> Model
new_deal = |deal_no| {
    fresh = {
        deal_no: deal_no,
        columns: dealt(deal_no),
        cells: [no_card, no_card, no_card, no_card],
        home: [0, 0, 0, 0],
        moves: 0,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    logged = log(fresh, "deal ${U64.to_str(deal_no)}")
    { ..logged, last_msg: "DEAL ${U64.to_str(deal_no)}" }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -------------------------------------------------------------------

## The classic numbered deal: a linear congruential generator seeded with
## the deal number picks each card from the cards left, and card i goes to
## column i mod 8. The generator orders the deck ace to king, clubs,
## diamonds, hearts, spades within each rank.
dealt : U64 -> List(List(U64))
dealt = |deal_no| {
    start = { left: seq(52), out: [], state: deal_no }
    mixed = List.fold(seq(52), start, |acc, i| {
        state = (acc.state * 214013 + 2531011) % 2147483648
        remaining = 52 - i
        pick = (state / 65536) % remaining
        card = at(acc.left, pick)
        last = at(acc.left, remaining - 1)
        { left: put_at(acc.left, pick, last), out: List.append(acc.out, card), state: state }
    })
    List.map(seq(8), |col| List.map(List.keep_if(seq(52), |i| i % 8 == col), |i| from_generator(at(mixed.out, i))))
}

## The generator numbers a card `rank * 4 + suit`.
from_generator : U64 -> U64
from_generator = |k| (k % 4) * 13 + k / 4

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "move" => handle_move(model, cmd.args)
        "m" => handle_move(model, cmd.args)
        "auto" => handle_auto(model)
        "new" => handle_new(model, cmd.args)
        "restart" => restarted(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE freecell" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: move <from> <to> [count] | move <from><to> | auto | new [deal 1-1000000] | restart | quit. Places: columns 1-8, free cells a-d, home h. Example: move 3 a, move 1h, move 2 5 3."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    deal_no = if List.is_empty(args) { model.deal_no % max_deal + 1 } else { parse_u64_or(arg(args, 0), 0) }
    if deal_no == 0 or deal_no > max_deal {
        { ..model, last_msg: "ERROR: invalid_deal 1 to 1000000" }
    } else {
        new_deal(deal_no)
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = new_deal(model.deal_no)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

## `move 3 a`, `move 3a`, `move 1 h`, `move 2 5 3`: from, to and an
## optional count of cards for a move between columns.
handle_move : Model, List(Str) -> Model
handle_move = |model, args| {
    first = Str.to_utf8(arg(args, 0))
    compact = List.len(first) == 2
    from_text = if compact { bytes_to_str(List.take_first(first, 1)) } else { arg(args, 0) }
    to_text = if compact { bytes_to_str(List.drop_first(first, 1)) } else { arg(args, 1) }
    count_text = if compact { arg(args, 1) } else { arg(args, 2) }
    from = parse_place(from_text)
    to = parse_place(to_text)
    count = if count_text == "" { 0 } else { parse_u64_or(count_text, no_place) }
    if from_text == "" or to_text == "" {
        { ..model, last_msg: "ERROR: usage move <from> <to> [count]" }
    } else if from == no_place {
        { ..model, last_msg: "ERROR: unknown_place ${Line.format_line(from_text)}" }
    } else if to == no_place {
        { ..model, last_msg: "ERROR: unknown_place ${Line.format_line(to_text)}" }
    } else if count == no_place or count > 13 {
        { ..model, last_msg: "ERROR: invalid_count" }
    } else {
        move(model, from, to, count)
    }
}

parse_place : Str -> U64
parse_place = |text| {
    bytes = Str.to_utf8(text)
    b = List.first(bytes) ?? 0
    if List.len(bytes) != 1 {
        no_place
    } else if b >= 49 and b <= 56 {
        (b - 49).to_u64()
    } else if b >= 97 and b <= 100 {
        (b - 97).to_u64() + 8
    } else if b >= 65 and b <= 68 {
        (b - 65).to_u64() + 8
    } else if b == 104 or b == 72 {
        home_place
    } else {
        no_place
    }
}

## Move `count` cards from one place to another, or as many as fit when
## `count` is 0. A refused move leaves the model as it was apart from the
## message.
move : Model, U64, U64, U64 -> Model
move = |model, from, to, count| {
    refusal = move_refusal(model, from, to, count)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else {
        n = move_count(model, from, to, count)
        place(model, from, to, n)
    }
}

## Why a move is refused, or "" when it is legal.
move_refusal : Model, U64, U64, U64 -> Str
move_refusal = |model, from, to, count| {
    card = top_at(model, from)
    if won(model) {
        "deal_won"
    } else if from == home_place {
        "cannot_move_from_home"
    } else if from == to {
        "same_place ${place_name(from)}"
    } else if card == no_card {
        "empty ${place_name(from)}"
    } else if to >= 8 and count > 1 {
        "one_card_at_a_time ${place_name(to)}"
    } else if from >= 8 and count > 1 {
        "one_card_at_a_time ${place_name(from)}"
    } else if to == home_place {
        if at(model.home, suit(card)) == rank(card) { "" } else { "cannot_go_home ${card_name(card)}" }
    } else if to >= 8 {
        if at(model.cells, to - 8) == no_card { "" } else { "cell_full ${place_name(to)}" }
    } else {
        column_refusal(model, from, to, count)
    }
}

## A move onto column `to`, from a free cell (one card) or from a column (a
## run of up to the supermove capacity).
column_refusal : Model, U64, U64, U64 -> Str
column_refusal = |model, from, to, count| {
    dest = list_at(model.columns, to)
    run_n = if from >= 8 { 1 } else { run_len(list_at(model.columns, from)) }
    cap = capacity(model, to)
    n = move_count(model, from, to, count)
    if count > 0 and count > run_n {
        "not_a_run ${U64.to_str(count)} cards from ${place_name(from)}"
    } else if n == 0 {
        "does_not_fit ${card_name(top_at(model, from))} on ${card_name(List.last(dest) ?? no_card)}"
    } else if n > cap {
        "too_many_cards ${U64.to_str(n)} capacity ${U64.to_str(cap)}"
    } else if List.is_empty(dest) {
        ""
    } else if fits_on(moved_base(model, from, n), List.last(dest) ?? no_card) {
        ""
    } else {
        "does_not_fit ${card_name(moved_base(model, from, n))} on ${card_name(List.last(dest) ?? no_card)}"
    }
}

## How many cards a move carries. A move home or to a free cell carries
## one. Onto a column with no count given, it is the run whose lowest card
## fits there, or, onto an empty column, the longest run the capacity
## allows; 0 when no run fits.
move_count : Model, U64, U64, U64 -> U64
move_count = |model, from, to, count| {
    if to >= 8 or from >= 8 {
        1
    } else if count > 0 {
        count
    } else {
        src = list_at(model.columns, from)
        run_n = run_len(src)
        dest = list_at(model.columns, to)
        match List.last(dest) {
            Ok(target) => {
                top = List.last(src) ?? no_card
                if rank(target) > rank(top) and rank(target) - rank(top) <= run_n { rank(target) - rank(top) } else { 0 }
            }
            Err(_) => {
                cap = capacity(model, to)
                if run_n < cap { run_n } else { cap }
            }
        }
    }
}

## The lowest card of the `n` cards moved from a place.
moved_base : Model, U64, U64 -> U64
moved_base = |model, from, n| {
    if from >= 8 {
        top_at(model, from)
    } else {
        src = list_at(model.columns, from)
        len = List.len(src)
        if n == 0 or n > len { no_card } else { at(src, len - n) }
    }
}

## Make a legal move of `n` cards and log it.
place : Model, U64, U64, U64 -> Model
place = |model, from, to, n| {
    moving =
        if from >= 8 {
            [at(model.cells, from - 8)]
        } else {
            src = list_at(model.columns, from)
            List.drop_first(src, List.len(src) - n)
        }
    lifted =
        if from >= 8 {
            { ..model, cells: put_at(model.cells, from - 8, no_card) }
        } else {
            src = list_at(model.columns, from)
            { ..model, columns: put_at(model.columns, from, List.take_first(src, List.len(src) - n)) }
        }
    card = List.first(moving) ?? no_card
    dropped =
        if to == home_place {
            { ..lifted, home: put_at(lifted.home, suit(card), rank(card) + 1) }
        } else if to >= 8 {
            { ..lifted, cells: put_at(lifted.cells, to - 8, card) }
        } else {
            { ..lifted, columns: put_at(lifted.columns, to, List.concat(list_at(lifted.columns, to), moving)) }
        }
    counted = { ..dropped, moves: dropped.moves + 1 }
    logged = log(counted, "${U64.to_str(counted.moves)}. ${deck_text(moving)} from ${place_name(from)} to ${place_name(to)}")
    finished(logged, "MOVED ${deck_text(moving)} to ${place_name(to)}")
}

## The message after a move, or the win when every king is home.
finished : Model, Str -> Model
finished = |model, msg| {
    if won(model) {
        logged = log(model, "won in ${U64.to_str(model.moves)} moves")
        { ..logged, last_msg: "WON deal ${U64.to_str(model.deal_no)} in ${U64.to_str(model.moves)} moves" }
    } else {
        { ..model, last_msg: msg }
    }
}

# --- Auto ----------------------------------------------------------------------

handle_auto : Model -> Model
handle_auto = |model| {
    if won(model) {
        { ..model, last_msg: "ERROR: deal_won" }
    } else {
        after = auto_home(model, 52)
        sent = cards_home(after) - cards_home(model)
        if sent == 0 {
            { ..model, last_msg: "AUTO nothing safe to send home" }
        } else if won(after) {
            after
        } else {
            { ..after, last_msg: "AUTO sent ${U64.to_str(sent)} home" }
        }
    }
}

## Send home, one at a time, each top card that no card still out could need.
auto_home : Model, U64 -> Model
auto_home = |model, guard| {
    pick = List.fold(seq(12), no_place, |found, p| {
        if found == no_place and safe_home(model, top_at(model, p)) { p } else { found }
    })
    if guard == 0 or pick == no_place {
        model
    } else {
        auto_home(place(model, pick, home_place, 1), guard - 1)
    }
}

## A card is safe to send home when it fits there and both home piles of
## the other colour hold the rank below it, so no card left could need it.
safe_home : Model, U64 -> Bool
safe_home = |model, card| {
    if card == no_card or at(model.home, suit(card)) != rank(card) {
        Bool.False
    } else if rank(card) <= 1 {
        Bool.True
    } else {
        others = if is_red(card) { [0, 3] } else { [1, 2] }
        List.all(others, |s| at(model.home, s) >= rank(card))
    }
}

# --- Rules ---------------------------------------------------------------------

won : Model -> Bool
won = |model| List.all(model.home, |h| h == 13)

cards_home : Model -> U64
cards_home = |model| List.fold(model.home, 0, |acc, h| acc + h)

is_red : U64 -> Bool
is_red = |card| suit(card) == 1 or suit(card) == 2

## `card` can sit on `below` in a column.
fits_on : U64, U64 -> Bool
fits_on = |card, below| card < 52 and below < 52 and is_red(card) != is_red(below) and rank(below) == rank(card) + 1

## The number of cards at the top of a column that lie in order.
run_len : List(U64) -> U64
run_len = |col| {
    n = List.len(col)
    if n == 0 {
        0
    } else {
        counted = List.fold(seq(n - 1), { len: 1, open: Bool.True }, |acc, k| {
            if acc.open and fits_on(at(col, n - 1 - k), at(col, n - 2 - k)) {
                { len: acc.len + 1, open: Bool.True }
            } else {
                { len: acc.len, open: Bool.False }
            }
        })
        counted.len
    }
}

## The most cards a supermove can carry onto column `to`:
## (free cells + 1) * 2^(empty columns other than `to`).
capacity : Model, U64 -> U64
capacity = |model, to| {
    free = List.len(List.keep_if(model.cells, |c| c == no_card))
    empty = List.len(List.keep_if(seq(8), |i| i != to and List.is_empty(list_at(model.columns, i))))
    (free + 1) * List.fold(seq(empty), 1, |acc, _| acc * 2)
}

top_at : Model, U64 -> U64
top_at = |model, p| {
    if p < 8 {
        List.last(list_at(model.columns, p)) ?? no_card
    } else if p < 12 {
        at(model.cells, p - 8)
    } else {
        no_card
    }
}

cell_letter : U64 -> Str
cell_letter = |i| at_str(["a", "b", "c", "d"], i)

place_name : U64 -> Str
place_name = |p| {
    if p < 8 {
        "column ${U64.to_str(p + 1)}"
    } else if p < 12 {
        "cell ${cell_letter(p - 8)}"
    } else {
        "home"
    }
}

# --- Views ---------------------------------------------------------------------

projection : Model -> List(Str)
projection = |model| {
    cells = Str.join_with(List.map(seq(4), |i| "${cell_letter(i)}:${slot_text(at(model.cells, i))}"), " ")
    home = Str.join_with(List.map(seq(4), |s| home_text(at(model.home, s), s)), " ")
    cols = List.map(seq(8), |i| {
        col = list_at(model.columns, i)
        cards = if List.is_empty(col) { "(empty)" } else { deck_text(col) }
        "${U64.to_str(i + 1)}: ${cards}"
    })
    List.concat(["free cells ${cells}", "home ${home}"], cols)
}

## The top card of a home pile holding `h` cards of suit `s`.
home_text : U64, U64 -> Str
home_text = |h, s| if h == 0 { "--" } else { card_name(s * 13 + h - 1) }

slot_text : U64 -> Str
slot_text = |card| if card == no_card { "--" } else { card_name(card) }

status_line : Model -> Str
status_line = |model| {
    free = List.len(List.keep_if(model.cells, |c| c == no_card))
    state = if won(model) { "won" } else { "playing" }
    "FREECELL deal=${U64.to_str(model.deal_no)} moves=${U64.to_str(model.moves)} home=${U64.to_str(cards_home(model))}/52 free_cells=${U64.to_str(free)} ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("FreeCell", [
            Ui.heading(1, "FreeCell deal ${U64.to_str(model.deal_no)}"),
            Ui.alert(if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }, model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("freecell", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("FreeCell", root, [
        Ui.action("auto", "auto", "Send safe cards home"),
        Ui.action("new", "new", "Next deal"),
        Ui.action("restart", "restart", "Restart deal"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("freecell") },
    { key: "deal", value: num(model.deal_no) },
    { key: "moves", value: num(model.moves) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |c| RocJson.String(if c == no_card { "" } else { card_name(c) }))) },
    { key: "home", value: RocJson.Array(List.map(model.home, num)) },
    { key: "columns", value: RocJson.Array(List.map(model.columns, |c| RocJson.String(deck_text(c)))) },
    { key: "cards_home", value: num(cards_home(model)) },
    { key: "won", value: RocJson.Bool(won(model)) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("freecell") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if won(model) { "won" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("Deal ${U64.to_str(model.deal_no)}: ${U64.to_str(cards_home(model))} of 52 cards home in ${U64.to_str(model.moves)} moves") },
        ]),
    },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("FREECELL1") },
    { key: "deal", value: num(model.deal_no) },
    { key: "columns", value: RocJson.Array(List.map(model.columns, |c| RocJson.String(deck_text(c)))) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |c| RocJson.String(if c == no_card { "" } else { card_name(c) }))) },
    { key: "home", value: RocJson.Array(List.map(model.home, num)) },
    { key: "moves", value: num(model.moves) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## A restore refuses any table that does not hold each of the 52 cards
## exactly once, counting the cards that each home pile stands for.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "FREECELL1" {
            init(0)
        } else {
            deal_no = json_u64_or(obj, "deal", 0)
            column_texts = List.map(json_array(obj, "columns"), json_as_str)
            columns = List.map(column_texts, cards_in)
            cell_texts = List.map(json_array(obj, "cells"), json_as_str)
            cells = List.map(cell_texts, slot_card)
            home = List.map(json_array(obj, "home"), json_num)
            words_ok = List.all(column_texts, |t| List.len(List.keep_if(Str.split_on(t, " "), |w| w != "")) == List.len(cards_in(t)))
            shape_ok = deal_no >= 1 and deal_no <= max_deal and List.len(columns) == 8 and List.len(cells) == 4 and List.len(home) == 4 and List.all(home, |h| h <= 13)
            cells_ok = List.all(List.map_with_index(cells, |c, i| { card: c, text: at_str(cell_texts, i) }), |s| s.card < 52 or s.text == "")
            homed = List.join(List.map(seq(4), |s| List.map(seq(at(home, s)), |r| s * 13 + r)))
            held = List.concat(List.concat(List.join(columns), List.keep_if(cells, |c| c < 52)), homed)
            cards_ok = List.len(held) == 52 and distinct(held) == 52
            if !shape_ok or !words_ok or !cells_ok or !cards_ok {
                init(0)
            } else {
                {
                    deal_no: deal_no,
                    columns: columns,
                    cells: cells,
                    home: home,
                    moves: json_u64_or(obj, "moves", 0),
                    journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                    steps: json_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY freecell")),
                }
            }
        }
}

## A free cell's card, or no card for "".
slot_card : Str -> U64
slot_card = |t| if t == "" { no_card } else { parse_card(t) }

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
card_name = |card| if card >= 52 { "none" } else { bytes_to_str([List.get(rank_chars, rank(card)) ?? 63, List.get(suit_chars, suit(card)) ?? 63]) }

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

## `QS`, `10h`, `ah`: a rank then a suit, either case. 52 when it is not one.
parse_card : Str -> U64
parse_card = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    len = List.len(bytes)
    suit_byte = List.last(bytes) ?? 0
    rank_bytes = List.take_first(bytes, if len > 0 { len - 1 } else { 0 })
    st = index_of(suit_chars, suit_byte)
    rk = if rank_bytes == [49, 48] { 9 } else if List.len(rank_bytes) == 1 { index_of(rank_chars, List.first(rank_bytes) ?? 0) } else { 13 }
    if st < 4 and rk < 13 { st * 13 + rk } else { no_card }
}

## The cards named in `text`, skipping anything that is not a card.
cards_in : Str -> List(U64)
cards_in = |text| List.keep_if(List.map(List.keep_if(Str.split_on(text, " "), |w| w != ""), parse_card), |c| c < 52)

index_of : List(U8), U8 -> U64
index_of = |bytes, b| List.fold(seq(List.len(bytes)), List.len(bytes), |found, i| if found == List.len(bytes) and (List.get(bytes, i) ?? 0) == b { i } else { found })

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if holds(acc, c) { acc } else { List.append(acc, c) }))

# --- Small helpers -------------------------------------------------------------

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

## The list with the item at `idx` replaced.
put_at : List(a), U64, a -> List(a)
put_at = |list, idx, item| List.map_with_index(list, |x, i| if i == idx { item } else { x })

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

holds : List(U64), U64 -> Bool
holds = |list, card| List.any(list, |x| x == card)

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => json_as_str_or(v, fallback)
    Err(_) => fallback
}

json_as_str : RocJson -> Str
json_as_str = |v| json_as_str_or(v, "")

json_as_str_or : RocJson, Str -> Str
json_as_str_or = |v, fallback| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => fallback
}

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => parse_u64_or(s, 99)
    Err(_) => 99
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## A table with the given columns, free cells and home piles.
table : List(Str), List(Str), List(U64) -> Model
table = |cols, cells, home| {
    start = init(1)
    {
        ..start,
        columns: List.map(seq(8), |i| cards_in(at_str(cols, i))),
        cells: List.map(seq(4), |i| slot_card(at_str(cells, i))),
        home: home,
    }
}

## The model without its message and step count.
quiet : Model -> Model
quiet = |model| { ..model, last_msg: "", steps: 0 }

## Every card is somewhere exactly once.
whole : Model -> Bool
whole = |model| {
    homed = List.join(List.map(seq(4), |s| List.map(seq(at(model.home, s)), |r| s * 13 + r)))
    held = List.concat(List.concat(List.join(model.columns), List.keep_if(model.cells, |c| c < 52)), homed)
    List.len(held) == 52 and distinct(held) == 52
}

## A random player: try a random move, keep it when it is legal.
wander : Model, U64, U64 -> Model
wander = |model, rng, n| {
    if n == 0 {
        model
    } else {
        r = xorshift(rng)
        from = (r / 7) % 12
        to = (r / 131) % 13
        next = run(model, ["move ${place_letter(from)} ${place_letter(to)}"])
        wander(next, r, n - 1)
    }
}

place_letter : U64 -> Str
place_letter = |p| if p < 8 { U64.to_str(p + 1) } else if p < 12 { cell_letter(p - 8) } else { "h" }

expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
expect parse_place("1") == 0 and parse_place("8") == 7 and parse_place("a") == 8 and parse_place("D") == 11 and parse_place("h") == home_place and parse_place("9") == no_place and parse_place("") == no_place

# Deal 1 is the classic deal 1: its first two rows are JD 2D 9H JC 5D 7H 7C
# 5H and KD KC 9S 5S AD QC KH 3H.
expect {
    m = init(1)
    List.map(m.columns, |c| at(c, 0)) == cards_in("JD 2D 9H JC 5D 7H 7C 5H")
    and List.map(m.columns, |c| at(c, 1)) == cards_in("KD KC 9S 5S AD QC KH 3H")
    and list_at(m.columns, 0) == cards_in("JD KD 2S 4C 3S 6D 6S")
}

# Deal 617 starts 7D AD 5C 3S 5S 8C 2D AH.
expect List.map(init(617).columns, |c| at(c, 0)) == cards_in("7D AD 5C 3S 5S 8C 2D AH")

# Every deal lays out all 52 cards, seven in the first four columns and six
# in the rest, with empty cells and home piles, and the same number gives the
# same deal.
expect {
    m = init(11982)
    whole(m)
    and List.map(m.columns, List.len) == [7, 7, 7, 7, 6, 6, 6, 6]
    and m.cells == [no_card, no_card, no_card, no_card]
    and m.home == [0, 0, 0, 0]
    and init(11982) == m
    and init(1) != m
    and run(m, ["new 11982"]).columns == m.columns
    and run(m, ["new"]).deal_no == 11983
    and init(0).deal_no == 1
}

# Single moves: to a free cell, home, and onto a column of the other colour.
expect {
    m = table(["5H", "6S", "AC", "6H"], ["", "", "", ""], [0, 0, 0, 0])
    a = run(m, ["move 1 a"])
    h = run(m, ["move 3 h"])
    c = run(m, ["move 1 2"])
    at(a.cells, 0) == parse_card("5H") and List.is_empty(list_at(a.columns, 0)) and a.moves == 1
    and at(h.home, 0) == 1 and h.last_msg == "MOVED AC to home"
    and list_at(c.columns, 1) == cards_in("6S 5H")
    and run(m, ["move 1a"]).cells == a.cells
    and run(a, ["move a 2"]).columns == c.columns
}

# Illegal moves are refused with a reason and change nothing else.
expect {
    m = table(["5H", "6S", "AC", "6H", "2C"], ["KS", "", "", ""], [0, 0, 0, 0])
    same = |r, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(m)
    same(run(m, ["move 1 4"]), "does_not_fit 5H on 6H")
    and same(run(m, ["move 5 h"]), "cannot_go_home 2C")
    and same(run(m, ["move 3 a"]), "cell_full cell a")
    and same(run(m, ["move 8 1"]), "empty column 8")
    and same(run(m, ["move h 1"]), "cannot_move_from_home")
    and same(run(m, ["move 1 1"]), "same_place column 1")
    and same(run(m, ["move 1 z"]), "unknown_place z")
    and same(run(m, ["move 1"]), "usage move <from> <to> [count]")
    and same(run(m, ["move 1 2 2"]), "not_a_run 2 cards from column 1")
    and same(run(m, ["move a 1 2"]), "one_card_at_a_time cell a")
    and same(run(m, ["new 0"]), "invalid_deal 1 to 1000000")
    and same(run(m, ["shuffle"]), "unknown_command shuffle")
}

# A supermove carries (free cells + 1) * 2^(empty columns) cards, not
# counting the column it moves to.
expect {
    # Column 1 holds the run 9S 8H 7C 6D 5S 4H; column 2 ends in TH.
    run6 = "9S 8H 7C 6D 5S 4H"
    full = ["KS", "KH", "KD", "KC"]
    open = table([run6, "TH", "2C", "3C", "4C", "5C", "6C", "7C"], ["", "", "", ""], [0, 0, 0, 0])
    tight = table([run6, "TH", "2C", "3C", "4C", "5C", "6C", "7C"], ["KS", "KH", "", ""], [0, 0, 0, 0])
    spaced = table([run6, "TH", "2C", "3C", "4C", "5C", "", ""], ["KS", "KH", "KD", ""], [0, 0, 0, 0])
    capacity(open, 1) == 5
    and capacity(table([], full, [0, 0, 0, 0]), 0) == 128
    and run(open, ["move 1 2"]).last_msg == "ERROR: too_many_cards 6 capacity 5"
    and run(tight, ["move 1 2"]).last_msg == "ERROR: too_many_cards 6 capacity 3"
    and list_at(run(spaced, ["move 1 2"]).columns, 1) == cards_in("TH ${run6}")
    and list_at(run(open, ["move 1 2 5"]).columns, 1) == cards_in("TH")
    and run(open, ["move 1 2 5"]).last_msg == "ERROR: does_not_fit 8H on TH"
    and list_at(run(open, ["move 1 6 1"]).columns, 5) == cards_in("5C 4H")
}

# Onto an empty column, a supermove takes the longest run that fits, and
# that column does not count toward the capacity.
expect {
    m = table(["9S 8H 7C 6D 5S 4H", "TH", "2C", "3C", "4C", "5C", "6C", ""], ["KS", "KH", "", ""], [0, 0, 0, 0])
    moved = run(m, ["move 1 8"])
    capacity(m, 7) == 3 and list_at(moved.columns, 7) == cards_in("6D 5S 4H") and list_at(moved.columns, 0) == cards_in("9S 8H 7C")
}

# Auto sends home only cards no other card could need, and a deal is won
# when every king is home.
expect {
    # The threes stay out while no spade is home.
    m = table(["AC", "2C", "2D AD", "3D", "2H", "3H"], ["AH", "", "", ""], [0, 0, 0, 0])
    a = run(m, ["auto"])
    a.home == [2, 2, 2, 0]
    and list_at(a.columns, 3) == cards_in("3D")
    and list_at(a.columns, 5) == cards_in("3H")
    and a.last_msg == "AUTO sent 6 home"
    and run(table(["3H"], ["", "", "", ""], [2, 1, 2, 1]), ["auto"]).last_msg == "AUTO nothing safe to send home"
    and run(table(["3H"], ["", "", "", ""], [2, 1, 2, 2]), ["auto"]).home == [2, 1, 3, 2]
}

expect {
    piles = ["KC QC JC TC 9C 8C 7C 6C 5C 4C 3C 2C AC", "KD QD JD TD 9D 8D 7D 6D 5D 4D 3D 2D AD", "KH QH JH TH 9H 8H 7H 6H 5H 4H 3H 2H AH", "KS QS JS TS 9S 8S 7S 6S 5S 4S 3S 2S AS"]
    w = run(table(piles, ["", "", "", ""], [0, 0, 0, 0]), ["auto"])
    nearly = table(["KS"], ["", "", "", ""], [13, 13, 13, 12])
    last = run(nearly, ["move 1 h"])
    won(w) and w.last_msg == "WON deal 1 in 52 moves"
    and won(last) and last.last_msg == "WON deal 1 in 1 moves"
    and run(last, ["move 1 h"]).last_msg == "ERROR: deal_won"
    and Str.contains(records(last), "\"outcome\":\"won\"")
}

# Random play keeps every card on the table exactly once, and snapshots
# round-trip and refuse a table that is not whole.
expect {
    played = wander(init(42), 7, 400)
    restore(snapshot(played)) == played
    and whole(played)
    and played.moves > 0
}

expect {
    m = run(init(5), ["move 1 a", "move 2 b"])
    doubled = { ..m, cells: put_at(m.cells, 2, at(m.cells, 0)) }
    List.all([init(5), m, run(m, ["restart"]), run(m, ["auto"])], |s| restore(snapshot(s)) == s)
    and restore(snapshot(doubled)) == init(0)
    and restore(snapshot({ ..m, home: [1, 0, 0, 0] })) == init(0)
    and restore("junk") == init(0)
}
