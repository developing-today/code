# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Pure Roc Klondike solitaire game logic (`Model`, seeded `id-cards` deal,
# moves, and snapshots) with zero FFI exports or Roc host ABI shims.
# Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

import lib.RocJson
import cards.Cards
import rng.Rng
import lib.RocText
import lib.RocList
import primitives.Cohort

# Patience: a one-player game of Klondike-style solitaire with a seeded deal.
#
# Fifty-two cards are shuffled by the shared id-cards deal, seeded by the host,
# so every peer deals the same layout. Seven columns get one to seven cards
# with only the last card of each face up; the other twenty-four start in
# the stock. A draw turns the top stock card onto the waste, one at a time,
# and once the stock is empty the next draw turns the waste back over into
# the stock, as many times as the player likes. A column takes a card one
# rank lower and of the other colour than its last card, and an empty column
# takes only a king; a run of face-up cards moves together from the first
# card that fits. Each foundation builds one suit up from the ace. When a
# column's last face-up card leaves, the card under it turns face up. The
# game is won once all fifty-two cards are on the foundations.
#
# Face-down cards are hidden from every view and record; only the snapshot
# holds them, so a game can be checkpointed and resumed.
#
# Inputs: "draw" (or "d"), a move written as from>to where from is w (the
# waste) or a column 1-7 and to is f (the foundations) or a column ("w>3",
# "6>f", "4>7"), "auto" to send every card that can go to the foundations,
# clicks (on [draw]; on the waste or a column to pick it, then on the
# foundations or a column to move it there; on the picked pile again to
# send its card home), and "reset".

Model : {
    difficulty : Str,
    seed : U64,
    stock : List(U64),
    waste : List(U64),
    found : List(U64),
    tab : List(List(U64)),
    down : List(U64),
    moves : U64,
    passes : U64,
    picked : Str,
    hints : U64,
    prev : Str,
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
}

## No such card.
none_card : U64
none_card = 99

## No such column.
none_column : U64
none_column = 99

columns : List(U64)
columns = [0, 1, 2, 3, 4, 5, 6]

suits : List(U64)
suits = [0, 1, 2, 3]

## Where a card may come from, in the order "auto" tries them.
sources : List(Str)
sources = ["w", "1", "2", "3", "4", "5", "6", "7"]

rank_letters : List(Str)
rank_letters = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"]

suit_letters : List(Str)
suit_letters = ["S", "H", "D", "C"]

init : U64 -> Model
init = |seed| {
    dealt = Cards.shuffle(Rng.initialize(seed)).deck
    tab = List.map(columns, |c| List.sublist(dealt, { start: c * (c + 1) / 2, len: c + 1 }))
    { difficulty: "normal", seed: seed, stock: List.drop_first(dealt, 28), waste: [], found: [0, 0, 0, 0], tab: tab, down: columns, moves: 0, passes: 0, picked: "", hints: 0, prev: "" }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(model.seed)
    } else if trimmed == "next" {
        if is_won(model) { init(model.seed + 1) } else { model }
    } else if is_won(model) {
        model
    } else {
        result = match RocJson.decode(trimmed) {
            Ok(doc) => click(model, click_target(doc))
            Err(_) => command(model, trimmed)
        }
        if result.moves != model.moves and trimmed != "undo" {
            { ..result, prev: snapshot({ ..model, prev: "", picked: "" }) }
        } else {
            result
        }
    }
}

## A typed input; anything that is not a legal command is ignored.
command : Model, Str -> Model
command = |model, text| {
    if text == "hint" {
        hint_move(model)
    } else if text == "undo" {
        undo_move(model)
    } else if text == "draw" or text == "d" {
        draw_card(model)
    } else if text == "auto" {
        auto_play(model)
    } else {
        parts = Str.split_on(text, ">")
        if List.len(parts) == 2 {
            match try_move(model, part(parts, 0), part(parts, 1)) {
                Ok(next) => next
                Err(_) => model
            }
        } else {
            model
        }
    }
}

## A click on a pile: the first picks it, a second click on another pile
## moves the picked card (or run) there, and a second click on the same pile
## sends its card to the foundations. A click that moves nothing picks the
## clicked pile if it has a card, and drops the pick otherwise.
click : Model, Str -> Model
click = |model, target| {
    cleared = { ..model, picked: "" }
    chosen = { ..model, picked: target }
    if target == "" {
        model
    } else if target == "draw" {
        draw_card(model)
    } else if model.picked == target {
        match to_foundation(model, target) {
            Ok(next) => next
            Err(_) => cleared
        }
    } else {
        attempt = if model.picked == "" { Err(Illegal) } else { try_move(model, model.picked, target) }
        match attempt {
            Ok(next) => next
            Err(_) => if source_top(model, target) == none_card { cleared } else { chosen }
        }
    }
}

## Turn the top stock card onto the waste, or the waste back into the stock
## once the stock is empty.
draw_card : Model -> Model
draw_card = |model|
    match List.last(model.stock) {
        Ok(card) => counted({ ..model, stock: List.drop_last(model.stock, 1), waste: List.append(model.waste, card) })
        Err(_) =>
            if List.is_empty(model.waste) {
                model
            } else {
                more = if model.passes < 9999 { model.passes + 1 } else { model.passes }
                counted({ ..model, stock: reversed(model.waste), waste: [], passes: more })
            }
    }

## Send cards to the foundations until none can go.
auto_play : Model -> Model
auto_play = |model| {
    step = List.fold(
        sources,
        Err(Illegal),
        |sofar, src|
            match sofar {
                Ok(next) => Ok(next)
                Err(_) => to_foundation(model, src)
            },
    )
    match step {
        Ok(next) => auto_play(next)
        Err(_) => model
    }
}

try_move : Model, Str, Str -> Try(Model, [Illegal])
try_move = |model, src, dst| {
    si = col_index(src)
    di = col_index(dst)
    if dst == "f" {
        to_foundation(model, src)
    } else if di == none_column {
        Err(Illegal)
    } else if src == "w" {
        waste_to(model, di)
    } else if si == none_column or si == di {
        Err(Illegal)
    } else {
        pile_to(model, si, di)
    }
}

to_foundation : Model, Str -> Try(Model, [Illegal])
to_foundation = |model, src| {
    card = source_top(model, src)
    if card == none_card {
        Err(Illegal)
    } else if at(model.found, suit_of(card)) + 1 != rank_of(card) {
        Err(Illegal)
    } else {
        ci = col_index(src)
        from_waste = { ..model, waste: List.drop_last(model.waste, 1) }
        from_pile = take_from(model, ci, List.drop_last(pile_at(model, ci), 1))
        taken = if src == "w" { from_waste } else { from_pile }
        Ok(counted({ ..taken, found: RocList.replace_at(taken.found, suit_of(card), rank_of(card)) }))
    }
}

waste_to : Model, U64 -> Try(Model, [Illegal])
waste_to = |model, di| {
    card = last_or_none(model.waste)
    target = pile_at(model, di)
    if card == none_card {
        Err(Illegal)
    } else if !fits(card, target) {
        Err(Illegal)
    } else {
        Ok(counted({ ..model, waste: List.drop_last(model.waste, 1), tab: set_pile(model.tab, di, List.append(target, card)) }))
    }
}

## Move the run that starts at the first face-up card that fits.
pile_to : Model, U64, U64 -> Try(Model, [Illegal])
pile_to = |model, si, di| {
    source = pile_at(model, si)
    target = pile_at(model, di)
    face_up = List.drop_first(List.map_with_index(source, |_c, i| i), at(model.down, si))
    match List.first(List.keep_if(face_up, |i| fits(at(source, i), target))) {
        Ok(i) => {
            shifted = take_from(model, si, List.take_first(source, i))
            Ok(counted({ ..shifted, tab: set_pile(shifted.tab, di, List.concat(target, List.drop_first(source, i))) }))
        }
        Err(_) => Err(Illegal)
    }
}

## Leave `left` in column `ci`, turning up its last card if all that is left
## is face down.
take_from : Model, U64, List(U64) -> Model
take_from = |model, ci, left| {
    hidden = at(model.down, ci)
    flipped = if hidden > 0 and List.len(left) == hidden { hidden - 1 } else { hidden }
    { ..model, tab: set_pile(model.tab, ci, left), down: RocList.replace_at(model.down, ci, flipped) }
}

## Count a move and drop any pick.
counted : Model -> Model
counted = |model| {
    more = if model.moves < 99999 { model.moves + 1 } else { model.moves }
    { ..model, moves: more, picked: "" }
}

## Live arcade score: cards home pay, moves/passes/hints cost, win bonus.
score : Model -> I64
score = |model| {
    bonus = if is_won(model) { 500 } else { 0 }
    (home_count(model) * 100).to_i64_wrap() - model.moves.to_i64_wrap() - (model.passes * 20).to_i64_wrap() - (model.hints * 150).to_i64_wrap() + bonus
}

grade : Model -> Str
grade = |model| if model.hints == 0 { "S" } else if model.hints <= 2 { "A" } else if model.hints <= 5 { "B" } else { "C" }

## Hint picks the first pile with a legal move (foundation first, then a
## column move, else the stock) for 150 points; it moves nothing itself.
hint_move : Model -> Model
hint_move = |model| {
    dests = List.concat(["f"], List.map(columns, |c| (c + 1).to_str()))
    pairs = List.join_map(sources, |src| List.map(dests, |dst| { src: src, dst: dst }))
    legal = List.keep_if(pairs, |pair| match try_move(model, pair.src, pair.dst) { Ok(_) => Bool.True Err(_) => Bool.False })
    match List.first(legal) {
        Ok(pair) => { ..model, picked: pair.src, hints: model.hints + 1 }
        Err(_) => { ..model, picked: "", hints: model.hints + 1 }
    }
}

## Undo takes back the last counted move (one level).
undo_move : Model -> Model
undo_move = |model|
    if model.prev == "" {
        model
    } else {
        restored = restore(model.prev)
        { ..restored, prev: "", hints: model.hints }
    }

fits : U64, List(U64) -> Bool
fits = |card, pile|
    match List.last(pile) {
        Ok(top) => rank_of(card) + 1 == rank_of(top) and is_red(card) != is_red(top)
        Err(_) => rank_of(card) == 13
    }

is_won : Model -> Bool
is_won = |model| home_count(model) == 52

home_count : Model -> U64
home_count = |model| List.fold(model.found, 0, |acc, n| acc + n)

## The cards 0-51 follow the shared deck: suit is card / 13 (spades, hearts,
## diamonds, clubs) and rank is card % 13 + 1.
suit_of : U64 -> U64
suit_of = |card| Cards.suit(card)

rank_of : U64 -> U64
rank_of = |card| Cards.rank(card)

is_red : U64 -> Bool
is_red = |card| Cards.is_red(card)

card_text : U64 -> Str
card_text = |card| "${letter(rank_letters, card % 13)}${letter(suit_letters, card / 13)}"

letter : List(Str), U64 -> Str
letter = |names, index|
    match List.get(names, index) {
        Ok(text) => text
        Err(_) => "?"
    }

## Column "1"-"7" as 0-6; none_column for anything else.
col_index : Str -> U64
col_index = |name|
    match U64.from_str(name) {
        Ok(n) => if n >= 1 and n <= 7 and List.len(Str.to_utf8(name)) == 1 { n - 1 } else { none_column }
        Err(_) => none_column
    }

## The card a source would give up: the waste's top or a column's last card.
source_top : Model, Str -> U64
source_top = |model, src| {
    ci = col_index(src)
    if src == "w" {
        last_or_none(model.waste)
    } else if ci == none_column {
        none_card
    } else {
        last_or_none(pile_at(model, ci))
    }
}

last_or_none : List(U64) -> U64
last_or_none = |pile|
    match List.last(pile) {
        Ok(card) => card
        Err(_) => none_card
    }

pile_at : Model, U64 -> List(U64)
pile_at = |model, index|
    match List.get(model.tab, index) {
        Ok(pile) => pile
        Err(_) => []
    }

set_pile : List(List(U64)), U64, List(U64) -> List(List(U64))
set_pile = |tab, index, pile|
    match List.set(tab, index, pile) {
        Ok(updated) => updated
        Err(_) => tab
    }

reversed : List(U64) -> List(U64)
reversed = |cards| List.fold(cards, [], |acc, card| List.prepend(acc, card))

part : List(Str), U64 -> Str
part = |parts, index|
    match List.get(parts, index) {
        Ok(text) => text
        Err(_) => ""
    }

## What a primary click hits: "draw" on the button (row 0, columns 0-5),
## "w" on the waste (row 0, columns 16-23), "f" on the foundations (row 1),
## or a column "1"-"7" on the tableau rows (four columns a pile). Only the
## click-classified primary `release` counts.
click_target : RocJson -> Str
click_target = |doc| {
    is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
    is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    x = RocJson.get_number_u64_or(doc, "x", 255)
    y = RocJson.get_number_u64_or(doc, "y", 255)
    column = x / 4 + 1
    if !is_click {
        ""
    } else if y == 0 and x <= 5 {
        "draw"
    } else if y == 0 and x >= 16 and x <= 23 {
        "w"
    } else if y == 1 and x <= 16 {
        "f"
    } else if y >= 2 and y < 255 and column <= 7 {
        column.to_str()
    } else {
        ""
    }
}

view : Model -> Str
view = |model| {
    waste_top = last_or_none(model.waste)
    shown = if waste_top == none_card { "--" } else { card_text(waste_top) }
    row0 = "[draw] stock ${RocText.zero_pad(List.len(model.stock), 2)} waste ${shown}"
    row1 = "found ${Str.join_with(List.map(suits, |s| found_text(model, s)), " ")}"
    header = " 1   2   3   4   5   6   7"
    height = List.fold(model.tab, 0, |acc, pile| if List.len(pile) > acc { List.len(pile) } else { acc })
    rows = List.map_with_index(List.repeat("", height), |_z, r| row_text(model, r))
    hidden = List.fold(model.down, List.len(model.stock), |acc, d| acc + d)
    pick = if model.picked == "" { "" } else { " picked ${model.picked}" }
    status = if is_won(model) {
        "won in ${model.moves.to_str()} moves score ${score(model).to_str()} grade ${grade(model)} - next deals again"
    } else {
        "moves ${model.moves.to_str()} passes ${model.passes.to_str()} hidden ${hidden.to_str()} score ${score(model).to_str()}${pick}"
    }
    Str.join_with(List.concat([row0, row1, header], List.concat(rows, [status, "[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"])), "\n")
}

found_text : Model, U64 -> Str
found_text = |model, suit| {
    count = at(model.found, suit)
    if count > 0 { card_text(suit * 13 + count - 1) } else { "--" }
}

row_text : Model, U64 -> Str
row_text = |model, r| {
    line = List.fold(columns, "", |acc, c| "${acc}${cell(model, c, r)}")
    RocText.text_of(trim_end(Str.to_utf8(line)))
}

cell : Model, U64, U64 -> Str
cell = |model, c, r|
    match List.get(pile_at(model, c), r) {
        Ok(card) => if r < at(model.down, c) { " ## " } else { " ${card_text(card)} " }
        Err(_) => "    "
    }

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Face-down cards appear only as a count.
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
id_raw_records = |model| {
    home = home_count(model)
    won = is_won(model)
    waste_top = last_or_none(model.waste)
    shown = if waste_top == none_card { "" } else { card_text(waste_top) }
    outcome = if won { "won" } else { "in_progress" }
    summary = if won {
        "Won in ${model.moves.to_str()} moves"
    } else {
        "In progress (${home.to_str()} of 52 cards home)"
    }
    piles = List.map(
        columns,
        |c| {
            hidden = at(model.down, c)
            up = List.map(List.drop_first(pile_at(model, c), hidden), |card| RocJson.String(card_text(card)))
            RocJson.Object([{ key: "hidden", value: RocJson.Number(hidden.to_str()) }, { key: "up", value: RocJson.Array(up) }])
        },
    )
    homes = List.map(suits, |s| { key: letter(suit_letters, s), value: RocJson.Number(at(model.found, s).to_str()) })
    encode_or_crash(
        RocJson.Object([
            { key: "stock", value: RocJson.Number(List.len(model.stock).to_str()) },
            { key: "waste", value: RocJson.String(shown) },
            { key: "foundations", value: RocJson.Object(homes) },
            { key: "columns", value: RocJson.Array(piles) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "moves", value: RocJson.Number(model.moves.to_str()) },
            { key: "passes", value: RocJson.Number(model.passes.to_str()) },
            { key: "picked", value: RocJson.String(model.picked) },
            { key: "won", value: RocJson.Bool(won) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("patience") },
                    { key: "result_kind", value: RocJson.String("solo") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is the seed (20 digits), the moves (5), the passes (4), the
## picked pile (- for none), the foundations (2 digits a suit), the face-down
## count of each column (1 digit each), then the stock, the waste and the
## seven columns, each as two-digit cards (bottom first), split by "/".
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
id_raw_snapshot = |model| {
    sel = if model.picked == "" { "-" } else { model.picked }
    homes = List.fold(model.found, "", |acc, f| "${acc}${RocText.zero_pad(f, 2)}")
    hidden = List.fold(model.down, "", |acc, d| "${acc}${d.to_str()}")
    piles = List.concat([model.stock, model.waste], model.tab)
    body = Str.join_with(List.map(piles, cards_text), "/")
    base = "${RocText.zero_pad(model.seed, 20)}${RocText.zero_pad(model.moves, 5)}${RocText.zero_pad(model.passes, 4)}${sel}${homes}${hidden}${body}"
    if model.hints == 0 and model.prev == "" { base } else { "${base}h${model.hints.to_str()}p${model.prev}" }
}

cards_text : List(U64) -> Str
cards_text = |pile| List.fold(pile, "", |acc, card| "${acc}${RocText.zero_pad(card, 2)}")

## A snapshot is only taken back if play could leave it: every card exactly
## once across the piles and the foundations, foundations no higher than
## kings, no more face-down cards in a column than it was dealt and fewer
## than it holds, face-up runs that step down in alternating colours, and a
## pick only of a pile with a card. Anything else restores a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    p_parts = Str.split_on(raw, "p")
    left = part(p_parts, 0)
    prev = Str.join_with(List.drop_first(p_parts, 1), "p")
    h_parts = Str.split_on(left, "h")
    text = part(h_parts, 0)
    hints = match U64.from_str(part(h_parts, 1)) { Ok(n) => n Err(_) => 0 }
    parts = Str.split_on(text, "/")
    first = Str.to_utf8(part(parts, 0))
    head = List.take_first(first, 45)
    seed_digits = RocText.text_of(List.take_first(head, 20))
    seed = match U64.from_str(seed_digits) {
        Ok(n) => n
        Err(_) => 0
    }
    seed_ok = match U64.from_str(seed_digits) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    sel_code = byte_str(head, 29)
    homes = List.map(suits, |s| number_at(head, 30 + 2 * s, 2))
    hidden = List.map(columns, |c| digit_at(head, 38 + c))
    texts = List.concat([List.drop_first(first, 45)], List.map(List.drop_first(parts, 1), Str.to_utf8))
    piles = List.map(texts, parse_cards)
    stock = match List.get(piles, 0) {
        Ok(p) => p
        Err(_) => []
    }
    waste = match List.get(piles, 1) {
        Ok(p) => p
        Err(_) => []
    }
    sel = if sel_code == "-" { "" } else { sel_code }
    candidate = { difficulty: "normal", seed: seed, stock: stock, waste: waste, found: homes, tab: List.drop_first(piles, 2), down: hidden, moves: number_at(head, 20, 5), passes: number_at(head, 25, 4), picked: sel, hints: hints, prev: prev }
    head_digits = List.all(List.map_with_index(head, |b, i| i == 29 or (b >= 48 and b <= 57)), |ok| ok)
    shape_ok = List.len(parts) == 9 and List.len(head) == 45 and head_digits and seed_ok and List.all(texts, pile_ok)
    homes_ok = List.all(homes, |f| f <= 13)
    columns_ok = List.all(columns, |c| column_ok(candidate, c))
    homed = List.fold(suits, [], |acc, s| List.concat(acc, List.map_with_index(List.repeat("", at(homes, s)), |_z, r| s * 13 + r)))
    every = List.concat(List.fold(piles, [], |acc, p| List.concat(acc, p)), homed)
    cards_ok = List.len(every) == 52 and List.all(Cards.fresh_deck, |card| List.any(every, |e| e == card))
    sel_ok = sel_code == "-" or source_top(candidate, sel_code) != none_card
    if shape_ok and homes_ok and columns_ok and cards_ok and sel_ok {
        candidate
    } else {
        init(0)
    }
}

column_ok : Model, U64 -> Bool
column_ok = |model, c| {
    pile = pile_at(model, c)
    hidden = at(model.down, c)
    size = List.len(pile)
    depth_ok = if size == 0 { hidden == 0 } else { hidden < size }
    later = List.drop_first(List.map_with_index(pile, |_x, i| i), hidden + 1)
    runs_ok = List.all(later, |i| fits(at(pile, i), List.take_first(pile, i)))
    hidden <= c and depth_ok and runs_ok
}

parse_cards : List(U8) -> List(U64)
parse_cards = |bytes| List.map_with_index(List.repeat("", List.len(bytes) / 2), |_z, i| number_at(bytes, 2 * i, 2))

pile_ok : List(U8) -> Bool
pile_ok = |bytes| List.len(bytes) % 2 == 0 and List.all(bytes, |b| b >= 48 and b <= 57) and List.all(parse_cards(bytes), |card| card < 52)

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "patience attempted to encode an invalid or oversized JSON value"
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

## A non-negative integer field; 255 when absent or not a U64.

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 { d.to_u64() - 48 } else { 99 }
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

## `n` in decimal, padded with zeros to `count` digits.


at : List(U64), U64 -> U64
at = |counts, index|
    match List.get(counts, index) {
        Ok(n) => n
        Err(_) => 0
    }

# --- expects ---------------------------------------------------------------
run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

# The deal: one to seven cards a column, only the last face up.
expect view(init(3)) == "[draw] stock 24 waste --\nfound -- -- -- --\n 1   2   3   4   5   6   7\n TC  ##  ##  ##  ##  ##  ##\n     8D  ##  ##  ##  ##  ##\n         6C  ##  ##  ##  ##\n             4D  ##  ##  ##\n                 2C  ##  ##\n                     7C  ##\n                         5C\nmoves 0 passes 0 hidden 45 score 0\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect snapshot(init(3)) == "00000000000000000003000000000-000000000123456284241102601353922160850271912313024134938231803//48/4733/512144/36092029/0514173240/063707020045/25463411041543"
expect view(init(0)) == "[draw] stock 24 waste --\nfound -- -- -- --\n 1   2   3   4   5   6   7\n AC  ##  ##  ##  ##  ##  ##\n     6D  ##  ##  ##  ##  ##\n         3C  ##  ##  ##  ##\n             AH  ##  ##  ##\n                 JS  ##  ##\n                     4C  ##\n                         8C\nmoves 0 passes 0 hidden 45 score 0\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"

# Typed moves; anything illegal or unknown is ignored.
expect view(run(3, ["4>7"])) == "[draw] stock 24 waste --\nfound -- -- -- --\n 1   2   3   4   5   6   7\n TC  ##  ##  ##  ##  ##  ##\n     8D  ##  ##  ##  ##  ##\n         6C  8H  ##  ##  ##\n                 ##  ##  ##\n                 2C  ##  ##\n                     7C  ##\n                         5C\n                         4D\nmoves 1 passes 0 hidden 44 score -1\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect List.all(["w>f", "1>1", "8>1", "f>1", "1>f", "2>1", "w>1", "1>2>3", "nonsense", "", "7>9"], |ev| run(3, [ev]) == init(3))
expect view(run(3, ["draw"])) == "[draw] stock 23 waste 4S\nfound -- -- -- --\n 1   2   3   4   5   6   7\n TC  ##  ##  ##  ##  ##  ##\n     8D  ##  ##  ##  ##  ##\n         6C  ##  ##  ##  ##\n             4D  ##  ##  ##\n                 2C  ##  ##\n                     7C  ##\n                         5C\nmoves 1 passes 0 hidden 44 score -1\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect run(3, ["d"]) == run(3, ["draw"])
expect run(3, List.repeat("draw", 25)).passes == 1 and List.len(run(3, List.repeat("draw", 25)).stock) == 24 and run(3, List.repeat("draw", 25)).moves == 25
expect run(3, List.repeat("draw", 25)).stock == init(3).stock and run(3, List.repeat("draw", 24)).waste == reversed(init(3).stock)

# Seed 3 played greedily to a win.
game : List(Str)
game = ["4>7", "6>2", "6>f", "6>7", "draw", "draw", "w>2", "7>2", "5>7", "3>5", "3>1", "5>6", "5>6", "5>2", "6>1", "6>3", "w>1", "7>1", "draw", "draw", "draw", "w>3", "draw", "w>f", "2>f", "draw", "draw", "w>5", "draw", "w>6", "7>6", "draw", "draw", "draw", "w>2", "draw", "draw", "draw", "w>6", "draw", "w>3", "w>3", "2>3", "4>2", "draw", "w>f", "1>f", "1>f", "6>f", "draw", "draw", "w>f", "draw", "w>f", "3>f", "3>f", "1>f", "1>f", "6>f", "draw", "draw", "w>f", "draw", "w>f", "draw", "w>f", "3>f", "3>f", "1>f", "3>f", "3>f", "5>f", "5>f", "6>f", "1>f", "3>f", "6>f", "1>f", "3>f", "4>f", "w>f", "7>f", "7>f", "w>f", "4>f", "7>f", "w>7", "w>f", "w>f", "2>f", "1>f", "2>f", "1>f", "3>f", "3>f", "3>f", "7>f", "3>f", "draw", "draw", "w>f", "draw", "w>f", "draw", "w>f", "7>f"]

played : U64 -> Model
played = |n| run(3, List.take_first(game, n))

expect view(played(3)) == "[draw] stock 24 waste --\nfound AS -- -- --\n 1   2   3   4   5   6   7\n TC  ##  ##  ##  ##  ##  ##\n     8D  ##  ##  ##  ##  ##\n     7C  6C  8H  ##  ##  ##\n                 ##  3S  ##\n                 2C      ##\n                         ##\n                         5C\n                         4D\nmoves 3 passes 0 hidden 42 score 97\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect view(played(8)) == "[draw] stock 22 waste 4S\nfound AS -- -- --\n 1   2   3   4   5   6   7\n TC  ##  ##  ##  ##  ##  ##\n     8D  ##  ##  ##  ##  ##\n     7C  6C  8H  ##  8S  ##\n     6H          ##      ##\n     5C          2C      ##\n     4D                  3H\n     3S\nmoves 8 passes 0 hidden 38 score 92\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect view(played(24)) == "[draw] stock 18 waste KD\nfound AS AH -- --\n 1   2   3   4   5   6   7\n TC  ##  KC  ##  6S  7S  ##\n 9H  8D  QD  ##          ##\n 8S  7C  JC  8H          ##\n 7D  6H                  ##\n 6C  5C                  5S\n 5H  4D\n 4S  3S\n 3H  2H\n 2C\nmoves 24 passes 0 hidden 25 score 176\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect view(played(46)) == "[draw] stock 07 waste QC\nfound AS 2H -- AC\n 1   2   3   4   5   6   7\n TC  9C  KC  ##  6S  7S  ##\n 9H  8H  QD  TS  5D  6D  ##\n 8S      JC          5S  ##\n 7D      TH          4H  QS\n 6C      9S\n 5H      8D\n 4S      7C\n 3H      6H\n 2C      5C\n         4D\n         3S\n         2D\nmoves 46 passes 0 hidden 11 score 354\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"

# "auto" sends every card it can to the foundations.
expect view(run(3, List.concat(List.take_first(game, 45), ["auto"]))) == "[draw] stock 07 waste QC\nfound AS 4H -- 2C\n 1   2   3   4   5   6   7\n TC  9C  KC  ##  6S  7S  ##\n 9H  8H  QD  TS  5D  6D  ##\n 8S      JC          5S  ##\n 7D      TH              QS\n 6C      9S\n 5H      8D\n 4S      7C\n         6H\n         5C\n         4D\n         3S\n         2D\nmoves 49 passes 0 hidden 11 score 651\n[Draw] [Auto] [Hint] [Undo] [Next] [Reset]"
expect run(3, List.concat(List.take_first(game, 104), ["auto"])).moves == 106 and is_won(run(3, List.concat(List.take_first(game, 104), ["auto"])))

whole : Model
whole = run(3, game)

expect is_won(whole) and Str.contains(view(whole), "won in 106 moves score ") and Str.contains(view(whole), "grade S - next deals again")
expect update(whole, 1, "draw") == whole and update(whole, 1, "1>f") == whole and update(whole, 1, "reset") == init(3)
expect Str.contains(records(whole), "\"summary\":\"Won in 106 moves\"") and Str.contains(records(whole), "\"outcome\":\"won\"")
expect Str.contains(records(init(3)), "\"summary\":\"In progress (0 of 52 cards home)\"") and Str.contains(records(init(3)), "\"outcome\":\"in_progress\"")
expect Str.contains(records(played(46)), "\"summary\":\"In progress (4 of 52 cards home)\"")
expect Str.contains(records(init(3)), "{\"hidden\":6,\"up\":[\"5C\"]}")
expect List.all(["9C", "KC", "9H", "JD", "TS", "8H", "6S", "2H", "5H", "7D", "7S", "QD", "8S", "3S", "AS", "KH", "8C", "9D", "QS", "5S", "3H", "3D", "4C", "3C", "JS", "AD", "2S", "TD", "AC", "TH", "4H", "9S", "QC", "2D", "7H", "KS", "6D", "5D", "QH", "AH", "JC", "KD", "JH", "6H", "4S"], |t| !Str.contains(records(init(3)), "\"${t}\""))

# Clicks: [draw] draws; a pile picks, then another pile takes the move;
# the picked pile again sends its card home; a click off the piles keeps it.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":2,\"y\":0}"

expect update(init(3), 1, click_release("2", "0")) == run(3, ["draw"]) and update(init(3), 1, press_at) == init(3)
expect List.fold([click_release("13", "2"), click_release("25", "3")], init(3), |m, ev| update(m, 1, ev)) == run(3, ["4>7"])
expect List.fold([click_release("21", "8"), click_release("22", "8")], played(2), |m, ev| update(m, 1, ev)) == played(3)
expect update(init(3), 1, click_release("13", "2")).picked == "4" and Str.contains(view(update(init(3), 1, click_release("13", "2"))), "picked 4")
expect List.fold([click_release("13", "2"), click_release("40", "2")], init(3), |m, ev| update(m, 1, ev)).picked == "4"
expect List.fold([click_release("13", "2"), click_release("1", "2")], init(3), |m, ev| update(m, 1, ev)).picked == "1"
expect List.fold([click_release("13", "2"), click_release("13", "2")], init(3), |m, ev| update(m, 1, ev)) == init(3)
expect update(init(3), 1, click_release("18", "0")) == init(3) and update(run(3, ["draw"]), 1, click_release("18", "0")).picked == "w"

# Snapshots round-trip, and states play could not leave restore a new game.
expect Str.starts_with(snapshot(played(24)), "00000000000000000003000240000-010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104h0p")
expect List.all([0, 1, 5, 24, 46, 80, 105], |n| restore(snapshot(played(n))) == played(n))
expect restore(snapshot(whole)) == whole and restore(snapshot(init(0))) == init(0)
expect restore(snapshot(update(init(3), 1, click_release("13", "2")))) == update(init(3), 1, click_release("13", "2"))
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect List.all(["00000000000000000003000240000x010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000f010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-140100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-010100001102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "99999999999999999999000240000-010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "000000000000000000030000a0000-010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06", "00000000000000000003000240000-010100000102004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104/", "00000000000000000003000240000-0101000001020042842411026013539221608502719123130245/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-010100000102004284241102601353922160850271912313052/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-010100000102004284241102601353922160850271912313024/233824/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-0101000001020042842411026013539221608502719123130/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-010100000102004284241102601353922160850271912313024/2338/402107324417031548/4733451843290214/513749/360920/05/06/2546341104", "00000000000000000003000240000-010100000103004284241102601353922160850271912313024/2338/482107324417031540/4733451843290214/513749/360920/05/06/2546341104"], |t| restore(t) == init(0))

# Resume from a mid-game checkpoint and play on to the same win.
expect {
    restored = restore(snapshot(played(46)))
    finished = List.fold(List.drop_first(game, 46), restored, |m, ev| update(m, 1, ev))
    restored == played(46) and finished == whole and records(finished) == records(whole)
}

## Arcade pass: hint picks a pile at a score cost, undo restores the table,
## next only after a win, button row declared, snapshot round-trips.
expect {
    hinted = update(init(3), 1, "hint")
    hinted.hints == 1 and score(hinted) == -150 and restore(snapshot(hinted)) == hinted and Str.contains(view(init(3)), "[Draw] [Auto] [Hint] [Undo] [Next] [Reset]") and update(init(3), 1, "next") == init(3)
}
expect {
    drawn = update(init(3), 1, "draw")
    undone = update(drawn, 1, "undo")
    drawn.moves == 1 and undone.moves == 0 and List.len(undone.stock) == 24 and restore(snapshot(drawn)) == drawn
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
