import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText

## set-daily: a daily-style Set puzzle of twelve cards with six sets to find.
##
## Pure and deterministic: the seed picks the puzzle, and the same seed and
## guesses give the same game on every surface.
##
## - Each card has four features, each in one of three forms: a count (one,
##   two or three), a colour (red, green or purple), a shading (solid,
##   striped or open) and a shape (diamond, oval or squiggle).
## - A set is three cards where each feature is the same on all three or
##   different on all three.
## - Every deal holds exactly six sets. The puzzle is solved when all six are
##   found.
## - A guess that is not a set, or names a set already found, is refused with
##   a reason and changes nothing. `hint` names a card in a set not yet found.

Model : {
    seed : U64,
    puzzle : U64,
    cards : List(U64),
    sets : List(List(U64)),
    found : List(List(U64)),
    hints : U64,
    misses : U64,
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

card_count : U64
card_count = 12

set_count : U64
set_count = 6

max_seed : U64
max_seed = 1000000

max_journal : U64
max_journal = 200

labels : List(Str)
labels = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"]

## Twelve-card deals, each found by search to hold exactly six sets. A card
## is a number from 0 to 80 whose base-3 digits, lowest first, are its count,
## colour, shading and shape.
bank : List(List(U64))
bank = [
    [51, 37, 13, 26, 50, 80, 75, 79, 15, 32, 57, 41],
    [63, 33, 32, 61, 13, 44, 29, 31, 57, 19, 76, 3],
    [32, 46, 22, 13, 7, 74, 5, 79, 42, 61, 17, 9],
    [58, 51, 60, 62, 11, 15, 14, 2, 13, 25, 47, 64],
    [9, 77, 16, 7, 75, 26, 32, 54, 72, 78, 27, 23],
    [17, 25, 65, 78, 29, 22, 9, 33, 37, 16, 34, 30],
    [62, 58, 48, 5, 15, 29, 66, 78, 37, 4, 54, 33],
    [41, 0, 79, 68, 2, 26, 19, 73, 36, 1, 78, 14],
    [75, 16, 29, 21, 51, 11, 6, 26, 79, 40, 58, 61],
    [43, 68, 75, 26, 14, 4, 54, 73, 63, 53, 10, 2],
]

## The six orders of three forms.
orders : List(List(U64))
orders = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(norm_seed(seed))

## Seeds run from 1 to 1000000; any seed maps onto one of them.
norm_seed : U64 -> U64
norm_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % max_seed + 1 }

## The seed picks a bank deal, renames the forms of each feature (which keeps
## every set a set) and shuffles the cards.
deal : U64 -> Model
deal = |seed| {
    puzzle = seed % List.len(bank)
    base = List.get(bank, puzzle) ?? []
    renamed = List.map(base, |card| relabel(card, seed / List.len(bank)))
    cards = shuffled(renamed, seed)
    fresh = {
        seed: seed,
        puzzle: puzzle,
        cards: cards,
        sets: sets_in(cards),
        found: [],
        hints: 0,
        misses: 0,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    logged = log(fresh, "puzzle ${U64.to_str(seed)}")
    { ..logged, last_msg: "NEW puzzle ${U64.to_str(seed)}: find the 6 sets among cards A to L" }
}

## Feature `k` of a card: 0 count, 1 colour, 2 shading, 3 shape.
feature : U64, U64 -> U64
feature = |card, k| (card / pow3(k)) % 3

pow3 : U64 -> U64
pow3 = |n| List.fold(RocList.indices(n), 1, |acc, _| acc * 3)

## A card with each feature's forms put in the order that `key` picks.
relabel : U64, U64 -> U64
relabel = |card, key| List.sum(List.map(RocList.indices(4), |k| {
    order = List.get(orders, (key / pow6(k)) % 6) ?? [0, 1, 2]
    at(order, feature(card, k)) * pow3(k)
}))

pow6 : U64 -> U64
pow6 = |n| List.fold(RocList.indices(n), 1, |acc, _| acc * 6)

## The cards in an order drawn from a linear congruential generator.
shuffled : List(U64), U64 -> List(U64)
shuffled = |cards, seed| {
    drawn = List.fold(RocList.indices(List.len(cards)), { state: seed, left: cards, out: [] }, |acc, _| {
        state = (acc.state * 1103515245 + 12345) % 2147483648
        pick = (state / 65536) % List.len(acc.left)
        card = at(acc.left, pick)
        { state: state, left: List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1)), out: List.append(acc.out, card) }
    })
    drawn.out
}

is_set : U64, U64, U64 -> Bool
is_set = |a, b, c| List.all(RocList.indices(4), |k| (feature(a, k) + feature(b, k) + feature(c, k)) % 3 == 0)

## Every set among the cards, as card positions in order.
sets_in : List(U64) -> List(List(U64))
sets_in = |cards| {
    n = List.len(cards)
    List.join(List.map(RocList.indices(n), |i| List.join(List.map(RocList.indices(n), |j| List.keep_if(List.map(RocList.indices(n), |k| [i, j, k]), |t| {
        a = at(t, 0)
        b = at(t, 1)
        c = at(t, 2)
        a < b and b < c and is_set(at(cards, a), at(cards, b), at(cards, c))
    })))))
}

solved : Model -> Bool
solved = |model| List.len(model.found) == set_count

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    if cmd.command == "reset" {
        init(model.seed)
    } else {
        result = match cmd.command {
            "" => model
            "set" => handle_set(model, cmd.args)
            "s" => handle_set(model, cmd.args)
            "hint" => handle_hint(model)
            "undo" => handle_undo(model)
            "next" => handle_new(model, [])
            "new" => handle_new(model, cmd.args)
            "restart" => restarted(model)
            "help" => { ..model, last_msg: help_text }
            "usage" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE set-daily" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
        }
        if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
    }
}

help_text : Str
help_text = "COMMANDS: set <three cards> | hint | undo | next | new [seed] | restart | reset | help | usage | quit. Cards are A to L, as in set A C F or s acf."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { model.seed % max_seed + 1 } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    if seed == 0 or seed > max_seed {
        { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
    } else {
        deal(seed)
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = deal(model.seed)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

## Card positions from text: letters A to L in either case, spaces ignored.
## Any other character reads as 99.
positions : Str -> List(U64)
positions = |text| List.map(List.keep_if(Str.to_utf8(text), |b| b != 32), |b| {
    up = if b >= 97 and b <= 122 { b - 32 } else { b }
    if up >= 65 and up <= 76 { (up - 65).to_u64() } else { 99 }
})

## Three positions in increasing order.
sorted3 : List(U64) -> List(U64)
sorted3 = |t| {
    a = at(t, 0)
    b = at(t, 1)
    c = at(t, 2)
    lo = if a <= b and a <= c { a } else if b <= c { b } else { c }
    hi = if a >= b and a >= c { a } else if b >= c { b } else { c }
    [lo, a + b + c - lo - hi, hi]
}

triple_text : List(U64) -> Str
triple_text = |t| Str.join_with(List.map(t, |i| List.get(labels, i) ?? "?"), " ")

## Why three cards are not a set: the first feature that is neither all the
## same nor all different.
not_set_reason : Model, List(U64) -> Str
not_set_reason = |model, t| {
    names = ["counts", "colours", "shadings", "shapes"]
    bad = List.keep_if(RocList.indices(4), |k| (feature(at(model.cards, at(t, 0)), k) + feature(at(model.cards, at(t, 1)), k) + feature(at(model.cards, at(t, 2)), k)) % 3 != 0)
    name = List.get(names, at(bad, 0)) ?? "features"
    "the ${name} are neither all the same nor all different"
}

handle_set : Model, List(Str) -> Model
handle_set = |model, args| {
    picked = positions(Str.join_with(args, ""))
    t = sorted3(picked)
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else if List.is_empty(args) {
        { ..model, last_msg: "ERROR: usage set <three cards>" }
    } else if List.len(picked) != 3 {
        { ..model, last_msg: "ERROR: need_three_cards got ${U64.to_str(List.len(picked))}" }
    } else if List.any(picked, |p| p >= card_count) {
        { ..model, last_msg: "ERROR: unknown_card use A to L" }
    } else if at(t, 0) == at(t, 1) or at(t, 1) == at(t, 2) {
        { ..model, last_msg: "ERROR: repeated_card ${triple_text(t)}" }
    } else if List.any(model.found, |f| f == t) {
        { ..model, last_msg: "ERROR: already_found ${triple_text(t)}" }
    } else if !List.any(model.sets, |s| s == t) {
        { ..model, misses: model.misses + 1, last_msg: "ERROR: not_a_set ${triple_text(t)}: ${not_set_reason(model, t)}" }
    } else {
        added = { ..model, found: List.append(model.found, t) }
        n = List.len(added.found)
        logged = log(added, "${U64.to_str(n)}. ${triple_text(t)}")
        if solved(logged) {
            done = log(logged, "solved with ${U64.to_str(logged.hints)} hints")
            { ..done, last_msg: "SOLVED: all 6 sets found with ${U64.to_str(done.hints)} hints - score ${U64.to_str(score(done))} grade ${grade(done)} - next for another puzzle" }
        } else {
            { ..logged, last_msg: "FOUND set ${U64.to_str(n)} of 6: ${triple_text(t)}" }
        }
    }
}

## Live score: 100 a set, a solve bonus, hints and misses cost.
score : Model -> U64
score = |model| {
    raw = List.len(model.found) * 100 + (if solved(model) { 300 } else { 0 })
    penalty = model.hints * 25 + model.misses * 10
    if raw > penalty { raw - penalty } else { 0 }
}

grade : Model -> Str
grade = |model|
    if !solved(model) { "" }
    else if model.hints == 0 and model.misses == 0 { "S" }
    else if model.hints + model.misses <= 3 { "A" }
    else if model.hints + model.misses <= 8 { "B" } else { "C" }

## Undo takes back the last set found; hints and misses stay spent.
handle_undo : Model -> Model
handle_undo = |model|
    if List.is_empty(model.found) {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        undone = { ..model, found: List.drop_last(model.found, 1) }
        logged = log(undone, "undo")
        { ..logged, last_msg: "UNDO: ${U64.to_str(List.len(logged.found))} of 6 sets found" }
    }

## Name the first card of the first set not yet found.
handle_hint : Model -> Model
handle_hint = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else {
        missing = List.keep_if(model.sets, |s| !List.any(model.found, |f| f == s))
        first = List.first(missing) ?? [0, 0, 0]
        card = List.get(labels, at(first, 0)) ?? "?"
        hinted = log({ ..model, hints: model.hints + 1 }, "hint ${card}")
        { ..hinted, last_msg: "HINT card ${card} is in a set you have not found" }
    }
}

# --- Views ---------------------------------------------------------------------

## A card in words, like "2 green striped ovals".
card_name : U64 -> Str
card_name = |card| {
    count = feature(card, 0) + 1
    colour = List.get(["red", "green", "purple"], feature(card, 1)) ?? "?"
    shading = List.get(["solid", "striped", "open"], feature(card, 2)) ?? "?"
    shape = List.get(["diamond", "oval", "squiggle"], feature(card, 3)) ?? "?"
    plural = if count == 1 { "" } else { "s" }
    "${U64.to_str(count)} ${colour} ${shading} ${shape}${plural}"
}

card_lines : Model -> List(Str)
card_lines = |model| List.map_with_index(model.cards, |card, i| {
    label = List.get(labels, i) ?? "?"
    "${label}: ${card_name(card)}"
})

status_line : Model -> Str
status_line = |model| {
    state = if solved(model) { "solved" } else { "playing" }
    "SET puzzle=${U64.to_str(model.seed)} found=${U64.to_str(List.len(model.found))}/6 hints=${U64.to_str(model.hints)} misses=${U64.to_str(model.misses)} score=${U64.to_str(score(model))} ${state}"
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
        Ui.page("Set Daily", [
            Ui.heading(1, "Set Daily puzzle ${U64.to_str(model.seed)}"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Cards", [Ui.list("unordered", List.map(card_lines(model), Ui.item_text))]),
            Ui.panel("Found", [Ui.list("ordered", List.map(model.found, |t| Ui.item_text(triple_text(t))))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("set-daily", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Set Daily", root, [
        Ui.action("set", "set", "Set"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("next", "next", "Next puzzle"),
        Ui.action("new", "new", "New puzzle"),
        Ui.action("reset", "reset", "Reset puzzle"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(card_lines(model), |l| "  ${l}")
    found = List.map(model.found, |t| "  found: ${triple_text(t)}")
    Line.format_lines(List.concat(List.concat(List.prepend(body, status_line(model)), found), [model.last_msg, "[Hint] [Undo] [Next] [Reset]"]))
}

# --- Records, snapshot, restore -------------------------------------------------

## Records show the cards and the sets found so far, never the sets still to
## find.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("set-daily") },
    { key: "puzzle", value: num(model.seed) },
    { key: "cards", value: RocJson.from_strings(card_lines(model)) },
    { key: "found", value: RocJson.Array(List.map(model.found, |t| RocJson.String(triple_text(t)))) },
    { key: "sets_total", value: num(set_count) },
    { key: "hints", value: num(model.hints) },
    { key: "misses", value: num(model.misses) },
    { key: "score", value: num(score(model)) },
    { key: "solved", value: RocJson.Bool(solved(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("set-daily") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "score", value: num(score(model)) },
            { key: "outcome", value: RocJson.String(if solved(model) { "solved" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(List.len(model.found))} of 6 sets found with ${U64.to_str(model.hints)} hints") },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("SETDAILY1") },
    { key: "seed", value: num(model.seed) },
    { key: "found", value: RocJson.Array(List.map(model.found, |t| RocJson.String(triple_text(t)))) },
    { key: "hints", value: num(model.hints) },
    { key: "misses", value: num(model.misses) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

## A restore deals the seed again and refuses found sets that are not sets
## of that deal, or that repeat, and deals puzzle 1 instead.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "SETDAILY1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            found = List.map(RocJson.get_array_or(obj, "found", []), |v| positions(RocJson.as_string_or(v, "")))
            if seed < 1 or seed > max_seed {
                init(0)
            } else {
                base = deal(seed)
                real = List.all(found, |t| List.any(base.sets, |s| s == t))
                distinct = List.all(RocList.indices(List.len(found)), |i| List.len(List.keep_if(found, |u| u == (List.get(found, i) ?? []))) == 1)
                if !real or !distinct {
                    init(0)
                } else {
                    {
                        ..base,
                        found: found,
                        hints: RocJson.get_u64_or(obj, "hints", 0),
                        misses: RocJson.get_u64_or(obj, "misses", 0),
                        journal: List.take_last(List.map(RocJson.get_array_or(obj, "journal", []), |v| Line.format_line(RocJson.as_string_or(v, ""))), max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY set-daily")),
                    }
                }
            }
        }
}
# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}



# --- Tests ---------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

solving : Model -> List(Str)
solving = |model| List.map(model.sets, |t| "set ${triple_text(t)}")

# The seed sets the deal, the same way every time.
expect {
    m = init(1)
    m.cards == [32, 29, 13, 33, 31, 3, 63, 76, 61, 44, 19, 57]
    and m.sets == [[1, 3, 4], [1, 5, 8], [1, 6, 10], [2, 4, 7], [2, 6, 9], [9, 10, 11]]
    and init(1) == m
    and init(0).seed == 1
    and init(1000001).seed == 1
    and init(17).sets == [[0, 2, 3], [0, 4, 11], [1, 3, 10], [3, 6, 9], [4, 5, 6], [4, 8, 9]]
    and m.last_msg == "NEW puzzle 1: find the 6 sets among cards A to L"
    and play(m, ["new"]).cards == init(2).cards
    and play(m, ["new 0"]).last_msg == "ERROR: invalid_seed 1 to 1000000"
}

# Every deal is twelve different cards holding exactly six sets.
expect List.all(List.map(RocList.indices(300), |s| init(s + 1)), |m| {
    distinct = List.all(m.cards, |c| List.len(List.keep_if(m.cards, |d| d == c)) == 1)
    List.len(m.cards) == 12 and distinct and List.len(m.sets) == 6 and List.all(m.cards, |c| c < 81)
})

# The set rule: each feature all the same or all different.
expect is_set(0, 1, 2)
expect is_set(0, 40, 80)
expect !is_set(0, 1, 3)
expect sets_in([0, 1, 2, 3]) == [[0, 1, 2]]

# Cards read in words.
expect {
    lines = card_lines(init(1))
    (List.get(lines, 0) ?? "") == "A: 3 green solid ovals"
    and (List.get(lines, 3) ?? "") == "D: 1 purple solid oval"
    and (List.get(lines, 10) ?? "") == "K: 2 red open diamonds"
}

# Finding a set, in any order and case of the letters.
expect {
    m = play(init(1), ["set B D E"])
    m.found == [[1, 3, 4]]
    and m.last_msg == "FOUND set 1 of 6: B D E"
    and play(init(1), ["s edb"]).found == [[1, 3, 4]]
    and play(m, ["s edb"]).last_msg == "ERROR: already_found B D E"
}

# Illegal guesses are refused with a reason and change nothing else.
expect {
    m = play(init(1), ["set B D E"])
    quiet = |r| { ..r, last_msg: "", steps: 0, misses: 0 }
    same = |r, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(m)
    same(play(m, ["set"]), "usage set <three cards>")
    and same(play(m, ["set A B"]), "need_three_cards got 2")
    and same(play(m, ["set A B C D"]), "need_three_cards got 4")
    and same(play(m, ["set A B M"]), "unknown_card use A to L")
    and same(play(m, ["set A A B"]), "repeated_card A A B")
    and same(play(m, ["set A B D"]), "not_a_set A B D: the counts are neither all the same nor all different")
    and same(play(m, ["shuffle"]), "unknown_command shuffle")
}

# Finding all six solves the puzzle, and nothing more can be played.
expect {
    m = init(1)
    done = play(m, solving(m))
    solved(done)
    and Str.starts_with(done.last_msg, "SOLVED: all 6 sets found with 0 hints - score 900 grade S")
    and play(done, ["set B D E"]).last_msg == "ERROR: solved"
    and play(done, ["hint"]).last_msg == "ERROR: solved"
    and Str.contains(records(done), "\"outcome\":\"solved\"")
    and List.all(List.map(RocList.indices(20), |s| init(s + 1)), |d| solved(play(d, solving(d))))
}

# A hint names a card of a set not yet found.
expect {
    m = play(init(1), ["hint"])
    n = play(init(1), ["set B D E", "set B F I", "set B G K", "hint"])
    m.last_msg == "HINT card B is in a set you have not found"
    and m.hints == 1
    and n.last_msg == "HINT card C is in a set you have not found"
    and Str.starts_with(play(play(init(1), ["hint"]), solving(init(1))).last_msg, "SOLVED: all 6 sets found with 1 hints - score 875 grade A")
}

# Records name the sets found and never the sets still to find.
expect {
    m = play(init(1), ["set B D E", "set C E H"])
    r = records(m)
    Str.contains(r, "\"B D E\"")
    and Str.contains(r, "\"C E H\"")
    and List.all(List.keep_if(m.sets, |s| !List.any(m.found, |f| f == s)), |s| !Str.contains(r, "\"${triple_text(s)}\""))
}

# Snapshots round-trip at every step of a scripted game, and the restored
# game finishes as the uninterrupted one did.
expect {
    start = init(17)
    script = List.concat(["set A C D", "hint", "set A B C", "help", "set E F G"], solving(start))
    finish = play(start, script)
    List.all(RocList.indices(List.len(script) + 1), |k| {
        s = play(start, List.take_first(script, k))
        restore(snapshot(s)) == s
    })
    and play(restore(snapshot(play(start, List.take_first(script, 4)))), List.drop_first(script, 4)) == finish
    and solved(finish)
}

# A restore refuses found sets that are not sets of the deal or repeat, and
# deals puzzle 1 instead.
expect {
    start = play(init(1), ["set B D E"])
    restore(snapshot({ ..start, found: [[0, 1, 2]] })) == init(0)
    and restore(snapshot({ ..start, found: [[1, 3, 4], [1, 3, 4]] })) == init(0)
    and restore(snapshot({ ..start, seed: 0 })) == init(0)
    and restore("junk") == init(0)
}

# Interactive help/usage enumerate real commands, reset returns init(seed), invalid command reports error.
expect {
    m0 = init(1)
    m1 = play(m0, ["hint", "set A B C"])
    helped = update(m1, 1, "help")
    used = update(m1, 1, "usage")
    bad = update(m1, 1, "bogus")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "reset")
    and Str.contains(helped.last_msg, "usage")
    and used.last_msg == helped.last_msg
    and update(m1, 1, "reset") == m0
    and Str.starts_with(bad.last_msg, "ERROR:")
    and Str.contains(view(m0), "\"reset\"")
}

# Score/undo/next/buttons: misses and hints cost, undo takes back a
# set, next deals the following puzzle.
expect {
    m = play(init(1), ["set A B D", "hint", "set B D E"])
    m.misses == 1 and m.hints == 1 and score(m) == 65
    and play(m, ["undo"]).found == [] and score(play(m, ["undo"])) == 0
    and play(init(1), ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and play(m, ["next"]).seed == 2
    and restore(snapshot(m)) == m
    and Str.contains(stdio_view(m), "[Hint]") and Str.contains(status_line(m), "score=65")
}
