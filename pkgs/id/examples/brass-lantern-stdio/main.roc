app [program] {
    pf: platform "../roc-stdio/platform.roc",
    brass: "../../packages/id-brass-lantern/package.roc",
}

import brass.Episode
import brass.Checkpoint

Model : { game : Episode.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| {
    opening = Episode.command(Episode.start, "look")
    { game: Episode.start, reply: "BRASS LANTERN: ${opening.text} Type help for commands." }
}

update : Model, Str -> Model
update = |model, raw| {
    words = List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "")
    match words {
        ["save"] => match Checkpoint.snapshot(model.game) {
            Ok(saved) => { ..model, reply: "SAVE ${saved}" }
            Err(_) => { ..model, reply: "ERROR invalid game state" }
        }
        ["restore", saved] => match Checkpoint.restore(saved) {
            Ok(game) => {
                look = Episode.command(game, "look")
                { game, reply: "RESTORED ${look.text}" }
            }
            Err(_) => { ..model, reply: "ERROR invalid checkpoint" }
        }
        ["help"] => {
            info = Episode.command(model.game, "help")
            { ..model, reply: "${info.text} Host commands: save, restore <checkpoint>, quit." }
        }
        ["quit"] => { ..model, reply: "BYE brass-lantern" }
        [] => model
        _ => {
            result = Episode.command(model.game, Str.join_with(words, " "))
            { game: result.state, reply: result.text }
        }
    }
}

view : Model -> Str
view = |model| model.reply
