import kit.Commands
import kit.Panel
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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

## `bytes` holds the 16 bytes of the identifier, most significant first.
## `kind` is "uuid" or "ulid".
Ident : { kind : Str, bytes : List(U64) }
Parsed : { ok : Bool, id : Ident }

## `mode` is the last result shown: "", "inspect", "compare" or "sort".
## The `chal` fields hold the arcade challenge; `hist` is its replay log.
Model : { mode : Str, ids : List(Ident), saved : List(Ident), message : Str, ok : Bool, chal : Bool, base : U64, round_no : U64, score : U64, streak : U64, tries : U64, hinted : Bool, done : Bool, over : Bool, won : Bool, hist : List(Str), level : U64, lives : U64, bank : U64, seed : U64, step : U64, debt : U64, undos : U64 }

title = "UUID & ULID Inspector"
app_id = "uuid-ulid-inspect"
help = "inspect <id>, compare <a> <b>, sort <2-8 ids>, save, forget, example. challenge (play) starts the arcade game from the host seed: answer/guess <text>, hint (full cost, owed if score is short), undo (twice a level), next, restart after game over, lab/quit exits; 3 lives, reach the GOAL before rounds run out, winning banks excess into a harder level. Try example, then inspect the identifier it shows."

## State-aware declared buttons: every label typed verbatim (brackets
## and case included) is a live command in that state, so no row offers
## a dead control: undo appears only while an undo is actually available,
## and reset is lab-only (mid-game it is refused by name instead).
buttons : Model -> Str
buttons = |model| {
    can_undo = !List.is_empty(model.hist) and model.undos < 2
    if !model.chal { "Buttons: [Example] [Challenge] [Help] [Reset]" }
    else if model.over { "Buttons: [Next] [Restart] [Lab] [Help]" }
    else if model.done and can_undo { "Buttons: [Next] [Undo] [Lab] [Help]" }
    else if model.done { "Buttons: [Next] [Lab] [Help]" }
    else if can_undo { "Buttons: [Hint] [Undo] [Lab] [Help]" }
    else { "Buttons: [Hint] [Lab] [Help]" }
}

## Help never carries an identifier or answer while a round is live:
## the lab text (and its example route) is an oracle mid-challenge.
help_for : Model -> Str
help_for = |model|
    if model.chal { "Challenge level ${model.level.to_str()}: GOAL ${goal_of(model.level).to_str()} in ${rounds_of(model.level).to_str()} rounds, ${model.lives.to_str()} lives. answer <text>, hint costs ${hint_cost_of(model.level).to_str()} (owed if score is short), undo twice a level, next after a resolved round, restart after game over, lab exits. Inspector, example and saved identifiers stay hidden until lab." }
    else { help }

max_saved : U64
max_saved = 8

max_sort : U64
max_sort = 8

## The host seed picks the starting offset and a stride coprime with the
## pool size, so sessions do not all walk the pool in the same order.
step_of : U64 -> U64
step_of = |seed| List.get([1, 5, 7, 11, 13, 17, 19, 23], seed % 8) ?? 1

init : U64 -> Model
init = |seed| { mode: "", ids: [], saved: [], message: help, ok: Bool.True, chal: Bool.False, base: 0, round_no: 0, score: 0, streak: 0, tries: 0, hinted: Bool.False, done: Bool.False, over: Bool.False, won: Bool.False, hist: [], level: 0, lives: 0, bank: 0, seed: seed % List.len(pool), step: step_of(seed), debt: 0, undos: 0 }

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat([buttons(model)], lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => fail(model, "Use at most 400 UTF-8 bytes. Enter help for the commands.")
    Multiline => fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help_for(model) }
    Reset => reset_model(model)
    Example => example_model(model)
    Submit(words) => apply(model, words)
}

## Every refusal is a NOTICE and leaves the state otherwise intact.
fail : Model, Str -> Model
fail = |model, text| { ..model, ok: Bool.False, message: if Str.starts_with(text, "NOTICE:") { text } else { "NOTICE: ${text}" } }

## Reset is lab-only and keeps the host-seed setup; mid-game it would be
## a free escape from a bad round, so it is refused by name.
reset_model : Model -> Model
reset_model = |model|
    if model.chal { fail(model, "Reset is unavailable during the challenge: lab exits (losing the level), restart works after game over.") }
    else { { ..init(0), seed: model.seed, step: model.step } }

example_model : Model -> Model
example_model = |model|
    if model.chal { fail(model, "Example is unavailable during the challenge: answer, hint, undo, next, restart after game over, or lab to exit first.") }
    else { apply(model, ["inspect", "01AN4Z07BY79KA1307SR9X4MV3"]) }

## The first word that does not parse, or "" when all do.
first_bad : List(Str) -> Str
first_bad = |words| List.fold_until(words, "", |found, w| if parse_id(w).ok { Continue(found) } else { Break(w) })

## A button label typed verbatim: brackets and case do not matter.
unbracket : Str -> Str
unbracket = |word| {
    bytes = Str.to_utf8(word)
    inner = if List.first(bytes) == Ok(91) { List.drop_first(bytes, 1) } else { bytes }
    trimmed = if List.last(inner) == Ok(93) { List.drop_last(inner, 1) } else { inner }
    Str.from_utf8_lossy(trimmed)
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    raw_verb = unbracket(lower_text(Commands.arg(words, 0)))
    verb =
        if raw_verb == "play" { "challenge" }
        else if raw_verb == "guess" { "answer" }
        else if raw_verb == "quit" or raw_verb == "exit" { "lab" }
        else if raw_verb == "again" { "restart" }
        else { raw_verb }
    rest = List.drop_first(words, 1)
    count = List.len(rest)
    bad = first_bad(rest)
    if verb == "" {
        fail(model, "Enter a command. ${help_for(model)}")
    } else if verb == "buttons:" or verb == "buttons" {
        fail(model, "Type one button label from the Buttons row, like hint. ${buttons(model)}")
    } else if verb == "help" {
        if count == 0 { { ..model, ok: Bool.True, message: help_for(model) } } else { fail(model, "Enter help on its own.") }
    } else if verb == "reset" {
        if count == 0 { reset_model(model) } else { fail(model, "Enter reset on its own.") }
    } else if verb == "example" {
        if count == 0 { example_model(model) } else { fail(model, "Enter example on its own.") }
    } else if verb == "challenge" {
        if count == 1 and lower_text(Commands.arg(rest, 0)) == "off" {
            if model.chal { exit_game(model) } else { fail(model, "No challenge running to turn off. Enter challenge to start.") }
        } else if model.chal { fail(model, "Challenge already running: answer, hint, undo, next, restart after game over, or lab to exit.") }
        else if count == 0 { start_game(model, model.seed, 1, 0, model.step) }
        else { fail(model, "Enter challenge on its own (the host seed picks the questions; seed/level/bank are snapshot fields, not commands), or challenge off.") }
    } else if verb == "lab" {
        if count != 0 { fail(model, "Enter lab on its own to leave the challenge.") }
        else if model.chal { exit_game(model) }
        else { fail(model, "No challenge running. Enter challenge to start, or inspect an identifier.") }
    } else if verb == "undo" {
        if count == 0 { undo_game(model) } else { fail(model, "Enter undo on its own.") }
    } else if verb == "restart" {
        if count == 0 { restart_game(model) } else { fail(model, "Enter restart on its own.") }
    } else if verb == "answer" {
        answer_game(model, rest)
    } else if verb == "hint" {
        if count == 0 { hint_game(model) } else { fail(model, "Enter hint on its own.") }
    } else if verb == "next" {
        if count == 0 { next_game(model) } else { fail(model, "Enter next on its own.") }
    } else if model.chal and (verb == "inspect" or verb == "compare" or verb == "sort" or verb == "save" or verb == "forget") {
        fail(model, "Challenge running: the inspector is hidden until lab. answer, hint, undo, next, restart after game over, or lab to exit first.")
    } else if verb == "inspect" or verb == "compare" or verb == "sort" {
        wanted =
            if verb == "inspect" { count == 1 }
            else if verb == "compare" { count == 2 }
            else { count >= 2 and count <= max_sort }
        if !wanted { fail(model, usage(verb)) }
        else if bad != "" { fail(model, bad_id(bad)) }
        else {
            ids = List.map(rest, |w| parse_id(w).id)
            note =
                if verb == "inspect" { "Times are UTC. Version and variant come from the bits, not from how the identifier was made." }
                else if verb == "compare" { "Identifiers compare as 128-bit numbers, the order of their bytes. ULID text sorts the same way." }
                else { "Sorted as 128-bit numbers, smallest first. Equal identifiers keep their order." }
            { ..model, mode: verb, ids, ok: Bool.True, message: note }
        }
    } else if verb == "save" {
        if count == 0 { when_saving(model) } else { fail(model, "Enter save on its own to keep the inspected identifier.") }
    } else if verb == "forget" {
        if count != 0 { fail(model, "Enter forget on its own to clear the saved identifiers.") }
        else if List.is_empty(model.saved) { fail(model, "No saved identifiers to forget. Inspect one, then save it.") }
        else { { ..model, saved: [], ok: Bool.True, message: "Cleared the saved identifiers." } }
    } else {
        fail(model, "Unknown command '${raw_verb}'. ${help_for(model)}")
    }
}

when_saving : Model -> Model
when_saving = |model| match List.first(model.ids) {
    Ok(id) =>
        if model.mode != "inspect" { fail(model, "Inspect an identifier first, then save it.") }
        else if List.any(model.saved, |s| s == id) { fail(model, "That identifier is already saved.") }
        else if List.len(model.saved) >= max_saved { fail(model, "Up to 8 identifiers can be saved. Enter forget to clear them.") }
        else { { ..model, saved: List.append(model.saved, id), ok: Bool.True, message: "Saved ${canonical(id)}." } }
    Err(_) => fail(model, "Inspect an identifier first, then save it.")
}

## Arcade challenge: level 1 is 5 rounds striding a 24-question pool, reach 300
## to win, with 3 lives (an exhausted round costs one). Correct scores
## 100/60/30 by attempt, plus a streak bonus of 10 per consecutive correct
## round (capped at 30) and a round bonus of 10 per round past the first,
## so later rounds pay more. A hint costs points (25 on level 1, more on
## higher levels) and resets the streak, once a round. Winning banks the
## excess over the goal (capped at 100) as the starting score of the next,
## harder level: more rounds, a higher goal, dearer hints, and from
## level 3 only 2 attempts a round; levels keep escalating past 5 (goal
## and hint cost keep rising). A hint is never free: what the score
## cannot pay becomes debt taken from the next correct gain. Undo (twice
## a level, never after game over) replays the round log minus its last
## move, so snapshots stay exact. Restart only works after game over and
## preserves the level/bank setup on a fresh stride offset; quitting to
## the lab loses the level, and the next challenge starts at a new offset.
goal_of : U64 -> U64
goal_of = |level| if level <= 1 { 300 } else { 300 + 150 * (level - 1) }

rounds_of : U64 -> U64
rounds_of = |level| if level <= 1 { 5 } else if 4 + level > 9 { 9 } else { 4 + level }

hint_cost_of : U64 -> U64
hint_cost_of = |level| if level <= 1 { 25 } else { 25 + 15 * (level - 1) }

attempts_of : U64 -> U64
attempts_of = |level| if level >= 3 { 2 } else { 3 }

Seed : { ok : Bool, value : U64 }

## A small natural number word, at most `cap` (snapshot fields only;
## seed/level/bank are never typed commands, so they cannot be forged
## from the prompt to start at a chosen question or bank).
parse_nat : Str, U64 -> Seed
parse_nat = |word, cap| {
    bytes = Str.to_utf8(word)
    if List.is_empty(bytes) or List.any(bytes, |c| c < 48 or c > 57) { { ok: Bool.False, value: 0 } }
    else {
        value = List.fold(bytes, 0, |acc, c| if acc > cap { acc } else { acc * 10 + (U8.to_u64(c) - 48) })
        { ok: value <= cap, value }
    }
}

Question : { prompt : List(Str), answers : List(Str), hint_text : Str, reveal : Str }

## Answers are stored cleaned: lower case, letters and digits only.
pool : List(Question)
pool = [
    { prompt: ["What kind/version is this identifier?", "919108f7-52d1-4320-9bac-f847db4148a8", "Answer like: v4, v1, ulid, nil, invalid"], answers: ["v4", "uuidv4", "version4", "uuidversion4", "4"], hint_text: "The 13th hex digit (first of group 3) is the version.", reveal: "UUID v4: version nibble 4, variant digit 9." },
    { prompt: ["Which ULID is earlier?", "A: 01AN4Z07BY79KA1307SR9X4MV3", "B: 01FWHE4YDGFK1SHH6W1G60EECF", "Answer: first or second"], answers: ["first", "a", "1", "01an4z07by79ka1307sr9x4mv3"], hint_text: "The first 10 ULID characters encode the time; compare left to right.", reveal: "The first ULID is earlier: 2016, against 2022 for the second." },
    { prompt: ["In what year was this version 1 UUID made?", "c232ab00-9414-11ec-b3c8-9f6bdeced846", "Answer: a four-digit year"], answers: ["2022"], hint_text: "Version 1 embeds Gregorian time in the first three groups; decode them as 100 ns ticks from 1582.", reveal: "2022: it decodes to 2022-02-22T19:22:22Z." },
    { prompt: ["Which identifier is invalid?", "A: 01AN4Z07BY79KA1307SR9X4MV3", "B: 01AN4Z07BY79KA1307SR9X4MVU", "Answer: first or second"], answers: ["second", "b", "2", "01an4z07by79ka1307sr9x4mvu"], hint_text: "ULIDs use Crockford base-32, which has no I, L, O or U.", reveal: "The second is invalid: U is not a Crockford base-32 character." },
    { prompt: ["What is this special UUID called?", "00000000-0000-0000-0000-000000000000", "Answer like: nil, max, v4"], answers: ["nil", "niluuid", "zero", "allzero", "zeros"], hint_text: "Every bit is zero.", reveal: "The nil UUID: every bit is 0." },
    { prompt: ["What kind/version is this identifier?", "6ba7b810-9dad-11d1-80b4-00c04fd430c8", "Answer like: v4, v1, ulid, nil, invalid"], answers: ["v1", "uuidv1", "version1", "uuidversion1", "1"], hint_text: "The 13th hex digit is the version; the variant digit is 8.", reveal: "UUID v1: version nibble 1, variant digit 8." },
    { prompt: ["What kind of identifier is this?", "01FWHE4YDGFK1SHH6W1G60EECF", "Answer like: v4, v1, ulid, nil, invalid"], answers: ["ulid"], hint_text: "26 Crockford base-32 characters; the first 10 encode milliseconds.", reveal: "A ULID: 26 Crockford base-32 characters." },
    { prompt: ["In what year was this ULID made?", "01AN4Z07BY79KA1307SR9X4MV3", "Answer: a four-digit year"], answers: ["2016"], hint_text: "The first 10 characters encode milliseconds since 1970; decode that prefix as base-32.", reveal: "2016: it decodes to 2016-06-13T13:25:20.894Z." },
    { prompt: ["In what year was this version 7 UUID made?", "017f22e2-79b0-7cc3-98c4-dc0c0c07398f", "Answer: a four-digit year"], answers: ["2022"], hint_text: "Version 7 starts with Unix milliseconds in the first 48 bits; read them as hex.", reveal: "2022: it decodes to 2022-02-22T19:22:22.000Z." },
    { prompt: ["What is this special UUID called?", "ffffffff-ffff-ffff-ffff-ffffffffffff", "Answer like: nil, max, v4"], answers: ["max", "maxuuid", "allones", "ones"], hint_text: "Every bit is one.", reveal: "The max UUID: every bit is 1." },
    { prompt: ["Which identifier is invalid?", "A: 8AN4Z07BY79KA1307SR9X4MV3", "B: 01AN4Z07BY79KA1307SR9X4MV3", "Answer: first or second"], answers: ["first", "a", "1", "8an4z07by79ka1307sr9x4mv3"], hint_text: "A ULID's first character must be 0 to 7 so the value fits in 128 bits.", reveal: "The first is invalid: a ULID must start with 0 to 7." },
    { prompt: ["What kind/version is this identifier?", "1ec9414c-232a-6b00-b3c8-9f6bdeced846", "Answer like: v4, v1, v6, v7, ulid"], answers: ["v6", "uuidv6", "version6", "uuidversion6", "6"], hint_text: "The 13th hex digit is the version; this one reorders Gregorian time.", reveal: "UUID v6: reordered Gregorian time, version nibble 6." },
    { prompt: ["What kind/version is this identifier?", "017f22e2-79b0-7cc3-a98c-4dc0c0c07398f", "Answer like: v4, v1, v6, v7, ulid"], answers: ["v7", "uuidv7", "version7", "uuidversion7", "7"], hint_text: "The 13th hex digit is the version; the first 48 bits are Unix milliseconds.", reveal: "UUID v7: Unix time ordered, version nibble 7." },
    { prompt: ["What kind/version is this identifier?", "3d813cbb-47fb-32ba-91df-831e1593ac29", "Answer like: v3, v4, v5, ulid"], answers: ["v3", "uuidv3", "version3", "uuidversion3", "3"], hint_text: "The 13th hex digit is the version; this family is name-based with MD5.", reveal: "UUID v3: name-based MD5, version nibble 3." },
    { prompt: ["What kind/version is this identifier?", "2ed6657d-e927-568b-95e1-2665a8aea6a2", "Answer like: v3, v4, v5, ulid"], answers: ["v5", "uuidv5", "version5", "uuidversion5", "5"], hint_text: "The 13th hex digit is the version; this family is name-based with SHA-1.", reveal: "UUID v5: name-based SHA-1, version nibble 5." },
    { prompt: ["What kind/version is this identifier?", "01890f3a-7b2c-8d4e-9f10-112233445566", "Answer like: v4, v7, v8, ulid"], answers: ["v8", "uuidv8", "version8", "uuidversion8", "8"], hint_text: "The 13th hex digit is the version; this one is the custom/experimental slot.", reveal: "UUID v8: custom format, version nibble 8." },
    { prompt: ["In what year was this ULID made?", "01FWHE4YDGFK1SHH6W1G60EECG", "Answer: a four-digit year"], answers: ["2022"], hint_text: "The first 10 characters encode milliseconds since 1970; decode that prefix as base-32.", reveal: "2022: the timestamp prefix is the same 2022-02-22 millisecond as its sibling." },
    { prompt: ["Which ULID is earlier?", "A: 01FWHE4YDGFK1SHH6W1G60EECF", "B: 01AN4Z07BY79KA1307SR9X4MV3", "Answer: first or second"], answers: ["second", "b", "2", "01an4z07by79ka1307sr9x4mv3"], hint_text: "The first 10 ULID characters encode the time; compare left to right.", reveal: "The second ULID is earlier: 2016, against 2022 for the first." },
    { prompt: ["Which identifier is invalid?", "A: 01AN4Z07BY79KA1307SR9X4MV3", "B: 01AN4Z07BY79KA1307SR9X4MVL", "Answer: first or second"], answers: ["second", "b", "2", "01an4z07by79ka1307sr9x4mvl"], hint_text: "ULIDs use Crockford base-32, which has no I, L, O or U.", reveal: "The second is invalid: L is not a Crockford base-32 character." },
    { prompt: ["Which identifier is invalid?", "A: 919108f7-52d1-4320-9bac-f847db4148a8", "B: 919108f7-52d1-4320-9bac-f847db4148ag", "Answer: first or second"], answers: ["second", "b", "2"], hint_text: "A UUID is hex digits only, 0 to 9 and a to f.", reveal: "The second is invalid: g is not a hex digit." },
    { prompt: ["In what year was this version 1 UUID made?", "c232ab00-9414-11ec-b3c8-001122334455", "Answer: a four-digit year"], answers: ["2022"], hint_text: "Version 1 embeds Gregorian time in the first three groups; the node at the end is not time.", reveal: "2022: the time fields decode to 2022-02-22, whatever the node is." },
    { prompt: ["What kind of identifier is this?", "01an4z07by79ka1307sr9x4mv3", "Answer like: v4, v1, ulid, nil, invalid"], answers: ["ulid"], hint_text: "Case does not matter; count the characters and check the alphabet.", reveal: "A ULID in lower case: 26 Crockford base-32 characters." },
    { prompt: ["What variant family is this UUID?", "919108f7-52d1-4320-9bac-f847db4148a8", "Answer like: rfc, ncs, microsoft"], answers: ["rfc", "rfc4122", "rfc9562"], hint_text: "The first digit of group 4 holds the variant bits; 8, 9, a and b are one family.", reveal: "RFC variant: group 4 starts with 9, the 10x bit pattern." },
    { prompt: ["In what year was this version 6 UUID made?", "1ec9414c-232a-6b00-b3c8-001122334455", "Answer: a four-digit year"], answers: ["2022"], hint_text: "Version 6 puts Gregorian time most-significant first, so it reads left to right.", reveal: "2022: the reordered time fields decode to 2022-02-22." },
]

## Stride through the pool: base plus a coprime step per round, so the
## order is a permutation of all 24 questions, not a memorisable rotation.
question_for : Model -> Question
question_for = |model| {
    offset = if model.round_no == 0 { 0 } else { model.round_no - 1 }
    List.get(pool, (model.base + offset * model.step) % List.len(pool)) ?? { prompt: [], answers: [], hint_text: "", reveal: "" }
}

## Case, spacing and punctuation do not matter: "UUID-V4" cleans to "uuidv4".
clean_answer : List(Str) -> Str
clean_answer = |words| {
    bytes = lower(Str.to_utf8(Str.join_with(words, " ")))
    Str.from_utf8_lossy(List.keep_if(bytes, |c| (c >= 97 and c <= 122) or (c >= 48 and c <= 57)))
}

## Grades are relative to the level goal: a win grades S to C, a game
## over close to the goal grades D, otherwise F.
grade : U64, U64 -> Str
grade = |score, target|
    if score >= target + 80 { "S" }
    else if score >= target + 40 { "A" }
    else if score >= target + 10 { "B" }
    else if score >= target { "C" }
    else if score + 100 >= target { "D" }
    else { "F" }

base_points : U64 -> U64
base_points = |tries| if tries == 0 { 100 } else if tries == 1 { 60 } else { 30 }

streak_bonus : U64 -> U64
streak_bonus = |streak| 10 * (if streak > 3 { 3 } else { streak })

## Starting a level advances the seed offset, so the next start (retry,
## restart, re-challenge after lab) never replays the same order.
start_game : Model, U64, U64, U64, U64 -> Model
start_game = |model, base, level, bank, step| { ..model, chal: Bool.True, base, level, bank, step, seed: (base + step) % List.len(pool), lives: 3, round_no: 1, score: bank, streak: 0, tries: 0, hinted: Bool.False, done: Bool.False, over: Bool.False, won: Bool.False, hist: [], debt: 0, undos: 0, ok: Bool.True, message: "Challenge level ${level.to_str()}! GOAL ${goal_of(level).to_str()} in ${rounds_of(level).to_str()} rounds with 3 lives. answer <text>; hint costs ${hint_cost_of(level).to_str()} (owed if score is short); undo twice a level; lab exits and loses the level." }

exit_game : Model -> Model
exit_game = |model| { ..model, chal: Bool.False, base: 0, round_no: 0, score: 0, streak: 0, tries: 0, hinted: Bool.False, done: Bool.False, over: Bool.False, won: Bool.False, hist: [], level: 0, lives: 0, bank: 0, debt: 0, undos: 0, ok: Bool.True, message: "Challenge off. Back in the lab." }

## Restart preserves the setup (level and bank) but only after game
## over, on a fresh offset: mid-round it would farm seen questions.
restart_game : Model -> Model
restart_game = |model|
    if !model.chal { fail(model, "No challenge to restart. Enter challenge to start.") }
    else if !model.over { fail(model, "Restart works after game over and preserves level ${model.level.to_str()} with bank ${model.bank.to_str()}. Mid-round: answer, hint, undo, or lab to exit and lose the level.") }
    else {
        started = start_game(model, model.seed, model.level, model.bank, model.step)
        { ..started, message: "Restarted level ${model.level.to_str()} with bank ${model.bank.to_str()} preserved, new questions. ${started.message}" }
    }

## Undo drops the last logged move and replays the rest from this level's
## starting bank, so score, lives, tries and hint state all revert and
## the snapshot (base, level, bank, hist) still rebuilds the state.
undo_game : Model -> Model
undo_game = |model|
    if !model.chal { fail(model, "No challenge running. Enter challenge to start.") }
    else if model.over { fail(model, "Game over: undo cannot take back the result. Enter next, restart, or lab to exit.") }
    else if model.undos >= 2 { fail(model, "No undos left this level (2 used): answer, hint, next, or lab to exit.") }
    else if List.is_empty(model.hist) { fail(model, "Nothing to undo yet: answer or hint first.") }
    else {
        kept = List.take_first(model.hist, List.len(model.hist) - 1)
        rebuilt = List.fold(kept, start_game(model, model.base, model.level, model.bank, model.step), |m, cmd| update(m, 1, cmd))
        undos = model.undos + 1
        { ..rebuilt, undos, seed: model.seed, ok: Bool.True, message: "Undid the last move (${(2 - undos).to_str()} undos left). Round ${rebuilt.round_no.to_str()}/${rounds_of(rebuilt.level).to_str()}, score ${rebuilt.score.to_str()}/${goal_of(rebuilt.level).to_str()}, lives ${rebuilt.lives.to_str()}." }
    }

## Generous ceiling for rounds `from` to `total` (first-try 100 plus
## full streak and round bonuses): if even that cannot reach the goal,
## the level is lost as soon as the round resolves.
future_max : U64, U64 -> U64
future_max = |from, total| List.fold(sixteen, 0, |acc, i| {
    round_no = from + i
    if round_no <= total { acc + 120 + 10 * round_no } else { acc }
})

answer_game : Model, List(Str) -> Model
answer_game = |model, words| {
    q = question_for(model)
    given = clean_answer(words)
    target = goal_of(model.level)
    total = rounds_of(model.level)
    allowed = attempts_of(model.level)
    if !model.chal { fail(model, "No challenge running. Enter challenge to start.") }
    else if model.over { fail(model, "Game over. Enter next to play again, restart to preserve this setup, or lab to exit.") }
    else if model.done { fail(model, "Round resolved. Enter next, or undo to take the answer back.") }
    else if List.len(words) > 4 { fail(model, "Enter answer and one short answer, like answer v4 or answer version 4.") }
    else if given == "" { fail(model, "Enter answer followed by your answer, like answer v4.") }
    else if List.any(q.answers, |a| a == given) {
        raw_gain = base_points(model.tries) + streak_bonus(model.streak) + 10 * (model.round_no - 1)
        repaid = if model.debt >= raw_gain { raw_gain } else { model.debt }
        gained = raw_gain - repaid
        debt = model.debt - repaid
        score = model.score + gained
        won = score >= target
        over = won or model.round_no >= total or score + future_max(model.round_no + 1, total) < target + debt
        next_level = model.level + 1
        debt_note = if repaid > 0 { " (${repaid.to_str()} hint debt repaid)" } else { "" }
        note =
            if won { "Correct! +${gained.to_str()} points${debt_note}. ${q.reveal} WIN! Score ${score.to_str()} - Grade ${grade(score, target)}. Enter next to bank the excess into level ${next_level.to_str()}, restart, or lab to exit." }
            else if over and model.round_no < total { "Correct! +${gained.to_str()} points${debt_note}. ${q.reveal} GAME OVER: GOAL ${target.to_str()} out of reach at ${score.to_str()}/${target.to_str()} - Grade ${grade(score, target)}. Enter next to retry this level, restart, or lab to exit." }
            else if over { "Correct! +${gained.to_str()} points${debt_note}. ${q.reveal} GAME OVER: ${score.to_str()}/${target.to_str()} after ${total.to_str()} rounds - Grade ${grade(score, target)}. Enter next to retry this level, restart, or lab to exit." }
            else { "Correct! +${gained.to_str()} points${debt_note}. ${q.reveal} Score ${score.to_str()}/${target.to_str()}, lives ${model.lives.to_str()}. Enter next." }
        { ..model, score, debt, streak: model.streak + 1, done: Bool.True, over, won, hist: List.append(model.hist, "answer ${List.first(q.answers) ?? "zzz"}"), ok: Bool.True, message: note }
    } else {
        tries = model.tries + 1
        if tries >= allowed {
            lives = if model.lives >= 1 { model.lives - 1 } else { 0 }
            over = lives == 0 or model.round_no >= total or model.score + future_max(model.round_no + 1, total) < target + model.debt
            note =
                if over { "Out of attempts. ${q.reveal} GAME OVER: ${model.score.to_str()}/${target.to_str()} - Grade ${grade(model.score, target)}. Enter next to retry this level, restart, or lab to exit." }
                else if lives == 1 { "Out of attempts. ${q.reveal} DANGER: 1 life left! Score ${model.score.to_str()}/${target.to_str()}. Enter next." }
                else { "Out of attempts. ${q.reveal} Lives left: ${lives.to_str()}. Score ${model.score.to_str()}/${target.to_str()}. Enter next." }
            { ..model, tries, lives, streak: 0, done: Bool.True, over, hist: List.append(model.hist, "answer zzz"), ok: Bool.True, message: note }
        } else {
            left = allowed - tries
            note =
                if left == 1 and model.lives == 1 { "Wrong. DANGER: last attempt and 1 life left!" }
                else if left == 1 { "Wrong. DANGER: last attempt!" }
                else if model.lives == 1 { "Wrong. DANGER: 1 life left! ${left.to_str()} attempts left." }
                else { "Wrong. ${left.to_str()} attempts left." }
            { ..model, tries, hist: List.append(model.hist, "answer zzz"), ok: Bool.True, message: note }
        }
    }
}

hint_game : Model -> Model
hint_game = |model| {
    q = question_for(model)
    if !model.chal { fail(model, "No challenge running. Enter challenge to start.") }
    else if model.over { fail(model, "Game over. Enter next, restart, or lab to exit.") }
    else if model.done { fail(model, "Round resolved. Enter next, or undo to take the last move back.") }
    else if model.hinted { { ..model, ok: Bool.True, message: "Hint (already paid): ${q.hint_text}" } }
    else {
        cost = hint_cost_of(model.level)
        charged = if model.score >= cost { cost } else { model.score }
        owed = cost - charged
        score = model.score - charged
        debt = model.debt + owed
        owed_note = if owed > 0 { ", ${owed.to_str()} owed from the next correct gain" } else { "" }
        { ..model, score, debt, streak: 0, hinted: Bool.True, hist: List.append(model.hist, "hint"), ok: Bool.True, message: "Hint (-${cost.to_str()}${owed_note}, streak reset): ${q.hint_text} Score ${score.to_str()}/${goal_of(model.level).to_str()}." }
    }
}

next_game : Model -> Model
next_game = |model|
    if !model.chal { fail(model, "No challenge running. Enter challenge to start.") }
    else if model.over and model.won {
        excess = model.score - goal_of(model.level)
        banked = if excess > 100 { 100 } else { excess }
        started = start_game(model, model.seed, model.level + 1, banked, model.step)
        { ..started, message: "Banked ${banked.to_str()} excess points into harder level ${started.level.to_str()} (GOAL ${goal_of(started.level).to_str()}, hint ${hint_cost_of(started.level).to_str()}). ${started.message}" }
    } else if model.over {
        started = start_game(model, model.seed, model.level, model.bank, model.step)
        { ..started, message: "Retrying level ${model.level.to_str()} with bank ${model.bank.to_str()} preserved, new questions. ${started.message}" }
    } else if !model.done { fail(model, "Answer first: ${attempts_of(model.level).to_str()} attempts, hint costs ${hint_cost_of(model.level).to_str()}, undo takes back a move, lab exits and loses the level.") }
    else {
        round_no = model.round_no + 1
        debt_note = if model.debt > 0 { ", hint debt ${model.debt.to_str()}" } else { "" }
        { ..model, round_no, tries: 0, hinted: Bool.False, done: Bool.False, hist: List.append(model.hist, "next"), ok: Bool.True, message: "Round ${round_no.to_str()}/${rounds_of(model.level).to_str()}. Score ${model.score.to_str()}/${goal_of(model.level).to_str()}, lives ${model.lives.to_str()}${debt_note}." }
    }

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    target = goal_of(model.level)
    total = rounds_of(model.level)
    allowed = attempts_of(model.level)
    header = "CHALLENGE L${model.level.to_str()} Round ${model.round_no.to_str()}/${total.to_str()}  GOAL ${target.to_str()}  Score ${model.score.to_str()}/${target.to_str()}  Streak ${model.streak.to_str()}  Lives ${model.lives.to_str()}"
    status =
        if model.over and model.won { "WIN! Final score ${model.score.to_str()} - Grade ${grade(model.score, target)}" }
        else if model.over { "GAME OVER. Final score ${model.score.to_str()}/${target.to_str()} - Grade ${grade(model.score, target)}" }
        else if model.done and model.lives == 1 { "Round resolved. DANGER: 1 life left!" }
        else if model.done { "Round resolved." }
        else if model.tries + 1 >= allowed and model.lives == 1 { "DANGER: last attempt and 1 life left!" }
        else if model.tries + 1 >= allowed { "DANGER: last attempt!" }
        else if model.lives == 1 { "DANGER: 1 life left! Attempts left: ${(allowed - model.tries).to_str()}" }
        else if model.round_no >= total { "DANGER: final round - GOAL ${target.to_str()} or game over! Attempts left: ${(allowed - model.tries).to_str()}" }
        else if model.debt > 0 { "Hint debt ${model.debt.to_str()} comes off the next correct gain. Attempts left: ${(allowed - model.tries).to_str()}" }
        else { "Attempts left: ${(allowed - model.tries).to_str()}" }
    footer =
        if model.over and model.won { "next banks excess into a harder level - restart preserves setup - lab exits" }
        else if model.over { "next retries this level - restart preserves setup - lab exits" }
        else if model.done { "Enter next for the next round, or undo." }
        else { "answer <text> - hint (-${hint_cost_of(model.level).to_str()}) - undo - lab exits" }
    List.concat(List.concat([header, status], question_for(model).prompt), [footer])
}

usage : Str -> Str
usage = |verb|
    if verb == "inspect" { "Enter inspect and one UUID or ULID." }
    else if verb == "compare" { "Enter compare and two identifiers." }
    else { "Enter sort and 2 to 8 identifiers." }

bad_id : Str -> Str
bad_id = |word| "${word} is not a UUID or ULID. A UUID has 32 hex digits, usually as 8-4-4-4-12; a ULID has 26 Crockford base-32 characters and starts with 0 to 7."

## Parsing. Hex digits, ULID letters and the urn:uuid: prefix ignore case.
lower : List(U8) -> List(U8)
lower = |bytes| List.map(bytes, |c| if c >= 65 and c <= 90 { c + 32 } else { c })

lower_text : Str -> Str
lower_text = |text| Str.from_utf8_lossy(lower(Str.to_utf8(text)))

hex_digit : U8 -> U64
hex_digit = |c|
    if c >= 48 and c <= 57 { U8.to_u64(c) - 48 }
    else if c >= 97 and c <= 102 { U8.to_u64(c) - 87 }
    else { 99 }

## Crockford base 32 without I, L, O and U.
alphabet : List(U8)
alphabet = Str.to_utf8("0123456789abcdefghjkmnpqrstvwxyz")

base32_digit : U8 -> U64
base32_digit = |c| List.fold_until(alphabet, { i: 0, found: 99 }, |acc, a| if a == c { Break({ i: acc.i, found: acc.i }) } else { Continue({ i: acc.i + 1, found: 99 }) }).found

nothing : Parsed
nothing = { ok: Bool.False, id: { kind: "", bytes: [] } }

parse_id : Str -> Parsed
parse_id = |word| {
    raw = lower(Str.to_utf8(word))
    n = List.len(raw)
    if n == 26 { parse_ulid(raw) }
    else if n > 45 { nothing }
    else { parse_uuid(raw) }
}

drop_urn : List(U8) -> List(U8)
drop_urn = |raw| {
    urn = Str.to_utf8("urn:uuid:")
    if List.take_first(raw, 9) == urn { List.drop_first(raw, 9) } else { raw }
}

drop_braces : List(U8) -> List(U8)
drop_braces = |raw| {
    n = List.len(raw)
    if n == 38 and List.first(raw) == Ok(123) and List.last(raw) == Ok(125) { List.sublist(raw, { start: 1, len: 36 }) } else { raw }
}

parse_uuid : List(U8) -> Parsed
parse_uuid = |raw| {
    text = drop_braces(drop_urn(raw))
    dashed = List.len(text) == 36 and List.all([8, 13, 18, 23], |i| List.get(text, i) == Ok(45))
    digits =
        if dashed { List.keep_if(text, |c| c != 45) }
        else if List.len(text) == 32 { text }
        else { [] }
    values = List.map(digits, hex_digit)
    if List.len(values) != 32 or List.any(values, |v| v > 15) { nothing }
    else {
        bytes = List.map(sixteen, |i| nibble(values, 2 * i) * 16 + nibble(values, 2 * i + 1))
        { ok: Bool.True, id: { kind: "uuid", bytes } }
    }
}

sixteen : List(U64)
sixteen = List.map_with_index(List.repeat(0, 16), |_z, i| i)

nibble : List(U64), U64 -> U64
nibble = |values, i| List.get(values, i) ?? 0

## 26 digits of 5 bits make 130 bits, so the first digit must be 0 to 7.
parse_ulid : List(U8) -> Parsed
parse_ulid = |raw| {
    digits = List.map(raw, base32_digit)
    if List.any(digits, |d| d > 31) or (List.first(digits) ?? 99) > 7 { nothing }
    else {
        bytes = List.fold(digits, List.repeat(0, 16), |acc, d| times_add(acc, 32, d))
        { ok: Bool.True, id: { kind: "ulid", bytes } }
    }
}

## Big-endian bytes times `factor` plus `extra`, dropping any carry out.
times_add : List(U64), U64, U64 -> List(U64)
times_add = |bytes, factor, extra| {
    backwards = List.fold(bytes, [], |acc, b| List.prepend(acc, b))
    walked = List.fold(backwards, { out: [], carry: extra }, |acc, b| {
        v = b * factor + acc.carry
        { out: List.prepend(acc.out, v % 256), carry: v / 256 }
    })
    walked.out
}

## Big-endian bytes divided by `divisor`, with the remainder.
Division : { quotient : List(U64), rem : U64 }
divide : List(U64), U64 -> Division
divide = |bytes, divisor| {
    walked = List.fold(bytes, { out: [], rem: 0 }, |acc, b| {
        v = acc.rem * 256 + b
        { out: List.append(acc.out, v / divisor), rem: v % divisor }
    })
    { quotient: walked.out, rem: walked.rem }
}

ulid_text : List(U64) -> Str
ulid_text = |bytes| {
    upper = Str.to_utf8("0123456789ABCDEFGHJKMNPQRSTVWXYZ")
    walked = List.fold(List.repeat(0, 26), { value: bytes, chars: [] }, |acc, _z| {
        step = divide(acc.value, 32)
        { value: step.quotient, chars: List.prepend(acc.chars, List.get(upper, step.rem) ?? 48) }
    })
    Str.from_utf8_lossy(walked.chars)
}

hex_pair : U64 -> Str
hex_pair = |n| {
    chars = Str.to_utf8("0123456789abcdef")
    Str.from_utf8_lossy([List.get(chars, n / 16) ?? 48, List.get(chars, n % 16) ?? 48])
}

hex_span : List(U64), U64, U64 -> Str
hex_span = |bytes, start, len| Str.join_with(List.map(List.sublist(bytes, { start, len }), hex_pair), "")

uuid_text : List(U64) -> Str
uuid_text = |bytes| "${hex_span(bytes, 0, 4)}-${hex_span(bytes, 4, 2)}-${hex_span(bytes, 6, 2)}-${hex_span(bytes, 8, 2)}-${hex_span(bytes, 10, 6)}"

canonical : Ident -> Str
canonical = |id| if id.kind == "ulid" { ulid_text(id.bytes) } else { uuid_text(id.bytes) }

byte : List(U64), U64 -> U64
byte = |bytes, i| List.get(bytes, i) ?? 0

## The big-endian number in bytes `start` to `start + len - 1`.
field : List(U64), U64, U64 -> U64
field = |bytes, start, len| List.fold(List.sublist(bytes, { start, len }), 0, |acc, b| acc * 256 + b)

## Variants: 0xx NCS, 10x RFC, 110 Microsoft, 111 future.
variant : List(U64) -> Str
variant = |bytes| {
    v = byte(bytes, 8)
    if v < 128 { "NCS, reserved" }
    else if v < 192 { "RFC 4122 (RFC 9562)" }
    else if v < 224 { "Microsoft, reserved" }
    else { "reserved for the future" }
}

rfc : List(U64) -> Bool
rfc = |bytes| byte(bytes, 8) >= 128 and byte(bytes, 8) < 192

version : List(U64) -> U64
version = |bytes| byte(bytes, 6) / 16

version_name : U64 -> Str
version_name = |v| match List.get(["", "Gregorian time", "DCE security", "name-based, MD5", "random", "name-based, SHA-1", "reordered Gregorian time", "Unix time, ordered", "custom"], v) {
    Ok(text) => text
    Err(_) => "not assigned"
}

## Gregorian timestamps count 100 ns ticks from 1582-10-15, which is
## 141427 days before 1970-01-01.
gregorian_offset : U64
gregorian_offset = 122192928000000000

ticks_per_ms : U64
ticks_per_ms = 10000

## Ticks since 1582-10-15 for UUIDs and ULIDs that carry a time.
Moment : { known : Bool, ticks : U64, ms_only : Bool }

no_moment : Moment
no_moment = { known: Bool.False, ticks: 0, ms_only: Bool.False }

moment : Ident -> Moment
moment = |id|
    if id.kind == "ulid" { { known: Bool.True, ticks: field(id.bytes, 0, 6) * ticks_per_ms + gregorian_offset, ms_only: Bool.True } }
    else if !rfc(id.bytes) { no_moment }
    else {
        v = version(id.bytes)
        low12 = field(id.bytes, 6, 2) % 4096
        if v == 1 { { known: Bool.True, ticks: low12 * 281474976710656 + field(id.bytes, 4, 2) * 4294967296 + field(id.bytes, 0, 4), ms_only: Bool.False } }
        else if v == 6 { { known: Bool.True, ticks: field(id.bytes, 0, 4) * 268435456 + field(id.bytes, 4, 2) * 4096 + low12, ms_only: Bool.False } }
        else if v == 7 { { known: Bool.True, ticks: field(id.bytes, 0, 6) * ticks_per_ms + gregorian_offset, ms_only: Bool.True } }
        else { no_moment }
    }

pad : U64, U64 -> Str
pad = |n, width| {
    text = n.to_str()
    short = Str.count_utf8_bytes(text)
    if short >= width { text } else { Str.concat(Str.from_utf8_lossy(List.repeat(48, width - short)), text) }
}

## Hinnant's civil_from_days, counting days from 0000-03-01.
civil : U64 -> Str
civil = |days| {
    era = days / 146097
    doe = days - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    d = doy - (153 * mp + 2) / 5 + 1
    m = if mp < 10 { mp + 3 } else { mp - 9 }
    bump = if m <= 2 { 1 } else { 0 }
    y = yoe + era * 400 + bump
    "${pad(y, 4)}-${pad(m, 2)}-${pad(d, 2)}"
}

ticks_per_day : U64
ticks_per_day = 864000000000

## 1582-10-15 is day 578041 after 0000-03-01.
time_text : Moment -> Str
time_text = |t| {
    days = t.ticks / ticks_per_day + 578041
    rest = t.ticks % ticks_per_day
    secs = rest / 10000000
    frac = rest % 10000000
    fraction = if t.ms_only { pad(frac / 10000, 3) } else { pad(frac, 7) }
    "${civil(days)}T${pad(secs / 3600, 2)}:${pad(secs / 60 % 60, 2)}:${pad(secs % 60, 2)}.${fraction}Z"
}

grouped : U64 -> Str
grouped = |n| if n < 1000 { n.to_str() } else { "${grouped(n / 1000)},${pad(n % 1000, 3)}" }

node_text : List(U64) -> Str
node_text = |bytes| Str.join_with(List.map(List.sublist(bytes, { start: 10, len: 6 }), hex_pair), ":")

uuid_lines : List(U64) -> List(Str)
uuid_lines = |bytes| {
    head = "UUID ${uuid_text(bytes)}"
    convert = "As ULID: ${ulid_text(bytes)}"
    v = version(bytes)
    t = moment({ kind: "uuid", bytes })
    if List.all(bytes, |b| b == 0) { [head, "The nil UUID: every bit is 0", convert] }
    else if List.all(bytes, |b| b == 255) { [head, "The max UUID: every bit is 1", convert] }
    else if !rfc(bytes) { [head, "Variant: ${variant(bytes)}", "Version: not defined for this variant", convert] }
    else {
        base = [head, "Version ${v.to_str()}: ${version_name(v)}", "Variant: ${variant(bytes)}"]
        timed =
            if v == 1 or v == 6 {
                [
                    "Time: ${time_text(t)}",
                    "Clock sequence: ${(field(bytes, 8, 2) % 16384).to_str()}",
                    "Node: ${node_text(bytes)}",
                ]
            } else if v == 7 {
                ["Time: ${time_text(t)}", "Unix milliseconds: ${grouped(field(bytes, 0, 6))}"]
            } else { [] }
        List.append(List.concat(base, timed), convert)
    }
}

ulid_lines : List(U64) -> List(Str)
ulid_lines = |bytes| {
    t = moment({ kind: "ulid", bytes })
    [
        "ULID ${ulid_text(bytes)}",
        "Time: ${time_text(t)}",
        "Unix milliseconds: ${grouped(field(bytes, 0, 6))}",
        "Randomness: ${hex_span(bytes, 6, 10)}",
        "As UUID: ${uuid_text(bytes)}",
    ]
}

inspect_lines : Ident -> List(Str)
inspect_lines = |id| if id.kind == "ulid" { ulid_lines(id.bytes) } else { uuid_lines(id.bytes) }

## Lexicographic order of equal-length byte lists.
undecided : U64
undecided = 0

less : List(U64), List(U64) -> Bool
less = |a, b| {
    step = List.fold_until(sixteen, undecided, |state, i| {
        x = byte(a, i)
        y = byte(b, i)
        if x < y { Break(1) } else if x > y { Break(2) } else { Continue(state) }
    })
    step == 1
}

label : Ident -> Str
label = |id|
    if id.kind == "ulid" { "ULID" }
    else if List.all(id.bytes, |b| b == 0) { "nil UUID" }
    else if List.all(id.bytes, |b| b == 255) { "max UUID" }
    else if rfc(id.bytes) { "UUID v${version(id.bytes).to_str()}" }
    else { "UUID" }

seconds_text : U64, Bool -> Str
seconds_text = |ticks, ms_only|
    if ms_only { "${grouped(ticks / 10000000)}.${pad(ticks % 10000000 / 10000, 3)} s" }
    else { "${grouped(ticks / 10000000)}.${pad(ticks % 10000000, 7)} s" }

compare_lines : Ident, Ident -> List(Str)
compare_lines = |a, b| {
    order =
        if a.bytes == b.bytes { "Order: the same 128-bit value" }
        else if less(a.bytes, b.bytes) { "Order: the first sorts before the second" }
        else { "Order: the first sorts after the second" }
    ta = moment(a)
    tb = moment(b)
    both = ta.ms_only and tb.ms_only
    gap =
        if !ta.known or !tb.known { [] }
        else if ta.ticks == tb.ticks { ["Time: both at ${time_text(ta)}"] }
        else if ta.ticks < tb.ticks { ["Time: the second is ${seconds_text(tb.ticks - ta.ticks, both)} later"] }
        else { ["Time: the second is ${seconds_text(ta.ticks - tb.ticks, both)} earlier"] }
    List.concat(["First: ${canonical(a)} (${label(a)})", "Second: ${canonical(b)} (${label(b)})", order], gap)
}

## Insertion sort, stable for equal values.
insert : List(Ident), Ident -> List(Ident)
insert = |sorted, id| {
    keep = List.fold_until(sorted, 0, |n, s| if less(id.bytes, s.bytes) { Break(n) } else { Continue(n + 1) })
    List.concat(List.append(List.take_first(sorted, keep), id), List.drop_first(sorted, keep))
}

sort_lines : List(Ident) -> List(Str)
sort_lines = |ids| {
    sorted = List.fold(ids, [], insert)
    List.prepend(List.map_with_index(sorted, |id, i| "${(i + 1).to_str()}. ${canonical(id)} (${label(id)})"), "Sorted ${List.len(ids).to_str()} identifiers:")
}

saved_lines : Model -> List(Str)
saved_lines = |model|
    if List.is_empty(model.saved) { [] }
    else { List.prepend(List.map_with_index(model.saved, |id, i| "${(i + 1).to_str()}. ${canonical(id)} (${label(id)})"), "Saved identifiers:") }

lines : Model -> List(Str)
lines = |model| {
    count = List.len(model.ids)
    first = List.get(model.ids, 0) ?? { kind: "", bytes: [] }
    second = List.get(model.ids, 1) ?? { kind: "", bytes: [] }
    result =
        if model.chal { challenge_lines(model) }
        else if model.mode == "inspect" and count == 1 { inspect_lines(first) }
        else if model.mode == "compare" and count == 2 { compare_lines(first, second) }
        else if model.mode == "sort" { sort_lines(model.ids) }
        else { [] }
    if model.chal { result } else { List.concat(result, saved_lines(model)) }
}

## Snapshots are the commands that rebuild the state, versioned: v2 wraps
## the body with a checksum, and a challenge opening carries its setup
## (base, level, bank, step, undos used) as snapshot-only fields that the
## prompt refuses, so a level/bank cannot be typed into existence. Legacy
## snapshots (no v2 wrapper; "challenge <base>" or "challenge <base>
## <level> <bank>" openings, or no challenge part) still restore, with
## step 1 and no undos used. The checksum only stops casual edits: with
## no secret available to a pure app, a determined editor who reads this
## file can recompute it, and legacy bodies carry no checksum at all.
checksum : Str -> U64
checksum = |body| List.fold(Str.to_utf8(body), 7, |acc, c| (acc * 31 + U8.to_u64(c)) % 9973)

snapshot_body : Model, Bool -> Str
snapshot_body = |m, legacy| {
    kept = List.map(m.saved, |id| "inspect ${canonical(id)};save")
    current = if m.mode == "" { [] } else { ["${m.mode} ${Str.join_with(List.map(m.ids, canonical), " ")}"] }
    opening =
        if legacy and m.level == 1 and m.bank == 0 { "challenge ${m.base.to_str()}" }
        else if legacy { "challenge ${m.base.to_str()} ${m.level.to_str()} ${m.bank.to_str()}" }
        else { "challenge ${m.base.to_str()} ${m.level.to_str()} ${m.bank.to_str()} ${m.step.to_str()} ${m.undos.to_str()}" }
    game = if m.chal { List.concat([opening], m.hist) } else { [] }
    Str.join_with(List.concat(List.concat(kept, current), game), ";")
}

snapshot : Model -> Str
snapshot = |m| {
    body = snapshot_body(m, Bool.False)
    if body == "" { "" } else { "v2;${body};check ${checksum(body).to_str()}" }
}

## One snapshot step. A challenge opening is parsed here, never through
## the prompt: base/level/bank/step/undos are range-checked, and the
## stride must be one of the coprime steps.
restore_step : Model, Str -> Model
restore_step = |model, step| {
    words = Str.split_on(step, " ")
    if List.first(words) == Ok("challenge") {
        args = List.drop_first(words, 1)
        base = parse_nat(Commands.arg(args, 0), 23)
        level = if List.len(args) == 1 { { ok: Bool.True, value: 1 } } else { parse_nat(Commands.arg(args, 1), 99) }
        bank = if List.len(args) == 1 { { ok: Bool.True, value: 0 } } else { parse_nat(Commands.arg(args, 2), 100) }
        stride = if List.len(args) == 5 { parse_nat(Commands.arg(args, 3), 23) } else { { ok: Bool.True, value: 1 } }
        undos = if List.len(args) == 5 { parse_nat(Commands.arg(args, 4), 2) } else { { ok: Bool.True, value: 0 } }
        valid = (List.len(args) == 1 or List.len(args) == 3 or List.len(args) == 5) and base.ok and level.ok and level.value >= 1 and bank.ok and stride.ok and List.any([1, 5, 7, 11, 13, 17, 19, 23], |v| v == stride.value) and undos.ok and !model.chal
        if valid { { ..start_game(model, base.value, level.value, bank.value, stride.value), undos: undos.value } }
        else { fail(model, "Bad challenge snapshot opening.") }
    } else {
        update(model, 1, step)
    }
}

restore : Str -> Model
restore = |text| {
    steps = Str.split_on(text, ";")
    if text == "" or Str.count_utf8_bytes(text) > 2400 or List.len(steps) > 2 * max_saved + 82 { init(0) }
    else if List.first(steps) == Ok("v2") {
        body_steps = List.drop_last(List.drop_first(steps, 1), 1)
        body = Str.join_with(body_steps, ";")
        check_words = Str.split_on(List.last(steps) ?? "", " ")
        check = parse_nat(Commands.arg(check_words, 1), 9972)
        rebuilt = List.fold(body_steps, init(0), restore_step)
        if List.len(steps) >= 3 and List.first(check_words) == Ok("check") and List.len(check_words) == 2 and check.ok and check.value == checksum(body) and rebuilt.ok and snapshot(rebuilt) == text { rebuilt } else { init(0) }
    } else {
        rebuilt = List.fold(steps, init(0), restore_step)
        if rebuilt.ok and snapshot_body(rebuilt, Bool.True) == text { rebuilt } else { init(0) }
    }
}

# The ULID spec's example, the RFC 9562 test vectors and their conversions.
expect lines(update(init(0), 1, "example")) == ["ULID 01AN4Z07BY79KA1307SR9X4MV3", "Time: 2016-06-13T13:25:20.894Z", "Unix milliseconds: 1,465,824,320,894", "Randomness: 3a66a08c07ce13d25363", "As UUID: 015549f0-1d7e-3a66-a08c-07ce13d25363"]
expect lines(update(init(0), 1, "inspect C232AB00-9414-11EC-B3C8-9F6BDECED846")) == ["UUID c232ab00-9414-11ec-b3c8-9f6bdeced846", "Version 1: Gregorian time", "Variant: RFC 4122 (RFC 9562)", "Time: 2022-02-22T19:22:22.0000000Z", "Clock sequence: 13256", "Node: 9f:6b:de:ce:d8:46", "As ULID: 626ANG150M27PB7J4ZDFFCXP26"]
expect lines(update(init(0), 1, "inspect 1EC9414C-232A-6B00-B3C8-9F6BDECED846")) == ["UUID 1ec9414c-232a-6b00-b3c8-9f6bdeced846", "Version 6: reordered Gregorian time", "Variant: RFC 4122 (RFC 9562)", "Time: 2022-02-22T19:22:22.0000000Z", "Clock sequence: 13256", "Node: 9f:6b:de:ce:d8:46", "As ULID: 0YS50MR8SADC0B7J4ZDFFCXP26"]
expect lines(update(init(0), 1, "inspect 017F22E2-79B0-7CC3-98C4-DC0C0C07398F")) == ["UUID 017f22e2-79b0-7cc3-98c4-dc0c0c07398f", "Version 7: Unix time, ordered", "Variant: RFC 4122 (RFC 9562)", "Time: 2022-02-22T19:22:22.000Z", "Unix milliseconds: 1,645,557,742,000", "As ULID: 01FWHE4YDGFK1SHH6W1G60EECF"]
expect lines(update(init(0), 1, "inspect 919108f7-52d1-4320-9bac-f847db4148a8")) == ["UUID 919108f7-52d1-4320-9bac-f847db4148a8", "Version 4: random", "Variant: RFC 4122 (RFC 9562)", "As ULID: 4HJ44FEMPH8CG9QB7R8ZDM2J58"]
expect lines(update(init(0), 1, "inspect 00000000-0000-0000-0000-000000000000")) == ["UUID 00000000-0000-0000-0000-000000000000", "The nil UUID: every bit is 0", "As ULID: 00000000000000000000000000"]
expect List.get(lines(update(init(0), 1, "inspect FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF")), 1) == Ok("The max UUID: every bit is 1")
expect lines(update(init(0), 1, "inspect 00000000000000000000000000")) == ["ULID 00000000000000000000000000", "Time: 1970-01-01T00:00:00.000Z", "Unix milliseconds: 0", "Randomness: 00000000000000000000", "As UUID: 00000000-0000-0000-0000-000000000000"]
expect List.get(lines(update(init(0), 1, "inspect 7ZZZZZZZZZZZZZZZZZZZZZZZZZ")), 1) == Ok("Time: 10889-08-02T05:31:50.655Z")
expect List.get(lines(update(init(0), 1, "inspect 12345678-1234-1234-1234-123456789abc")), 1) == Ok("Variant: NCS, reserved")
# Every accepted spelling gives the same identifier.
expect {
    spellings = ["919108f752d143209bacf847db4148a8", "{919108F7-52D1-4320-9BAC-F847DB4148A8}", "urn:uuid:919108f7-52d1-4320-9bac-f847db4148a8", "URN:UUID:919108F7-52D1-4320-9BAC-F847DB4148A8"]
    List.all(spellings, |w| List.first(lines(update(init(0), 1, "inspect ${w}"))) == Ok("UUID 919108f7-52d1-4320-9bac-f847db4148a8"))
}
expect List.first(lines(update(init(0), 1, "inspect 01an4z07by79ka1307sr9x4mv3"))) == Ok("ULID 01AN4Z07BY79KA1307SR9X4MV3")
# Round trips between the two forms.
expect {
    words = ["01AN4Z07BY79KA1307SR9X4MV3", "7ZZZZZZZZZZZZZZZZZZZZZZZZZ", "01FWHE4YDGFK1SHH6W1G60EECF", "0000000000000000000000000Z"]
    List.all(words, |w| {
        id = parse_id(w).id
        again = parse_id(uuid_text(id.bytes)).id
        ulid_text(again.bytes) == w
    })
}
# Comparing and sorting.
expect lines(update(init(0), 1, "compare C232AB00-9414-11EC-B3C8-9F6BDECED846 017F22E2-79B0-7CC3-98C4-DC0C0C07398F")) == ["First: c232ab00-9414-11ec-b3c8-9f6bdeced846 (UUID v1)", "Second: 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)", "Order: the first sorts after the second", "Time: both at 2022-02-22T19:22:22.0000000Z"]
expect lines(update(init(0), 1, "compare 01AN4Z07BY79KA1307SR9X4MV3 017F22E2-79B0-7CC3-98C4-DC0C0C07398F")) == ["First: 01AN4Z07BY79KA1307SR9X4MV3 (ULID)", "Second: 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)", "Order: the first sorts before the second", "Time: the second is 179,733,421.106 s later"]
expect List.drop_first(lines(update(init(0), 1, "compare 01FWHE4YDGFK1SHH6W1G60EECF 017f22e279b07cc398c4dc0c0c07398f")), 2) == ["Order: the same 128-bit value", "Time: both at 2022-02-22T19:22:22.000Z"]
expect List.get(lines(update(init(0), 1, "compare 1EC9414C-232A-6B00-B3C8-9F6BDECED846 01AN4Z07BY79KA1307SR9X4MV3")), 3) == Ok("Time: the second is 179,733,421.1060000 s earlier")
expect List.len(lines(update(init(0), 1, "compare 919108f7-52d1-4320-9bac-f847db4148a8 01AN4Z07BY79KA1307SR9X4MV3"))) == 3
expect lines(update(init(0), 1, "sort 919108f7-52d1-4320-9bac-f847db4148a8 017F22E2-79B0-7CC3-98C4-DC0C0C07398F 01AN4Z07BY79KA1307SR9X4MV3 00000000-0000-0000-0000-000000000000")) == ["Sorted 4 identifiers:", "1. 00000000-0000-0000-0000-000000000000 (nil UUID)", "2. 01AN4Z07BY79KA1307SR9X4MV3 (ULID)", "3. 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)", "4. 919108f7-52d1-4320-9bac-f847db4148a8 (UUID v4)"]
expect lines(update(init(0), 1, "sort 01FWHE4YDGFK1SHH6W1G60EECF 017f22e2-79b0-7cc3-98c4-dc0c0c07398f")) == ["Sorted 2 identifiers:", "1. 01FWHE4YDGFK1SHH6W1G60EECF (ULID)", "2. 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)"]
# Malformed input is a typed error that keeps the previous result.
inspected = update(init(0), 1, "example")
expect {
    bad = ["inspect", "inspect 01AN4Z07BY79KA1307SR9X4MV3 01AN4Z07BY79KA1307SR9X4MV3", "inspect 81AN4Z07BY79KA1307SR9X4MV3",
        "inspect 01AN4Z07BY79KA1307SR9X4MVU", "inspect 919108f7-52d1-4320-9bac-f847db4148a", "inspect 919108f7-52d1-4320-9bac-f847db4148ag",
        "inspect 919108f752d1-4320-9bac-f847db4148a8-", "compare 01AN4Z07BY79KA1307SR9X4MV3", "sort 01AN4Z07BY79KA1307SR9X4MV3",
        "sort 0 1", "lookup 01AN4Z07BY79KA1307SR9X4MV3", "save now", "forget all", "inspect {919108f7-52d1-4320-9bac-f847db4148a8"]
    List.all(bad, |cmd| {
        after = update(inspected, 1, cmd)
        !after.ok and lines(after) == lines(inspected) and after.mode == "inspect"
    })
}
expect update(init(0), 1, "inspect xyz").message == "NOTICE: xyz is not a UUID or ULID. A UUID has 32 hex digits, usually as 8-4-4-4-12; a ULID has 26 Crockford base-32 characters and starts with 0 to 7."
expect {
    nine = List.repeat("01AN4Z07BY79KA1307SR9X4MV3", 9)
    update(init(0), 1, "sort ${Str.join_with(nine, " ")}").message == "NOTICE: Enter sort and 2 to 8 identifiers."
}
expect !update(init(0), 1, Str.from_utf8_lossy(List.repeat(97, 401))).ok and !update(init(0), 1, "inspect a\nb").ok
expect update(init(0), 1, "").ok == Bool.False and lines(init(0)) == [] and init(0).ok
expect update(inspected, 1, "help").message == help and update(inspected, 1, "reset") == init(0)
# Saving, refusing duplicates and the ninth identifier, and forgetting.
two_saved = List.fold(["save", "inspect 919108f7-52d1-4320-9bac-f847db4148a8", "save", "save"], inspected, |m, cmd| update(m, 1, cmd))
expect List.len(two_saved.saved) == 2 and !two_saved.ok and two_saved.message == "NOTICE: That identifier is already saved."
expect List.drop_first(lines(two_saved), 4) == ["Saved identifiers:", "1. 01AN4Z07BY79KA1307SR9X4MV3 (ULID)", "2. 919108f7-52d1-4320-9bac-f847db4148a8 (UUID v4)"]
expect !update(init(0), 1, "save").ok and update(two_saved, 1, "forget").saved == []
expect !update(update(init(0), 1, "sort 0000000000000000000000000Z 0000000000000000000000000Y"), 1, "save").ok
expect {
    tails = ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
    full = List.fold(tails, init(0), |m, t| update(update(m, 1, "inspect 0000000000000000000000000${t}"), 1, "save"))
    List.len(full.saved) == 8 and !full.ok and full.message == "NOTICE: Up to 8 identifiers can be saved. Enter forget to clear them."
}
# Snapshots are the commands that rebuild the state.
expect Str.starts_with(snapshot(two_saved), "v2;inspect 01AN4Z07BY79KA1307SR9X4MV3;save;inspect 919108f7-52d1-4320-9bac-f847db4148a8;save;inspect 919108f7-52d1-4320-9bac-f847db4148a8;check ")
expect restore(snapshot(two_saved)).saved == two_saved.saved and lines(restore(snapshot(two_saved))) == lines(two_saved)
expect {
    sorted = update(init(0), 1, "sort 919108F752D143209BACF847DB4148A8 01an4z07by79ka1307sr9x4mv3")
    Str.starts_with(snapshot(sorted), "v2;sort 919108f7-52d1-4320-9bac-f847db4148a8 01AN4Z07BY79KA1307SR9X4MV3;check ") and lines(restore(snapshot(sorted))) == lines(sorted)
}
expect snapshot(init(0)) == "" and restore("") == init(0) and restore("inspect nope") == init(0) and restore("inspect 919108F7-52D1-4320-9BAC-F847DB4148A8") == init(0)
expect restore("forget;inspect 01AN4Z07BY79KA1307SR9X4MV3") == init(0)
# Arcade challenge: start, answers, hint, next, win and lose.
game1 = update(init(0), 1, "challenge")
expect game1.chal and game1.round_no == 1 and game1.score == 0 and game1.level == 1 and game1.lives == 3 and List.first(lines(game1)) == Ok("CHALLENGE L1 Round 1/5  GOAL 300  Score 0/300  Streak 0  Lives 3") and List.get(lines(game1), 3) == Ok("919108f7-52d1-4320-9bac-f847db4148a8") and List.first(panel(game1).lines) == Ok("Buttons: [Hint] [Lab] [Help]") and List.first(panel(init(0)).lines) == Ok("Buttons: [Example] [Challenge] [Help] [Reset]")
expect update(game1, 1, "answer Version 4").score == 100 and update(game1, 1, "answer UUID-V4").score == 100 and update(game1, 1, "answer v4").done
expect {
    w1 = update(game1, 1, "answer zzz")
    w2 = update(w1, 1, "answer ulid")
    c = update(w1, 1, "answer v4")
    w1.ok and w1.tries == 1 and w2.tries == 2 and w2.message == "Wrong. DANGER: last attempt!" and List.any(lines(w2), |l| l == "DANGER: last attempt!") and c.score == 60 and c.done
}
expect {
    scored = update(game1, 1, "answer v4")
    hinted = update(update(scored, 1, "next"), 1, "hint")
    hinted.score == 75 and hinted.hinted and hinted.streak == 0 and update(hinted, 1, "hint").score == 75 and hinted.message == "Hint (-25, streak reset): The first 10 ULID characters encode the time; compare left to right. Score 75/300."
}
expect {
    advanced = update(update(game1, 1, "answer v4"), 1, "next")
    !update(game1, 1, "next").ok and advanced.round_no == 2 and advanced.tries == 0 and List.get(lines(advanced), 3) == Ok("A: 01AN4Z07BY79KA1307SR9X4MV3")
}
expect {
    won_game = List.fold(["answer v4", "next", "answer first", "next", "answer 2022"], game1, |m, cmd| update(m, 1, cmd))
    won_game.score == 360 and won_game.streak == 3 and won_game.won and won_game.over and won_game.message == "Correct! +140 points. 2022: it decodes to 2022-02-22T19:22:22Z. WIN! Score 360 - Grade A. Enter next to bank the excess into level 2, restart, or lab to exit."
}
expect {
    miss = ["answer zzz", "answer zzz", "answer zzz", "next"]
    lost_game = List.fold(List.concat(List.concat(miss, miss), ["answer zzz", "answer zzz", "answer zzz"]), game1, |m, cmd| update(m, 1, cmd))
    lost_game.over and !lost_game.won and lost_game.score == 0 and lost_game.round_no == 3 and lost_game.lives == 0 and lost_game.message == "Out of attempts. 2022: it decodes to 2022-02-22T19:22:22Z. GAME OVER: 0/300 - Grade F. Enter next to retry this level, restart, or lab to exit." and List.any(lines(lost_game), |l| l == "GAME OVER. Final score 0/300 - Grade F")
}
# The pool identifiers really are what the questions claim.
expect version(parse_id("919108f7-52d1-4320-9bac-f847db4148a8").id.bytes) == 4 and version(parse_id("6ba7b810-9dad-11d1-80b4-00c04fd430c8").id.bytes) == 1 and label(parse_id("00000000-0000-0000-0000-000000000000").id) == "nil UUID" and !parse_id("01AN4Z07BY79KA1307SR9X4MVU").ok and parse_id("01FWHE4YDGFK1SHH6W1G60EECF").id.kind == "ulid"
expect {
    answers = ["v4", "first", "2022", "b", "nil", "v1", "ulid", "2016", "2022", "max", "first", "v6", "v7", "v3", "v5", "v8", "2022", "second", "second", "second", "2022", "ulid", "rfc", "2022"]
    List.all(List.map_with_index(answers, |ans, seed| update(update(init(seed), 1, "challenge"), 1, "answer ${ans}").done), |done| done)
}
expect !update(game1, 1, "inspect 01AN4Z07BY79KA1307SR9X4MV3").ok and update(game1, 1, "inspect 01AN4Z07BY79KA1307SR9X4MV3").chal and !update(init(0), 1, "answer v4").ok
# Challenge snapshots replay exactly; legacy snapshots restore challenge-off.
expect {
    mid = List.fold(["challenge", "answer zzz", "hint", "answer first"], init(1), |m, cmd| update(m, 1, cmd))
    Str.starts_with(snapshot(mid), "v2;challenge 1 1 0 5 0;answer zzz;hint;answer first;check ") and restore(snapshot(mid)) == mid
}
expect {
    kept_game = List.fold(["inspect 01AN4Z07BY79KA1307SR9X4MV3", "save", "challenge", "answer v4"], init(0), |m, cmd| update(m, 1, cmd))
    Str.starts_with(snapshot(kept_game), "v2;inspect 01AN4Z07BY79KA1307SR9X4MV3;save;inspect 01AN4Z07BY79KA1307SR9X4MV3;challenge 0 1 0 1 0;answer v4;check ") and restore(snapshot(kept_game)) == kept_game
}
expect {
    legacy = restore("inspect 01AN4Z07BY79KA1307SR9X4MV3;save;inspect 919108f7-52d1-4320-9bac-f847db4148a8")
    !legacy.chal and legacy.score == 0 and List.len(legacy.saved) == 1 and !update(game1, 1, "lab").chal and !update(game1, 1, "challenge off").chal and snapshot(update(game1, 1, "lab")) == ""
}

# Second pass: banking into a harder level, and winning that level too.
expect {
    won_game = List.fold(["answer v4", "next", "answer first", "next", "answer 2022"], game1, |m, cmd| update(m, 1, cmd))
    banked = update(won_game, 1, "next")
    List.first(panel(won_game).lines) == Ok("Buttons: [Next] [Restart] [Lab] [Help]") and banked.level == 2 and banked.bank == 60 and banked.score == 60 and banked.lives == 3 and banked.round_no == 1 and List.first(lines(banked)) == Ok("CHALLENGE L2 Round 1/6  GOAL 450  Score 60/450  Streak 0  Lives 3")
}
expect {
    won_game = List.fold(["answer v4", "next", "answer first", "next", "answer 2022"], game1, |m, cmd| update(m, 1, cmd))
    level2 = List.fold(["next", "answer first", "next", "answer 2022", "next", "answer b", "next", "answer nil"], won_game, |m, cmd| update(m, 1, cmd))
    level2.won and level2.over and level2.level == 2 and level2.score == 580 and List.any(lines(level2), |l| l == "WIN! Final score 580 - Grade S")
}
expect {
    won_game = List.fold(["answer v4", "next", "answer first", "next", "answer 2022"], game1, |m, cmd| update(m, 1, cmd))
    mid2 = List.fold(["next", "answer first"], won_game, |m, cmd| update(m, 1, cmd))
    Str.starts_with(snapshot(mid2), "v2;challenge 1 2 60 1 0;answer first;check ") and restore(snapshot(mid2)) == mid2
}
# Lives: DANGER at one life, game over when the last life goes, retry.
expect {
    miss = ["answer zzz", "answer zzz", "answer zzz", "next"]
    one_life = List.fold(List.concat(miss, miss), game1, |m, cmd| update(m, 1, cmd))
    warned = update(one_life, 1, "answer zzz")
    one_life.lives == 1 and one_life.round_no == 3 and List.any(lines(one_life), |l| l == "DANGER: 1 life left! Attempts left: 3") and warned.message == "Wrong. DANGER: 1 life left! 2 attempts left."
}
expect {
    miss = ["answer zzz", "answer zzz", "answer zzz", "next"]
    lost_game = List.fold(List.concat(List.concat(miss, miss), ["answer zzz", "answer zzz", "answer zzz"]), game1, |m, cmd| update(m, 1, cmd))
    retry = update(lost_game, 1, "next")
    retry.chal and retry.level == 1 and retry.lives == 3 and retry.score == 0 and retry.round_no == 1 and grade(200, 300) == "D" and grade(380, 300) == "S"
}
# Undo reverts wrong, correct, hint and exhausted-round moves exactly.
expect {
    wrong = update(game1, 1, "answer zzz")
    undone = update(wrong, 1, "undo")
    scored = update(game1, 1, "answer v4")
    unscored = update(scored, 1, "undo")
    undone.tries == 0 and undone.hist == [] and Str.starts_with(snapshot(undone), "v2;challenge 0 1 0 1 1;check ") and unscored.score == 0 and !unscored.done and !update(game1, 1, "undo").ok
}
expect {
    hinted = List.fold(["answer v4", "next", "hint"], game1, |m, cmd| update(m, 1, cmd))
    unhinted = update(hinted, 1, "undo")
    exhausted = List.fold(["answer zzz", "answer zzz", "answer zzz"], game1, |m, cmd| update(m, 1, cmd))
    reopened = update(exhausted, 1, "undo")
    unhinted.score == 100 and !unhinted.hinted and unhinted.round_no == 2 and exhausted.lives == 2 and reopened.lives == 3 and !reopened.done and reopened.tries == 2 and Str.starts_with(snapshot(reopened), "v2;challenge 0 1 0 1 1;answer zzz;answer zzz;check ")
}
# Restart and text aliases drive the same commands as the buttons.
expect {
    played = update(init(0), 1, "play")
    guessed = update(played, 1, "guess v4")
    restarted = update(guessed, 1, "restart")
    played.chal and guessed.score == 100 and !restarted.ok and restarted.chal and restarted.score == 100 and Str.starts_with(restarted.message, "NOTICE: Restart works after game over") and !update(guessed, 1, "quit").chal and !update(init(0), 1, "restart").ok and !update(init(0), 1, "again").ok
}
# Dead controls and silent invalid input now fail by name, state intact.
expect {
    scored = update(game1, 1, "answer v4")
    !update(init(0), 1, "lab").ok and !update(init(0), 1, "challenge off").ok and !update(scored, 1, "challenge").ok and update(scored, 1, "challenge").score == 100 and !update(game1, 1, "example").ok and update(game1, 1, "example").chal
}
expect update(inspected, 1, "save now").message == "NOTICE: Enter save on its own to keep the inspected identifier." and update(inspected, 1, "forget all").message == "NOTICE: Enter forget on its own to clear the saved identifiers." and update(init(0), 1, "forget").message == "NOTICE: No saved identifiers to forget. Inspect one, then save it." and update(init(0), 1, "lookup xyz").message == "NOTICE: Unknown command 'lookup'. ${help}"
expect {
    free_hint = update(game1, 1, "hint")
    repaid = update(free_hint, 1, "answer v4")
    free_hint.score == 0 and free_hint.debt == 25 and free_hint.hinted and free_hint.message == "Hint (-25, 25 owed from the next correct gain, streak reset): The 13th hex digit (first of group 3) is the version. Score 0/300." and repaid.score == 75 and repaid.debt == 0
}
# Higher levels escalate: dearer hints, fewer attempts, invalid fields named.
expect {
    level3 = start_game(init(0), 0, 3, 100, 1)
    hinted = update(level3, 1, "hint")
    tired = List.fold(["answer zzz", "answer zzz"], start_game(init(0), 0, 3, 0, 1), |m, cmd| update(m, 1, cmd))
    level3.score == 100 and hinted.score == 45 and tired.done and tired.lives == 2 and !update(init(0), 1, "challenge 0 6 0").ok and !update(init(0), 1, "challenge 0 2 101").ok and !update(init(0), 1, "challenge x").ok
}
expect List.all([init(0), game1, update(game1, 1, "answer v4")], |m| Str.count_utf8_bytes(buttons(m)) <= 78) and List.first(panel(update(game1, 1, "answer v4")).lines) == Ok("Buttons: [Next] [Undo] [Lab] [Help]")

# Deeper pass: win and lose completions, escalating past level 5.
expect {
    level5 = start_game(init(0), 0, 5, 100, 1)
    won5 = List.fold(["answer v4", "next", "answer first", "next", "answer 2022", "next", "answer b", "next", "answer nil", "next", "answer v1"], level5, |m, cmd| update(m, 1, cmd))
    level6 = update(won5, 1, "next")
    won5.won and won5.over and won5.score == 970 and List.any(lines(won5), |l| l == "WIN! Final score 970 - Grade A") and level6.level == 6 and level6.bank == 70 and level6.score == 70 and List.first(lines(level6)) == Ok("CHALLENGE L6 Round 1/9  GOAL 1050  Score 70/1050  Streak 0  Lives 3") and hint_cost_of(6) == 100
}
expect {
    miss = ["answer zzz", "answer zzz", "answer zzz", "next"]
    lost = List.fold(List.concat(List.concat(miss, miss), ["answer zzz", "answer zzz", "answer zzz"]), game1, |m, cmd| update(m, 1, cmd))
    retried = update(lost, 1, "next")
    lost.over and !lost.won and lost.lives == 0 and List.any(lines(lost), |l| l == "GAME OVER. Final score 0/300 - Grade F") and retried.level == 1 and retried.bank == 0 and retried.base == 1 and List.get(lines(retried), 3) == Ok("A: 01AN4Z07BY79KA1307SR9X4MV3") and !update(lost, 1, "undo").ok
}
expect {
    early = List.fold(["answer zzz", "answer zzz", "answer zzz", "next", "answer zzz", "answer zzz", "answer zzz", "next", "answer zzz", "answer zzz", "answer 2022", "next", "answer zzz", "answer zzz", "answer b"], game1, |m, cmd| update(m, 1, cmd))
    early.over and !early.won and early.round_no == 4 and early.score == 120 and Str.contains(early.message, "GAME OVER: GOAL 300 out of reach")
}
# Buttons typed verbatim work; help/reset/example are case- and arity-safe,
# and mid-round help carries no identifier oracle.
expect update(game1, 1, "[Hint]").hinted and update(game1, 1, "[Hint]").debt == 25 and update(init(0), 1, "[Example]").mode == "inspect" and update(inspected, 1, "[Reset]") == init(0) and !update(game1, 1, "[Reset]").ok and update(game1, 1, "[Reset]").chal and !update(game1, 1, "Buttons: [Hint] [Lab] [Help]").ok and !update(game1, 1, "help extra").ok and !update(init(0), 1, "reset now").ok
expect update(game1, 1, "Help").message == help_for(game1) and !Str.contains(update(game1, 1, "help").message, "01AN4Z07BY") and !Str.contains(update(game1, 1, "lookup xyz").message, "01AN4Z07BY") and Str.starts_with(update(game1, 1, "lookup xyz").message, "NOTICE: Unknown command")
expect {
    kept = List.fold(["inspect 01AN4Z07BY79KA1307SR9X4MV3", "save", "challenge"], init(0), |m, cmd| update(m, 1, cmd))
    kept.chal and List.all(lines(kept), |l| l != "Saved identifiers:") and !update(kept, 1, "inspect 01AN4Z07BY79KA1307SR9X4MV3").ok
}
# Undo is capped, challenge setup cannot be typed, quitting rotates the
# offset, and the host seed strides the pool.
expect {
    capped = List.fold(["answer zzz", "undo", "answer zzz", "undo", "answer zzz"], game1, |m, cmd| update(m, 1, cmd))
    capped.undos == 2 and !update(capped, 1, "undo").ok and Str.starts_with(update(capped, 1, "undo").message, "NOTICE: No undos left") and List.first(panel(capped).lines) == Ok("Buttons: [Hint] [Lab] [Help]")
}
expect !update(init(0), 1, "challenge 0 5 100").ok and Str.starts_with(update(init(0), 1, "challenge 0 5 100").message, "NOTICE: Enter challenge on its own") and !update(game1, 1, "answer v4 v1 ulid nil max").ok and update(game1, 1, "answer v4 v1 ulid nil max").tries == 0
expect {
    requit = update(update(game1, 1, "lab"), 1, "challenge")
    strided = List.fold(["challenge", "answer first", "next"], init(1), |m, cmd| update(m, 1, cmd))
    requit.base == 1 and List.get(lines(requit), 3) == Ok("A: 01AN4Z07BY79KA1307SR9X4MV3") and strided.base == 1 and strided.step == 5 and List.get(lines(strided), 3) == Ok("01FWHE4YDGFK1SHH6W1G60EECF")
}
# Restart after game over preserves level and bank on fresh questions.
expect {
    won_game = List.fold(["answer v4", "next", "answer first", "next", "answer 2022"], game1, |m, cmd| update(m, 1, cmd))
    banked = update(won_game, 1, "next")
    miss = ["answer zzz", "answer zzz", "answer zzz", "next"]
    lost2 = List.fold(List.concat(List.concat(miss, miss), ["answer zzz", "answer zzz", "answer zzz"]), banked, |m, cmd| update(m, 1, cmd))
    restarted = update(lost2, 1, "restart")
    lost2.over and lost2.level == 2 and restarted.level == 2 and restarted.bank == 60 and restarted.score == 60 and restarted.lives == 3 and restarted.base == 2
}
# Legacy challenge snapshots restore; a forged v2 checksum does not.
expect {
    legacy1 = restore("challenge 1;answer first")
    legacy2 = restore("challenge 1 2 60;answer first")
    legacy1.chal and legacy1.base == 1 and legacy1.score == 100 and legacy2.level == 2 and legacy2.bank == 60 and legacy2.score == 160 and restore("v2;challenge 0 5 100 1 0;check 0") == init(0) and restore(snapshot(game1)) == game1
}
