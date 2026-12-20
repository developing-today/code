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
    flags = match round {
        Harbor => [1, 1, 2, 2]
        Orchard => [4, 3, 5, 6]
        Summit => [5, 2, 5, 1]
    }
    { round, game: Mastermind.start(flags), reply: "Arrange four flags, using digits 1 through 6." }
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
    "help" => { ..model, reply: "Exact means right flag and position; misplaced means right flag, wrong position. Use hint for a possible arrangement. Rounds: harbor, orchard, summit." }
    "hint" => hint(model)
    "quit" => { ..model, reply: "BYE festival-flags" }
    "" | "look" => model
    input => match model.game {
        Err(_) => { ..model, reply: "Round unavailable." }
        Ok(game) => match Mastermind.guess_text(game, input) {
            Ok(next) => { ..model, game: Ok(next), reply: "Flags placed." }
            Err(Mastermind.Failure.BadGuess) => { ..model, reply: "Use exactly four digits from 1 through 6." }
            Err(_) => { ..model, reply: "Round finished. Choose another or restart." }
        }
    }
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
