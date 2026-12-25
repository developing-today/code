## Brass Lantern interactive fiction — `roc-stdio` platform binding.
##
## Binds the 3-callback native (`x64musl`) line-oriented stdio contract in
## `../roc-stdio/platform.roc` (`init : U64 -> Model`, `update : Model, Str -> Model`,
## `view : Model -> Str`), driven by `../roc-stdio/host/src/stdio_host.zig`
## (newline-delimited stdin/stdout, `0x1B`/C1 escape stripping, and `quit` handling).
## Unlike the 8-callback `../roc-world/ABI.md` Plaza v1 `wasm32` contract,
## `roc-stdio` omits `layout`, `records`, `wants`, `snapshot`, and `restore`.
app [program] {
    pf: platform "../roc-stdio/platform.roc",
    widgets: "../../packages/id-ui-widgets/package.roc",
    brass: "../../packages/id-brass-lantern/package.roc",
}

import brass.Episode
import brass.Checkpoint
import brass.Harbor
import brass.Floodgate
import brass.FloodgateCheckpoint
import widgets.QuestLog

Story : [Bell(Episode.State), Rescue(Harbor.State), Watch(Floodgate.State)]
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
            Rescue(game) => if game.won { step({ ..model, history: [] }, Watch(Floodgate.start), "look") }
                else { { ..model, reply: "Finish the harbor rescue first." } }
            Watch(game) => { ..model, reply: if game.won { "You finished all three Brass Lantern episodes." } else { "Finish the floodgate watch first." } }
        }
        ["journal"] => { ..model, reply: journal(model.story) }
        ["chapters"] => {
            summary = match model.story {
                Bell(game) => if game.won { "CHAPTER 1/3: Signal Bell complete. Use next for Harbor Rescue." }
                    else { "CHAPTER 1/3: Signal Bell. Complete it to unlock Harbor Rescue." }
                Rescue(game) => if game.won { "CHAPTER 2/3: Harbor Rescue complete. Use next for Floodgate Watch." }
                    else { "CHAPTER 2/3: Harbor Rescue. Use hint if you are stuck." }
                Watch(game) => if game.won { "CHAPTER 3/3: Floodgate Watch complete." }
                    else { "CHAPTER 3/3: Floodgate Watch. Use hint if you are stuck." }
            }
            { ..model, reply: summary }
        }
        ["restart"] => match model.story {
            Bell(_) => init(0)
            Rescue(_) => step({ ..model, history: [] }, Rescue(Harbor.start), "look")
            Watch(_) => step({ ..model, history: [] }, Watch(Floodgate.start), "look")
        }
        ["help"] | ["?"] => {
            info = step(model, model.story, "help")
            { ..info, reply: Str.join_with([info.reply, " Host commands: save, restore <checkpoint>, undo, journal, chapters, next, restart, quit."], "") }
        }
        ["quit"] => { ..model, reply: "BYE brass-lantern" }
        [] => model
        _ => act(model, Str.join_with(words, " "))
    }
}

journal : Story -> Str
journal = |story| {
    entries = match story {
        Bell(game) => [
            objective("lantern", "Find a light", game.lantern, Bool.True),
            objective("lamp", "Light the passage", game.lit, game.lantern and game.oil),
            objective("signal", "Raise the signal", game.won, game.lit),
        ]
        Rescue(game) => [
            objective("line", "Prepare the rescue line", game.rope, Bool.True),
            objective("beacon", "Mark the channel", game.beam, Bool.True),
            objective("pilot", "Bring the pilot to safety", game.won, game.rope and game.beam),
        ]
        Watch(game) => [
            objective("wheel", "Fit the pump wheel", game.running, Bool.True),
            objective("water", "Lower the water", game.drained, game.running),
            objective("gate", "Raise the floodgate", game.open, game.drained),
            objective("keeper", "Escort the keeper", game.won, game.open),
        ]
    }
    match QuestLog.project(entries, QuestLog.Filter.All, 0, 4) {
        Err(_) => "ERROR journal unavailable"
        Ok(page) => {
            labels = List.map(page.rows, |entry| {
                label = match entry.status {
                    QuestLog.Status.Done => "done"
                    QuestLog.Status.Ready => "ready"
                    _ => "pending"
                }
                Str.join_with([entry.title, " (", label, ")"], "")
            })
            Str.join_with(["JOURNAL ", U64.to_str(page.completed), "/",
                U64.to_str(page.total_matches), ": ", Str.join_with(labels, "; ")], "")
        }
    }
}

objective : Str, Str, Bool, Bool -> QuestLog.Entry
objective = |id, title, done, ready| {
    status = if done { QuestLog.Status.Done } else if ready { QuestLog.Status.Ready } else { QuestLog.Status.Active }
    { id, title, status, pinned: Bool.False, objectives_done: if done { 1 } else { 0 }, objectives_total: 1 }
}

restore : Model, Str -> Model
restore = |model, saved| {
    restored = match Str.split_on(saved, ":") {
        ["BL3", _] => match FloodgateCheckpoint.restore(saved) {
            Ok(game) => Ok(Watch(game))
            Err(_) => Err(Invalid)
        }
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
    Watch(game) => FloodgateCheckpoint.snapshot(game) ?? ""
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
    Watch(game) => {
        result = Floodgate.command(game, line)
        { ..model, story: Watch(result.state), reply: result.text }
    }
}

view : Model -> Str
view = |model| model.reply
