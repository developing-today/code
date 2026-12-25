import lib.RocJson
import rng.Rng

# Anagram Arena: a seeded rack of seven letters and a bundled word list for
# that rack. Each submission of letters from the rack uses one of twenty
# turns; dictionary words score by length, other words are misses. The round
# ends when the turns run out, every word is found or the player gives up, and
# it is won with at least 24 points. The word list stays hidden until then.

Rack : { base : Str, words : List(Str) }

Command : [Reset, Shuffle, GiveUp, Hint, Next, Guess(Str), Invalid]

Model : {
    seed : U64,
    rack : U64,
    order : List(U8),
    found : List(Str),
    misses : List(Str),
    turns : U64,
    score : U64,
    over : Bool,
    round : U64,
    total : U64,
    streak : U64,
    history : List(Str),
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

turn_limit : U64
turn_limit = 20

target_score : U64
target_score = 24

help_line : Str
help_line = "Type a word made from the rack, hint, shuffle, giveup, next (after the round), or reset\n[Hint] [Shuffle] [GiveUp] [Next] [Reset]"

## Each rack's base word uses all seven letters and is the best word.
racks : List(Rack)
racks = [
    { base: "PLANETS", words: [
        "PLANETS", "PANELS", "PLANET", "PLANTS", "PLATES", "LANES", "LAPSE", "LEANS", "PALES",
        "PANEL", "PANES", "PANTS", "PLANE", "PLANS", "PLANT", "PLATE", "PLEAT", "SLANT",
        "SLATE", "SPENT", "SPLAT", "TALES", "TAPES", "ALES", "ANTS", "APES", "EAST", "EATS",
        "LANE", "LAPS", "LAST", "LATE", "LEAN", "LENS", "LENT", "LEST", "LETS", "NEAT", "NEST",
        "NETS", "PALE", "PALS", "PANE", "PANS", "PANT", "PATS", "PEAS", "PEAT", "PENS", "PENT",
        "PEST", "PETS", "PLAN", "SEAT", "SENT", "SLAP", "SLAT", "SPAN", "SPAT", "STEP", "TALE",
        "TANS", "TAPE", "TAPS", "TEAL", "TENS", "ALE", "ANT", "APE", "APT", "ATE", "EAT", "LAP",
        "LET", "NET", "PAL", "PAN", "PAT", "PEA", "PEN", "PET", "SAP", "SAT", "SEA", "SET",
        "SPA", "TAN", "TAP", "TEN",
    ] },
    { base: "GARDENS", words: [
        "DANGERS", "GARDENS", "ANGERS", "DANGER", "GARDEN", "GRADES", "RANGED", "RANGES",
        "ANGER", "DARES", "DEANS", "DEARS", "DRAGS", "EARNS", "GRADE", "GRAND", "NEARS",
        "RAGED", "RAGES", "RANGE", "READS", "RENDS", "SANER", "SEDAN", "SNARE", "AGED", "AGES",
        "DARE", "DEAN", "DEAR", "DENS", "DRAG", "EARN", "EARS", "ENDS", "ERAS", "NAGS", "NEAR",
        "RAGE", "RAGS", "RANG", "READ", "REDS", "REND", "SAGE", "SAND", "SANE", "SEAR", "SEND",
        "AGE", "AND", "ARE", "DEN", "EAR", "END", "ERA", "GAS", "NAG", "RAG", "RAN", "RED",
        "SAD", "SAG", "SEA",
    ] },
    { base: "STRANGE", words: [
        "GARNETS", "STRANGE", "AGENTS", "ANGERS", "GARNET", "GRANTS", "GRATES", "RANGES",
        "AGENT", "ANGER", "GATES", "GEARS", "GNATS", "GRANT", "GRATE", "GREAT", "RANGE",
        "RANTS", "RATES", "STAGE", "STARE", "STERN", "TEARS", "ANTS", "ARTS", "EARN", "EAST",
        "GATE", "GEAR", "GETS", "GNAT", "NEAR", "NEST", "RAGE", "RANG", "RANT", "RATE", "RATS",
        "REST", "SANE", "SANG", "SENT", "SNAG", "STAG", "STAR", "TAGS", "TANG", "TEAR", "ANT",
        "ART", "EAT", "GET", "NAG", "NET", "RAG", "RAT", "SAG", "TAG", "TAN",
    ] },
    { base: "CHAPTER", words: [
        "CHAPTER", "PREACH", "CATER", "CHART", "CHEAP", "CHEAT", "CRATE", "EARTH", "HATER",
        "HEART", "PARCH", "PATCH", "PEACH", "PERCH", "REACH", "REACT", "TAPER", "TEACH",
        "TRACE", "ACHE", "ACRE", "ARCH", "CAPE", "CARE", "CART", "CHAP", "CHAR", "CHAT", "EACH",
        "HARE", "HATE", "HEAP", "HEAR", "HEAT", "PACE", "PACT", "PART", "PATH", "PEAR", "PEAT",
        "RACE", "RATE", "TAPE", "TEAR", "TRAP", "ACE", "ACT", "HAT", "PAT", "PET", "RAP", "RAT",
        "TAP", "THE",
    ] },
    { base: "MINUTES", words: [
        "MINUTES", "MINUTE", "UNITES", "UNTIES", "EMITS", "ITEMS", "MENUS", "MINES", "MINTS",
        "MITES", "MUTES", "SMITE", "SUITE", "TIMES", "TUNES", "UNITE", "UNITS", "UNTIE", "EMIT",
        "MENU", "MINE", "MINT", "MIST", "MITE", "MUSE", "MUST", "MUTE", "NEST", "NETS", "NUTS",
        "SITE", "STEM", "STUN", "SUIT", "TENS", "TIES", "TIME", "TINS", "TUNE", "UNIT", "MEN",
        "NET", "NUT", "SET", "SIN", "SIT", "SUE", "SUM", "SUN", "TEN", "TIE", "TIN", "USE",
    ] },
    { base: "ORANGES", words: [
        "ORANGES", "GROANS", "ORANGE", "ORGANS", "RANGES", "REASON", "ANGER", "ARSON", "GEARS",
        "GROAN", "ORGAN", "RANGE", "SANER", "SNARE", "SNORE", "SONAR", "AGES", "EARN", "ERAS",
        "GEAR", "GOES", "GONE", "NEAR", "NOSE", "OARS", "ORES", "RAGE", "RAGS", "RANG", "ROSE",
        "SAGE", "SANE", "SANG", "SNAG", "SONG", "SORE", "AGO", "ARE", "EAR", "EGO", "ERA",
        "NAG", "NOR", "OAR", "ORE", "RAG", "RAN", "SEA", "SON",
    ] },
    { base: "BRIDGES", words: [
        "BRIDGES", "BRIDES", "BRIDGE", "RIDGES", "BIRDS", "BRIDE", "DIRGE", "DRIES", "GRIDS",
        "RIDES", "RIDGE", "BEDS", "BIDS", "BIRD", "DIGS", "DIRE", "GRID", "RIDE", "RIGS",
        "SIDE", "SIRE", "BED", "BID", "BIG", "DIG", "RED", "RID", "RIG", "SIR",
    ] },
    { base: "TRAINED", words: [
        "TRAINED", "RAINED", "RANTED", "RETAIN", "RETINA", "TIRADE", "AIRED", "DINER", "DRAIN",
        "IRATE", "TIRED", "TRADE", "TRAIN", "TREAD", "TRIED", "AIDE", "DARE", "DART", "DATE",
        "DEAR", "DIET", "DINE", "DIRT", "EARN", "EDIT", "IDEA", "NEAR", "NEAT", "RAID", "RAIN",
        "RANT", "RATE", "READ", "RIDE", "RIND", "TEND", "TIDE", "TIED", "AID", "AND", "ANT",
        "ART", "ATE", "DEN", "DIN", "EAT", "END", "NET", "TAN", "TAR", "TEA", "TEN", "TIN",
    ] },
]

init : U64 -> Model
init = |seed| deal(seed)

deal : U64 -> Model
deal = |seed| deal_round(seed, 1, 0, 0, [])

deal_round : U64, U64, U64, U64, List(Str) -> Model
deal_round = |seed, round, total, streak, history| {
    rack = (seed + round - 1) % List.len(racks)
    order = shuffle_letters(Str.to_utf8(rack_of_index(rack).base), U64.bitwise_xor(seed + round * 2654435761, 6364136223846793005))
    {
        seed: seed,
        rack: rack,
        order: order,
        found: [],
        misses: [],
        turns: 0,
        score: 0,
        over: Bool.False,
        round: round,
        total: total,
        streak: streak,
        history: history,
    }
}

update : Model, U64, Str -> Model
update = |model, _player, raw| match parse_command(raw) {
    Reset => deal(model.seed)
    Shuffle => if model.over { model } else { shuffle(model) }
    GiveUp => if model.over { model } else { { ..model, over: Bool.True, history: List.append(model.history, "giveup") } }
    Hint => hint(model)
    Next => if model.over {
        deal_round(model.seed, model.round + 1, model.total + model.score, if won(model) { model.streak + 1 } else { 0 }, List.append(model.history, "next"))
    } else {
        model
    }
    Guess(word) => guess(model, word)
    Invalid => model
}

## A bare word, `guess WORD`, `shuffle`, `giveup` and `reset`, in either case.
parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 32 {
        Invalid
    } else {
        text = upper_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        if text == "RESET" {
            Reset
        } else if text == "HINT" {
            Hint
        } else if text == "NEXT" {
            Next
        } else if text == "SHUFFLE" {
            Shuffle
        } else if text == "GIVEUP" or text == "GIVE UP" {
            GiveUp
        } else if List.len(args) == 2 and (List.get(args, 0) ?? "") == "GUESS" {
            letters_command(List.get(args, 1) ?? "")
        } else if List.len(args) == 1 {
            letters_command(text)
        } else {
            Invalid
        }
    }
}

letters_command : Str -> Command
letters_command = |word| {
    bytes = Str.to_utf8(word)
    if List.len(bytes) >= 3 and List.all(bytes, is_upper) { Guess(word) } else { Invalid }
}

## A submission must use rack letters only and must not repeat an earlier
## submission. It then uses a turn and either scores or counts as a miss.
guess : Model, Str -> Model
guess = |model, word| {
    rack = rack_of(model)
    legal = !model.over and buildable(rack.base, word) and !List.contains(model.found, word) and !List.contains(model.misses, word)
    if !legal {
        model
    } else {
        hit = List.contains(rack.words, word)
        found = if hit { List.append(model.found, word) } else { model.found }
        turns = model.turns + 1
        {
            ..model,
            found: found,
            misses: if hit { model.misses } else { List.append(model.misses, word) },
            turns: turns,
            score: if hit { model.score + points(word) } else { model.score },
            over: turns >= turn_limit or List.len(found) == List.len(rack.words),
            history: List.append(model.history, "guess ${word}"),
        }
    }
}

## Hint: first letter and length of the longest unfound word. Costs a turn,
## so it is a real decision late in the round; recorded for replay.
hint : Model -> Model
hint = |model| {
    rack = rack_of(model)
    unfound = List.keep_if(rack.words, |w| !List.contains(model.found, w))
    longest = List.fold(unfound, "", |best, w| if Str.count_utf8_bytes(w) > Str.count_utf8_bytes(best) { w } else { best })
    if model.over or longest == "" {
        model
    } else {
        turns = model.turns + 1
        { ..model, turns: turns, over: turns >= turn_limit, history: List.append(model.history, "hint") }
    }
}

hint_note : Model -> Str
hint_note = |model| {
    rack = rack_of(model)
    unfound = List.keep_if(rack.words, |w| !List.contains(model.found, w))
    longest = List.fold(unfound, "", |best, w| if Str.count_utf8_bytes(w) > Str.count_utf8_bytes(best) { w } else { best })
    if (List.last(model.history) ?? "") == "hint" and longest != "" {
        "Hint: a ${Str.count_utf8_bytes(longest).to_str()}-letter word starts with ${bytes_to_str(List.take_first(Str.to_utf8(longest), 1), "?")}."
    } else {
        ""
    }
}

shuffle : Model -> Model
shuffle = |model| {
    count = List.count_if(model.history, |step| step == "shuffle") + 1
    rng = U64.bitwise_xor(model.seed, U64.shl_wrap(count, 32))
    { ..model, order: shuffle_letters(model.order, rng), history: List.append(model.history, "shuffle") }
}

points : Str -> U64
points = |word| {
    len = Str.count_utf8_bytes(word)
    if len >= 7 { 8 } else if len == 6 { 5 } else if len == 5 { 3 } else if len == 4 { 2 } else { 1 }
}

won : Model -> Bool
won = |model| model.over and model.score >= target_score

## Seeded Fisher-Yates; a result equal to the input is rotated by one letter.
shuffle_letters : List(U8), U64 -> List(U8)
shuffle_letters = |letters, seed| {
    len = List.len(letters)
    steps = List.map_with_index(List.repeat(0, if len > 1 { len - 1 } else { 0 }), |_zero, i| len - 1 - i)
    mixed = List.fold(steps, { rng: seed, items: letters }, |acc, i| {
        next = Rng.step(acc.rng)
        { rng: next, items: swap_at(acc.items, i, next % (i + 1)) }
    })
    if mixed.items == letters and len > 1 { List.append(List.drop_first(letters, 1), byte_at(letters, 0)) } else { mixed.items }
}

rack_of_index : U64 -> Rack
rack_of_index = |index| List.get(racks, index) ?? { base: "", words: [] }

rack_of : Model -> Rack
rack_of = |model| rack_of_index(model.rack)

## Every letter of the word is used no more often than the rack holds it.
buildable : Str, Str -> Bool
buildable = |base, word| {
    pool = Str.to_utf8(base)
    letters = Str.to_utf8(word)
    List.len(letters) >= 3 and List.all(letters, |b| List.count_if(letters, |c| c == b) <= List.count_if(pool, |c| c == b))
}

# --- views and records --------------------------------------------------------

ending : Model -> Str
ending = |model| {
    rack = rack_of(model)
    missed = List.keep_if(rack.words, |w| !List.contains(model.found, w))
    result = if won(model) { "WON" } else { "LOST" }
    "Round over: ${result} with ${model.score.to_str()} points. Best word: ${rack.base}. Missed ${List.len(missed).to_str()}: ${Str.join_with(List.take_first(missed, 12), ", ")}"
}

last_note : Model -> Str
last_note = |model| {
    last = List.last(model.history) ?? ""
    word = List.get(Str.split_on(last, " "), 1) ?? ""
    if !Str.starts_with(last, "guess ") {
        ""
    } else if List.contains(model.found, word) {
        "${word} scores ${points(word).to_str()}."
    } else {
        "${word} is not in the word list."
    }
}

view : Model -> Str
view = |model| {
    rack = rack_of(model)
    letters = Str.join_with(List.map(model.order, letter_str), " ")
    status = "Round ${model.round.to_str()} · Total ${(model.total + model.score).to_str()} · Streak ${model.streak.to_str()} · Score ${model.score.to_str()}/${target_score.to_str()} · Turn ${model.turns.to_str()}/${turn_limit.to_str()} · Found ${List.len(model.found).to_str()}/${List.len(rack.words).to_str()}"
    tail = if model.over { "${ending(model)} Press Next for round ${(model.round + 1).to_str()}." } else if hint_note(model) != "" { hint_note(model) } else { last_note(model) }
    "ANAGRAM ARENA  seed=${model.seed.to_str()}\nRack: ${letters}\nFound: ${Str.join_with(model.found, ", ")}\n${status}\n${tail}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## Public projection: the rack, the player's own submissions and the score.
## The word list, the best word and the missed words appear only once the
## round is over.
records : Model -> Str
records = |model| {
    rack = rack_of(model)
    missed = if model.over { List.keep_if(rack.words, |w| !List.contains(model.found, w)) } else { [] }
    outcome = if !model.over { "in_progress" } else if won(model) { "won" } else { "lost" }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("anagram-arena") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "rack", value: RocJson.String(bytes_to_str(model.order, "")) },
        { key: "found", value: RocJson.from_strings(model.found) },
        { key: "misses", value: RocJson.from_strings(model.misses) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "target", value: RocJson.Number(target_score.to_str()) },
        { key: "turns_used", value: RocJson.Number(model.turns.to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "total", value: RocJson.Number((model.total + model.score).to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "turns_left", value: RocJson.Number((turn_limit - model.turns).to_str()) },
        { key: "words_total", value: RocJson.Number(List.len(rack.words).to_str()) },
        { key: "over", value: RocJson.Bool(model.over) },
        { key: "won", value: RocJson.Bool(won(model)) },
        { key: "best_word", value: RocJson.String(if model.over { rack.base } else { "" }) },
        { key: "missed_words", value: RocJson.from_strings(missed) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("anagram-arena") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${model.score.to_str()} points, ${List.len(model.found).to_str()} words in ${model.turns.to_str()} turns") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted move. The other
## fields are stored too and must agree with a replay of the moves.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "found", value: RocJson.from_strings(model.found) },
    { key: "misses", value: RocJson.from_strings(model.misses) },
    { key: "score", value: RocJson.Number(model.score.to_str()) },
    { key: "turns", value: RocJson.Number(model.turns.to_str()) },
    { key: "over", value: RocJson.Bool(model.over) },
    { key: "round", value: RocJson.Number(model.round.to_str()) },
    { key: "total", value: RocJson.Number(model.total.to_str()) },
    { key: "streak", value: RocJson.Number(model.streak.to_str()) },
]), "{}")

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "found", "misses", "score", "turns", "over"], |key| has_field(doc, key))
        numbers_valid = List.all(["version", "seed", "score", "turns"], |key| RocJson.has_number_u64(doc, key))
        history = RocJson.get_strings_or(doc, "history", [])
        replay = List.fold(history, { model: deal(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and RocJson.get_number_u64_or(doc, "version", 0) == 1 and replay.ok and rebuilt.history == history and rebuilt.found == RocJson.get_strings_or(doc, "found", []) and rebuilt.misses == RocJson.get_strings_or(doc, "misses", []) and rebuilt.score == RocJson.get_number_u64_or(doc, "score", 0) and rebuilt.turns == RocJson.get_number_u64_or(doc, "turns", 0) and rebuilt.over == RocJson.get_bool_or(doc, "over", Bool.False) and rebuilt.round == RocJson.get_number_u64_or(doc, "round", 1) and rebuilt.total == RocJson.get_number_u64_or(doc, "total", 0) and rebuilt.streak == RocJson.get_number_u64_or(doc, "streak", 0)
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------

is_upper : U8 -> Bool
is_upper = |b| b >= 65 and b <= 90

letter_str : U8 -> Str
letter_str = |b| bytes_to_str([b], "?")

set_byte : List(U8), U64, U8 -> List(U8)
set_byte = |items, index, value| match List.set(items, index, value) {
    Ok(next) => next
    Err(_) => items
}

swap_at : List(U8), U64, U64 -> List(U8)
swap_at = |items, i, j| {
    a = byte_at(items, i)
    b = byte_at(items, j)
    set_byte(set_byte(items, i, b), j, a)
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| List.get(bytes, index) ?? 0
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
upper_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }), "")
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }

# --- deterministic test oracle ---------------------------------------------------

## Three-letter arrangements of the rack that are not in its word list.
non_words : Model -> List(Str)
non_words = |model| {
    rack = rack_of(model)
    bytes = Str.to_utf8(rack.base)
    idx = List.map_with_index(bytes, |_b, i| i)
    List.fold(idx, [], |acc, i| List.fold(idx, acc, |acc2, j| List.fold(idx, acc2, |acc3, k| {
        word = bytes_to_str([byte_at(bytes, i), byte_at(bytes, j), byte_at(bytes, k)], "")
        if i != j and j != k and i != k and !List.contains(rack.words, word) { List.append(acc3, word) } else { acc3 }
    })))
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

fixture : Model
fixture = deal(2)

fixture_words : List(Str)
fixture_words = rack_of(fixture).words

expect deal(2) == fixture
expect rack_of(fixture).base == "STRANGE"
expect List.all(List.map_with_index(racks, |_r, i| i), |i| deal(i).rack == i and deal(i + 8).rack == i)
expect List.all(racks, |rack| Str.count_utf8_bytes(rack.base) == 7 and List.contains(rack.words, rack.base))
expect List.all(racks, |rack| List.all(rack.words, |w| buildable(rack.base, w)))
expect List.all(racks, |rack| List.all(rack.words, |w| List.count_if(rack.words, |v| v == w) == 1))
expect List.all(racks, |rack| List.len(rack.words) >= 20)
expect List.all(List.map_with_index(List.repeat(0, 24), |_z, i| i), |s| {
    m = deal(s)
    List.len(m.order) == 7 and buildable(bytes_to_str(m.order, ""), rack_of(m).base) and bytes_to_str(m.order, "") != rack_of(m).base
})
expect deal(2).order != deal(10).order
expect points("CAT") == 1 and points("CATS") == 2 and points("TRAIN") == 3 and points("GARDEN") == 5 and points("GARDENS") == 8

# Illegal input never changes state.
expect List.all([
    "", "nonsense", "QQQ", "SS", "STRANGER", "GUESS", "guess two words", "1234", "giveup now",
    Str.join_with(List.repeat("A", 40), ""),
], |cmd| update(fixture, 0, cmd) == fixture)

# Hits score by length, misses use a turn, repeats are rejected.
expect {
    one = update(fixture, 0, "strange")
    two = update(one, 0, "guess gnat")
    miss_word = List.first(non_words(fixture)) ?? "ZZZ"
    three = update(two, 0, miss_word)
    one.score == 8 and one.turns == 1 and one.found == ["STRANGE"] and two.score == 10 and update(two, 0, "GNAT") == two and three.misses == [miss_word] and three.turns == 3 and three.score == 10 and update(three, 0, miss_word) == three and !three.over
}

# Shuffling reorders the rack without using a turn.
expect {
    shuffled = update(fixture, 0, "shuffle")
    shuffled.order != fixture.order and shuffled.turns == 0 and buildable(bytes_to_str(shuffled.order, ""), "STRANGE") and update(shuffled, 0, "reset") == fixture
}

# Twenty misses end the round lost; the round is then frozen.
expect {
    lost = play(fixture, List.take_first(non_words(fixture), 20))
    lost.over and !won(lost) and lost.turns == 20 and lost.score == 0 and update(lost, 0, "strange") == lost and update(lost, 0, "shuffle") == lost and Str.contains(view(lost), "LOST")
}

# Long words win the round within the turn limit.
expect {
    best = List.take_first(fixture_words, 6)
    done = play(fixture, best)
    finished = play(done, List.take_first(non_words(fixture), 20))
    done.score >= target_score and !done.over and finished.over and won(finished) and finished.turns == 20 and Str.contains(view(finished), "WON")
}

# Giving up ends the round and reveals the list.
expect {
    gave = update(update(fixture, 0, "gnat"), 0, "giveup")
    gave.over and !won(gave) and Str.contains(records(gave), "\"best_word\":\"STRANGE\"") and update(gave, 0, "giveup") == gave
}

# Snapshot and restore round-trip at every step of a game.
expect {
    moves = List.concat(["shuffle"], List.concat(List.take_first(fixture_words, 4), List.take_first(non_words(fixture), 18)))
    walk = List.fold(moves, { model: fixture, ok: restore(snapshot(fixture)) == fixture }, |acc, move| {
        next = update(acc.model, 0, move)
        { model: next, ok: acc.ok and restore(snapshot(next)) == next }
    })
    walk.ok and walk.model.over and restore(snapshot(walk.model)) == walk.model
}
expect restore("not json") == init(0)
expect restore("{\"version\":1,\"seed\":2,\"history\":[],\"found\":[],\"misses\":[],\"score\":0,\"turns\":0,\"over\":false}") == fixture
expect restore("{\"version\":1,\"seed\":2,\"history\":[],\"found\":[],\"misses\":[],\"score\":8,\"turns\":0,\"over\":false}") == init(0)
expect restore("{\"version\":1,\"seed\":2,\"history\":[\"guess STRANGE\",\"guess STRANGE\"],\"found\":[\"STRANGE\"],\"misses\":[],\"score\":8,\"turns\":1,\"over\":false}") == init(0)

# Hidden information: no unfound word list entry or best word before the end.
expect {
    partway = play(fixture, ["gnat", "shuffle", List.first(non_words(fixture)) ?? "ZZZ"])
    text = records(partway)
    !Str.contains(text, "\"best_word\":\"STRANGE\"") and Str.contains(text, "\"missed_words\":[]") and !Str.contains(text, "GARNETS") and !Str.contains(view(partway), "GARNETS")
}

# Lane RF: hint costs a turn and names length+first letter without leaking the
# word; Next deals the following rack carrying total/streak; buttons declared.
expect {
    hinted = update(fixture, 0, "hint")
    hinted.turns == 1 and Str.contains(view(hinted), "Hint: a 7-letter word starts with") and
        !Str.contains(view(hinted), "STRANGE") and Str.contains(view(fixture), "[Hint]")
}
expect {
    done = play(fixture, List.take_first(fixture_words, 6))
    finished = play(done, List.take_first(non_words(fixture), 20))
    nxt = update(finished, 0, "next")
    update(fixture, 0, "next") == fixture and nxt.round == 2 and nxt.turns == 0 and
        nxt.total == finished.score and nxt.streak == 1 and restore(snapshot(nxt)) == nxt
}
