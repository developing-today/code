app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for star-swarm.
# Accepts friendly command words translated to game events:
# "left" (A / Left arrow), "right" (D / Right arrow), "fire" (Space),
# "emp" / "bomb" (X / K), "pause" (P), "help" (H / ?),
# "tick" (one host time.tick:120), "next" (Enter / R), and "restart".
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

summary : Game.State -> Str
summary = |g|
    "score=${g.core.score.to_str()} lives=${g.core.lives.to_str()} wave=${g.core.wave.to_str()} stage=${g.core.stage_kind} phase=${g.core.phase} ship_x=${g.core.player_x.to_str()} emp=${g.core.emp_charges.to_str()} dual=${if g.core.dual_fighter { "1" } else { "0" }} ticks=${g.core.ticks.to_str()} enemies=${List.len(g.core.enemies).to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY star-swarm ${summary(g)}" }
}

translate : Str -> Str
translate = |line|
    if line == "left" or line == "a" {
        "a"
    } else if line == "right" or line == "d" {
        "d"
    } else if line == "fire" or line == "space" {
        " "
    } else if line == "emp" or line == "bomb" {
        "x"
    } else if line == "pause" or line == "p" {
        "pause"
    } else if line == "help" or line == "h" or line == "?" {
        "help"
    } else if line == "tick" {
        "{\"cap\":\"time.tick\",\"interval\":120,\"now\":1}"
    } else if line == "next" or line == "enter" {
        "next"
    } else if line == "restart" {
        "restart"
    } else {
        ""
    }

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK star-swarm ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE star-swarm ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.init)(0)
        { game: next, reply: "RESET star-swarm ${summary(next)}" }
    } else {
        ev = translate(line)
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, 0, ev)
        if ev != "" and (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK star-swarm move=${line} ${summary(next)}" }
        } else {
            { game: model.game, reply: "ERR: move refused ${line} ${summary(model.game)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

# --- expects: adapter command handling ---------------------------------------

expect Str.starts_with((init(0)).reply, "READY star-swarm score=0 lives=3 wave=1 stage=formation phase=playing")
expect Str.starts_with((update(init(0), "quit")).reply, "BYE star-swarm ")
expect Str.starts_with((update(init(0), "reset")).reply, "RESET star-swarm ")
expect Str.starts_with((update(init(0), "xyz")).reply, "ERR: move refused xyz ")
expect Str.contains((update(init(0), "left")).reply, "ship_x=22")
expect Str.contains((update(init(0), "right")).reply, "ship_x=26")
expect Str.contains((update(init(0), "fire")).reply, "OK star-swarm move=fire")
expect Str.contains((update(init(0), "emp")).reply, "emp=0")
expect Str.contains((update(init(0), "pause")).reply, "phase=paused")
expect Str.contains((update(init(0), "tick")).reply, "ticks=1")
expect Str.contains((update(init(0), "records")).reply, "\"app_id\":\"star-swarm\"")
