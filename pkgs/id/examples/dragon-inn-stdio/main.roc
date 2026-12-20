app [program] {
    pf: platform "../roc-stdio/platform.roc",
    inn: "../../packages/id-dragon-inn/package.roc",
}

import inn.Inn

Model : { state : Inn.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { state: Inn.start({}), reply: "Restore the inn. Earn four renown to open the cellar. Type help." }

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "forage" => perform(model, Inn.Action.Forage, "FORAGED two wood and one herb, space permitting.")
    "batch" => perform(model, Inn.Action.Batch, "BREWED a batch for four coins.")
    "repair" => perform(model, Inn.Action.Repair, "REPAIRED the inn for three coins and two renown.")
    "story" => perform(model, Inn.Action.Story, "HOSTED a story night for one renown.")
    "tomorrow" => resolve(model, Inn.tomorrow(model.state), "The next day begins.")
    "cellar" => if Inn.cellar_open(model.state) {
        { ..model, reply: "CELLAR OPEN. The inn can store provisions again." }
    } else { { ..model, reply: "CELLAR LOCKED. Reach four renown." } }
    "help" => { ..model, reply: "forage; batch (1 herb); repair (2 wood); story (2 coins); tomorrow; cellar; look; save; load <DI1 token>; restart; quit. Repair and story once per day." }
    "save" => match Inn.snapshot(model.state) {
        Err(_) => { ..model, reply: "ERROR invalid inn state." }
        Ok(token) => { ..model, reply: token }
    }
    "look" => { ..model, reply: "Current inn." }
    "" => model
    "restart" => init(0)
    "quit" => { ..model, reply: "BYE dragon-inn" }
    _ => match Str.split_on(Str.trim(raw), " ") {
        ["load", token] => match Inn.restore(token) {
            Err(_) => { ..model, reply: "ERROR invalid DI1 checkpoint." }
            Ok(state) => { state, reply: "LOADED DI1" }
        }
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

perform : Model, Inn.Action, Str -> Model
perform = |model, action, message| resolve(model, Inn.act(model.state, action), message)

resolve : Model, Try(Inn.State, Inn.Failure), Str -> Model
resolve = |model, result, message| match result {
    Ok(state) => { state, reply: message }
    Err(reason) => {
        reply = match reason {
            Inn.Failure.BadState => "ERROR invalid inn state."
            Inn.Failure.NoTurns => "No turns left. Type tomorrow."
            Inn.Failure.NeedWood => "Repair needs two wood."
            Inn.Failure.NeedHerbs => "A batch needs an herb."
            Inn.Failure.NeedCoins => "Story night needs two coins."
            Inn.Failure.AlreadyToday => "Already done today."
            Inn.Failure.TurnsRemain => "Use your remaining turns first."
            Inn.Failure.FinalDay => "This calendar has ended. Start another game to continue."
        }
        { ..model, reply }
    }
}

view : Model -> Str
view = |model| {
    s = model.state
    cellar = if Inn.cellar_open(s) { "open" } else { "locked" }
    repaired = if s.repaired { "used" } else { "ready" }
    story_done = if s.story_done { "used" } else { "ready" }
    header = Str.join_with(["DRAGON INN day=", U64.to_str(s.day), " turns=", U64.to_str(s.turns), " cellar=", cellar], "")
    supplies = Str.join_with(["coins=", U64.to_str(s.coins), " wood=", U64.to_str(s.wood), " herbs=", U64.to_str(s.herbs),
        " renown=", U64.to_str(s.renown)], "")
    actions = Str.join_with(["repair=", repaired, " story=", story_done], "")
    Str.join_with([header, supplies, actions, model.reply], "\n")
}
