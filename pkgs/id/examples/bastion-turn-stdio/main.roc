## Bastion Turn tactical puzzle — `roc-stdio` platform binding.
##
## Binds the 3-callback native (`x64musl`) line-oriented stdio contract in
## `../roc-stdio/platform.roc` (`init : U64 -> Model`, `update : Model, Str -> Model`,
## `view : Model -> Str`), driven by `../roc-stdio/host/src/stdio_host.zig`
## (newline-delimited stdin/stdout and `0x1B`/C1 escape stripping).
## Unlike the 8-callback `../roc-world/ABI.md` Plaza v1 `wasm32` contract,
## `roc-stdio` omits `layout`, `records`, `wants`, `snapshot`, and `restore`.
app [program] {
    pf: platform "../roc-stdio/platform.roc",
    rescue: "../../packages/id-bastion-turn/package.roc",
}

import rescue.Bastion

Model : { state : Bastion.State, orders : List(Str), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Bastion.Mission.Canal)

start : Bastion.Mission -> Model
start = |mission| {
    state: Bastion.start(mission),
    orders: [],
    reply: "Seal both valves and reach the exit. Type help.",
}

move : Model, Bastion.Order -> Model
move = |model, order| match Bastion.play(model.state, order) {
    Err(Bastion.Failure.Outside) => { ..model, reply: "REFUSED edge of map" }
    Err(Bastion.Failure.Obstructed) => { ..model, reply: "REFUSED wall" }
    Err(Bastion.Failure.Flooded) => { ..model, reply: "REFUSED flooded next turn" }
    Err(Bastion.Failure.NoValve) => { ..model, reply: "REFUSED no open valve here" }
    Err(Bastion.Failure.Finished) => { ..model, reply: "Mission ended. Restart or choose another map." }
    Ok(state) => {
        reply = match Bastion.phase(state) {
            Bastion.Phase.Evacuated => "EVACUATED both valves sealed"
            Bastion.Phase.OutOfTime => "OUT OF TIME"
            Bastion.Phase.Active => match order {
                Bastion.Order.Step(_) => "MOVED"
                Bastion.Order.Wait => "WAITED"
                Bastion.Order.Seal => "SEALED valve"
            }
        }
        { state, orders: List.append(model.orders, order_key(order)), reply }
    }
}

update : Model, Str -> Model
update = |model, input| match Str.trim(input) {
    "n" => move(model, Bastion.Order.Step(Bastion.Direction.North))
    "e" => move(model, Bastion.Order.Step(Bastion.Direction.East))
    "s" => move(model, Bastion.Order.Step(Bastion.Direction.South))
    "w" => move(model, Bastion.Order.Step(Bastion.Direction.West))
    "wait" => move(model, Bastion.Order.Wait)
    "seal" => move(model, Bastion.Order.Seal)
    "canal" => start(Bastion.Mission.Canal)
    "relay" => start(Bastion.Mission.Relay)
    "tidegate" => start(Bastion.Mission.Tidegate)
    "restart" => start(model.state.mission)
    "orders" => { ..model, reply: legal_orders(model.state) }
    "hint" => { ..model, reply: hint(model.state) }
    "undo" => undo(model)
    "checkpoint" => { ..model, reply: checkpoint(model) }
    "help" => { ..model, reply: "n/e/s/w move; wait passes one turn; seal closes a valve under R; reach E after both valves. canal/relay/tidegate selects a map; orders previews safe choices; hint suggests one rescue order; undo reverts the last turn; checkpoint and load resume a run." }
    "quit" => { ..model, reply: "BYE bastion-turn" }
    "look" | "" => model
    command => if command == "load" or Str.starts_with(command, "load|") { restore(model, command) }
        else { { ..model, reply: "Unknown order. Type help." } }
}

mission_name : Bastion.Mission -> Str
mission_name = |mission| match mission {
    Bastion.Mission.Canal => "canal"
    Bastion.Mission.Relay => "relay"
    Bastion.Mission.Tidegate => "tidegate"
}

order_key : Bastion.Order -> Str
order_key = |order| match order {
    Bastion.Order.Wait => "wait"
    Bastion.Order.Seal => "seal"
    Bastion.Order.Step(direction) => match direction {
        Bastion.Direction.North => "n"
        Bastion.Direction.East => "e"
        Bastion.Direction.South => "s"
        Bastion.Direction.West => "w"
    }
}

legal_orders : Bastion.State -> Str
legal_orders = |state| match Bastion.legal(state) {
    [] => "ORDERS none"
    orders => Str.join_with(["ORDERS ", Str.join_with(List.map(orders, order_key), ", ")], "")
}

hint : Bastion.State -> Str
hint = |state| match Bastion.route(state) {
    Ok([]) => "HINT already evacuated"
    Ok(steps) => match List.get(steps, 0) {
        Ok(order) => Str.join_with(["HINT try ", order_key(order)], "")
        Err(_) => "HINT unavailable"
    }
    Err(Bastion.RouteFailure.NoRoute) => "HINT no route within remaining turns"
    Err(Bastion.RouteFailure.InvalidState) => "HINT unavailable"
}

parse_order : Str -> Try(Bastion.Order, Str)
parse_order = |token| match token {
    "wait" => Ok(Bastion.Order.Wait)
    "seal" => Ok(Bastion.Order.Seal)
    "n" => Ok(Bastion.Order.Step(Bastion.Direction.North))
    "e" => Ok(Bastion.Order.Step(Bastion.Direction.East))
    "s" => Ok(Bastion.Order.Step(Bastion.Direction.South))
    "w" => Ok(Bastion.Order.Step(Bastion.Direction.West))
    _ => Err("invalid order")
}

checkpoint : Model -> Str
checkpoint = |model| {
    history = if List.len(model.orders) == 0 { "-" } else { Str.join_with(model.orders, ",") }
    Str.join_with(["BT1", mission_name(model.state.mission), history], "|")
}

undo : Model -> Model
undo = |model| {
    length = List.len(model.orders)
    if length == 0 { { ..model, reply: "Nothing to undo." } }
    else {
        earlier = { ..model, orders: List.take_first(model.orders, length - 1) }
        restored = restore(model, Str.join_with(["load|", checkpoint(earlier)], ""))
        if restored.reply == "CHECKPOINT restored" { { ..restored, reply: "UNDONE" } }
        else { { ..model, reply: "Undo unavailable. Current rescue unchanged." } }
    }
}

restore : Model, Str -> Model
restore = |model, command| {
    invalid = { ..model, reply: "Invalid checkpoint. Current rescue unchanged." }
    if List.len(Str.to_utf8(command)) > 96 { invalid }
    else { match Str.split_on(command, "|") {
        ["load", "BT1", label, encoded] => {
            mission = match label {
                "canal" => Ok(Bastion.Mission.Canal)
                "relay" => Ok(Bastion.Mission.Relay)
                "tidegate" => Ok(Bastion.Mission.Tidegate)
                _ => Err("unknown mission")
            }
            match mission {
                Err(_) => invalid
                Ok(map) => {
                    orders = if encoded == "-" { [] } else { Str.split_on(encoded, ",") }
                    if List.len(orders) > Bastion.layout(map).limit { invalid }
                    else {
                        decoded = List.fold(orders, Ok([]), |prior, token| match prior {
                            Err(reason) => Err(reason)
                            Ok(parsed) => match parse_order(token) {
                                Err(reason) => Err(reason)
                                Ok(order) => Ok(List.append(parsed, order))
                            }
                        })
                        match decoded {
                            Err(_) => invalid
                            Ok(parsed) => match Bastion.replay(map, parsed) {
                                Err(_) => invalid
                                Ok(state) => { state, orders, reply: "CHECKPOINT restored" }
                            }
                        }
                    }
                }
            }
        }
        _ => invalid
    } }
}

cell_symbol : Bastion.State, Bastion.Layout, List(U64), U64 -> Str
cell_symbol = |state, map, flood, cell| {
    if cell == state.cell { "R" }
    else if List.any(map.walls, |wall| wall == cell) { "#" }
    else if List.any(flood, |next| next == cell) { "~" }
    else if cell == map.exit { "E" }
    else if (cell == map.firstValve and !state.first) or (cell == map.secondValve and !state.second) { "V" }
    else { "." }
}

view : Model -> Str
view = |model| {
    state = model.state
    map = Bastion.layout(state.mission)
    flood = Bastion.next_flood(state)
    rows = List.map([0.U64, 1, 2, 3], |y|
        Str.join_with(List.map([0.U64, 1, 2, 3], |x| cell_symbol(state, map, flood, y * 4 + x)), " "))
    closed = (if state.first { 1.U64 } else { 0 }) + (if state.second { 1.U64 } else { 0 })
    header = Str.join_with(["BASTION TURN ", mission_name(state.mission), " turn=", U64.to_str(state.turn),
        "/", U64.to_str(map.limit), " sealed=", U64.to_str(closed), "/2"], "")
    legend = "R rescue rover | E exit | V open valve | ~ next flood | # wall"
    Str.join_with([header, Str.join_with(rows, "\n"), legend, model.reply], "\n")
}
