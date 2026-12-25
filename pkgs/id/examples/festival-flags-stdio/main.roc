app [program] {
    pf: platform "../roc-stdio/platform.roc",
    engine: "../../packages/id-mastermind/package.roc",
}

import engine.Mastermind

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Ignores the host `U64` seed/mode code in `init`, bounds `FF1` checkpoints to
## 96 UTF-8 bytes, and returns escape-free newline-delimited text from `view`.

Round : [Harbor, Orchard, Summit]
Records : { harbor : U64, orchard : U64, summit : U64 }
Model : { round : Round, game : Try(Mastermind.State, Mastermind.Failure), records : Records, practice : Bool, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Harbor)

start : Round -> Model
start = |round| {
    { round, game: Mastermind.start(solution(round)), practice: Bool.False,
        records: { harbor: 0, orchard: 0, summit: 0 }, reply: "Arrange four flags, using digits 1 through 6 or names from palette." }
}

solution : Round -> List(U64)
solution = |round| match round {
    Harbor => [1, 1, 2, 2]
    Orchard => [4, 3, 5, 6]
    Summit => [5, 2, 5, 1]
}

label : Round -> Str
label = |round| match round {
    Harbor => "harbor"
    Orchard => "orchard"
    Summit => "summit"
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "harbor" => reset(model, Harbor)
    "orchard" => reset(model, Orchard)
    "summit" => reset(model, Summit)
    "restart" => reset(model, model.round)
    "help" => { ..model, reply: "Exact means right flag and position; misplaced means right flag, wrong position. Use palette for named flags. Use hint, records, checkpoint, or load|FF1|round|guesses. Rounds: harbor, orchard, summit." }
    "palette" => { ..model, reply: "PALETTE 1 red, 2 gold, 3 green, 4 blue, 5 violet, 6 white." }
    "hint" => hint(model)
    "records" => { ..model, reply: records_line(model) }
    "checkpoint" => { ..model, reply: checkpoint(model) }
    "quit" => { ..model, reply: "BYE festival-flags" }
    "" | "look" => model
    input => if input == "load" or Str.starts_with(input, "load|") {
        restore(model, input)
    } else { match model.game {
        Err(_) => { ..model, reply: "Round unavailable." }
        Ok(game) => match Mastermind.guess_text(game, normalized_guess(input)) {
            Ok(next) => accept_guess(model, next)
            Err(Mastermind.Failure.BadGuess) => { ..model, reply: "Use four digits from 1 through 6, or four names from palette." }
            Err(_) => { ..model, reply: "Round finished. Choose another or restart." }
        }
    } }
}

normalized_guess : Str -> Str
normalized_guess = |input| {
    if Str.count_utf8_bytes(input) > 96 { input }
    else {
        names = List.keep_if(Str.split_on(input, " "), |name| name != "")
        if List.len(names) != 4 { input }
        else {
            digits = List.map(names, flag_digit)
            if List.any(digits, |digit| digit == "") { input }
            else { Str.join_with(digits, "") }
        }
    }
}

flag_digit : Str -> Str
flag_digit = |name| match name {
    "red" => "1"
    "gold" => "2"
    "green" => "3"
    "blue" => "4"
    "violet" => "5"
    "white" => "6"
    _ => ""
}

reset : Model, Round -> Model
reset = |model, round| {
    fresh = start(round)
    { ..fresh, records: model.records }
}

accept_guess : Model, Mastermind.State -> Model
accept_guess = |model, next| {
    accepted = { ..model, game: Ok(next), reply: "Flags placed." }
    observed = Mastermind.observe(next)
    match observed.status {
        Mastermind.Status.Won => if model.practice { accepted } else {
            count = List.len(observed.history)
            best = model.records
            records = match model.round {
                Harbor => { ..best, harbor: lower(best.harbor, count) }
                Orchard => { ..best, orchard: lower(best.orchard, count) }
                Summit => { ..best, summit: lower(best.summit, count) }
            }
            { ..accepted, records }
        }
        _ => accepted
    }
}

lower : U64, U64 -> U64
lower = |old, count| if old == 0 or count < old { count } else { old }

count_text : U64 -> Str
count_text = |count| if count == 0 { "-" } else { U64.to_str(count) }

records_line : Model -> Str
records_line = |model| {
    best = model.records
    Str.join_with(["RECORDS harbor=", count_text(best.harbor), " orchard=", count_text(best.orchard),
        " summit=", count_text(best.summit), if model.practice { " practice" } else { " unassisted" }], "")
}

checkpoint : Model -> Str
checkpoint = |model| match model.game {
    Err(_) => "Round unavailable."
    Ok(game) => {
        history = Mastermind.observe(game).history
        encoded = if List.len(history) == 0 { "-" } else { Str.join_with(List.map(history, |entry|
            Str.join_with(List.map(entry.pegs, |peg| U64.to_str(peg)), "")), ",") }
        Str.join_with(["FF1", label(model.round), encoded], "|")
    }
}

restore : Model, Str -> Model
restore = |model, input| {
    rejected = { ..model, reply: "Invalid checkpoint. Current round unchanged." }
    if Str.count_utf8_bytes(input) > 96 { rejected }
    else { match Str.split_on(input, "|") {
        ["load", "FF1", name, encoded] => {
            round_id = match name {
                "harbor" => Ok(Harbor)
                "orchard" => Ok(Orchard)
                "summit" => Ok(Summit)
                _ => Err("unknown round")
            }
            match round_id {
                Err(_) => rejected
                Ok(round) => {
                    guesses = if encoded == "-" { [] } else { Str.split_on(encoded, ",") }
                    if List.len(guesses) > 10 { rejected }
                    else { match Mastermind.replay(solution(round), guesses) {
                        Ok(game) => { ..model, round, game: Ok(game), practice: Bool.True, reply: "CHECKPOINT restored" }
                        Err(_) => rejected
                    } }
                }
            }
        }
        _ => rejected
    } }
}

hint : Model -> Model
hint = |model| match model.game {
    Err(_) => { ..model, reply: "Round unavailable." }
    Ok(game) => match Mastermind.suggest(Mastermind.observe(game)) {
        Err(Finished) => { ..model, reply: "Hints are only available during a round." }
        Err(_) => { ..model, reply: "No hint is available." }
        Ok(flags) => {
            digits = Str.join_with(List.map(flags, |flag| U64.to_str(flag)), "")
            { ..model, practice: Bool.True, reply: Str.join_with(["Try ", digits, ": consistent with the clues so far."], "") }
        }
    }
}

view : Model -> Str
view = |model| {
    heading = Str.join_with(["FESTIVAL ", label(model.round)], "")
    match model.game {
        Err(_) => Str.join_with([heading, model.reply], "\n")
        Ok(game) => {
            board = Mastermind.show(Mastermind.observe(game))
            match Mastermind.reveal(game) {
                Err(_) => Str.join_with([heading, board, model.reply], "\n")
                Ok(flags) => {
                    answer = Str.join_with(List.map(flags, |flag| U64.to_str(flag)), "")
                    Str.join_with([heading, board, Str.join_with(["Flags were ", answer], ""), model.reply], "\n")
                }
            }
        }
    }
}
