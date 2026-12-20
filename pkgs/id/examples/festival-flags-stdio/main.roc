app [program] {
    pf: platform "../roc-stdio/platform.roc",
    engine: "../../packages/id-mastermind/package.roc",
}

import engine.Mastermind

Round : [Harbor, Orchard, Summit]
Model : { round : Round, game : Try(Mastermind.State, Mastermind.Failure), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Harbor)

start : Round -> Model
start = |round| {
    { round, game: Mastermind.start(solution(round)), reply: "Arrange four flags, using digits 1 through 6." }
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
    "harbor" => start(Harbor)
    "orchard" => start(Orchard)
    "summit" => start(Summit)
    "restart" => start(model.round)
    "help" => { ..model, reply: "Exact means right flag and position; misplaced means right flag, wrong position. Use hint, checkpoint, or load|FF1|round|guesses. Rounds: harbor, orchard, summit." }
    "hint" => hint(model)
    "checkpoint" => { ..model, reply: checkpoint(model) }
    "quit" => { ..model, reply: "BYE festival-flags" }
    "" | "look" => model
    input => if input == "load" or Str.starts_with(input, "load|") {
        restore(model, input)
    } else { match model.game {
        Err(_) => { ..model, reply: "Round unavailable." }
        Ok(game) => match Mastermind.guess_text(game, input) {
            Ok(next) => { ..model, game: Ok(next), reply: "Flags placed." }
            Err(Mastermind.Failure.BadGuess) => { ..model, reply: "Use exactly four digits from 1 through 6." }
            Err(_) => { ..model, reply: "Round finished. Choose another or restart." }
        }
    } }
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
                        Ok(game) => { round, game: Ok(game), reply: "CHECKPOINT restored" }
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
            { ..model, reply: Str.join_with(["Try ", digits, ": consistent with the clues so far."], "") }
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
