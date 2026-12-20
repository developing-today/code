app [program] {
    pf: platform "../roc-stdio/platform.roc",
    brass: "../../packages/id-brass-lantern/package.roc",
}

import brass.Episode
import brass.Checkpoint
import brass.Harbor

Story : [Bell(Episode.State), Rescue(Harbor.State)]
Model : { story : Story, reply : Str, history : List(Str) }

program = { init, update, view }

init : U64 -> Model
init = |_| {
    opening = Episode.command(Episode.start, "look")
    { story: Bell(Episode.start), history: [], reply: Str.join_with(["BRASS LANTERN: ", opening.text, " Type help for commands."], "") }
}

update : Model, Str -> Model
update = |model, raw| {
    words = List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "")
    match words {
        ["save"] => {
            saved = checkpoint(model.story)
            { ..model, reply: if saved == "" { "ERROR invalid game state" } else { Str.join_with(["SAVE ", saved], "") } }
        }
        ["restore", saved] => restore(model, saved)
        ["undo"] => undo(model)
        ["next"] => match model.story {
            Bell(game) => if game.won { step({ ..model, history: [] }, Rescue(Harbor.start), "look") }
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
            Rescue(_) => step({ ..model, history: [] }, Rescue(Harbor.start), "look")
        }
        ["help"] | ["?"] => {
            info = step(model, model.story, "help")
            { ..info, reply: Str.join_with([info.reply, " Host commands: save, restore <checkpoint>, undo, chapters, next, restart, quit."], "") }
        }
        ["quit"] => { ..model, reply: "BYE brass-lantern" }
        [] => model
        _ => act(model, Str.join_with(words, " "))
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
            { ..info, history: [], reply: Str.join_with(["RESTORED ", info.reply], "") }
        }
    }
}

checkpoint : Story -> Str
checkpoint = |story| match story {
    Bell(game) => Checkpoint.snapshot(game) ?? ""
    Rescue(game) => Harbor.snapshot(game) ?? ""
}

act : Model, Str -> Model
act = |model, command| {
    next = step(model, model.story, command)
    before = checkpoint(model.story)
    after = checkpoint(next.story)
    if before == "" or after == "" or before == after { next }
    else {
        previous = if List.len(model.history) == 32 { List.drop_first(model.history, 1) } else { model.history }
        { ..next, history: List.append(previous, before) }
    }
}

undo : Model -> Model
undo = |model| {
    size = List.len(model.history)
    if size == 0 { { ..model, reply: "No action to undo." } }
    else { match List.get(model.history, size - 1) {
        Err(_) => { ..model, reply: "ERROR invalid undo history" }
        Ok(saved) => {
            previous = restore(model, saved)
            if previous.reply == "ERROR invalid checkpoint" { { ..model, reply: "ERROR invalid undo history" } }
            else {
                info = step(previous, previous.story, "look")
                { ..info, history: List.take_first(model.history, size - 1),
                    reply: Str.join_with(["UNDONE ", info.reply], "") }
            }
        }
    } }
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
