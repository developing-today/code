app [program] {
    pf: platform "../roc-stdio/platform.roc",
    engine: "../../packages/id-ember-engine/package.roc",
}

import engine.Engine

Model : { state : Engine.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { state: Engine.start({}), reply: "Build a workshop and make 20 ingots. Type help." }

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "gather" => { state: Engine.gather(model.state), reply: "GATHERED ore and wood" }
    "kiln" => resolve(model, Engine.build_kiln(model.state), "BUILT kiln")
    "fuel" => resolve(model, Engine.fuel(model.state), "FUELED kiln")
    "bellows" => resolve(model, Engine.build_bellows(model.state), "BUILT bellows")
    "tick" => resolve(model, Engine.advance(model.state, 1), "ADVANCED 1 tick")
    "work" => resolve(model, Engine.advance(model.state, 4), "ADVANCED 4 ticks")
    "shift" => resolve(model, Engine.advance(model.state, 20), "ADVANCED 20 ticks")
    "help" => { ..model, reply: "gather; kiln (6 ore, 4 wood); fuel (1 wood); tick/work/shift (1/4/20 ticks); bellows (4 ingots); look; save; load <EE1 token>; restart; quit." }
    "save" => match Engine.snapshot(model.state) {
        Err(_) => { ..model, reply: "ERROR invalid workshop state" }
        Ok(token) => { ..model, reply: token }
    }
    "restart" => init(0)
    "look" | "" => model
    "quit" => { ..model, reply: "BYE ember-engine" }
    _ => match Str.split_on(Str.trim(raw), " ") {
        ["load", token] => match Engine.restore(token) {
            Err(_) => { ..model, reply: "ERROR invalid EE1 checkpoint" }
            Ok(state) => { state, reply: "LOADED EE1" }
        }
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

resolve : Model, Try(Engine.State, Engine.Failure), Str -> Model
resolve = |model, result, message| match result {
    Ok(state) => { state, reply: message }
    Err(reason) => {
        reply = match reason {
            Engine.Failure.BadDuration => "ERROR invalid tick count"
            Engine.Failure.InsufficientOre => "NEED 6 ore for a kiln"
            Engine.Failure.InsufficientWood => "NEED more wood"
            Engine.Failure.NeedKiln => "BUILD a kiln first"
            Engine.Failure.NeedIngots => "NEED 4 ingots for bellows"
            Engine.Failure.AlreadyBuilt => "ALREADY BUILT"
        }
        { ..model, reply }
    }
}

view : Model -> Str
view = |model| {
    s = model.state
    milestone = if Engine.milestone(s) { "complete" } else { "in-progress" }
    kiln = if s.kiln { "built" } else { "none" }
    bellows = if s.bellows { "built" } else { "none" }
    header = Str.join_with(["EMBER ENGINE milestone=", milestone, " ticks=", U64.to_str(s.ticks)], "")
    resource_line = Str.join_with(["ore=", U64.to_str(s.ore), " wood=", U64.to_str(s.wood), " fuel=", U64.to_str(s.fuel),
        " ingots=", U64.to_str(s.ingots), " total=", U64.to_str(s.total)], "")
    workshop = Str.join_with(["kiln=", kiln, " bellows=", bellows], "")
    Str.join_with([header, resource_line, workshop, model.reply], "\n")
}
