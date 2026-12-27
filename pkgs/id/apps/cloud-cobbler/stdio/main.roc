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
        { game: model.game, reply: "BYE cloud-cobbler phase=${model.game.phase}" }
    } else if word == "records" or word == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if word == "help" {
        { game: model.game, reply: "HELP stitch east shift wait undo reset next records quit" }
    } else {
        # The game canonicalises case, aliases and bracketed button labels,
        # so the terminal, text box and button deck drive identical verbs.
        next = (Game.program.update)(model.game, 1, line)
        reply = if next.notice != "" {
            "NOTICE ${next.notice} tick=${next.tick.to_str()} phase=${next.phase}"
        } else {
            "OK tick=${next.tick.to_str()} phase=${next.phase} outcome=${next.outcome}"
        }
        { game: next, reply }
    }
}

view : Model -> Str
view = |model| model.reply
