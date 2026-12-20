app [program] {
    pf: platform "../roc-stdio/platform.roc",
    brass: "../../packages/id-brass-lantern/package.roc",
}

import brass.Episode
import brass.Checkpoint
import brass.Harbor

Story : [Bell(Episode.State), Rescue(Harbor.State)]
Model : { story : Story, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| {
    opening = Episode.command(Episode.start, "look")
    { story: Bell(Episode.start), reply: Str.join_with(["BRASS LANTERN: ", opening.text, " Type help for commands."], "") }
}

update : Model, Str -> Model
update = |model, raw| {
    words = List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "")
    match words {
        ["save"] => {
            saved = match model.story {
                Bell(game) => match Checkpoint.snapshot(game) {
                    Ok(token) => token
                    Err(_) => ""
                }
                Rescue(game) => match Harbor.snapshot(game) {
                    Ok(token) => token
                    Err(_) => ""
                }
            }
            { ..model, reply: if saved == "" { "ERROR invalid game state" } else { Str.join_with(["SAVE ", saved], "") } }
        }
        ["restore", saved] => restore(model, saved)
        ["next"] => match model.story {
            Bell(game) => if game.won { step(model, Rescue(Harbor.start), "look") }
                else { { ..model, reply: "Ring the signal bell before starting the rescue." } }
            Rescue(game) => { ..model, reply: if game.won { "You finished both Brass Lantern episodes." } else { "Finish the harbor rescue first." } }
        }
        ["chapters"] => {
            summary = match model.story {
                Bell(game) => if game.won { "CHAPTER 1/2: Signal Bell complete. Use next for Harbor Rescue." }
                    else { "CHAPTER 1/2: Signal Bell. Complete it to unlock Harbor Rescue." }
                Rescue(game) => if game.won { "CHAPTER 2/2: Harbor Rescue complete." }
                    else { "CHAPTER 2/2: Harbor Rescue. Use hint if you are stuck." }
            }
            { ..model, reply: summary }
        }
        ["restart"] => match model.story {
            Bell(_) => init(0)
            Rescue(_) => step(model, Rescue(Harbor.start), "look")
        }
        ["help"] | ["?"] => {
            info = step(model, model.story, "help")
            { ..info, reply: Str.join_with([info.reply, " Host commands: save, restore <checkpoint>, chapters, next, restart, quit."], "") }
        }
        ["quit"] => { ..model, reply: "BYE brass-lantern" }
        [] => model
        _ => step(model, model.story, Str.join_with(words, " "))
    }
}

restore : Model, Str -> Model
restore = |model, saved| {
    restored = match Str.split_on(saved, ":") {
        ["BL2", _] => match Harbor.restore(saved) {
            Ok(game) => Ok(Rescue(game))
            Err(_) => Err(Invalid)
        }
        _ => match Checkpoint.restore(saved) {
            Ok(game) => Ok(Bell(game))
            Err(_) => Err(Invalid)
        }
    }
    match restored {
        Err(_) => { ..model, reply: "ERROR invalid checkpoint" }
        Ok(story) => {
            info = step(model, story, "look")
            { ..info, reply: Str.join_with(["RESTORED ", info.reply], "") }
        }
    }
}

step : Model, Story, Str -> Model
step = |model, story, line| match story {
    Bell(game) => {
        result = Episode.command(game, line)
        { ..model, story: Bell(result.state), reply: result.text }
    }
    Rescue(game) => {
        result = Harbor.command(game, line)
        { ..model, story: Rescue(result.state), reply: result.text }
    }
}

view : Model -> Str
view = |model| model.reply
