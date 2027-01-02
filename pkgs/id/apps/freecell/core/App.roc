import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel
import primitives.Cohort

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
## - `hint` names a legal move (home first, then a fitting column, an
##   empty column, a free cell); hints are limited (3, then 2, then 1 as
##   the level rises) and cost 25 x level score each. `undo` reverses
##   the last journalled move, including a card sent home or one card
##   of an `auto` run, and costs 10 each. Penalties are never refunded:
##   `restart` (50 score once a deal has been played, hinted or undone),
##   abandoning a live deal with `next`, and picking a seed with
##   `new <deal>` / `next <deal>` all preserve level and every penalty
##   count, so seed replay cannot farm hints, level or score back.
## - Score is derived, never stored: 100 per card home, 500 for winning,
##   less 2 per move, 25 x level per hint, 10 per undo and 50 per
##   restart, never below zero. Grade is S/A/B/C on a win (by moves
##   plus hint/undo/restart weight) and D/E/F on a loss by cards home.
## - The deal is won when every home pile reaches its king, and lost
##   (stuck) when no legal move remains; both are announced at once.
##   `next` after a win escalates the level and clears penalties,
##   `next` after a loss eases the level (floor 1) and clears them,
##   and `next` mid-deal abandons at the same level with penalties kept.
## - Commands are case-insensitive and a bare compact move (`1a`, `3h`)
##   moves. The state-aware `Buttons:` row and the deck buttons are the
##   exact lowercase commands they run, omitting dead ones (no `undo`
##   before a move, no `hint` when spent, no `auto`/`hint` once the
##   deal is won or stuck). Junk, empty input, illegal moves and stray
##   extra words get a loud ERROR and change no state at all, not even
##   the step count; only state-changing commands advance `steps`.
## - Snapshots gain only additive level/hints/undos/restarts/check
##   fields. A legacy snapshot without them restores at level 1 with no
##   penalties; a snapshot carrying `check` must match its table, so a
##   tampered near-win table is refused, and oversized journal/message
##   fields are bounded.

Model : {
    deal_no : U64,
    columns : List(List(U64)),
    cells : List(U64),
    home : List(U64),
    moves : U64,
    level : U64,
    hints_used : U64,
    undos_used : U64,
    restarts_used : U64,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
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
init = |seed| new_deal(norm_deal(seed), 1, 0, 0, 0)

## Deals run from 1 to 1000000; any seed maps onto one of them.
norm_deal : U64 -> U64
norm_deal = |seed| if seed == 0 { 1 } else { (seed - 1) % max_deal + 1 }

new_deal : U64, U64, U64, U64, U64 -> Model
new_deal = |deal_no, level, hints_used, undos_used, restarts_used| {
    fresh = {
        deal_no: deal_no,
        columns: dealt(deal_no),
        cells: [no_card, no_card, no_card, no_card],
        home: [0, 0, 0, 0],
        moves: 0,
        level: level,
        hints_used: hints_used,
        undos_used: undos_used,
        restarts_used: restarts_used,
        journal: [],
        steps: 0,
        last_msg: "",
        difficulty: "normal",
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
    start = { left: RocList.indices(52), out: [], state: deal_no }
    mixed = List.fold(RocList.indices(52), start, |acc, i| {
        state = (acc.state * 214013 + 2531011) % 2147483648
        remaining = 52 - i
        pick = (state / 65536) % remaining
        card = at(acc.left, pick)
        last = at(acc.left, remaining - 1)
        { left: RocList.replace_at(acc.left, pick, last), out: List.append(acc.out, card), state: state }
    })
    List.map(RocList.indices(8), |col| List.map(List.keep_if(RocList.indices(52), |i| i % 8 == col), |i| from_generator(at(mixed.out, i))))
}

## The generator numbers a card `rank * 4 + suit`.
from_generator : U64 -> U64
from_generator = |k| (k % 4) * 13 + k / 4

# --- Commands ------------------------------------------------------------------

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
id_cohort_base_update = |model, _pid, raw| {
    cmd = Line.parse_line(lower_text(raw))
    joined = Str.join_with(List.concat([cmd.command], cmd.args), " ")
    # Button labels verbatim, plus the bare compact move (`1a`, `3h`).
    label = match joined {
        "send safe cards home" => "auto"
        "undo last move" => "undo"
        "next deal" => "next"
        "restart deal" => "restart"
        _ => ""
    }
    bare = List.len(Str.to_utf8(cmd.command)) == 2 and List.is_empty(cmd.args) and parse_place(RocText.text_of(List.take_first(Str.to_utf8(cmd.command), 1))) != no_place and parse_place(RocText.text_of(List.drop_first(Str.to_utf8(cmd.command), 1))) != no_place
    command =
        if label != "" {
            label
        } else if bare {
            "move"
        } else {
            match cmd.command {
                "m" => "move"
                "mv" => "move"
                "a" => "auto"
                "u" => "undo"
                "tip" => "hint"
                "status" => "score"
                "reset" => "restart"
                "redeal" => "restart"
                "rules" => "help"
                "?" => "help"
                "exit" => "quit"
                other => other
            }
        }
    args = if bare and label == "" { [cmd.command] } else if label != "" { [] } else { cmd.args }
    no_arg = command == "auto" or command == "undo" or command == "hint" or command == "score" or command == "restart" or command == "help" or command == "quit"
    result =
        if command == "" {
            { ..model, last_msg: "ERROR: empty_command - try help" }
        } else if no_arg and !List.is_empty(args) {
            { ..model, last_msg: "ERROR: usage ${command} takes no arguments - try help" }
        } else {
            match command {
                "move" => handle_move(model, args)
                "auto" => handle_auto(model)
                "undo" => handle_undo(model)
                "hint" => handle_hint(model)
                "score" => { ..model, last_msg: score_line(model) }
                "new" => handle_new(model, args, Bool.False)
                "next" => handle_new(model, args, Bool.True)
                "restart" => restarted(model)
                "help" => { ..model, last_msg: help_text }
                "quit" => { ..model, last_msg: "BYE freecell" }
                _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)} - try help" }
            }
        }
    # Junk, refusals and read-only commands (help/score/quit, an `auto`
    # with nothing safe) change only the message: `steps` counts just
    # the commands that actually changed the table or the penalties.
    if { ..result, last_msg: "", steps: 0 } == { ..model, last_msg: "", steps: 0 } {
        { ..result, steps: model.steps }
    } else {
        { ..result, steps: result.steps + 1 }
    }
}

## ASCII-lowercased text, so commands and places ignore case.
lower_text : Str -> Str
lower_text = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

help_text : Str
help_text = "GOAL: build all four home piles ace to king. DANGER: a full set of free cells with no fit anywhere loses the deal. COMMANDS: move <from> <to> [count] | move <from><to> | <from><to> | auto (a) | undo (u, costs 10) | hint (tip, limited, costs 25 x level) | score (status) | next (after a win escalates, after a loss eases, mid-deal abandons keeping level and penalties) | next <deal 1-1000000> | new <deal> (seed pick keeps level and penalties) | restart (reset, keeps level and penalties, costs 50 once played) | help (rules) | quit. The Buttons row lists the exact commands available now; type them verbatim. Places: columns 1-8, free cells a-d, home h. Example: move 3 a, move 1h. Score is 100 per card home plus 500 for winning, less 2 per move and hint/undo/restart costs; grade S/A/B/C wins, D/E/F loses."

## The deal has been touched, so replaying it is worth a restart charge.
played : Model -> Bool
played = |model| model.moves > 0 or model.hints_used > 0 or model.undos_used > 0 or model.restarts_used > 0

handle_new : Model, List(Str), Bool -> Model
handle_new = |model, args, is_next| {
    deal_no = if List.is_empty(args) { model.deal_no % max_deal + 1 } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    if List.len(args) > 1 {
        { ..model, last_msg: "ERROR: usage new/next [deal 1-1000000]" }
    } else if !is_next and List.is_empty(args) {
        { ..model, last_msg: "ERROR: usage new <deal 1-1000000> - next takes no deal" }
    } else if deal_no == 0 or deal_no > max_deal {
        { ..model, last_msg: "ERROR: invalid_deal 1 to 1000000" }
    } else if is_next and List.is_empty(args) and won(model) {
        # A win escalates: level up (hints scarcer and dearer), and the
        # penalty counts clear because they were earned off.
        fresh = new_deal(deal_no, if model.level >= 99 { 99 } else { model.level + 1 }, 0, 0, 0)
        { ..fresh, last_msg: "NOTICE won: ${fresh.last_msg} level=${U64.to_str(fresh.level)} hints=${U64.to_str(hint_limit(fresh))} at ${U64.to_str(hint_cost(fresh))} each" }
    } else if is_next and List.is_empty(args) and stuck(model) {
        # A loss eases: level down (floor 1), penalties clear, retry.
        fresh = new_deal(deal_no, if model.level <= 1 { 1 } else { model.level - 1 }, 0, 0, 0)
        { ..fresh, last_msg: "NOTICE lost: ${fresh.last_msg} level=${U64.to_str(fresh.level)} hints=${U64.to_str(hint_limit(fresh))} at ${U64.to_str(hint_cost(fresh))} each" }
    } else if is_next and List.is_empty(args) {
        # Abandoning a live deal keeps the level and every penalty, so
        # skipping deals cannot farm hints or score back.
        fresh = new_deal(deal_no, model.level, model.hints_used, model.undos_used, model.restarts_used)
        { ..fresh, last_msg: "NOTICE abandoned deal ${U64.to_str(model.deal_no)}: ${fresh.last_msg} level=${U64.to_str(fresh.level)} penalties carried" }
    } else {
        # Picking a seed by number is not a reset either: level and
        # penalties carry, and replaying the same played deal costs
        # the restart charge. `next` after a win/loss is the way to
        # escalate or ease.
        restarts = model.restarts_used + (if deal_no == model.deal_no and played(model) { 1 } else { 0 })
        fresh = new_deal(deal_no, model.level, model.hints_used, model.undos_used, restarts)
        { ..fresh, last_msg: "NOTICE seed pick: ${fresh.last_msg} level=${U64.to_str(fresh.level)} penalties carried" }
    }
}

restarted : Model -> Model
restarted = |model| {
    # Reset preserves the setup: same deal, same level, and the hint and
    # undo penalties already paid stay paid. Replaying a touched deal
    # also charges 50 (via restarts_used) so a known solution cannot
    # be farmed into a clean grade for free.
    restarts = model.restarts_used + (if played(model) { 1 } else { 0 })
    fresh = new_deal(model.deal_no, model.level, model.hints_used, model.undos_used, restarts)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg} level=${U64.to_str(fresh.level)} restarts=${U64.to_str(restarts)}" }
}

## `move 3 a`, `move 3a`, `move 1 h`, `move 2 5 3`: from, to and an
## optional count of cards for a move between columns.
handle_move : Model, List(Str) -> Model
handle_move = |model, args| {
    first = Str.to_utf8(arg(args, 0))
    compact = List.len(first) == 2
    from_text = if compact { RocText.text_of(List.take_first(first, 1)) } else { arg(args, 0) }
    to_text = if compact { RocText.text_of(List.drop_first(first, 1)) } else { arg(args, 1) }
    count_text = if compact { arg(args, 1) } else { arg(args, 2) }
    from = parse_place(from_text)
    to = parse_place(to_text)
    count = if count_text == "" { 0 } else { RocText.digits_u64_or(count_text, 12, no_place) }
    if List.len(args) > 3 or (compact and List.len(args) > 2) {
        { ..model, last_msg: "ERROR: usage move <from> <to> [count]" }
    } else if stuck(model) {
        { ..model, last_msg: lose_line(model) }
    } else if from_text == "" or to_text == "" {
        { ..model, last_msg: "ERROR: usage move <from> <to> [count]" }
    } else if from == no_place {
        { ..model, last_msg: "ERROR: unknown_place ${Line.format_line(from_text)}" }
    } else if to == no_place {
        { ..model, last_msg: "ERROR: unknown_place ${Line.format_line(to_text)}" }
    } else if count == no_place or count > 13 or (count_text != "" and count == 0) {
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
            { ..model, cells: RocList.replace_at(model.cells, from - 8, no_card) }
        } else {
            src = list_at(model.columns, from)
            { ..model, columns: RocList.replace_at(model.columns, from, List.take_first(src, List.len(src) - n)) }
        }
    card = List.first(moving) ?? no_card
    dropped =
        if to == home_place {
            { ..lifted, home: RocList.replace_at(lifted.home, suit(card), rank(card) + 1) }
        } else if to >= 8 {
            { ..lifted, cells: RocList.replace_at(lifted.cells, to - 8, card) }
        } else {
            { ..lifted, columns: RocList.replace_at(lifted.columns, to, List.concat(list_at(lifted.columns, to), moving)) }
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
        { ..logged, last_msg: "WON deal ${U64.to_str(model.deal_no)} in ${U64.to_str(model.moves)} moves score=${U64.to_str(score(model))} grade=${grade(model)} level=${U64.to_str(model.level)} - next escalates" }
    } else if stuck(model) {
        { ..model, last_msg: lose_line(model) }
    } else if cards_home(model) == 13 or cards_home(model) == 26 or cards_home(model) == 39 {
        { ..model, last_msg: "${msg} - ${U64.to_str(cards_home(model))}/52 home, score=${U64.to_str(score(model))}" }
    } else {
        { ..model, last_msg: msg }
    }
}

# Derived score: 100 per card home and 500 for winning, less 2 per
# move, the hint costs, 10 per undo and 50 per restart, floored at
# zero. Never stored.
# Undo decrements the move count (the journal walks back) but the undo
# penalty itself is never refunded, so move/undo cycles only lose score.
hint_limit : Model -> U64
hint_limit = |model| if model.level >= 3 { 1 } else if model.level == 2 { 2 } else { 3 }

hint_cost : Model -> U64
hint_cost = |model| 25 * model.level

hints_left : Model -> U64
hints_left = |model| if model.hints_used >= hint_limit(model) { 0 } else { hint_limit(model) - model.hints_used }

score : Model -> U64
score = |model| {
    earned = cards_home(model) * 100 + (if won(model) { 500 } else { 0 })
    spent = model.moves * 2 + model.hints_used * hint_cost(model) + model.undos_used * 10 + model.restarts_used * 50
    if earned > spent { earned - spent } else { 0 }
}

## S/A/B/C for a win by effective moves (moves plus 10 per hint, 5
## per undo, 25 per restart, so help and replays cannot farm an S),
## D/E/F for a loss by cards home, "-" while the deal is still live.
grade : Model -> Str
grade = |model| {
    effective = model.moves + model.hints_used * 10 + model.undos_used * 5 + model.restarts_used * 25
    if won(model) {
        if effective <= 80 { "S" } else if effective <= 120 { "A" } else if effective <= 180 { "B" } else { "C" }
    } else if stuck(model) {
        if cards_home(model) >= 39 { "D" } else if cards_home(model) >= 26 { "E" } else { "F" }
    } else {
        "-"
    }
}

lose_line : Model -> Str
lose_line = |model| "LOSE deal ${U64.to_str(model.deal_no)} STUCK: no legal moves, ${U64.to_str(cards_home(model))}/52 home in ${U64.to_str(model.moves)} moves score=${U64.to_str(score(model))} grade=${grade(model)} - undo (costs 10), restart, or next eases the level"

score_line : Model -> Str
score_line = |model| "SCORE ${U64.to_str(score(model))} deal=${U64.to_str(model.deal_no)} level=${U64.to_str(model.level)} home=${U64.to_str(cards_home(model))}/52 moves=${U64.to_str(model.moves)} hints_left=${U64.to_str(hints_left(model))} restarts=${U64.to_str(model.restarts_used)} grade=${grade(model)} ${if won(model) { "won - next escalates" } else if stuck(model) { "LOSE stuck - undo, restart, or next eases" } else { "playing" }}"

# --- Auto ----------------------------------------------------------------------

handle_auto : Model -> Model
handle_auto = |model| {
    if won(model) {
        { ..model, last_msg: "ERROR: deal_won - next escalates" }
    } else if stuck(model) {
        { ..model, last_msg: lose_line(model) }
    } else {
        after = auto_home(model, 52)
        sent = cards_home(after) - cards_home(model)
        if won(after) or stuck(after) {
            # `finished` already announced the win or the dead end.
            after
        } else if sent == 0 {
            { ..model, last_msg: "AUTO nothing safe to send home - try hint" }
        } else {
            { ..after, last_msg: "AUTO sent ${U64.to_str(sent)} home (${U64.to_str(cards_home(after))}/52, score=${U64.to_str(score(after))})" }
        }
    }
}

## Send home, one at a time, each top card that no card still out could need.
auto_home : Model, U64 -> Model
auto_home = |model, guard| {
    pick = List.fold(RocList.indices(12), no_place, |found, p| {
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

# --- Hint, undo, dead ends ------------------------------------------------------

## How many moves are legal right now, counting each from/to pair once
## with the default card count a plain `move <from> <to>` would carry.
legal_count : Model -> U64
legal_count = |model| List.fold(RocList.indices(12), 0, |acc, from| acc + List.len(List.keep_if(RocList.indices(13), |to| to != from and move_refusal(model, from, to, 0) == "")))

## A dead end: not won, and nothing can move anywhere.
stuck : Model -> Bool
stuck = |model| !won(model) and legal_count(model) == 0

handle_hint : Model -> Model
handle_hint = |model| {
    if won(model) {
        { ..model, last_msg: "ERROR: deal_won - next escalates" }
    } else if stuck(model) {
        { ..model, last_msg: lose_line(model) }
    } else if hints_left(model) == 0 {
        { ..model, last_msg: "ERROR: hint_limit ${U64.to_str(hint_limit(model))} per deal at level ${U64.to_str(model.level)} - auto is free, or restart/next" }
    } else {
        pick = hint_pick(model)
        from = pick / 13
        to = pick % 13
        card = moved_base(model, from, move_count(model, from, to, 0))
        why =
            if to == home_place {
                "${card_name(card)} goes home"
            } else if to >= 8 {
                "${card_name(card)} parks in a free cell"
            } else if List.is_empty(list_at(model.columns, to)) {
                "${card_name(card)} opens ${place_name(to)}"
            } else {
                "${card_name(card)} fits on ${card_name(top_at(model, to))}"
            }
        charged = { ..model, hints_used: model.hints_used + 1 }
        { ..charged, last_msg: "HINT move ${place_letter(from)} ${place_letter(to)}: ${why} (${U64.to_str(legal_count(model))} legal moves, cost=${U64.to_str(hint_cost(model))} hints_left=${U64.to_str(hints_left(charged))} score=${U64.to_str(score(charged))})" }
    }
}

# The first legal move worth suggesting, encoded `from * 13 + to`:
# home before a fitting column, before an empty column, before parking
# in a free cell. Moving a whole column onto an empty column is never
# suggested; it changes nothing.
hint_pick : Model -> U64
hint_pick = |model| {
    tiered = List.fold(RocList.indices(4), no_place * 13, |found, tier| {
        if found != no_place * 13 {
            found
        } else {
            List.fold(RocList.indices(12), found, |acc, from| List.fold(RocList.indices(13), acc, |inner, to| {
                if inner == no_place * 13 and hint_tier_ok(model, from, to, tier) and move_refusal(model, from, to, 0) == "" {
                    from * 13 + to
                } else {
                    inner
                }
            }))
        }
    })
    if tiered != no_place * 13 {
        tiered
    } else {
        List.fold(RocList.indices(12), tiered, |acc, from| List.fold(RocList.indices(13), acc, |inner, to| {
            if inner == no_place * 13 and to != from and move_refusal(model, from, to, 0) == "" { from * 13 + to } else { inner }
        }))
    }
}

hint_tier_ok : Model, U64, U64, U64 -> Bool
hint_tier_ok = |model, from, to, tier| {
    if tier == 0 {
        to == home_place
    } else if tier == 1 {
        to < 8 and !List.is_empty(list_at(model.columns, to))
    } else if tier == 2 {
        to < 8 and List.is_empty(list_at(model.columns, to)) and !(from < 8 and List.len(list_at(model.columns, from)) == move_count(model, from, to, 0))
    } else {
        from < 8 and to >= 8 and to < 12
    }
}

# Undo reverses the last journalled move. The journal entry
# `N. <cards> from <place> to <place>` carries everything needed, so
# undo works after a restore too and the snapshot format is untouched.
# One `auto` card is one journalled move, so repeated undo walks an
# auto run back card by card; a trailing win entry goes with its move.
handle_undo : Model -> Model
handle_undo = |model| {
    idx = last_move_index(model.journal)
    entry = at_str(model.journal, idx)
    parts = Str.split_on(entry, " from ")
    head = Str.split_on(at_str(parts, 0), ". ")
    places = Str.split_on(at_str(parts, 1), " to ")
    moving = cards_in(at_str(head, 1))
    from = place_from_name(at_str(places, 0))
    to = place_from_name(at_str(places, 1))
    if idx == no_place or List.len(parts) != 2 or List.len(head) != 2 or List.len(places) != 2 or List.is_empty(moving) or from >= 12 or to > 12 or from == to or (from >= 8 and at(model.cells, from - 8) != no_card) or !undo_matches(model, moving, to) {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        lifted =
            if to == home_place {
                { ..model, home: RocList.replace_at(model.home, suit(at(moving, 0)), rank(at(moving, 0))) }
            } else if to >= 8 {
                { ..model, cells: RocList.replace_at(model.cells, to - 8, no_card) }
            } else {
                dest = list_at(model.columns, to)
                { ..model, columns: RocList.replace_at(model.columns, to, List.take_first(dest, List.len(dest) - List.len(moving))) }
            }
        dropped =
            if from >= 8 {
                { ..lifted, cells: RocList.replace_at(lifted.cells, from - 8, at(moving, 0)) }
            } else {
                { ..lifted, columns: RocList.replace_at(lifted.columns, from, List.concat(list_at(lifted.columns, from), moving)) }
            }
        counted = {
            ..dropped,
            moves: if dropped.moves > 0 { dropped.moves - 1 } else { 0 },
            undos_used: dropped.undos_used + 1,
            journal: List.take_first(dropped.journal, idx),
        }
        { ..counted, last_msg: "UNDO ${deck_text(moving)} back to ${place_name(from)} (${U64.to_str(cards_home(counted))}/52 home, cost=10 score=${U64.to_str(score(counted))})" }
    }
}

# The journal index of the last move entry, or no_place when the deal
# has not moved yet.
last_move_index : List(Str) -> U64
last_move_index = |journal| List.fold(RocList.indices(List.len(journal)), no_place, |found, i| if Str.contains(at_str(journal, i), " from ") { i } else { found })

## The moved cards are still where the journal says the move put them.
undo_matches : Model, List(U64), U64 -> Bool
undo_matches = |model, moving, to| {
    if to == home_place {
        List.len(moving) == 1 and at(model.home, suit(at(moving, 0))) == rank(at(moving, 0)) + 1
    } else if to >= 8 {
        List.len(moving) == 1 and at(model.cells, to - 8) == at(moving, 0)
    } else {
        dest = list_at(model.columns, to)
        List.len(dest) >= List.len(moving) and List.drop_first(dest, List.len(dest) - List.len(moving)) == moving
    }
}

place_from_name : Str -> U64
place_from_name = |name| {
    bytes = Str.to_utf8(name)
    col_digit = List.get(bytes, 7) ?? 0
    cell_char = List.get(bytes, 5) ?? 0
    if name == "home" {
        home_place
    } else if Str.starts_with(name, "column ") and col_digit >= 49 and col_digit <= 56 {
        (col_digit - 49).to_u64()
    } else if Str.starts_with(name, "cell ") and cell_char >= 97 and cell_char <= 100 {
        (cell_char - 97).to_u64() + 8
    } else {
        no_place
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
        counted = List.fold(RocList.indices(n - 1), { len: 1, open: Bool.True }, |acc, k| {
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
    empty = List.len(List.keep_if(RocList.indices(8), |i| i != to and List.is_empty(list_at(model.columns, i))))
    (free + 1) * List.fold(RocList.indices(empty), 1, |acc, _| acc * 2)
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

place_letter : U64 -> Str
place_letter = |p| if p < 8 { U64.to_str(p + 1) } else if p < 12 { cell_letter(p - 8) } else { "h" }

# --- Views ---------------------------------------------------------------------

projection : Model -> List(Str)
projection = |model| {
    cells = Str.join_with(List.map(RocList.indices(4), |i| "${cell_letter(i)}:${slot_text(at(model.cells, i))}"), " ")
    home = Str.join_with(List.map(RocList.indices(4), |s| home_text(at(model.home, s), s)), " ")
    cols = List.map(RocList.indices(8), |i| {
        col = list_at(model.columns, i)
        cards = if List.is_empty(col) { "(empty)" } else { deck_text(col) }
        "${U64.to_str(i + 1)}: ${cards}"
    })
    List.concat([goal_line(model), danger_line(model), buttons_line(model), "free cells ${cells}", "home ${home}"], cols)
}

goal_line : Model -> Str
goal_line = |model| "GOAL: build all four home piles ace to king (${U64.to_str(cards_home(model))}/52 home, level ${U64.to_str(model.level)}, hints ${U64.to_str(hints_left(model))} left at ${U64.to_str(hint_cost(model))} each)"

danger_line : Model -> Str
danger_line = |model| {
    free = List.len(List.keep_if(model.cells, |c| c == no_card))
    legal = legal_count(model)
    if won(model) {
        "DANGER: none - deal won, next escalates to level ${U64.to_str(if model.level >= 99 { 99 } else { model.level + 1 })}"
    } else if legal == 0 {
        "DANGER: LOSE - no legal moves; undo, restart, or next eases the level"
    } else if free == 0 {
        "DANGER: no free cells open and only ${U64.to_str(legal)} legal moves - free a cell or the deal can stick"
    } else if legal <= 3 {
        "DANGER: only ${U64.to_str(legal)} legal moves left"
    } else if model.moves > 180 {
        "DANGER: past 180 moves the win grade is capped at C and score keeps draining 2 per move"
    } else {
        # No exact legal-move oracle for free: `hint` is the paid way
        # to be told a move; the table only warns when moves run low.
        "DANGER: keep a free cell open"
    }
}

## The exact commands on offer right now, for the deck buttons, the
## text box and the terminal alike: dead buttons are omitted, so no
## `undo` before a move, no `hint` once spent, and no `auto`/`hint`
## once the deal is won or stuck. Labels are the commands verbatim.
buttons : Model -> List(Str)
buttons = |model| {
    undo_part = if last_move_index(model.journal) != no_place { ["undo"] } else { [] }
    if won(model) or stuck(model) {
        List.concat(undo_part, ["score", "next", "restart", "help", "quit"])
    } else {
        hint_part = if hints_left(model) > 0 { ["hint"] } else { [] }
        List.concat(List.concat(["auto"], undo_part), List.concat(hint_part, ["score", "next", "restart", "help", "quit"]))
    }
}

buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(buttons(model), " | ")}"

## The top card of a home pile holding `h` cards of suit `s`.
home_text : U64, U64 -> Str
home_text = |h, s| if h == 0 { "--" } else { card_name(s * 13 + h - 1) }

slot_text : U64 -> Str
slot_text = |card| if card == no_card { "--" } else { card_name(card) }

status_line : Model -> Str
status_line = |model| {
    free = List.len(List.keep_if(model.cells, |c| c == no_card))
    state = if won(model) { "won" } else if stuck(model) { "stuck" } else { "playing" }
    "FREECELL deal=${U64.to_str(model.deal_no)} level=${U64.to_str(model.level)} moves=${U64.to_str(model.moves)} home=${U64.to_str(cards_home(model))}/52 score=${U64.to_str(score(model))} grade=${grade(model)} hints_left=${U64.to_str(hints_left(model))} restarts=${U64.to_str(model.restarts_used)} free_cells=${U64.to_str(free)} ${state}"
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
    # Default-controls deck: the same state-aware verbatim commands as
    # the Buttons row, so a tap, a text-box entry and a terminal line
    # all run the identical command.
    Ui.render_json(Ui.doc("FreeCell", root, List.map(buttons(model), |b| Ui.action(b, b, b))))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("freecell") },
    { key: "deal", value: num(model.deal_no) },
    { key: "moves", value: num(model.moves) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |c| RocJson.String(if c == no_card { "" } else { card_name(c) }))) },
    { key: "home", value: RocJson.Array(List.map(model.home, num)) },
    { key: "columns", value: RocJson.Array(List.map(model.columns, |c| RocJson.String(deck_text(c)))) },
    { key: "cards_home", value: num(cards_home(model)) },
    { key: "score", value: num(score(model)) },
    { key: "level", value: num(model.level) },
    { key: "hints_used", value: num(model.hints_used) },
    { key: "undos_used", value: num(model.undos_used) },
    { key: "restarts_used", value: num(model.restarts_used) },
    { key: "grade", value: RocJson.String(grade(model)) },
    { key: "legal_moves", value: num(legal_count(model)) },
    { key: "won", value: RocJson.Bool(won(model)) },
    { key: "stuck", value: RocJson.Bool(stuck(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("freecell") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if won(model) { "won" } else if stuck(model) { "stuck" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("Deal ${U64.to_str(model.deal_no)}: ${U64.to_str(cards_home(model))} of 52 cards home in ${U64.to_str(model.moves)} moves") },
        ]),
    },
]), "{}")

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
    { key: "v", value: RocJson.String("FREECELL1") },
    { key: "deal", value: num(model.deal_no) },
    { key: "columns", value: RocJson.Array(List.map(model.columns, |c| RocJson.String(deck_text(c)))) },
    { key: "cells", value: RocJson.Array(List.map(model.cells, |c| RocJson.String(if c == no_card { "" } else { card_name(c) }))) },
    { key: "home", value: RocJson.Array(List.map(model.home, num)) },
    { key: "moves", value: num(model.moves) },
    { key: "level", value: num(model.level) },
    { key: "hints_used", value: num(model.hints_used) },
    { key: "undos_used", value: num(model.undos_used) },
    { key: "restarts_used", value: num(model.restarts_used) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "check", value: RocJson.String(U64.to_str(snapshot_check(model))) },
]), "{}")

## Tamper-evidence over the table and counters (not the message, which
## restore re-formats): a checked snapshot whose table was edited --
## say, 51 cards sent home for a forged win -- no longer matches.
snapshot_check : Model -> U64
snapshot_check = |model| {
    canonical = Str.join_with([
        U64.to_str(model.deal_no),
        Str.join_with(List.map(model.columns, deck_text), ";"),
        Str.join_with(List.map(model.cells, |c| if c == no_card { "" } else { card_name(c) }), ";"),
        Str.join_with(List.map(model.home, U64.to_str), ";"),
        U64.to_str(model.moves),
        U64.to_str(model.level),
        U64.to_str(model.hints_used),
        U64.to_str(model.undos_used),
        U64.to_str(model.restarts_used),
        U64.to_str(model.steps),
        Str.join_with(model.journal, "\n"),
    ], "|")
    List.fold(Str.to_utf8(canonical), 7, |acc, b| (acc * 31 + b.to_u64()) % 1000000007)
}

## A restore refuses any table that does not hold each of the 52 cards
## exactly once, counting the cards that each home pile stands for,
## any checked snapshot whose check does not match, and oversized
## journal entries or messages. A legacy snapshot with no additive
## fields (and no check) still restores, at level 1, no penalties.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "FREECELL1" {
            init(0)
        } else {
            deal_no = RocJson.get_u64_or(obj, "deal", 0)
            column_texts = RocJson.get_strings_or(obj, "columns", [])
            columns = List.map(column_texts, cards_in)
            cell_texts = RocJson.get_strings_or(obj, "cells", [])
            cells = List.map(cell_texts, slot_card)
            home = List.map(RocJson.get_array_or(obj, "home", []), json_num)
            words_ok = List.all(column_texts, |t| List.len(List.keep_if(Str.split_on(t, " "), |w| w != "")) == List.len(cards_in(t)))
            shape_ok = deal_no >= 1 and deal_no <= max_deal and List.len(columns) == 8 and List.len(cells) == 4 and List.len(home) == 4 and List.all(home, |h| h <= 13)
            cells_ok = List.all(List.map_with_index(cells, |c, i| { card: c, text: at_str(cell_texts, i) }), |s| s.card < 52 or s.text == "")
            homed = List.join(List.map(RocList.indices(4), |s| List.map(RocList.indices(at(home, s)), |r| s * 13 + r)))
            held = List.concat(List.concat(List.join(columns), List.keep_if(cells, |c| c < 52)), homed)
            cards_ok = List.len(held) == 52 and distinct(held) == 52
            journal = Panel.journal_read(obj, max_journal)
            raw_msg = RocJson.get_string_or(obj, "last_msg", "READY freecell")
            bounds_ok = List.len(journal) <= max_journal and List.all(journal, |entry| List.len(Str.to_utf8(entry)) <= 120) and List.len(Str.to_utf8(raw_msg)) <= 2000
            restored = {
                deal_no: deal_no,
                columns: columns,
                cells: cells,
                home: home,
                moves: clamp_u64(RocJson.get_u64_or(obj, "moves", 0), 1000000),
                # Additive fields: a legacy snapshot has none of
                # these and restores at level 1 with no penalties.
                level: clamp_level(RocJson.get_u64_or(obj, "level", 1)),
                hints_used: clamp_u64(RocJson.get_u64_or(obj, "hints_used", 0), 10000),
                undos_used: clamp_u64(RocJson.get_u64_or(obj, "undos_used", 0), 10000),
                restarts_used: clamp_u64(RocJson.get_u64_or(obj, "restarts_used", 0), 10000),
                journal: journal,
                steps: clamp_u64(RocJson.get_u64_or(obj, "steps", 0), 1000000),
                last_msg: Line.format_line(raw_msg),
                difficulty: "normal",
            }
            check_text = RocJson.get_string_or(obj, "check", "")
            check_ok = check_text == "" or RocText.digits_u64_or(check_text, 12, 2000000000) == snapshot_check(restored)
            if !shape_ok or !words_ok or !cells_ok or !cards_ok or !bounds_ok or !check_ok {
                init(0)
            } else {
                restored
            }
        }
}

clamp_u64 : U64, U64 -> U64
clamp_u64 = |n, cap| if n > cap { cap } else { n }

clamp_level : U64 -> U64
clamp_level = |n| if n == 0 { 1 } else { clamp_u64(n, 99) }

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

## A table with the given columns, free cells and home piles.
table : List(Str), List(Str), List(U64) -> Model
table = |cols, cells, home| {
    start = init(1)
    {
        ..start,
        columns: List.map(RocList.indices(8), |i| cards_in(at_str(cols, i))),
        cells: List.map(RocList.indices(4), |i| slot_card(at_str(cells, i))),
        home: home,
    }
}

## The model without its message and step count.
quiet : Model -> Model
quiet = |model| { ..model, last_msg: "", steps: 0 }

## Every card is somewhere exactly once.
whole : Model -> Bool
whole = |model| {
    homed = List.join(List.map(RocList.indices(4), |s| List.map(RocList.indices(at(model.home, s)), |r| s * 13 + r)))
    held = List.concat(List.concat(List.join(model.columns), List.keep_if(model.cells, |c| c < 52)), homed)
    List.len(held) == 52 and distinct(held) == 52
}

## A random player: try a random move, keep it when it is legal.
wander : Model, U64, U64 -> Model
wander = |model, rng, n| {
    if n == 0 {
        model
    } else {
        r = Rng.step(rng)
        from = (r / 7) % 12
        to = (r / 131) % 13
        next = run(model, ["move ${place_letter(from)} ${place_letter(to)}"])
        wander(next, r, n - 1)
    }
}

expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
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
    and Str.starts_with(run(m, ["new"]).last_msg, "ERROR: usage new")
    and run(m, ["new"]).deal_no == 11982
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
    and same(run(m, ["shuffle"]), "unknown_command shuffle - try help")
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
    and a.last_msg == "AUTO sent 6 home (6/52, score=588)"
    and run(table(["3H"], ["", "", "", ""], [2, 1, 2, 1]), ["auto"]).last_msg == "AUTO nothing safe to send home - try hint"
    and run(table(["3H"], ["", "", "", ""], [2, 1, 2, 2]), ["auto"]).home == [2, 1, 3, 2]
}

expect {
    piles = ["KC QC JC TC 9C 8C 7C 6C 5C 4C 3C 2C AC", "KD QD JD TD 9D 8D 7D 6D 5D 4D 3D 2D AD", "KH QH JH TH 9H 8H 7H 6H 5H 4H 3H 2H AH", "KS QS JS TS 9S 8S 7S 6S 5S 4S 3S 2S AS"]
    w = run(table(piles, ["", "", "", ""], [0, 0, 0, 0]), ["auto"])
    nearly = table(["KS"], ["", "", "", ""], [13, 13, 13, 12])
    last = run(nearly, ["move 1 h"])
    won(w) and w.last_msg == "WON deal 1 in 52 moves score=5596 grade=S level=1 - next escalates"
    and won(last) and last.last_msg == "WON deal 1 in 1 moves score=5698 grade=S level=1 - next escalates"
    and run(last, ["move 1 h"]).last_msg == "ERROR: deal_won"
    and Str.contains(records(last), "\"outcome\":\"won\"")
}

# Random play keeps every card on the table exactly once, and snapshots
# round-trip and refuse a table that is not whole.
expect {
    wandered = wander(init(42), 7, 400)
    restore(snapshot(wandered)) == wandered
    and whole(wandered)
    and wandered.moves > 0
}

expect {
    m = run(init(5), ["move 1 a", "move 2 b"])
    doubled = { ..m, cells: RocList.replace_at(m.cells, 2, at(m.cells, 0)) }
    List.all([init(5), m, run(m, ["restart"]), run(m, ["auto"])], |s| restore(snapshot(s)) == s)
    and restore(snapshot(doubled)) == init(0)
    and restore(snapshot({ ..m, home: [1, 0, 0, 0] })) == init(0)
    and restore("junk") == init(0)
}

# Hint names a legal move, home first, and changes nothing; the text
# aliases tip/a/next are the same commands as hint/auto/new, and score
# is 100 per card home less 2 per move.
expect {
    m = table(["5H", "6S", "AC", "6H"], ["", "", "", ""], [0, 0, 0, 0])
    h = run(m, ["hint"])
    Str.starts_with(h.last_msg, "HINT move 3 h: AC goes home")
    and h.hints_used == 1 and quiet({ ..h, hints_used: 0 }) == quiet(m)
    and run(m, ["tip"]).last_msg == h.last_msg
    and run(m, ["a"]).home == run(m, ["auto"]).home
    and run(m, ["next"]).deal_no == 2
    and run(m, ["next"]).columns == run(m, ["new 2"]).columns
    and run(m, ["score"]).last_msg == "SCORE 0 deal=1 level=1 home=0/52 moves=0 hints_left=3 restarts=0 grade=- playing"
    and score(run(m, ["move 3 h"])) == 98
    and Str.starts_with(run(table(["5H", "6S"], ["KS", "KH", "KD", "KC"], [0, 0, 0, 0]), ["hint"]).last_msg, "HINT move 1 2: 5H fits on 6S")
}

# Undo reverses the last journalled move exactly: a single card, a
# supermove run, a card sent home, and one card of an auto run. The
# alias u is undo, and a fresh deal has nothing to undo.
expect {
    m = init(1)
    moved = run(m, ["move 1 a"])
    back = run(moved, ["undo"])
    run6 = table(["6D 5S 4H", "7C"], ["", "", "", ""], [0, 0, 0, 0])
    homed = table(["AC"], ["", "", "", ""], [0, 0, 0, 0])
    autoed = run(table(["AC", "2C", "2D AD", "3D", "2H", "3H"], ["AH", "", "", ""], [0, 0, 0, 0]), ["auto"])
    quiet({ ..back, undos_used: 0 }) == quiet(m) and back.undos_used == 1
    and Str.starts_with(back.last_msg, "UNDO ")
    and quiet(run(moved, ["u"])) == quiet(back)
    and run(moved, ["u"]).last_msg == back.last_msg
    and run(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and quiet(run(m, ["undo"])) == quiet(m)
    and quiet({ ..run(run(run6, ["move 1 2"]), ["undo"]), undos_used: 0 }) == quiet(run6)
    and quiet({ ..run(run(homed, ["move 1 h"]), ["undo"]), undos_used: 0 }) == quiet(homed)
    and cards_home(run(autoed, ["undo"])) == 5
    and run(autoed, ["undo"]).moves == 5
}

# Terminal dead end: filling the last free cell with no fit anywhere is
# announced as STUCK, recorded as stuck, and undo rescues the table. The
# 8D under the KH matters: without it the move would empty column 1, and
# an empty column takes any card, so the table would not be stuck. Every
# exposed card is red and none is an ace, so nothing fits or goes home.
expect {
    m = table(["8D KH", "KD", "QH", "QD", "JH", "JD", "TH", "TD"], ["9H", "9D", "8H", ""], [0, 0, 0, 0])
    dead = run(m, ["move 1 d"])
    stuck(dead)
    and legal_count(dead) == 0
    and Str.starts_with(dead.last_msg, "LOSE deal 1 STUCK: no legal moves, 0/52 home in 1 moves score=0 grade=F")
    and Str.starts_with(run(dead, ["hint"]).last_msg, "LOSE deal 1 STUCK: no legal moves")
    and Str.contains(records(dead), "\"outcome\":\"stuck\"")
    and Str.contains(status_line(dead), "score=0")
    and Str.contains(status_line(dead), "stuck")
    and quiet({ ..run(dead, ["undo"]), undos_used: 0 }) == quiet(m)
    and !stuck(run(dead, ["undo"]))
    and run(dead, ["restart"]).moves == 0
}

# Terminal win: the last king home wins with its score, hint refuses,
# undo takes the win back, and a quarter of the deck home is announced.
expect {
    nearly = table(["KS"], ["", "", "", ""], [13, 13, 13, 12])
    w = run(nearly, ["move 1 h"])
    back = run(w, ["undo"])
    quarter = run(table(["KC", "5H", "6S"], ["", "", "", ""], [12, 0, 0, 0]), ["move 1 h"])
    won(w)
    and score(w) == 5698
    and Str.starts_with(run(w, ["hint"]).last_msg, "ERROR: deal_won")
    and !won(back)
    and list_at(back.columns, 0) == cards_in("KS")
    and back.home == [13, 13, 13, 12]
    and back.moves == 0
    and quarter.last_msg == "MOVED KC to home - 13/52 home, score=1298"
}

# The view offers undo/hint/auto buttons, and hint/undo add no model
# state: snapshots of hinted and undone tables still round-trip.
expect {
    m = run(init(3), ["move 1 a"])
    v = view(run(m, ["hint"]))
    Str.contains(v, "undo")
    and Str.contains(v, "hint")
    and Str.contains(v, "auto")
    and restore(snapshot(run(m, ["undo"]))) == run(m, ["undo"])
    and restore(snapshot(run(m, ["hint"]))) == run(m, ["hint"])
}

# Legacy capitalised labels still work as typed aliases, commands
# ignore case, aliases and the
# bare compact move drive the same commands, and stray extra words or
# an explicit zero count are refused instead of silently ignored.
expect {
    m = init(1)
    moved = run(m, ["move 1 a"])
    run(m, ["Send safe cards home"]).last_msg == run(m, ["auto"]).last_msg
    and quiet(run(moved, ["Undo last move"])) == quiet(run(moved, ["undo"]))
    and run(m, ["HINT"]).hints_used == 1
    and Str.starts_with(run(m, ["Score"]).last_msg, "SCORE ")
    and run(m, ["Next Deal"]).deal_no == 2 and run(m, ["Next Deal"]).level == 1
    and run(moved, ["Restart Deal"]).moves == 0
    and Str.contains(run(m, ["HELP"]).last_msg, "GOAL:")
    and Str.contains(run(m, ["help"]).last_msg, "DANGER:")
    and run(m, ["Quit"]).last_msg == "BYE freecell"
    and run(m, ["MOVE 1 A"]).cells == moved.cells
    and run(m, ["1a"]).cells == moved.cells
    and run(m, ["mv 1 a"]).cells == moved.cells
    and run(m, ["status"]).last_msg == run(m, ["score"]).last_msg
    and run(moved, ["reset"]).moves == 0
    and Str.starts_with(run(m, ["auto junk"]).last_msg, "ERROR: usage auto")
    and quiet(run(m, ["auto junk"])) == quiet(m)
    and run(m, ["move 1 a 0"]).last_msg == "ERROR: invalid_count"
    and Str.starts_with(run(m, ["move 1 a 1 junk"]).last_msg, "ERROR: usage move")
    and Str.starts_with(run(m, ["new 5 junk"]).last_msg, "ERROR: usage new/next")
    and Str.contains(view(m), "GOAL:")
    and Str.contains(view(m), "DANGER:")
    and Str.contains(view(m), "Buttons: auto | hint | score | next | restart | help | quit")
}

# Hints are limited and costly, undo costs 10 and never refunds the
# penalties, and restart preserves level and both penalty counts.
expect {
    m = table(["5H", "6S", "AC", "6H"], ["", "", "", ""], [0, 0, 0, 0])
    hinted = run(m, ["hint", "hint", "hint"])
    homed = run(hinted, ["move 3 h"])
    back = run(homed, ["undo"])
    again = run(back, ["move 3 h"])
    hinted.hints_used == 3 and hints_left(hinted) == 0
    and Str.starts_with(run(hinted, ["hint"]).last_msg, "ERROR: hint_limit 3")
    and run(hinted, ["hint"]).hints_used == 3
    and score(homed) == 23
    and back.moves == 0 and back.undos_used == 1 and cards_home(back) == 0
    and score(again) == 13
    and run(hinted, ["restart"]).hints_used == 3
    and run(back, ["restart"]).undos_used == 1
    and run(hinted, ["restart"]).level == 1
}

# Win and lose played to completion: each win grades S and `next`
# escalates level, hint limit and hint cost, while a seed pick with
# `new <deal>` preserves the level; the loss grades F, refuses
# move/auto/hint as LOSE, `next` eases the level, and restart retries.
expect {
    w = run(table(["KS"], ["", "", "", ""], [13, 13, 13, 12]), ["move 1 h"])
    level2 = run(w, ["next"])
    w2 = run({ ..table(["KS"], ["", "", "", ""], [13, 13, 13, 12]), level: 2, deal_no: 2 }, ["move 1 h"])
    level3 = run(w2, ["next"])
    dead = run(table(["8D KH", "KD", "QH", "QD", "JH", "JD", "TH", "TD"], ["9H", "9D", "8H", ""], [0, 0, 0, 0]), ["move 1 d"])
    won(w) and grade(w) == "S"
    and level2.deal_no == 2 and level2.level == 2 and hint_limit(level2) == 2
    and won(w2) and level3.deal_no == 3 and level3.level == 3 and hint_limit(level3) == 1
    and Str.contains(run(level3, ["hint"]).last_msg, "cost=75")
    and run(level3, ["new 7"]).level == 3 and run(level3, ["new 7"]).deal_no == 7
    and stuck(dead) and grade(dead) == "F"
    and Str.starts_with(run(dead, ["auto"]).last_msg, "LOSE deal 1")
    and Str.starts_with(run(dead, ["move 2 a"]).last_msg, "LOSE deal 1")
    and Str.contains(run(dead, ["score"]).last_msg, "LOSE")
    and run(dead, ["restart"]).moves == 0 and !stuck(run(dead, ["restart"]))
    and run(dead, ["next"]).deal_no == 2 and run(dead, ["next"]).level == 1
    and run({ ..dead, level: 3 }, ["next"]).level == 2
    and Str.starts_with(run({ ..dead, level: 3 }, ["next"]).last_msg, "NOTICE lost:")
}

# A legacy snapshot with no level/hints/undos fields restores at level
# 1 with no penalties (and an absurd move count is clamped), the new
# fields round-trip, and a crafted journal cannot make undo overwrite
# an occupied free cell and lose its card.
expect {
    legacy = restore("{\"v\":\"FREECELL1\",\"deal\":1,\"columns\":[\"KC QC JC TC 9C 8C 7C 6C 5C 4C 3C 2C AC\",\"KD QD JD TD 9D 8D 7D 6D 5D 4D 3D 2D AD\",\"KH QH JH TH 9H 8H 7H 6H 5H 4H 3H 2H AH\",\"KS QS JS TS 9S 8S 7S 6S 5S 4S 3S 2S AS\",\"\",\"\",\"\",\"\"],\"cells\":[\"\",\"\",\"\",\"\"],\"home\":[0,0,0,0],\"moves\":999999999999,\"journal\":[\"deal 1\"],\"steps\":0,\"last_msg\":\"DEAL 1\"}")
    charged = { ..run(init(3), ["hint", "move 1 a", "undo"]), level: 2 }
    crafted = { ..table(["5H"], ["9H", "KH", "", ""], [0, 0, 0, 0]), moves: 1, journal: ["deal 1", "1. KH from cell a to cell b"] }
    legacy.level == 1 and legacy.hints_used == 0 and legacy.undos_used == 0
    and legacy.moves == 1000000 and whole(legacy)
    and restore(snapshot(charged)) == charged
    and run(crafted, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and run(crafted, ["undo"]).cells == crafted.cells
}

# Buttons are state-aware and verbatim: a fresh deal offers no dead
# `undo`, a moved deal does, spent hints drop out, and won/stuck deals
# offer only the way out. Every offered button is an accepted command,
# and the stdio view carries the same row as the deck.
expect {
    fresh = init(1)
    moved = run(fresh, ["move 1 a"])
    spent = run(table(["5H", "6S", "AC", "6H"], ["", "", "", ""], [0, 0, 0, 0]), ["hint", "hint", "hint"])
    w = run(table(["KS"], ["", "", "", ""], [13, 13, 13, 12]), ["move 1 h"])
    dead = run(table(["8D KH", "KD", "QH", "QD", "JH", "JD", "TH", "TD"], ["9H", "9D", "8H", ""], [0, 0, 0, 0]), ["move 1 d"])
    buttons(fresh) == ["auto", "hint", "score", "next", "restart", "help", "quit"]
    and buttons_line(moved) == "Buttons: auto | undo | hint | score | next | restart | help | quit"
    and !List.contains(buttons(spent), "hint")
    and buttons(w) == ["undo", "score", "next", "restart", "help", "quit"]
    and buttons(dead) == ["undo", "score", "next", "restart", "help", "quit"]
    and List.all(buttons(moved), |b| !Str.contains(run(moved, [b]).last_msg, "unknown_command"))
    and Str.contains(stdio_view(moved), buttons_line(moved))
    and Str.contains(view(w), buttons_line(w))
}

# Junk is loud and changes nothing at all, steps included: empty
# input, unknown commands, stray words and illegal moves. Read-only
# commands also leave steps alone; a real move advances them.
expect {
    m = run(init(1), ["move 1 a"])
    same = |r| { ..r, last_msg: "" } == { ..m, last_msg: "" }
    same(run(m, [""]))
    and same(run(m, ["   "]))
    and Str.starts_with(run(m, [""]).last_msg, "ERROR: empty_command")
    and same(run(m, ["frobnicate"]))
    and same(run(m, ["auto junk"]))
    and same(run(m, ["move 1 a"]))
    and same(run(m, ["help"]))
    and same(run(m, ["score"]))
    and same(run(m, ["quit"]))
    and run(m, ["move 2 b"]).steps == m.steps + 1
}

# Anti-farm progression: abandoning, seed-picking and restarting all
# keep level and penalties, a played restart charges 50, and only a
# win (escalate) or a loss (ease) clears the counts.
expect {
    m = { ..run(table(["5H", "6S", "AC", "6H"], ["", "", "", ""], [0, 0, 0, 0]), ["hint", "move 3 h", "undo"]), level: 2 }
    abandoned = run(m, ["next"])
    picked = run(m, ["new 7"])
    replayed = run(m, ["new 1"])
    restarted_m = run(m, ["restart"])
    m.hints_used == 1 and m.undos_used == 1
    and abandoned.level == 2 and abandoned.hints_used == 1 and abandoned.undos_used == 1
    and Str.starts_with(abandoned.last_msg, "NOTICE abandoned")
    and picked.deal_no == 7 and picked.level == 2 and picked.hints_used == 1 and picked.restarts_used == 0
    and replayed.restarts_used == 1
    and restarted_m.restarts_used == 1 and restarted_m.hints_used == 1 and restarted_m.moves == 0
    and score({ ..restarted_m, home: [1, 0, 0, 0] }) == 0
    and run(init(1), ["restart"]).restarts_used == 0
}

# Grades span S-F and penalties weigh on a win: five restarts turn a
# one-move S into a B, a stuck deal with 26 home grades E and one
# with 39 home grades D.
expect {
    w = run(table(["KS"], ["", "", "", ""], [13, 13, 13, 12]), ["move 1 h"])
    e = table(["KH", "QH", "JH", "TH", "9H", "8H", "7H", "6H"], ["KD", "QD", "JD", "TD"], [13, 13, 0, 0])
    d = table(["KS", "QS", "JS", "TS", "9S", "8S", "7S", "6S"], ["5S", "4S", "3S", "2S"], [13, 13, 13, 0])
    grade(w) == "S"
    and grade({ ..w, restarts_used: 5 }) == "B"
    and stuck(e) and grade(e) == "E"
    and stuck(d) and grade(d) == "D"
}

# Checked snapshots refuse tampering while legacy ones still restore:
# the same near-win table with a wrong check is rejected, without a
# check it is a legacy save, and restarts round-trip in new saves.
expect {
    near = "{\"v\":\"FREECELL1\",\"deal\":1,\"columns\":[\"KS\",\"\",\"\",\"\",\"\",\"\",\"\",\"\"],\"cells\":[\"\",\"\",\"\",\"\"],\"home\":[13,13,13,12],\"moves\":0,\"journal\":[\"deal 1\"],\"steps\":0,\"last_msg\":\"DEAL 1\"}"
    forged = "{\"v\":\"FREECELL1\",\"deal\":1,\"columns\":[\"KS\",\"\",\"\",\"\",\"\",\"\",\"\",\"\"],\"cells\":[\"\",\"\",\"\",\"\"],\"home\":[13,13,13,12],\"moves\":0,\"level\":1,\"hints_used\":0,\"undos_used\":0,\"restarts_used\":0,\"journal\":[\"deal 1\"],\"steps\":0,\"last_msg\":\"DEAL 1\",\"check\":\"123\"}"
    charged = { ..run(init(3), ["move 1 a", "restart"]), level: 2 }
    restore(forged) == init(0)
    and cards_home(restore(near)) == 51
    and restore(near).restarts_used == 0
    and charged.restarts_used == 1
    and restore(snapshot(charged)) == charged
    and Str.contains(snapshot(charged), "\"check\"")
    and Str.contains(records(charged), "\"restarts_used\":1")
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
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
