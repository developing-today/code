app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import midway.Inspect
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for yacht.
# Accepts the game inputs ("roll", a die number "1"-"5" to hold or
# release it, and the scoring category names).
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

scored_count : List(U64) -> U64
scored_count = |scores| List.fold(scores, 0, |acc, s| if s == 255 { acc } else { acc + 1 })

summary : Game.State -> Str
summary = |g| "rolls=${g.rolls.to_str()} scored=${(scored_count(g.scores)).to_str()}"

seat : Game.State -> U64
seat = |_g| 1

stdio_game = { ..Game.program, snapshot: |g| (Game.program.snapshot)({ ..g, notice: 0 }) }

program = Inspect.stdio_turns(stdio_game, "yacht", summary, seat)

init : U64 -> Model
init = |seed| (program.init)(seed)

update : Model, Str -> Model
update = |model, line| (program.update)(model, line)

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY yacht rolls=0 scored=0"
expect (update(init(7), "quit")).reply == "BYE yacht rolls=0 scored=0"
expect (update(init(7), "reset")).reply == "RESET yacht rolls=0 scored=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command rolls=0 scored=0"
expect (update(init(7), "roll")).reply == "OK yacht move=roll rolls=1 scored=0"
expect RocText.trim("  reset\r\n") == "reset"
