app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY cloud-cobbler tick=${g.tick.to_str()} phase=${g.phase}" }
}

lower : Str -> Str
lower = |text| {
    bytes = List.map(Str.to_utf8(text), |c| if c >= 65 and c <= 90 { c + 32 } else { c })
    match Str.from_utf8(bytes) {
        Ok(clean) => clean
        Err(_) => ""
    }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = Str.trim(raw_line)
    word = lower(line)
    if word == "quit" or word == "exit" {
        # Quitting mid-sky is a recorded forfeit loss, not a free escape;
        # quitting at a fresh sky or after the perch/fall just says bye.
        g =
            if model.game.phase == "crossing" and model.game.tick > 0 {
                (Game.program.update)(model.game, 1, "forfeit")
            } else {
                model.game
            }
        { game: g, reply: "BYE cloud-cobbler phase=${g.phase} outcome=${g.outcome} losses=${g.losses.to_str()} debt=${g.debt.to_str()}" }
    } else if word == "records" or word == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if word == "help" {
        { game: model.game, reply: "HELP stitch east shift wait hint undo forfeit reset next records quit" }
    } else {
        # Exact tokens only (case-insensitive): the terminal, text box and
        # button deck drive identical verbs, and bracketed junk ERRORs
        # with no game-state change.
        next = (Game.program.update)(model.game, 1, line)
        reply = if Str.starts_with(next.notice, "notice-") {
            "ERROR ${next.notice} tick=${next.tick.to_str()} phase=${next.phase}"
        } else if next.notice != "" {
            "OK ${next.notice} tick=${next.tick.to_str()} phase=${next.phase} debt=${next.debt.to_str()}"
        } else {
            "OK tick=${next.tick.to_str()} phase=${next.phase} outcome=${next.outcome} debt=${next.debt.to_str()}"
        }
        { game: next, reply }
    }
}

view : Model -> Str
view = |model| model.reply
