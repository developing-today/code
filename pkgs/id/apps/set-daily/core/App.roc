import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import primitives.Cohort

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
## - A wrong set claim is a strike: run out of strikes and the puzzle is
##   lost. `hint` names a card in a set not yet found, is capped per puzzle,
##   and each hint costs more score than the last, as does each strike.
## - Solving banks the puzzle score into a running total (once per seed, so
##   rematching a solved puzzle cannot farm it) and `next` then raises the
##   level: sets pay more, but strikes and hints allowed shrink.
## - Commands are case-insensitive word aliases, normalized before anything
##   is recorded, so the journal and snapshots stay canonical. The declared
##   Buttons row labels work verbatim as typed commands.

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
    level : U64,
    total : U64,
    banked : List(U64),
    lost : Bool,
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
    fresh = { difficulty: "normal",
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
        level: 1,
        total: 0,
        banked: [],
        lost: Bool.False,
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

game_over : Model -> Bool
game_over = |model| solved(model) or model.lost

## Wrong set claims allowed before the puzzle is lost. Higher levels pay
## more per set but allow fewer strikes and fewer hints.
strike_limit : Model -> U64
strike_limit = |model|
    if model.level >= 4 { 3 } else if model.level == 3 { 4 } else if model.level == 2 { 5 } else { 6 }

hint_limit : Model -> U64
hint_limit = |model| if model.level >= 3 { 2 } else { 3 }

strikes_left : Model -> U64
strikes_left = |model| {
    limit = strike_limit(model)
    if limit > model.misses { limit - model.misses } else { 0 }
}

hints_left : Model -> U64
hints_left = |model| {
    limit = hint_limit(model)
    if limit > model.hints { limit - model.hints } else { 0 }
}

## A fresh deal carrying the run setup (level, banked total, banked seeds)
## over from the previous puzzle, so restart/rematch/reset/next/new never
## drop it and a solved seed can never be banked twice.
with_meta : Model, Model -> Model
with_meta = |fresh, old| { ..fresh, level: old.level, total: old.total, banked: old.banked }

advance_level : U64 -> U64
advance_level = |lvl| if lvl >= 10000 { 10000 } else if lvl == 0 { 1 } else { lvl + 1 }

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

## Input is lowercased and aliases are canonicalized before parsing or any
## recording, so "SET", "Set", "claim" and "s" are the same command on the
## tape, in the journal and in snapshots. Button labels therefore work
## verbatim, in any case, from the text box or the terminal alike.
lowered : Str -> Str
lowered = |raw| Str.from_utf8(List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) ?? raw

canonical : Str -> Str
canonical = |name|
    if name == "s" or name == "claim" or name == "guess" {
        "set"
    } else if name == "again" or name == "retry" {
        "rematch"
    } else if name == "skip" {
        "next"
    } else if name == "concede" {
        "giveup"
    } else if name == "?" {
        "help"
    } else if name == "q" or name == "exit" {
        "quit"
    } else {
        name
    }

buttons_text : Str
buttons_text = "Buttons: [Set] [Hint] [Undo] [Next] [New] [Rematch] [Restart] [Reset] [Help] [Quit]"

goal_text : Model -> Str
goal_text = |model| "GOAL: find all 6 sets among cards A-L before ${U64.to_str(strike_limit(model))} strikes (wrong sets) lose the puzzle - level ${U64.to_str(model.level)}, at most ${U64.to_str(hint_limit(model))} hints, solving banks score into your total"

danger_text : Model -> Str
danger_text = |model|
    if game_over(model) {
        ""
    } else if strikes_left(model) == 0 {
        "DANGER: no strikes left - the next wrong set loses the puzzle"
    } else if strikes_left(model) == 1 {
        "DANGER: one strike left - the next wrong set loses the puzzle"
    } else {
        ""
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    cmd = Line.parse_line(lowered(raw))
    name = canonical(cmd.command)
    no_args = List.any(["hint", "undo", "next", "rematch", "restart", "help", "usage", "giveup", "quit"], |n| n == name)
    if name == "reset" and List.is_empty(cmd.args) {
        reset_model(model)
    } else {
        result =
            if name == "" {
                { ..model, last_msg: "ERROR: empty_command - type help, or set <three cards>" }
            } else if no_args and !List.is_empty(cmd.args) {
                { ..model, last_msg: "ERROR: usage ${name} takes no arguments" }
            } else if name == "reset" {
                { ..model, last_msg: "ERROR: usage reset takes no arguments" }
            } else {
                match name {
                    "set" => handle_set(model, cmd.args)
                    "hint" => handle_hint(model)
                    "undo" => handle_undo(model)
                    "next" => handle_next(model)
                    "new" => handle_new(model, cmd.args)
                    "rematch" => rematched(model)
                    "restart" => restarted(model)
                    "giveup" => handle_giveup(model)
                    "help" => { ..model, last_msg: help_text }
                    "usage" => { ..model, last_msg: help_text }
                    "quit" => { ..model, last_msg: "BYE set-daily - found ${U64.to_str(List.len(model.found))}/6 score ${U64.to_str(score(model))} total ${U64.to_str(model.total)}" }
                    _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
                }
            }
        if name == "" { result } else { { ..result, steps: result.steps + 1 } }
    }
}

help_text : Str
help_text = "COMMANDS: set <three cards> (s/claim/guess) | hint | undo | next (skip) | new [seed] | rematch (again/retry) | restart | reset | giveup (concede) | help (?) | usage | quit (q/exit). Cards are A to L, as in set A C F or s acf. Commands are case-insensitive; button labels work verbatim. Wrong sets are strikes: run out and the puzzle is lost."

## Advance to the following puzzle, keeping the run setup. Leaving a solved
## puzzle raises the level; skipping or losing keeps it.
handle_next : Model -> Model
handle_next = |model| {
    seed = model.seed % max_seed + 1
    kept = with_meta(deal(seed), model)
    lvl = if solved(model) { advance_level(model.level) } else { model.level }
    note =
        if solved(model) {
            "NEXT level ${U64.to_str(lvl)} puzzle ${U64.to_str(seed)}: find the 6 sets among cards A to L - total ${U64.to_str(model.total)} banked"
        } else if model.lost {
            "NEXT puzzle ${U64.to_str(seed)} at level ${U64.to_str(lvl)}: find the 6 sets among cards A to L"
        } else {
            "NEXT puzzle ${U64.to_str(seed)} at level ${U64.to_str(lvl)}: skipped puzzle ${U64.to_str(model.seed)} - find the 6 sets among cards A to L"
        }
    { ..kept, level: lvl, last_msg: note }
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    if List.is_empty(args) {
        handle_next(model)
    } else if List.len(args) != 1 {
        { ..model, last_msg: "ERROR: usage new [seed]" }
    } else {
        seed = RocText.digits_u64_or(arg(args, 0), 12, 0)
        if seed == 0 or seed > max_seed {
            { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
        } else {
            kept = with_meta(deal(seed), model)
            banked_note = if List.any(model.banked, |s| s == seed) { " - already banked, solving again adds no total" } else { "" }
            { ..kept, last_msg: "NEW puzzle ${U64.to_str(seed)} at level ${U64.to_str(model.level)}: find the 6 sets among cards A to L${banked_note}" }
        }
    }
}

restarted : Model -> Model
restarted = |model| {
    kept = with_meta(deal(model.seed), model)
    { ..kept, last_msg: "RESTART puzzle ${U64.to_str(model.seed)} at level ${U64.to_str(model.level)}: find the 6 sets among cards A to L - total ${U64.to_str(model.total)} preserved" }
}

## Rematch is the post-ending retry: same puzzle, same level, same total.
rematched : Model -> Model
rematched = |model| {
    kept = with_meta(deal(model.seed), model)
    { ..kept, last_msg: "REMATCH puzzle ${U64.to_str(model.seed)} at level ${U64.to_str(model.level)}: find the 6 sets among cards A to L - total ${U64.to_str(model.total)} preserved" }
}

## Reset restarts the same puzzle without dropping the run setup. On a
## fresh run it is exactly init(seed).
reset_model : Model -> Model
reset_model = |model| {
    kept = with_meta(deal(model.seed), model)
    if model.level == 1 and model.total == 0 and List.is_empty(model.banked) {
        kept
    } else {
        { ..kept, last_msg: "RESET puzzle ${U64.to_str(model.seed)} at level ${U64.to_str(model.level)}: find the 6 sets among cards A to L - total ${U64.to_str(model.total)} preserved" }
    }
}

handle_giveup : Model -> Model
handle_giveup = |model|
    if solved(model) {
        { ..model, last_msg: "ERROR: solved - next or rematch for another puzzle" }
    } else if model.lost {
        { ..model, last_msg: "ERROR: lost - rematch or next for another puzzle" }
    } else {
        given = log({ ..model, lost: Bool.True }, "gave up puzzle ${U64.to_str(model.seed)}")
        { ..given, last_msg: "LOST: gave up on puzzle ${U64.to_str(model.seed)} with ${U64.to_str(List.len(model.found))}/6 sets - score ${U64.to_str(score(given))} total ${U64.to_str(model.total)} - rematch to retry or next" }
    }

## Card positions from text: letters A to L in either case, spaces ignored.
## Any other character reads as 99.
positions : Str -> List(U64)
positions = |text| List.map(List.keep_if(Str.to_utf8(text), |b| b != 32 and b != 44), |b| {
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
    } else if model.lost {
        { ..model, last_msg: "ERROR: lost - rematch or next for another puzzle" }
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
        struck = { ..model, misses: model.misses + 1 }
        if struck.misses >= strike_limit(model) {
            done = log({ ..struck, lost: Bool.True }, "lost puzzle ${U64.to_str(model.seed)}")
            { ..done, last_msg: "LOST: not_a_set ${triple_text(t)}: ${not_set_reason(model, t)} - strike ${U64.to_str(done.misses)} of ${U64.to_str(strike_limit(model))}, no strikes left - score ${U64.to_str(score(done))} total ${U64.to_str(model.total)} - rematch to retry puzzle ${U64.to_str(model.seed)} or next" }
        } else if strikes_left(struck) == 1 {
            { ..struck, last_msg: "ERROR: not_a_set ${triple_text(t)}: ${not_set_reason(model, t)} - DANGER: one strike left, the next wrong set loses the puzzle" }
        } else {
            { ..struck, last_msg: "ERROR: not_a_set ${triple_text(t)}: ${not_set_reason(model, t)} - strike ${U64.to_str(struck.misses)} of ${U64.to_str(strike_limit(model))}" }
        }
    } else {
        added = { ..model, found: List.append(model.found, t) }
        n = List.len(added.found)
        logged = log(added, "${U64.to_str(n)}. ${triple_text(t)}")
        if solved(logged) {
            pts = score(logged)
            already = List.any(model.banked, |s| s == model.seed)
            banked_total = if already { model.total } else { model.total + pts }
            banked_seeds = if already { model.banked } else { List.append(model.banked, model.seed) }
            done = log({ ..logged, total: banked_total, banked: banked_seeds }, "solved with ${U64.to_str(logged.hints)} hints")
            bank_note = if already { "already banked, total unchanged" } else { "banked" }
            { ..done, last_msg: "SOLVED: all 6 sets found with ${U64.to_str(done.hints)} hints - score ${U64.to_str(pts)} grade ${grade(done)} - total ${U64.to_str(done.total)} (${bank_note}) - next for level ${U64.to_str(advance_level(model.level))} or rematch" }
        } else {
            { ..logged, last_msg: "FOUND set ${U64.to_str(n)} of 6: ${triple_text(t)} - score ${U64.to_str(score(logged))}" }
        }
    }
}

## Live score: sets pay more at higher levels, plus a solve bonus. Hints
## and strikes cost escalating amounts (25/50/75... and 10/20/30...), so
## probing and hint-spamming get expensive fast and cannot be farmed at a
## zero floor: hints are capped and strikes lose the puzzle outright.
score : Model -> U64
score = |model| {
    lvl = if model.level == 0 { 1 } else { model.level }
    per_set = 100 + (lvl - 1) * 25
    raw = List.len(model.found) * per_set + (if solved(model) { 300 + (lvl - 1) * 50 } else { 0 })
    penalty = 25 * model.hints * (model.hints + 1) / 2 + 10 * model.misses * (model.misses + 1) / 2
    if raw > penalty { raw - penalty } else { 0 }
}

grade : Model -> Str
grade = |model|
    if !solved(model) { "" }
    else if model.hints == 0 and model.misses == 0 { "S" }
    else if model.hints + model.misses <= 3 { "A" }
    else if model.hints + model.misses <= 8 { "B" } else { "C" }

## Undo takes back the last set found; hints and misses stay spent, so
## undo-and-refind cannot farm score. Endings are terminal: no undoing a
## solve or a loss, rematch or next instead.
handle_undo : Model -> Model
handle_undo = |model|
    if solved(model) {
        { ..model, last_msg: "ERROR: solved - next or rematch for another puzzle" }
    } else if model.lost {
        { ..model, last_msg: "ERROR: lost - rematch or next for another puzzle" }
    } else if List.is_empty(model.found) {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        undone = { ..model, found: List.drop_last(model.found, 1) }
        logged = log(undone, "undo")
        { ..logged, last_msg: "UNDO: ${U64.to_str(List.len(logged.found))} of 6 sets found - score ${U64.to_str(score(logged))}" }
    }

## Name the first card of the first set not yet found. Hints are capped per
## puzzle and each costs more than the last; the notice states the price.
handle_hint : Model -> Model
handle_hint = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else if model.lost {
        { ..model, last_msg: "ERROR: lost - rematch or next for another puzzle" }
    } else if model.hints >= hint_limit(model) {
        { ..model, last_msg: "ERROR: no_hints_left (max ${U64.to_str(hint_limit(model))} at level ${U64.to_str(model.level)}) - ${U64.to_str(strikes_left(model))} strikes left" }
    } else {
        missing = List.keep_if(model.sets, |s| !List.any(model.found, |f| f == s))
        first = List.first(missing) ?? [0, 0, 0]
        card = List.get(labels, at(first, 0)) ?? "?"
        hinted = log({ ..model, hints: model.hints + 1 }, "hint ${card}")
        cost = 25 * (model.hints + 1)
        left_note =
            if hints_left(hinted) == 0 {
                "DANGER: that was the last hint"
            } else {
                "${U64.to_str(hints_left(hinted))} hints left"
            }
        { ..hinted, last_msg: "HINT card ${card} is in a set you have not found - cost ${U64.to_str(cost)} score, ${left_note}" }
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
    state = if solved(model) { "solved" } else if model.lost { "lost" } else { "playing" }
    "SET puzzle=${U64.to_str(model.seed)} level=${U64.to_str(model.level)} found=${U64.to_str(List.len(model.found))}/6 hints=${U64.to_str(model.hints)}/${U64.to_str(hint_limit(model))} strikes=${U64.to_str(model.misses)}/${U64.to_str(strike_limit(model))} strikes_left=${U64.to_str(strikes_left(model))} score=${U64.to_str(score(model))} total=${U64.to_str(model.total)} ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    alert_level = if Str.starts_with(model.last_msg, "ERROR") or Str.starts_with(model.last_msg, "LOST") { "error" } else { "info" }
    danger = danger_text(model)
    goal_items = if danger == "" { [goal_text(model)] } else { [goal_text(model), danger] }
    root = Ui.document([
        Ui.page("Set Daily", [
            Ui.heading(1, "Set Daily puzzle ${U64.to_str(model.seed)}"),
            Ui.alert(alert_level, model.last_msg),
            Ui.panel("Goal", [Ui.list("unordered", List.map(goal_items, Ui.item_text))]),
            Ui.panel("Cards", [Ui.list("unordered", List.map(card_lines(model), Ui.item_text))]),
            Ui.panel("Found", [Ui.list("ordered", List.map(model.found, |t| Ui.item_text(triple_text(t))))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.panel("Buttons", [Ui.list("unordered", [Ui.item_text(buttons_text)])]),
            Ui.status_bar_text("set-daily", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Set Daily", root, [
        Ui.action("set", "set", "Set"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("next", "next", "Next"),
        Ui.action("new", "new", "New"),
        Ui.action("rematch", "rematch", "Rematch"),
        Ui.action("restart", "restart", "Restart"),
        Ui.action("reset", "reset", "Reset"),
        Ui.action("help", "help", "Help"),
        Ui.action("quit", "quit", "Quit"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(card_lines(model), |l| "  ${l}")
    found = List.map(model.found, |t| "  found: ${triple_text(t)}")
    danger = danger_text(model)
    tail = if danger == "" { [model.last_msg, buttons_text] } else { [model.last_msg, danger, buttons_text] }
    Line.format_lines(List.concat(List.concat(List.concat([goal_text(model), status_line(model)], body), found), tail))
}

# --- Records, snapshot, restore -------------------------------------------------

## Records show the cards and the sets found so far, never the sets still to
## find.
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
    { key: "level", value: num(model.level) },
    { key: "total", value: num(model.total) },
    { key: "strikes_left", value: num(strikes_left(model)) },
    { key: "hints_left", value: num(hints_left(model)) },
    { key: "lost", value: RocJson.Bool(model.lost) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("set-daily") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "score", value: num(score(model)) },
            { key: "total", value: num(model.total) },
            { key: "level", value: num(model.level) },
            { key: "outcome", value: RocJson.String(if solved(model) { "solved" } else if model.lost { "lost" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(List.len(model.found))} of 6 sets found with ${U64.to_str(model.hints)} hints and ${U64.to_str(model.misses)} strikes at level ${U64.to_str(model.level)}, total ${U64.to_str(model.total)}") },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## Legacy SETDAILY1 keys keep their exact meaning; level/total/banked/lost
## are additive, so an old snapshot restores with level 1 and a total/banked
## set derived from whether it was already solved.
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
    { key: "v", value: RocJson.String("SETDAILY1") },
    { key: "seed", value: num(model.seed) },
    { key: "found", value: RocJson.Array(List.map(model.found, |t| RocJson.String(triple_text(t)))) },
    { key: "hints", value: num(model.hints) },
    { key: "misses", value: num(model.misses) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "level", value: num(model.level) },
    { key: "total", value: num(model.total) },
    { key: "banked", value: RocJson.Array(List.map(model.banked, num)) },
    { key: "lost", value: num(if model.lost { 1 } else { 0 }) },
]), "{}")

## A restore deals the seed again and refuses found sets that are not sets
## of that deal, or that repeat, and deals puzzle 1 instead.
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
                    lvl_raw = RocJson.get_u64_or(obj, "level", 1)
                    lvl = if lvl_raw == 0 { 1 } else if lvl_raw > 10000 { 10000 } else { lvl_raw }
                    hints_raw = RocJson.get_u64_or(obj, "hints", 0)
                    misses_raw = RocJson.get_u64_or(obj, "misses", 0)
                    restored0 = {
                        ..base,
                        found: found,
                        hints: if hints_raw > 1000 { 1000 } else { hints_raw },
                        misses: if misses_raw > 1000 { 1000 } else { misses_raw },
                        journal: List.take_last(List.map(RocJson.get_array_or(obj, "journal", []), |v| Line.format_line(RocJson.as_string_or(v, ""))), max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY set-daily")),
                        level: lvl,
                        total: 0,
                        banked: [],
                        lost: RocJson.get_u64_or(obj, "lost", 0) == 1,
                    }
                    total_raw = RocJson.get_u64_or(obj, "total", 999999999999)
                    total_final =
                        if total_raw == 999999999999 {
                            if solved(restored0) { score(restored0) } else { 0 }
                        } else if total_raw > 999999999999 {
                            999999999999
                        } else {
                            total_raw
                        }
                    banked_raw = List.keep_if(List.map(RocJson.get_array_or(obj, "banked", []), json_num), |s| s >= 1 and s <= max_seed)
                    banked_final = if List.is_empty(banked_raw) and solved(restored0) { [seed] } else { banked_raw }
                    { ..restored0, total: total_final, banked: banked_final }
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
    and m.last_msg == "FOUND set 1 of 6: B D E - score 100"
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
    and same(play(m, ["set A B D"]), "not_a_set A B D: the counts are neither all the same nor all different - strike 1 of 6")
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
    m.last_msg == "HINT card B is in a set you have not found - cost 25 score, 2 hints left"
    and m.hints == 1
    and n.last_msg == "HINT card C is in a set you have not found - cost 25 score, 2 hints left"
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
    and Str.contains(helped.last_msg, "rematch")
    and Str.contains(helped.last_msg, "giveup")
    and Str.contains(helped.last_msg, "usage")
    and used.last_msg == helped.last_msg
    and update(m1, 1, "reset") == m0
    and Str.starts_with(bad.last_msg, "ERROR:")
    and Str.contains(view(m0), "\"reset\"")
    and Str.contains(view(m0), "\"rematch\"")
    and Str.contains(view(m0), "GOAL:")
    and Str.contains(view(m0), "Buttons: [Set] [Hint]")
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
    and Str.contains(stdio_view(m), "GOAL: find all 6 sets")
    and Str.contains(stdio_view(m), "Buttons: [Set] [Hint] [Undo] [Next] [New] [Rematch] [Restart] [Reset] [Help] [Quit]")
    and Str.contains(status_line(m), "score=65")
}

# Win to completion: solving banks the score once, Next raises the level
# (sets pay more, strikes shrink), and rematch/reset/restart/new preserve
# the run setup without letting a solved seed bank twice.
expect {
    done1 = play(init(1), ["SET B D E", "Set B F I", "set B G K", "set C E H", "set C G J", "set J K L"])
    m2 = play(done1, ["Next"])
    done2 = play(m2, solving(m2))
    again2 = play(done2, ["Rematch"])
    resolved2 = play(again2, solving(again2))
    back1 = play(done2, ["new 1"])
    solved(done1) and done1.total == 900 and done1.level == 1 and done1.banked == [1]
    and m2.seed == 2 and m2.level == 2 and m2.total == 900 and strikes_left(m2) == 5
    and solved(done2) and score(done2) == 1100 and done2.total == 2000
    and Str.starts_with(play(done2, ["undo"]).last_msg, "ERROR: solved")
    and again2.seed == 2 and again2.level == 2 and again2.total == 2000 and List.is_empty(again2.found)
    and solved(resolved2) and resolved2.total == 2000 and Str.contains(resolved2.last_msg, "already banked")
    and play(done2, ["Reset"]).level == 2 and play(done2, ["Reset"]).total == 2000 and List.is_empty(play(done2, ["Reset"]).found)
    and play(done2, ["Restart"]).seed == 2 and play(done2, ["Restart"]).total == 2000
    and back1.seed == 1 and back1.level == 2 and back1.total == 2000 and Str.contains(back1.last_msg, "already banked")
    and play(back1, solving(back1)).total == 2000
    and restore(snapshot(done2)) == done2
}

# Lose to completion: five wrong sets leave one strike with a DANGER
# notice, the sixth loses, endings refuse further play, and rematch
# retries the same puzzle at the same level.
expect {
    wrongs = ["set A B C", "set A B D", "set A B E", "set A B F", "set A B G"]
    near = play(init(1), wrongs)
    lost_m = play(near, ["set A B H"])
    retry = play(lost_m, ["Rematch"])
    given = play(init(1), ["set B D E", "concede"])
    !near.lost and near.misses == 5 and strikes_left(near) == 1
    and Str.contains(near.last_msg, "DANGER: one strike left")
    and Str.contains(stdio_view(near), "DANGER: one strike left")
    and lost_m.lost and Str.starts_with(lost_m.last_msg, "LOST: not_a_set A B H")
    and Str.contains(records(lost_m), "\"outcome\":\"lost\"")
    and Str.starts_with(play(lost_m, ["set B D E"]).last_msg, "ERROR: lost")
    and Str.starts_with(play(lost_m, ["hint"]).last_msg, "ERROR: lost")
    and Str.starts_with(play(lost_m, ["undo"]).last_msg, "ERROR: lost")
    and restore(snapshot(lost_m)) == lost_m
    and retry.seed == 1 and retry.level == 1 and retry.misses == 0 and !retry.lost
    and play(retry, solving(retry)).total == 900
    and given.lost and Str.starts_with(given.last_msg, "LOST: gave up") and given.total == 0
    and !play(given, ["again"]).lost
}

# Every declared button label works verbatim, word aliases are
# case-insensitive, and invalid input always answers with a notice.
expect {
    mid = play(init(1), ["set B D E"])
    aliased = play(init(1), ["SET B D E", "Claim b f i", "GUESS BGK", "set C,E,H"])
    play(init(1), ["Set"]).last_msg == "ERROR: usage set <three cards>"
    and play(init(1), ["Hint"]).hints == 1
    and play(mid, ["Undo"]).found == []
    and play(mid, ["Next"]).seed == 2
    and play(mid, ["New"]).seed == 2
    and List.is_empty(play(mid, ["Rematch"]).found) and play(mid, ["Rematch"]).seed == 1
    and List.is_empty(play(mid, ["Restart"]).found) and List.is_empty(play(mid, ["Reset"]).found)
    and Str.starts_with(play(mid, ["Help"]).last_msg, "COMMANDS:")
    and Str.starts_with(play(mid, ["Quit"]).last_msg, "BYE set-daily")
    and List.len(aliased.found) == 4
    and play(init(1), ["HINT"]).hints == 1
    and play(mid, ["Skip"]).seed == 2
    and Str.starts_with(play(mid, ["Again"]).last_msg, "REMATCH puzzle 1")
    and Str.starts_with(play(mid, ["?"]).last_msg, "COMMANDS:")
    and Str.starts_with(play(mid, ["q"]).last_msg, "BYE set-daily")
    and play(mid, [""]).last_msg == "ERROR: empty_command - type help, or set <three cards>"
    and play(mid, [""]).steps == mid.steps
    and play(mid, ["hint please"]).last_msg == "ERROR: usage hint takes no arguments"
    and play(mid, ["hint please"]).hints == 0
    and play(mid, ["next 5"]).last_msg == "ERROR: usage next takes no arguments"
    and play(mid, ["new 1 2"]).last_msg == "ERROR: usage new [seed]"
    and play(mid, ["frobnicate"]).last_msg == "ERROR: unknown_command frobnicate"
    and play(mid, ["set A B Z"]).last_msg == "ERROR: unknown_card use A to L"
}

# Hints are capped with escalating cost, strikes cost more each time, and
# higher levels shrink both allowances.
expect {
    hinted = play(init(1), ["hint", "hint", "hint"])
    struck2 = play(init(1), ["set A B C", "set A B D", "set B D E"])
    Str.contains(play(init(1), ["hint"]).last_msg, "cost 25 score")
    and Str.contains(play(init(1), ["hint", "hint"]).last_msg, "cost 50 score")
    and Str.contains(hinted.last_msg, "cost 75 score")
    and Str.contains(hinted.last_msg, "DANGER: that was the last hint")
    and Str.starts_with(play(hinted, ["hint"]).last_msg, "ERROR: no_hints_left")
    and play(hinted, ["hint"]).hints == 3
    and score(play(hinted, ["set B D E"])) == 0
    and score(struck2) == 70
    and strike_limit({ ..init(1), level: 2 }) == 5 and hint_limit({ ..init(1), level: 2 }) == 3
    and strike_limit({ ..init(1), level: 3 }) == 4 and hint_limit({ ..init(1), level: 3 }) == 2
    and strike_limit({ ..init(1), level: 4 }) == 3 and hint_limit({ ..init(1), level: 4 }) == 2
}

# Legacy snapshots (no level/total/banked/lost keys) restore exactly as
# before, with banked/total derived for an already-solved save so it
# cannot be farmed; new snapshots carry the additive keys.
expect {
    legacy_mid = restore("{\"v\":\"SETDAILY1\",\"seed\":1,\"found\":[\"B D E\"],\"hints\":1,\"misses\":1,\"journal\":[],\"steps\":3,\"last_msg\":\"x\"}")
    legacy_done = restore("{\"v\":\"SETDAILY1\",\"seed\":1,\"found\":[\"B D E\",\"B F I\",\"B G K\",\"C E H\",\"C G J\",\"J K L\"],\"hints\":0,\"misses\":0,\"journal\":[],\"steps\":6,\"last_msg\":\"x\"}")
    legacy_retry = play(legacy_done, ["rematch"])
    legacy_mid.found == [[1, 3, 4]] and legacy_mid.level == 1 and legacy_mid.total == 0
    and List.is_empty(legacy_mid.banked) and !legacy_mid.lost and legacy_mid.steps == 3
    and solved(legacy_done) and legacy_done.total == 900 and legacy_done.banked == [1]
    and play(legacy_retry, solving(legacy_retry)).total == 900
    and Str.contains(snapshot(init(1)), "\"level\":1")
    and Str.contains(snapshot(init(1)), "\"total\":0")
    and Str.contains(snapshot(init(1)), "\"banked\":[]")
    and Str.contains(snapshot(init(1)), "\"lost\":0")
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
