app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Line-oriented native `roc-stdio` entrypoint for yacht.
# Accepts the game inputs ("roll", a die number "1"-"5" to hold or
# release it, and the scoring category names).
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

scored_count : List(U64) -> U64
scored_count = |scores| List.fold(scores, 0, |acc, s| if s == 255 { acc } else { acc + 1 })

summary : Game.State -> Str
summary = |g| "rolls=${g.rolls.to_str()} scored=${(scored_count(g.scores)).to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY yacht ${summary(g)}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = trim_ascii(raw_line)
    if line == "" {
        { game: model.game, reply: "OK yacht ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE yacht ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET yacht ${summary(next)}" }
    } else {
        pid = 1
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, pid, line)
        if (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK yacht move=${line} ${summary(next)}" }
        } else {
            { game: next, reply: "ERR: move refused ${line} ${summary(next)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    match Str.from_utf8(trimmed) {
        Ok(s) => s
        Err(_) => ""
    }
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY yacht rolls=0 scored=0"
expect (update(init(7), "quit")).reply == "BYE yacht rolls=0 scored=0"
expect (update(init(7), "reset")).reply == "RESET yacht rolls=0 scored=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command rolls=0 scored=0"
expect (update(init(7), "roll")).reply == "OK yacht move=roll rolls=1 scored=0"
expect trim_ascii("  reset\r\n") == "reset"
