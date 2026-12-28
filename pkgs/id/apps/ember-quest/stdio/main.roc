app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for ember-quest.
# Friendly commands: "up"/"down"/"left"/"right", "slash", "shield", "boomerang",
# "bomb", "tick"/"wait", "pause", "help", "restart", "next"/"continue"/"enter",
# "records"/"state", "reset", "quit". Any case; "[Bomb]" button labels accepted
# (same canonicalisation Game.update applies to word commands).

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

summary : Game.State -> Str
summary = |g|
    "room=${g.room.to_str()} pos=${g.px.to_str()},${g.py.to_str()} hp=${g.hp.to_str()}/${g.max_hp.to_str()} keys=${g.keys.to_str()} bombs=${g.bombs.to_str()} rupees=${g.rupees.to_str()} score=${g.score.to_str()} phase=${g.phase} ticks=${g.ticks.to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY ember-quest ${summary(g)}" }
}

translate : Str -> Str
translate = |line|
    if line == "up" or line == "north" {
        "w"
    } else if line == "down" or line == "south" {
        "s"
    } else if line == "left" or line == "west" {
        "a"
    } else if line == "right" or line == "east" {
        "d"
    } else if line == "slash" or line == "attack" or line == "sword" {
        " "
    } else if line == "shield" or line == "block" {
        "f"
    } else if line == "boomerang" or line == "boom" {
        "b"
    } else if line == "bomb" {
        "e"
    } else if line == "pause" {
        "p"
    } else if line == "help" {
        "h"
    } else if line == "restart" {
        "r"
    } else if line == "enter" or line == "next" or line == "continue" {
        "\r"
    } else if line == "tick" or line == "wait" {
        "{\"cap\":\"time.tick\",\"interval\":300,\"now\":1}"
    } else {
        ""
    }

update : Model, Str -> Model
update = |model, raw_line| {
    lowered = RocText.lowercase(RocText.trim(raw_line))
    line = RocText.drop_suffix(RocText.drop_prefix(lowered, "["), "]")
    if line == "" {
        { game: model.game, reply: "OK ember-quest ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE ember-quest ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" {
        next = (Game.program.init)(0)
        { game: next, reply: "RESET ember-quest ${summary(next)}" }
    } else {
        ev = translate(line)
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, 0, ev)
        if ev != "" and ((Game.program.snapshot)(next) != before or line == "slash" or line == "attack" or line == "sword" or line == "boomerang" or line == "boom" or line == "bomb" or line == "tick" or line == "wait" or line == "enter" or line == "next" or line == "continue") {
            { game: next, reply: "OK ember-quest move=${line} ${summary(next)}" }
        } else {
            { game: model.game, reply: "ERR: move refused ${line} ${summary(model.game)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

# --- expects: adapter command handling -------------------------------------

expect (init(0)).reply == "READY ember-quest room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "quit")).reply == "BYE ember-quest room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "reset")).reply == "RESET ember-quest room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "xyz")).reply == "ERR: move refused xyz room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "left")).reply == "OK ember-quest move=left room=0 pos=8,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "right")).reply == "OK ember-quest move=right room=0 pos=10,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "up")).reply == "OK ember-quest move=up room=0 pos=9,5 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "bomb")).reply == "OK ember-quest move=bomb room=0 pos=9,6 hp=6/6 keys=0 bombs=3 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "pause")).reply == "OK ember-quest move=pause room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=paused ticks=0"
expect (update(init(0), "tick")).reply == "OK ember-quest move=tick room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=1"
expect Str.contains((update(init(0), "records")).reply, "\"app_id\":\"ember-quest\"")
# Capitals and [button] labels canonicalise like Game word commands; "wait"
# and "next" (Enter: slash in play, Quest+1 after a win) are accepted too.
expect (update(init(0), "UP")).reply == "OK ember-quest move=up room=0 pos=9,5 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "[Bomb]")).reply == "OK ember-quest move=bomb room=0 pos=9,6 hp=6/6 keys=0 bombs=3 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "HELP")).reply == "OK ember-quest move=help room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
expect (update(init(0), "wait")).reply == "OK ember-quest move=wait room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=1"
expect (update(init(0), "Next")).reply == "OK ember-quest move=next room=0 pos=9,6 hp=6/6 keys=0 bombs=4 rupees=0 score=0 phase=playing ticks=0"
