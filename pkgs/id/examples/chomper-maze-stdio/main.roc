app [program] {
    pf: platform "../roc-stdio/platform.roc",
    maze: "../../packages/id-chomper-maze/package.roc",
}

import maze.Maze

Stage := [Chase, Tutorial].{}
Model : { state : Try(Maze.State, Maze.Failure), stage : Stage, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Stage.Chase)

start : Stage -> Model
start = |stage| {
    rows = match stage {
        Stage.Chase => ["#######", "#P...G#", "#.###.#", "#o....#", "#.###.#", "#.....#", "#######"]
        Stage.Tutorial => ["#######", "#P.  G#", "#######", "#######", "#######", "#######", "#######"]
    }
    { state: Maze.from_map(Str.join_with(rows, "")), stage, reply: "Eat the pellets; avoid the ghost. Type help." }
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "chase" => start(Stage.Chase)
    "tutorial" => start(Stage.Tutorial)
    "restart" => start(model.stage)
    "help" => { ..model, reply: "Use n/e/s/w or north/east/south/west; wait; tutorial; chase; restart; look; quit." }
    "look" => model
    "" => model
    "quit" => { ..model, reply: "BYE chomper-maze" }
    "n" | "north" => move(model, Maze.Direction.North)
    "e" | "east" => move(model, Maze.Direction.East)
    "s" | "south" => move(model, Maze.Direction.South)
    "w" | "west" => move(model, Maze.Direction.West)
    "wait" => move(model, Maze.Direction.Wait)
    _ => { ..model, reply: "Unknown command. Type help." }
}

move : Model, Maze.Direction -> Model
move = |model, direction| match model.state {
    Err(_) => { ..model, reply: "ERROR invalid built-in layout" }
    Ok(state) => match Maze.play(state, direction) {
        Err(Maze.Failure.Blocked) => { ..model, reply: "BLOCKED: no turn used" }
        Err(Maze.Failure.Finished) => { ..model, reply: "Round finished. Type restart or pick a board." }
        Err(_) => { ..model, reply: "ERROR invalid maze state" }
        Ok(next) => {
            reply = match next.status {
                Maze.Status.Playing => "TURN"
                Maze.Status.Won => "CLEARED"
                Maze.Status.Lost => "CAUGHT"
            }
            { ..model, state: Ok(next), reply }
        }
    }
}

view : Model -> Str
view = |model| match model.state {
    Err(_) => "ERROR invalid built-in layout"
    Ok(state) => {
        name = match model.stage {
            Stage.Chase => "chase"
            Stage.Tutorial => "tutorial"
        }
        status = match state.status {
            Maze.Status.Playing => "playing"
            Maze.Status.Won => "won"
            Maze.Status.Lost => "lost"
        }
        header = Str.join_with(["CHOMPER MAZE ", name, " ", status, " score=", U64.to_str(state.points),
            " power=", U64.to_str(state.power), " pellets=", U64.to_str(Maze.remaining(state))], "")
        rows = List.map([0.U64, 7, 14, 21, 28, 35, 42], |base| {
            cells = List.map([0.U64, 1, 2, 3, 4, 5, 6], |col| cell(state, base + col))
            Str.join_with(cells, "")
        })
        Str.join_with(List.append(List.prepend(rows, header), model.reply), "\n")
    }
}

cell : Maze.State, U64 -> Str
cell = |state, i| {
    if i == state.player and i == state.ghost { "X" }
    else if i == state.player { "P" }
    else if i == state.ghost { "G" }
    else {
        match List.get(state.tiles, i) ?? 35 {
            35 => "#"
            46 => "."
            111 => "o"
            _ => " "
        }
    }
}
