app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Line-oriented native `roc-stdio` entrypoint for space-invaders.
# Accepts friendly command words, translated to the game's key events:
# "left" (A / Left arrow), "right" (D / Right arrow), "fire" (Space),
# "tick" (one host time.tick), and "next" (Enter / R, next wave or retry
# after the game ends).
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

summary : Game.State -> Str
summary = |g| "score=${g.score.to_str()} lives=${g.lives.to_str()} wave=${g.wave.to_str()} phase=${g.phase} ship_x=${g.player_x.to_str()} ticks=${g.ticks.to_str()} bullet=${g.bullet_on.to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY space-invaders ${summary(g)}" }
}

# Translate a friendly command word into the raw event the game reads.
# Returns "" for words with no translation (refused by snapshot compare).
translate : Str -> Str
translate = |line|
    if line == "left" {
        "a"
    } else if line == "right" {
        "d"
    } else if line == "fire" {
        " "
    } else if line == "tick" {
        "{\"cap\":\"time.tick\",\"interval\":1000,\"now\":1}"
    } else if line == "next" {
        "r"
    } else {
        ""
    }

update : Model, Str -> Model
update = |model, raw_line| {
    line = trim_ascii(raw_line)
    if line == "" {
        { game: model.game, reply: "OK space-invaders ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE space-invaders ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.init)(0)
        { game: next, reply: "RESET space-invaders ${summary(next)}" }
    } else {
        ev = translate(line)
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, 0, ev)
        if ev != "" and (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK space-invaders move=${line} ${summary(next)}" }
        } else {
            { game: model.game, reply: "ERR: move refused ${line} ${summary(model.game)}" }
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

expect (init(0)).reply == "READY space-invaders score=0 lives=3 wave=1 phase=playing ship_x=20 ticks=0 bullet=0"
expect (update(init(0), "quit")).reply == "BYE space-invaders score=0 lives=3 wave=1 phase=playing ship_x=20 ticks=0 bullet=0"
expect (update(init(0), "reset")).reply == "RESET space-invaders score=0 lives=3 wave=1 phase=playing ship_x=20 ticks=0 bullet=0"
expect (update(init(0), "xyz")).reply == "ERR: move refused xyz score=0 lives=3 wave=1 phase=playing ship_x=20 ticks=0 bullet=0"
expect (update(init(0), "left")).reply == "OK space-invaders move=left score=0 lives=3 wave=1 phase=playing ship_x=19 ticks=0 bullet=0"
expect (update(init(0), "right")).reply == "OK space-invaders move=right score=0 lives=3 wave=1 phase=playing ship_x=21 ticks=0 bullet=0"
expect (update(init(0), "fire")).reply == "OK space-invaders move=fire score=0 lives=3 wave=1 phase=playing ship_x=20 ticks=0 bullet=1"
expect (update(init(0), "tick")).reply == "OK space-invaders move=tick score=0 lives=3 wave=1 phase=playing ship_x=20 ticks=1 bullet=0"
expect trim_ascii("  reset\r\n") == "reset"
