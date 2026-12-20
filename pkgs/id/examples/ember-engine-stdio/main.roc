app [program] {
    pf: platform "../roc-stdio/platform.roc",
    engine: "../../packages/id-ember-engine/package.roc",
}

import engine.Engine

Workshop : { state : Engine.State, reply : Str }
Model : { current : Workshop, previous : List(Engine.State) }

program = { init, update, view }

init : U64 -> Model
init = |_| { current: { state: Engine.start({}), reply: "Build a workshop and make 20 ingots. Type help." }, previous: [] }

update : Model, Str -> Model
update = |model, raw| match Str.split_on(Str.trim(raw), " ") {
    ["restart"] => init(0)
    ["undo"] => match model.previous {
        [older] => { current: { state: older, reply: "UNDID last workshop action" }, previous: [] }
        _ => { ..model, current: { ..model.current, reply: "Nothing to undo." } }
    }
    ["load", token] => match Engine.restore(token) {
        Err(_) => { ..model, current: { ..model.current, reply: "ERROR invalid EE1 checkpoint" } }
        Ok(state) => { current: { state, reply: "LOADED EE1" }, previous: [] }
    }
    _ => {
        current = workshop_update(model.current, raw)
        previous = if changed(model.current.state, current.state) { [model.current.state] } else { model.previous }
        { current, previous }
    }
}

changed : Engine.State, Engine.State -> Bool
changed = |a, b|
    a.ore != b.ore or a.wood != b.wood or a.fuel != b.fuel or a.ingots != b.ingots or a.total != b.total
        or a.kiln != b.kiln or a.bellows != b.bellows or a.ticks != b.ticks

view : Model -> Str
view = |model| workshop_view(model.current)

workshop_update : Workshop, Str -> Workshop
workshop_update = |model, raw| match Str.trim(raw) {
    "gather" => { state: Engine.gather(model.state), reply: "GATHERED ore and wood" }
    "kiln" => resolve(model, Engine.build_kiln(model.state), "BUILT kiln")
    "fuel" => resolve(model, Engine.fuel(model.state), "FUELED kiln")
    "bellows" => resolve(model, Engine.build_bellows(model.state), "BUILT bellows")
    "tick" => resolve(model, Engine.advance(model.state, 1), "ADVANCED 1 tick")
    "work" => resolve(model, Engine.advance(model.state, 4), "ADVANCED 4 ticks")
    "shift" => resolve(model, Engine.advance(model.state, 20), "ADVANCED 20 ticks")
    "help" => { ..model, reply: "gather [1-60]; kiln (6 ore, 4 wood); fuel [1-60] (1 wood each); advance <1-60>; forecast <1-60>; smelt <1-60>; tick/work/shift (1/4/20 ticks); bellows (4 ingots); look; save; load <EE1 token>; undo; restart; quit." }
    "save" => match Engine.snapshot(model.state) {
        Err(_) => { ..model, reply: "ERROR invalid workshop state" }
        Ok(token) => { ..model, reply: token }
    }
    "look" | "" => model
    "quit" => { ..model, reply: "BYE ember-engine" }
    _ => match Str.split_on(Str.trim(raw), " ") {
        ["gather", value] => match batch_count(value) {
            Err(_) => { ..model, reply: batch_error }
            Ok(count) => {
                next = List.fold(List.repeat(0.U8, count), model.state, |state, _| Engine.gather(state))
                { state: next, reply: Str.join_with(["GATHERED batches=", U64.to_str(count)], "") }
            }
        }
        ["fuel", value] => match batch_count(value) {
            Err(_) => { ..model, reply: batch_error }
            Ok(count) => {
                if model.state.wood < count { { ..model, reply: "NEED more wood for the entire batch" } }
                else if model.state.fuel + count * 4 > 999 { { ..model, reply: "NEED fuel storage for the entire batch" } }
                else {
                    next = List.fold(List.repeat(0.U8, count), Ok(model.state), |result, _| match result {
                        Err(reason) => Err(reason)
                        Ok(state) => Engine.fuel(state)
                    })
                    resolve(model, next, Str.join_with(["FUELED batches=", U64.to_str(count)], ""))
                }
            }
        }
        ["smelt", value] => match batch_count(value) {
            Err(_) => { ..model, reply: batch_error }
            Ok(count) => smelt(model, count)
        }
        ["forecast", value] => match batch_count(value) {
            Err(_) => { ..model, reply: batch_error }
            Ok(count) => forecast(model, count)
        }
        ["advance", value] => match batch_count(value) {
            Err(_) => { ..model, reply: batch_error }
            Ok(count) => resolve(model, Engine.advance(model.state, count),
                Str.join_with(["ADVANCED ", U64.to_str(count), " ticks"], ""))
        }
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

forecast : Workshop, U64 -> Workshop
forecast = |model, count| match Engine.advance(model.state, count) {
    Err(_) => { ..model, reply: "ERROR forecast unavailable" }
    Ok(projected) => {
        produced = projected.total - model.state.total
        reply = Str.join_with(["FORECAST ", U64.to_str(produced), " ingots; ore=", U64.to_str(projected.ore),
            " fuel=", U64.to_str(projected.fuel), " after ", U64.to_str(count), " ticks"], "")
        { ..model, reply }
    }
}

smelt : Workshop, U64 -> Workshop
smelt = |model, target| {
    initial = model.state
    result = List.fold(List.repeat(0.U8, target), { state: initial, elapsed: 0.U64 }, |before, _| {
        if before.state.ingots - initial.ingots >= target or stop_reason(before.state) != "" { before }
        else { match Engine.advance(before.state, 1) {
            Err(_) => before
            Ok(state) => { state, elapsed: before.elapsed + 1 }
        } }
    })
    made = result.state.ingots - initial.ingots
    reason = if made >= target { "target reached" } else { stop_reason(result.state) }
    { state: result.state,
        reply: Str.join_with(["SMELTED ", U64.to_str(made), " in ", U64.to_str(result.elapsed),
            " ticks (", reason, ")"], "") }
}

stop_reason : Engine.State -> Str
stop_reason = |state| {
    if !state.kiln { "no kiln" }
    else if state.ingots >= 999 { "ingot storage full" }
    else if state.ore == 0 { "ore exhausted" }
    else if state.fuel == 0 { "fuel exhausted" }
    else { "" }
}

batch_error : Str
batch_error = "ERROR batch count must be an integer from 1 to 60"

batch_count : Str -> Try(U64, [Invalid])
batch_count = |value| {
    bytes = Str.to_utf8(value)
    if List.len(bytes) == 0 or List.len(bytes) > 2 { Err(Invalid) }
    else {
        parsed = List.fold(bytes, Ok(0.U64), |acc, byte| match acc {
            Err(_) => Err(Invalid)
            Ok(n) => if byte >= 48 and byte <= 57 { Ok(n * 10 + U8.to_u64(byte - 48)) }
                else { Err(Invalid) }
        })
        match parsed {
            Ok(n) => if n >= 1 and n <= 60 and U64.to_str(n) == value { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

resolve : Workshop, Try(Engine.State, Engine.Failure), Str -> Workshop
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

workshop_view : Workshop -> Str
workshop_view = |model| {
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
