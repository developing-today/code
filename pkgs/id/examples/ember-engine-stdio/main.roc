app [program] {
    pf: platform "../roc-stdio/platform.roc",
    engine: "../../packages/id-ember-engine/package.roc",
    orders: "../../packages/id-ember-contracts/package.roc",
}

import engine.Engine
import orders.Orders

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Ignores the host `U64` seed/mode code in `init`, bounds `EO1`/`EE1` checkpoints
## to 72 UTF-8 bytes and batch counts to 1..60, and emits plain text from `view`.

Workshop : { state : Engine.State, reply : Str }
History : { state : Engine.State, progress : Orders.Progress }
Model : { current : Workshop, previous : List(History), progress : Orders.Progress }

program = { init, update, view }

init : U64 -> Model
init = |_| { current: { state: Engine.start({}), reply: "Build a workshop and make 20 ingots. Type help." }, previous: [], progress: Orders.start({}) }

update : Model, Str -> Model
update = |model, raw| match Str.split_on(Str.trim(raw), " ") {
    ["restart"] => init(0)
    ["undo"] => match model.previous {
        [older] => { current: { state: older.state, reply: "UNDID last workshop action" }, previous: [], progress: older.progress }
        _ => note(model, "Nothing to undo.")
    }
    ["orders"] => note(model, order_board(model))
    ["deliver"] => deliver_order(model)
    ["save"] => match Engine.snapshot(model.current.state) {
        Err(_) => note(model, "ERROR invalid workshop state")
        Ok(token) => {
            phase = phase_code(model.progress)
            if phase == "0" { note(model, token) }
            else { note(model, Str.join_with(["EO1", phase, token], "/")) }
        }
    }
    ["load", token] => load_campaign(model, token)
    ["bellows"] => if !model.current.state.bellows and model.current.state.ingots >= 4 and available_stock(model) < 4 {
        note(model, "NEED 4 available ingots for bellows")
    } else { run_workshop(model, raw) }
    _ => run_workshop(model, raw)
}

run_workshop : Model, Str -> Model
run_workshop = |model, raw| {
    current = workshop_update(model.current, raw)
    previous = if changed(model.current.state, current.state) { [history(model)] } else { model.previous }
    { ..model, current, previous }
}

note : Model, Str -> Model
note = |model, reply| { ..model, current: { ..model.current, reply } }

history : Model -> History
history = |model| { state: model.current.state, progress: model.progress }

phase_code : Orders.Progress -> Str
phase_code = |progress| match progress {
    Orders.Progress.NewWorkshop => "0"
    Orders.Progress.LanternsDone => "1"
    Orders.Progress.PumpDone => "2"
    Orders.Progress.OrdersDone => "3"
}

order_cost : Orders.Progress -> U64
order_cost = |progress| match Orders.next(progress) {
    [spec] => spec.ingots
    _ => 0
}

reserved : Orders.Progress -> U64
reserved = |progress| {
    first = order_cost(Orders.Progress.NewWorkshop)
    second = order_cost(Orders.Progress.LanternsDone)
    third = order_cost(Orders.Progress.PumpDone)
    match progress {
        Orders.Progress.NewWorkshop => 0
        Orders.Progress.LanternsDone => first
        Orders.Progress.PumpDone => first + second
        Orders.Progress.OrdersDone => first + second + third
    }
}

available_stock : Model -> U64
available_stock = |model| model.current.state.ingots - reserved(model.progress)

order_board : Model -> Str
order_board = |model| {
    merit = U64.to_str(Orders.score(model.progress))
    match Orders.next(model.progress) {
        [spec] => Str.join_with(["ORDER ", spec.label, " needs ", U64.to_str(spec.ingots), " ingots; available=",
            U64.to_str(available_stock(model)), " merit=", merit], "")
        _ => Str.join_with(["ALL ORDERS COMPLETE; merit=", merit], "")
    }
}

deliver_order : Model -> Model
deliver_order = |model| match Orders.next(model.progress) {
    [spec] => match Orders.fulfill(model.progress, spec.project, available_stock(model)) {
        Err(Orders.Failure.Shortfall(missing)) => note(model, Str.join_with(["NEED ", U64.to_str(missing), " more available ingots"], ""))
        Err(_) => note(model, "ERROR order no longer available")
        Ok(receipt) => {
            advanced = { ..model, previous: [history(model)], progress: receipt.progress }
            note(advanced, Str.join_with(["DELIVERED ", spec.label, "; available=", U64.to_str(receipt.remaining),
                " merit=", U64.to_str(Orders.score(receipt.progress))], ""))
        }
    }
    _ => note(model, order_board(model))
}

load_campaign : Model, Str -> Model
load_campaign = |model, token| {
    if List.len(Str.to_utf8(token)) > 72 { note(model, "ERROR invalid EO1 checkpoint") }
    else { match Str.split_on(token, "/") {
        ["EO1", phase, workshop] => {
            decoded = match phase {
                "1" => Ok(Orders.Progress.LanternsDone)
                "2" => Ok(Orders.Progress.PumpDone)
                "3" => Ok(Orders.Progress.OrdersDone)
                _ => Err(Invalid)
            }
            match (decoded, Engine.restore(workshop)) {
                (Ok(progress), Ok(state)) => if state.ingots >= reserved(progress) {
                    { current: { state, reply: "LOADED EO1" }, previous: [], progress }
                } else { note(model, "ERROR invalid EO1 checkpoint") }
                _ => note(model, "ERROR invalid EO1 checkpoint")
            }
        }
        [workshop] => match Engine.restore(workshop) {
            Err(_) => note(model, "ERROR invalid EE1 checkpoint")
            Ok(state) => { current: { state, reply: "LOADED EE1" }, previous: [], progress: Orders.start({}) }
        }
        _ => note(model, "ERROR invalid EO1 checkpoint")
    } }
}

changed : Engine.State, Engine.State -> Bool
changed = |a, b|
    a.ore != b.ore or a.wood != b.wood or a.fuel != b.fuel or a.ingots != b.ingots or a.total != b.total
        or a.kiln != b.kiln or a.bellows != b.bellows or a.ticks != b.ticks

view : Model -> Str
view = |model| workshop_view({ ..model.current, state: { ..model.current.state, ingots: available_stock(model) } })

workshop_update : Workshop, Str -> Workshop
workshop_update = |model, raw| match Str.trim(raw) {
    "gather" => { state: Engine.gather(model.state), reply: "GATHERED ore and wood" }
    "kiln" => resolve(model, Engine.build_kiln(model.state), "BUILT kiln")
    "fuel" => resolve(model, Engine.fuel(model.state), "FUELED kiln")
    "bellows" => resolve(model, Engine.build_bellows(model.state), "BUILT bellows")
    "tick" => resolve(model, Engine.advance(model.state, 1), "ADVANCED 1 tick")
    "work" => resolve(model, Engine.advance(model.state, 4), "ADVANCED 4 ticks")
    "shift" => resolve(model, Engine.advance(model.state, 20), "ADVANCED 20 ticks")
    "help" => { ..model, reply: "gather [1-60]; kiln (6 ore, 4 wood); fuel [1-60] (1 wood each); advance <1-60>; forecast <1-60>; smelt <1-60>; tick/work/shift (1/4/20 ticks); bellows (4 ingots); look; orders; deliver; save; load <EE1 or EO1 token>; undo; restart; quit." }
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
