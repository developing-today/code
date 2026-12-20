app [program] {
    pf: platform "../roc-stdio/platform.roc",
    rescue: "../../packages/id-bastion-turn/package.roc",
}

import rescue.Bastion

Model : { state : Bastion.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Bastion.Mission.Canal)

start : Bastion.Mission -> Model
start = |mission| {
    state: Bastion.start(mission),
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
        { state, reply }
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
    "restart" => start(model.state.mission)
    "help" => { ..model, reply: "n/e/s/w move; wait passes one turn; seal closes a valve under R; reach E after both valves. canal/relay selects a map." }
    "quit" => { ..model, reply: "BYE bastion-turn" }
    "look" | "" => model
    _ => { ..model, reply: "Unknown order. Type help." }
}

mission_name : Bastion.Mission -> Str
mission_name = |mission| match mission {
    Bastion.Mission.Canal => "canal"
    Bastion.Mission.Relay => "relay"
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
