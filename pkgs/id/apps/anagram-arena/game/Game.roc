import lib.RocNum
import lib.RocText
import lib.RocJson
import rng.Rng
import primitives.OptionalCap

# Anagram Arena: a seeded rack of seven letters and a bundled word list for
# that rack. Each submission of letters from the rack uses one turn;
# dictionary words score by length, other buildable words are misses. Level 1
# allows 20 turns and is won with at least 24 net points; winning escalates
# the level (higher target, fewer turns, both capped so every rack stays
# winnable) and losing eases it back down. Hints and resets accrue debt that
# is deducted from the score and survives reset, so neither can be farmed.
# The round ends when the turns run out, every word is found or the player
# gives up; reaching the target early can be banked straight into the next
# round. The word list stays hidden until the round is over. Every rejected
# input explains itself (ERROR:/NOTICE:) and consumes nothing.

Rack : { base : Str, words : List(Str) }

Command : [Reset, Shuffle, GiveUp, Hint, Next, Help, Guess(Str), Invalid(Str)]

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
    level : U64,
    debt : U64,
    shift : U64,
    total : U64,
    streak : U64,
    history : List(Str),
    notice : Str,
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

## Round-1 setup; later rounds escalate from here (see target_for/limit_for).
turn_limit : U64
turn_limit = 20

target_score : U64
target_score = 24

## Free shuffles and paid hints are capped per round so neither can be farmed
## (or used to burn turns / grow the replay history without limit).
shuffle_cap : U64
shuffle_cap = 8

hint_cap : U64
hint_cap = 3

## Debt: each hint adds 2 and each redeal adds 1, deducted from the gross
## score to give the net score that must reach the target. Debt and the
## per-round hint count survive reset (only banking a round clears them),
## capped so a round always stays winnable.
debt_cap : U64
debt_cap = 12

hint_debt : U64
hint_debt = 2

help_line : Str
help_line = "Type a word made from the rack, or a Buttons command exactly as labelled (aliases h/s/n/r/q; brackets and case are ignored)."

## Escalation by level: +4 target per level capped at 40, -1 turn per level
## floored at 12. The caps keep every rack winnable: even the thinnest rack
## (CHAPTER) has 43 points in its twelve best words. Winning raises the
## level, losing lowers it (floor 1), so Next never just gets harder.
target_for : U64 -> U64
target_for = |level| if level <= 1 { target_score } else if level >= 5 { 40 } else { target_score + 4 * (level - 1) }

limit_for : U64 -> U64
limit_for = |level| if level <= 1 { turn_limit } else if level >= 9 { 12 } else { turn_limit + 1 - level }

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
deal = |seed| deal_round(seed, 1, 1, 0, 0, 0, 0, [])

## The rack rotates with the round and with every redeal (shift), so a reset
## after the answers were revealed never replays the same rack. Shift 0 keeps
## the legacy seed deal exactly (seed 0 is rack 0).
deal_round : U64, U64, U64, U64, U64, U64, U64, List(Str) -> Model
deal_round = |seed, round, level, total, streak, debt, shift, history| {
    rack = (seed % List.len(racks) + (round - 1) % List.len(racks) + shift % List.len(racks)) % List.len(racks)
    order = shuffle_letters(Str.to_utf8(rack_of_index(rack).base), U64.bitwise_xor(seed + round * 2654435761 + shift * 40503, 6364136223846793005))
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
        level: level,
        debt: debt,
        shift: shift,
        total: total,
        streak: streak,
        history: history,
        notice: "",
    }
}

## Net score: gross points minus hint/reset debt (saturating). The target,
## grade and banked total all use the net score.

net : Model -> U64
net = |model| RocNum.sub_floor(model.score, model.debt)

add_debt : U64, U64 -> U64
add_debt = |debt, amount| if debt + amount >= debt_cap { debt_cap } else { debt + amount }

update : Model, U64, Str -> Model
update = |model, _player, raw| match parse_command(raw) {
    Reset => reset_round(model)
    Shuffle => shuffle(model)
    GiveUp => give_up(model)
    Hint => hint(model)
    Next => next_round(model)
    Help => { ..model, notice: "Commands: a word or guess WORD; hint/clue (1 turn + ${hint_debt.to_str()} debt, max ${hint_cap.to_str()}/round, debt survives reset); shuffle/mix (free, max ${shuffle_cap.to_str()}/round); giveup/quit; next (bank a reached target, or advance: win raises the level, loss eases it); reset/retry (fresh rack, +1 debt, keeps round/level/total/streak/hint debt). Aliases: h s n r q. Button labels are exact commands." }
    Guess(word) => guess(model, word)
    Invalid(reason) => { ..model, notice: "ERROR: ${reason}" }
}

## Reset redeals the same round/level on the *next* rack in the cycle (never
## the rack whose answers may just have been revealed), keeping banked total
## and streak, discarding only the current attempt — and it is not free: it
## adds 1 debt, and hint debt plus the hints already used carry over, so
## hint/reset farming cannot wipe the cost. Recorded for replay; resetting
## an already-fresh rack is a NOTICE-only no-op that records and costs
## nothing (so the rack cannot be cycled for free either).
reset_round : Model -> Model
reset_round = |model| if model.turns == 0 and model.score == 0 and !model.over and List.is_empty(model.found) and List.is_empty(model.misses) {
    { ..model, notice: "NOTICE: already at a fresh rack for round ${model.round.to_str()} — nothing to reset, nothing charged." }
} else {
    fresh = deal_round(model.seed, model.round, model.level, model.total, model.streak, add_debt(model.debt, 1), model.shift + 1, List.append(model.history, "reset"))
    { ..fresh, notice: "Round ${model.round.to_str()} redealt on a fresh rack (+1 debt, debt now ${fresh.debt.to_str()}): level, total ${model.total.to_str()}, streak ${model.streak.to_str()} and hints used kept, this attempt discarded." }
}

give_up : Model -> Model
give_up = |model| if model.over {
    { ..model, notice: over_notice(model) }
} else {
    {
        ..model,
        over: Bool.True,
        history: List.append(model.history, "giveup"),
        notice: if net(model) >= target_for(model.level) { "Target already reached, so giving up banks the win." } else { "Gave up round ${model.round.to_str()}." },
    }
}

## Next advances after the round ends, or banks the win immediately once the
## net target is reached — no burning the remaining turns on hints/misses.
## A win raises the level (harder), a loss eases it (floor 1) on a fresh
## rack; banking clears the debt because it was already deducted from the
## net score added to the total.
next_level : Model -> U64
next_level = |model| if net(model) >= target_for(model.level) { model.level + 1 } else if model.level > 1 { model.level - 1 } else { 1 }

next_round : Model -> Model
next_round = |model| if model.over or net(model) >= target_for(model.level) {
    round = model.round + 1
    level = next_level(model)
    dealt = deal_round(model.seed, round, level, model.total + net(model), if net(model) >= target_for(model.level) { model.streak + 1 } else { 0 }, 0, model.shift, List.append(model.history, "next"))
    { ..dealt, notice: "Round ${round.to_str()} at level ${level.to_str()}: reach ${target_for(level).to_str()} net points in ${limit_for(level).to_str()} turns." }
} else {
    { ..model, notice: "NOTICE: next unlocks when the round ends or you reach ${target_for(model.level).to_str()} net points (${needed(model).to_str()} to go) — giveup or reset if you are stuck." }
}

over_notice : Model -> Str
over_notice = |model| "NOTICE: round ${model.round.to_str()} is over — type next for round ${(model.round + 1).to_str()} or reset to retry this round on a fresh rack."

## A bare word, `guess WORD` (also play/submit/try), and the command words
## with their aliases, canonicalised: either case, surrounding brackets or
## quotes (so a copied Buttons label like [hint] works verbatim), underscores
## as spaces, and trailing . ! ? punctuation are all ignored.
strip_lead : List(U8) -> List(U8)
strip_lead = |bytes| match List.first(bytes) {
    Ok(b) => if List.contains([91, 40, 123, 34, 39], b) { strip_lead(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => bytes
}

strip_trail : List(U8) -> List(U8)
strip_trail = |bytes| match List.get(bytes, if List.len(bytes) > 0 { List.len(bytes) - 1 } else { 0 }) {
    Ok(b) => if List.len(bytes) > 0 and List.contains([93, 41, 125, 34, 39, 46, 33, 63], b) { strip_trail(List.take_first(bytes, List.len(bytes) - 1)) } else { bytes }
    Err(_) => bytes
}

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 32 {
        Invalid("Too long — commands are at most 32 characters. Type help for the list.")
    } else {
        trimmed = upper_ascii(Str.trim(raw))
        spaced = bytes_to_str(List.map(Str.to_utf8(trimmed), |b| if b == 95 { 32 } else { b }), "")
        text = if spaced == "?" { spaced } else { Str.trim(bytes_to_str(strip_trail(strip_lead(Str.to_utf8(spaced))), "")) }
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        first = List.get(args, 0) ?? ""
        if text == "" {
            Invalid("Type a word made from the rack, or help for commands.")
        } else if List.contains(["RESET", "R", "RESTART", "REDEAL", "RETRY"], text) {
            Reset
        } else if List.contains(["HINT", "H", "CLUE"], text) {
            Hint
        } else if List.contains(["NEXT", "N", "CONTINUE", "ADVANCE"], text) {
            Next
        } else if List.contains(["SHUFFLE", "S", "SHUF", "MIX"], text) {
            Shuffle
        } else if List.contains(["GIVEUP", "GIVE UP", "GIVE-UP", "Q", "QUIT", "SURRENDER", "FORFEIT"], text) {
            GiveUp
        } else if List.contains(["HELP", "?", "COMMANDS"], text) {
            Help
        } else if List.contains(["GUESS", "PLAY", "SUBMIT", "TRY"], first) {
            if List.len(args) == 2 { letters_command(List.get(args, 1) ?? "") } else { Invalid("Use guess WORD with exactly one word after guess.") }
        } else if List.len(args) == 1 {
            letters_command(text)
        } else {
            Invalid("Unknown command — type a single word, or help for commands.")
        }
    }
}

letters_command : Str -> Command
letters_command = |word| {
    bytes = Str.to_utf8(word)
    if List.len(bytes) >= 3 and List.all(bytes, is_upper) {
        Guess(word)
    } else if List.all(bytes, is_upper) {
        Invalid("${word} is too short — words need at least 3 letters.")
    } else {
        Invalid("Letters only — type a word made from the rack, or help for commands.")
    }
}

## A submission must use rack letters only and must not repeat an earlier
## submission; rejections explain themselves and cost no turn. An accepted
## submission uses a turn and either scores or counts as a miss.
guess : Model, Str -> Model
guess = |model, word| {
    rack = rack_of(model)
    if model.over {
        { ..model, notice: over_notice(model) }
    } else if List.contains(model.found, word) or List.contains(model.misses, word) {
        { ..model, notice: "ERROR: already tried ${word} this round — no turn used." }
    } else if !buildable(rack.base, word) {
        { ..model, notice: "ERROR: ${word} cannot be built from this rack (each letter at most as often as the rack holds it) — no turn used." }
    } else {
        hit = List.contains(rack.words, word)
        found = if hit { List.append(model.found, word) } else { model.found }
        turns = model.turns + 1
        score = if hit { model.score + points(word) } else { model.score }
        over = turns >= limit_for(model.level) or List.len(found) == List.len(rack.words)
        base_notice = if hit { "${word} scores ${points(word).to_str()}." } else { "${word} is not in the word list." }
        {
            ..model,
            found: found,
            misses: if hit { model.misses } else { List.append(model.misses, word) },
            turns: turns,
            score: score,
            over: over,
            history: List.append(model.history, "guess ${word}"),
            notice: if hit and !over and RocNum.sub_floor(score, model.debt) >= target_for(model.level) and net(model) < target_for(model.level) {
                "${base_notice} Target reached — next banks the win, or keep playing for a better grade."
            } else {
                base_notice
            },
        }
    }
}

## Hint: length and opening letters of the longest unfound word. Costs a
## turn plus hint_debt debt, reveals one more letter per hint this round
## (never the whole word), and stops at hint_cap per round — the count and
## the debt both survive reset, so hints cannot be farmed or used to burn
## turns; recorded for replay. Rejected hints cost nothing.
hint : Model -> Model
hint = |model| {
    rack = rack_of(model)
    unfound = List.keep_if(rack.words, |w| !List.contains(model.found, w))
    longest = List.fold(unfound, "", |best, w| if Str.count_utf8_bytes(w) > Str.count_utf8_bytes(best) { w } else { best })
    used = steps_this_round(model, "hint", Bool.False)
    if model.over {
        { ..model, notice: over_notice(model) }
    } else if longest == "" {
        { ..model, notice: "NOTICE: every word is already found — no hint to give." }
    } else if used >= hint_cap {
        { ..model, notice: "NOTICE: no hints left this round (${hint_cap.to_str()} max, reset does not restore them) — no turn used." }
    } else {
        turns = model.turns + 1
        len = Str.count_utf8_bytes(longest)
        reveal = if used + 1 < len { used + 1 } else { len - 1 }
        shown = bytes_to_str(List.take_first(Str.to_utf8(longest), reveal), "?")
        blanks = Str.join_with(List.repeat("_", len - reveal), "")
        debt = add_debt(model.debt, hint_debt)
        {
            ..model,
            turns: turns,
            debt: debt,
            over: turns >= limit_for(model.level),
            history: List.append(model.history, "hint"),
            notice: "Hint ${(used + 1).to_str()}/${hint_cap.to_str()}: a ${len.to_str()}-letter word starts ${shown}${blanks} (cost 1 turn + ${hint_debt.to_str()} debt; debt now ${debt.to_str()}, net score ${RocNum.sub_floor(model.score, debt).to_str()}).",
        }
    }
}

## Free, but capped per round, and the result never spells the best word —
## shuffling cannot deal the answer face-up or grow history without limit.
shuffle : Model -> Model
shuffle = |model| {
    used = steps_this_round(model, "shuffle", Bool.True)
    if model.over {
        { ..model, notice: over_notice(model) }
    } else if used >= shuffle_cap {
        { ..model, notice: "NOTICE: no shuffles left this round (${shuffle_cap.to_str()} max) — reset redeals instead." }
    } else {
        count = List.count_if(model.history, |step| step == "shuffle") + 1
        rng = U64.bitwise_xor(model.seed, U64.shl_wrap(count, 32))
        candidate = shuffle_letters(model.order, rng)
        base = Str.to_utf8(rack_of(model).base)
        order = if candidate == base { List.append(List.drop_first(candidate, 1), RocText.byte_at(candidate, 0)) } else { candidate }
        {
            ..model,
            order: order,
            history: List.append(model.history, "shuffle"),
            notice: "Rack shuffled (${(used + 1).to_str()}/${shuffle_cap.to_str()} free this round).",
        }
    }
}

## Accepted steps of one kind since the current round began. The counter
## restarts at each recorded next; shuffles also restart at reset, but hints
## do not — resetting must not restore spent hints.
steps_this_round : Model, Str, Bool -> U64
steps_this_round = |model, kind, clear_on_reset| List.fold(model.history, 0, |count, step| if step == "next" or (clear_on_reset and step == "reset") { 0 } else if step == kind { count + 1 } else { count })

points : Str -> U64
points = |word| {
    len = Str.count_utf8_bytes(word)
    if len >= 7 { 8 } else if len == 6 { 5 } else if len == 5 { 3 } else if len == 4 { 2 } else { 1 }
}

won : Model -> Bool
won = |model| model.over and net(model) >= target_for(model.level)

## Net points still needed for the target (0 once reached; never underflows).
needed : Model -> U64
needed = |model| if net(model) >= target_for(model.level) { 0 } else { target_for(model.level) - net(model) }

## Turns left this round (saturating, so records stay sane for any model).
turns_left : Model -> U64
turns_left = |model| if model.turns >= limit_for(model.level) { 0 } else { limit_for(model.level) - model.turns }

## Best points still on the table: the longest unfound word's value.
best_unfound_points : Model -> U64
best_unfound_points = |model| List.fold(rack_of(model).words, 0, |best, w| if !List.contains(model.found, w) and points(w) > best { points(w) } else { best })

## End-of-round grade of the net score against this level's target.
grade : Model -> Str
grade = |model| {
    target = target_for(model.level)
    score = net(model)
    if score >= target + 16 { "S" } else if score >= target + 8 { "A" } else if score >= target { "B" } else if score * 4 >= target * 3 { "C" } else if score * 2 >= target { "D" } else { "F" }
}

## The goal line: what is needed, whether it is still reachable, and the
## DANGER states (out of reach, or down to the last turns) with the exits.
goal_line : Model -> Str
goal_line = |model| {
    left = turns_left(model)
    best = best_unfound_points(model)
    if net(model) >= target_for(model.level) {
        "GOAL REACHED with ${left.to_str()} turns to spare — next banks the win and the streak, or chase grade A at ${(target_for(model.level) + 8).to_str()} / S at ${(target_for(model.level) + 16).to_str()} net."
    } else if needed(model) > left * best {
        "DANGER: target out of reach — need ${needed(model).to_str()} net points but at most ${(left * best).to_str()} are possible in ${left.to_str()} turns. Type giveup then next (level eases), or reset to retry this round on a fresh rack."
    } else if left <= 3 {
        "DANGER: need ${needed(model).to_str()} net points in ${left.to_str()} turns — the best unfound word is worth ${best.to_str()}."
    } else {
        "GOAL: need ${needed(model).to_str()} more net points in ${left.to_str()} turns (best unfound word worth ${best.to_str()})."
    }
}

## Seeded Fisher-Yates; a result equal to the input is rotated by one letter.
shuffle_letters : List(U8), U64 -> List(U8)
shuffle_letters = |letters, seed| {
    len = List.len(letters)
    steps = List.map_with_index(List.repeat(0, if len > 1 { len - 1 } else { 0 }), |_zero, i| len - 1 - i)
    mixed = List.fold(steps, { rng: seed, items: letters }, |acc, i| {
        next = Rng.step(acc.rng)
        { rng: next, items: swap_at(acc.items, i, next % (i + 1)) }
    })
    if mixed.items == letters and len > 1 { List.append(List.drop_first(letters, 1), RocText.byte_at(letters, 0)) } else { mixed.items }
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
    next_round_number = model.round + 1
    level = next_level(model)
    direction = if won(model) { "escalated" } else { "eased" }
    "Round over: ${result} with ${net(model).to_str()}/${target_for(model.level).to_str()} net points (gross ${model.score.to_str()}, debt ${model.debt.to_str()}) — grade ${grade(model)}. Best word: ${rack.base}. Missed ${List.len(missed).to_str()}: ${Str.join_with(List.take_first(missed, 12), ", ")}. Type next for round ${next_round_number.to_str()} at level ${level.to_str()} (${direction}: target ${target_for(level).to_str()} in ${limit_for(level).to_str()} turns) or reset to retry this round on a fresh rack."
}

## State-aware Buttons row: every label is exactly a typed command, and only
## commands that would currently be accepted are offered (no dead buttons:
## next appears only once bankable or over, hint/shuffle vanish when spent).
buttons : Model -> Str
buttons = |model| {
    labels = if model.over {
        ["next", "reset", "help"]
    } else {
        List.concat(
            if steps_this_round(model, "hint", Bool.False) < hint_cap { ["hint"] } else { [] },
            List.concat(
                if steps_this_round(model, "shuffle", Bool.True) < shuffle_cap { ["shuffle"] } else { [] },
                List.concat(["giveup"], List.concat(if net(model) >= target_for(model.level) { ["next"] } else { [] }, ["reset", "help"])),
            ),
        )
    }
    "Buttons: ${Str.join_with(List.map(labels, |label| "[${label}]"), " ")}"
}

view : Model -> Str
view = |model| {
    rack = rack_of(model)
    letters = Str.join_with(List.map(model.order, letter_str), " ")
    status = "Round ${model.round.to_str()} · Level ${model.level.to_str()} · Total ${(model.total + net(model)).to_str()} · Streak ${model.streak.to_str()} · Score ${model.score.to_str()} - Debt ${model.debt.to_str()} = Net ${net(model).to_str()}/${target_for(model.level).to_str()} · Turn ${model.turns.to_str()}/${limit_for(model.level).to_str()} · Found ${List.len(model.found).to_str()}/${List.len(rack.words).to_str()}"
    progress = if model.over { ending(model) } else { goal_line(model) }
    "ANAGRAM ARENA  seed=${model.seed.to_str()}\nRack: ${letters}\nFound: ${Str.join_with(model.found, ", ")}\n${status}\n${progress}\n${model.notice}\n${buttons(model)}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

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
        { key: "target", value: RocJson.Number(target_for(model.level).to_str()) },
        { key: "turns_used", value: RocJson.Number(model.turns.to_str()) },
        { key: "turn_limit", value: RocJson.Number(limit_for(model.level).to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "net_score", value: RocJson.Number(net(model).to_str()) },
        { key: "total", value: RocJson.Number((model.total + net(model)).to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "turns_left", value: RocJson.Number(turns_left(model).to_str()) },
        { key: "grade", value: RocJson.String(if model.over { grade(model) } else { "" }) },
        { key: "hints_used", value: RocJson.Number(steps_this_round(model, "hint", Bool.False).to_str()) },
        { key: "shuffles_used", value: RocJson.Number(steps_this_round(model, "shuffle", Bool.True).to_str()) },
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
            { key: "summary", value: RocJson.String("${net(model).to_str()} net points, ${List.len(model.found).to_str()} words in ${model.turns.to_str()} turns") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted move. The other
## fields are stored too and must agree with a replay of the moves, so a
## forged score/debt/level/shift or an unreachable history fails closed to a
## fresh seed-zero deal. The notice is stored as well (rejected inputs set
## it without entering the history) but only honoured when it is the replay
## notice or an ERROR:/NOTICE:/Commands: refusal. Legacy snapshots without
## round/total/streak/notice/level/debt/shift still restore when their
## history is reachable under current rules, with the missing fields derived
## from the replay (a legacy reset now rotates the rack and adds debt, and a
## legacy loss now eases the level, so histories that farmed hint/reset or
## relied on the old flat escalation fail closed).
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
    { key: "level", value: RocJson.Number(model.level.to_str()) },
    { key: "debt", value: RocJson.Number(model.debt.to_str()) },
    { key: "shift", value: RocJson.Number(model.shift.to_str()) },
    { key: "total", value: RocJson.Number(model.total.to_str()) },
    { key: "streak", value: RocJson.Number(model.streak.to_str()) },
    { key: "notice", value: RocJson.String(model.notice) },
]), "{}")

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "found", "misses", "score", "turns", "over"], |key| has_field(doc, key))
        numbers_valid = List.all(["version", "seed", "score", "turns"], |key| RocJson.has_number_u64(doc, key))
        optional_numbers_valid = List.all(["round", "total", "streak", "level", "debt", "shift"], |key| !has_field(doc, key) or RocJson.has_number_u64(doc, key))
        notice_valid = !has_field(doc, "notice") or has_string_field(doc, "notice")
        history = RocJson.get_strings_or(doc, "history", [])
        replay = List.fold(history, { model: deal(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and optional_numbers_valid and notice_valid and has_array_field(doc, "history") and has_array_field(doc, "found") and has_array_field(doc, "misses") and RocJson.get_number_u64_or(doc, "version", 0) == 1 and replay.ok and rebuilt.history == history and rebuilt.found == RocJson.get_strings_or(doc, "found", []) and rebuilt.misses == RocJson.get_strings_or(doc, "misses", []) and rebuilt.score == RocJson.get_number_u64_or(doc, "score", 0) and rebuilt.turns == RocJson.get_number_u64_or(doc, "turns", 0) and rebuilt.over == RocJson.get_bool_or(doc, "over", Bool.False) and rebuilt.round == RocJson.get_number_u64_or(doc, "round", 1) and rebuilt.total == RocJson.get_number_u64_or(doc, "total", 0) and rebuilt.streak == RocJson.get_number_u64_or(doc, "streak", 0) and (!has_field(doc, "level") or rebuilt.level == RocJson.get_number_u64_or(doc, "level", 0)) and (!has_field(doc, "debt") or rebuilt.debt == RocJson.get_number_u64_or(doc, "debt", 0)) and (!has_field(doc, "shift") or rebuilt.shift == RocJson.get_number_u64_or(doc, "shift", 0))
        stored_notice = string_field(doc, "notice")
        notice_prefix = bytes_to_str(List.take_first(Str.to_utf8(stored_notice), 9), "")
        notice = if stored_notice != "" and Str.count_utf8_bytes(stored_notice) <= 480 and (stored_notice == rebuilt.notice or Str.contains(notice_prefix, "ERROR:") or Str.contains(notice_prefix, "NOTICE:") or Str.contains(notice_prefix, "Commands:")) { stored_notice } else { rebuilt.notice }
        if valid { { ..rebuilt, notice: notice } } else { init(0) }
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
    a = RocText.byte_at(items, i)
    b = RocText.byte_at(items, j)
    set_byte(set_byte(items, i, b), j, a)
}

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
upper_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }), "")
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }
has_string_field = |json, key| match RocJson.get(json, key) { Ok(value) => match RocJson.as_string(value) { Ok(_) => Bool.True Err(_) => Bool.False } Err(_) => Bool.False }
string_field = |json, key| match RocJson.get(json, key) { Ok(value) => match RocJson.as_string(value) { Ok(text) => text Err(_) => "" } Err(_) => "" }

# --- deterministic test oracle ---------------------------------------------------

## Three-letter arrangements of the rack that are not in its word list.
non_words : Model -> List(Str)
non_words = |model| {
    rack = rack_of(model)
    bytes = Str.to_utf8(rack.base)
    idx = List.map_with_index(bytes, |_b, i| i)
    List.fold(idx, [], |acc, i| List.fold(idx, acc, |acc2, j| List.fold(idx, acc2, |acc3, k| {
        word = bytes_to_str([RocText.byte_at(bytes, i), RocText.byte_at(bytes, j), RocText.byte_at(bytes, k)], "")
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

# Illegal input never changes gameplay, but always explains itself in the
# notice (and records nothing, so history cannot be farmed with junk).
expect List.all([
    "", "nonsense", "QQQ", "SS", "STRANGER", "GUESS", "guess two words", "1234", "giveup now",
    Str.join_with(List.repeat("A", 40), ""),
], |cmd| {
    rejected = update(fixture, 0, cmd)
    rejected.notice != "" and rejected.turns == 0 and rejected.score == 0 and
        rejected.found == fixture.found and rejected.misses == fixture.misses and
        rejected.history == fixture.history and rejected.order == fixture.order and
        Str.contains(view(rejected), rejected.notice)
})

# Hits score by length, misses use a turn, repeats are rejected with a notice.
expect {
    one = update(fixture, 0, "strange")
    two = update(one, 0, "guess gnat")
    miss_word = List.first(non_words(fixture)) ?? "ZZZ"
    three = update(two, 0, miss_word)
    repeat_hit = update(two, 0, "GNAT")
    repeat_miss = update(three, 0, miss_word)
    one.score == 8 and one.turns == 1 and one.found == ["STRANGE"] and two.score == 10 and
        repeat_hit.turns == two.turns and Str.contains(repeat_hit.notice, "ERROR: already tried GNAT") and
        three.misses == [miss_word] and three.turns == 3 and three.score == 10 and
        repeat_miss.turns == three.turns and Str.contains(repeat_miss.notice, "ERROR: already tried") and !three.over
}

# Shuffling reorders the rack without using a turn. Resetting a fresh (or
# only shuffled) rack is a free NOTICE no-op; resetting after a real attempt
# redeals the same round/level on the next rack for +1 debt (recorded).
expect {
    shuffled = update(fixture, 0, "shuffle")
    noop = update(shuffled, 0, "reset")
    played = update(fixture, 0, "gnat")
    reset = update(played, 0, "reset")
    shuffled.order != fixture.order and shuffled.turns == 0 and buildable(bytes_to_str(shuffled.order, ""), "STRANGE") and
        noop.history == ["shuffle"] and noop.debt == 0 and Str.contains(noop.notice, "NOTICE:") and
        reset.rack != fixture.rack and reset.round == 1 and reset.level == 1 and reset.turns == 0 and
        reset.score == 0 and reset.debt == 1 and reset.history == ["guess GNAT", "reset"] and
        restore(snapshot(reset)) == reset and update(fixture, 0, "reset").history == fixture.history
}

# Lose to completion: twenty misses end the round lost with grade F; the
# DANGER line fires before the end, and moves after the end explain the exits.
expect {
    almost = play(fixture, List.take_first(non_words(fixture), 18))
    lost = play(fixture, List.take_first(non_words(fixture), 20))
    late_guess = update(lost, 0, "strange")
    lost.over and !won(lost) and lost.turns == 20 and lost.score == 0 and
        Str.contains(view(almost), "DANGER: target out of reach") and
        Str.contains(view(lost), "LOST") and Str.contains(view(lost), "grade F") and
        late_guess.turns == lost.turns and Str.contains(late_guess.notice, "is over") and
        Str.contains(update(lost, 0, "shuffle").notice, "is over") and
        Str.contains(records(lost), "\"grade\":\"F\"") and Str.contains(records(lost), "\"turns_left\":0")
}

# Win to completion: long words reach the target, the goal line offers the
# bank, and playing out the turns finishes WON with a grade.
expect {
    best = List.take_first(fixture_words, 6)
    done = play(fixture, best)
    finished = play(done, List.take_first(non_words(fixture), 14))
    done.score >= target_score and !done.over and Str.contains(view(done), "GOAL REACHED") and
        finished.over and won(finished) and finished.turns == 20 and
        Str.contains(view(finished), "WON") and Str.contains(view(finished), "grade A") and
        grade(finished) == "A" and Str.contains(records(finished), "\"outcome\":\"won\"")
}

# Giving up ends the round and reveals the list; giving up again is a notice.
expect {
    gave = update(update(fixture, 0, "gnat"), 0, "giveup")
    gave.over and !won(gave) and Str.contains(records(gave), "\"best_word\":\"STRANGE\"") and
        Str.contains(update(gave, 0, "giveup").notice, "is over")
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

# The notice survives a snapshot even when a rejected input set it; a legacy
# snapshot without notice/round/total/streak rebuilds the notice by replay,
# and a mistyped optional field fails closed instead of defaulting.
expect {
    noticed = update(fixture, 0, "QQQ")
    legacy_hint = restore("{\"version\":1,\"seed\":2,\"history\":[\"hint\"],\"found\":[],\"misses\":[],\"score\":0,\"turns\":1,\"over\":false}")
    restore(snapshot(noticed)) == noticed and legacy_hint.turns == 1 and
        Str.contains(legacy_hint.notice, "Hint 1/3") and
        restore("{\"version\":1,\"seed\":2,\"history\":[],\"found\":[],\"misses\":[],\"score\":0,\"turns\":0,\"over\":false,\"round\":\"2\"}") == init(0)
}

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
    hinted.turns == 1 and Str.contains(view(hinted), "Hint 1/3: a 7-letter word starts G______") and
        !Str.contains(view(hinted), "GARNETS") and !Str.contains(view(hinted), "STRANGE") and hinted.debt == 2 and
        Str.contains(view(fixture), "Buttons: [hint] [shuffle] [giveup] [reset] [help]") and
        Str.contains(view(fixture), "GOAL: need 24 more net points in 20 turns")
}
expect {
    done = play(fixture, List.take_first(fixture_words, 6))
    finished = play(done, List.take_first(non_words(fixture), 14))
    nxt = update(finished, 0, "next")
    early = update(fixture, 0, "next")
    early.round == 1 and Str.contains(early.notice, "NOTICE: next unlocks") and
        nxt.round == 2 and nxt.turns == 0 and nxt.total == finished.score and nxt.streak == 1 and
        restore(snapshot(nxt)) == nxt
}

# Lane VO: aliases and case/punctuation leniency all reach the same commands.
expect {
    update(fixture, 0, "clue").turns == 1 and update(fixture, 0, "H").turns == 1 and
        update(fixture, 0, "hint!").turns == 1 and update(fixture, 0, "mix").history == ["shuffle"] and
        update(fixture, 0, "S").history == ["shuffle"] and update(fixture, 0, "try gnat").found == ["GNAT"] and
        update(fixture, 0, "play GNAT.").found == ["GNAT"] and update(fixture, 0, "give up").over and
        update(fixture, 0, "q").over and Str.contains(update(fixture, 0, "help").notice, "Commands:") and
        Str.contains(update(fixture, 0, "?").notice, "Commands:") and
        Str.contains(update(fixture, 0, "n").notice, "NOTICE: next unlocks") and
        Str.contains(update(fixture, 0, "retry").notice, "fresh rack")
}

# Lane VO: hints reveal one more letter each, cap at three per round, and a
# rejected hint costs no turn; shuffles cap at eight and never spell the
# best word face-up.
expect {
    hinted = play(fixture, ["hint", "hint", "hint"])
    fourth = update(hinted, 0, "hint")
    shuffled = play(fixture, List.repeat("shuffle", 8))
    ninth = update(shuffled, 0, "shuffle")
    hinted.turns == 3 and Str.contains(hinted.notice, "Hint 3/3") and Str.contains(hinted.notice, "GAR____") and
        fourth.turns == 3 and Str.contains(fourth.notice, "NOTICE: no hints left") and hinted.debt == 6 and
        shuffled.turns == 0 and bytes_to_str(shuffled.order, "") != "STRANGE" and
        ninth.order == shuffled.order and Str.contains(ninth.notice, "NOTICE: no shuffles left") and
        restore(snapshot(shuffled)) == shuffled
}

# Lane VO: Next escalates target/turns with winnable caps, banks a reached
# target without burning turns, and reset keeps round/total/streak.
expect {
    target_for(1) == 24 and target_for(2) == 28 and target_for(3) == 32 and target_for(4) == 36 and
        target_for(5) == 40 and target_for(20) == 40 and limit_for(1) == 20 and limit_for(2) == 19 and
        limit_for(8) == 13 and limit_for(9) == 12 and limit_for(20) == 12
}
expect {
    done = play(fixture, List.take_first(fixture_words, 6))
    banked = update(done, 0, "next")
    played = update(banked, 0, "hint")
    reset = update(played, 0, "reset")
    !done.over and banked.round == 2 and banked.streak == 1 and banked.total == done.score and
        Str.contains(view(banked), "Score 0 - Debt 0 = Net 0/28") and Str.contains(view(banked), "Turn 0/19") and
        Str.contains(records(banked), "\"target\":28") and Str.contains(records(banked), "\"turn_limit\":19") and
        banked.level == 2 and reset.round == 2 and reset.level == 2 and reset.total == banked.total and
        reset.streak == 1 and reset.debt == 3 and reset.turns == 0 and reset.score == 0 and
        restore(snapshot(reset)) == reset
}

# Lane VO: losing then advancing resets the streak, giving up after reaching
# the target still wins, and records saturate turns_left instead of
# underflowing on an out-of-range model.
expect {
    lost = play(fixture, List.take_first(non_words(fixture), 20))
    advanced = update(lost, 0, "next")
    done = play(fixture, List.take_first(fixture_words, 6))
    banked_by_giveup = update(done, 0, "giveup")
    advanced.round == 2 and advanced.level == 1 and advanced.streak == 0 and advanced.total == 0 and
        banked_by_giveup.over and won(banked_by_giveup) and
        Str.contains(records({ ..fixture, turns: 99 }), "\"turns_left\":0") and
        needed(fixture) == 24 and needed(done) == 0 and turns_left(fixture) == 20
}

expect {
    helped = update(init(1766560007919), 0, "help")
    restore(snapshot(helped)).notice == helped.notice
}

# Lane YV/HR: Buttons labels are verbatim typed commands and state-aware —
# next is offered only when bankable/over, hint vanishes once spent — and a
# copied label like [hint] parses as that command.
expect {
    done = play(fixture, List.take_first(fixture_words, 6))
    gave = update(fixture, 0, "giveup")
    hints_spent = play(fixture, ["hint", "hint", "hint"])
    Str.contains(view(fixture), "Buttons: [hint] [shuffle] [giveup] [reset] [help]") and
        !Str.contains(view(fixture), "[next]") and Str.contains(view(done), "[next]") and
        Str.contains(view(gave), "Buttons: [next] [reset] [help]") and
        !Str.contains(view(hints_spent), "[hint]") and
        update(fixture, 0, "[hint]").turns == 1 and update(fixture, 0, "[shuffle]").history == ["shuffle"]
}

# Lane YV/HR: canonicalisation (brackets, underscores, case) reaches the same
# commands; ERROR:/NOTICE: refusals consume no turn, history or round.
expect {
    err = update(fixture, 0, "QQQ")
    locked = update(fixture, 0, "next")
    update(fixture, 0, "[guess gnat]").found == ["GNAT"] and
        update(fixture, 0, "guess_gnat").found == ["GNAT"] and
        update(fixture, 0, "(gnat)").found == ["GNAT"] and
        Str.contains(err.notice, "ERROR:") and err.turns == 0 and err.history == [] and
        Str.contains(locked.notice, "NOTICE:") and locked.round == 1 and locked.turns == 0
}

# Lane YV/HR: hint debt and the spent hint count survive reset (which also
# rotates the rack and adds its own debt), and debt is deducted from the
# banked total — hints cannot be farmed by resetting.
expect {
    hinted = play(fixture, ["hint", "hint", "hint"])
    reset = update(hinted, 0, "reset")
    refused = update(reset, 0, "hint")
    word = List.first(rack_of(reset).words) ?? ""
    scored = update(reset, 0, word)
    hinted_done = play(hinted, List.take_first(fixture_words, 6))
    banked = update(hinted_done, 0, "next")
    hinted.debt == 6 and reset.debt == 7 and reset.rack != fixture.rack and reset.turns == 0 and
        Str.contains(records(reset), "\"hints_used\":3") and Str.contains(records(reset), "\"debt\":7") and
        refused.turns == 0 and Str.contains(refused.notice, "NOTICE: no hints left") and
        scored.score == points(word) and net(scored) == RocNum.sub_floor(points(word), 7) and
        restore(snapshot(scored)) == scored and
        net(hinted_done) == 30 and banked.total == 30 and banked.debt == 0 and banked.level == 2
}

# Lane YV/HR: winning escalates the level, losing eases it back (fresh rack,
# lower target) instead of next always getting harder.
expect {
    done = play(fixture, List.take_first(fixture_words, 6))
    banked = update(done, 0, "next")
    gave = update(banked, 0, "giveup")
    eased = update(gave, 0, "next")
    banked.level == 2 and Str.contains(view(gave), "eased") and
        eased.round == 3 and eased.level == 1 and eased.total == banked.total and
        Str.contains(records(eased), "\"target\":24") and Str.contains(view(eased), "Net 0/24") and
        restore(snapshot(eased)) == eased
}

# Lane YV/HR: reset after the answers were revealed rotates to a fresh rack
# (no replaying the revealed list) and the new rack hides its best word.
expect {
    gave = update(fixture, 0, "giveup")
    reset = update(gave, 0, "reset")
    reset.rack != fixture.rack and !reset.over and reset.debt == 1 and reset.round == 1 and
        Str.contains(records(reset), "\"best_word\":\"\"") and restore(snapshot(reset)) == reset
}

# Lane YV/HR: forged debt/level or mistyped fields fail closed; a legacy
# snapshot without level/debt/shift derives them from the replay.
expect {
    legacy = restore("{\"version\":1,\"seed\":2,\"history\":[\"hint\"],\"found\":[],\"misses\":[],\"score\":0,\"turns\":1,\"over\":false}")
    legacy.debt == 2 and legacy.level == 1 and legacy.shift == 0 and
        restore("{\"version\":1,\"seed\":2,\"history\":[\"hint\"],\"found\":[],\"misses\":[],\"score\":0,\"turns\":1,\"over\":false,\"round\":1,\"level\":1,\"debt\":0,\"shift\":0,\"total\":0,\"streak\":0}") == init(0) and
        restore("{\"version\":1,\"seed\":2,\"history\":[],\"found\":[],\"misses\":[],\"score\":0,\"turns\":0,\"over\":false,\"level\":9}") == init(0) and
        restore("{\"version\":1,\"seed\":2,\"history\":[],\"found\":\"STRANGE\",\"misses\":[],\"score\":0,\"turns\":0,\"over\":false}") == init(0)
}
