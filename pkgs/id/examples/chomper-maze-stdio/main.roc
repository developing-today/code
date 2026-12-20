app [program] {
    pf: platform "../roc-stdio/platform.roc",
    maze: "../../packages/id-chomper-maze/package.roc",
}

import maze.Maze

Stage := [Chase, Tutorial, PowerDrill].{}
Model : { state : Try(Maze.State, Maze.Failure), stage : Stage, turns : List(Str), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Stage.Chase)

start : Stage -> Model
start = |stage| {
    rows = match stage {
        Stage.Chase => ["#######", "#P...G#", "#.###.#", "#o....#", "#.###.#", "#.....#", "#######"]
        Stage.Tutorial => ["#######", "#P.  G#", "#######", "#######", "#######", "#######", "#######"]
        Stage.PowerDrill => ["#######", "#PoG..#", "#######", "#######", "#######", "#######", "#######"]
    }
    { state: Maze.from_map(Str.join_with(rows, "")), stage, turns: [], reply: "Eat the pellets; avoid the ghost. Type help." }
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "chase" => start(Stage.Chase)
    "tutorial" => start(Stage.Tutorial)
    "power" => start(Stage.PowerDrill)
    "boards" => { ..model, reply: "BOARDS tutorial: learn movement; power: practice timing a power pellet; chase: play the full maze." }
    "restart" => start(model.stage)
    "help" => { ..model, reply: "Use n/e/s/w or north/east/south/west; wait; moves; boards; tutorial; power; chase; restart; save; load <CM1 token>; undo; look; quit." }
    "look" => model
    "moves" => { ..model, reply: preview_moves(model) }
    "save" => { ..model, reply: checkpoint(model) }
    "undo" => undo(model)
    "" => model
    "quit" => { ..model, reply: "BYE chomper-maze" }
    "n" | "north" => move(model, Maze.Direction.North)
    "e" | "east" => move(model, Maze.Direction.East)
    "s" | "south" => move(model, Maze.Direction.South)
    "w" | "west" => move(model, Maze.Direction.West)
    "wait" => move(model, Maze.Direction.Wait)
    _ => match Str.split_on(Str.trim(raw), " ") {
        ["load", token] => match restore(token) {
            Err(_) => { ..model, reply: "ERROR invalid CM1 checkpoint" }
            Ok(next) => { ..next, reply: "LOADED CM1" }
        }
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

preview_moves : Model -> Str
preview_moves = |model| match model.state {
    Err(_) => "ERROR invalid built-in layout"
    Ok(state) => match state.status {
        Maze.Status.Playing => {
            if List.len(model.turns) >= 512 { "Practice turn limit reached. Undo or restart." }
            else {
                directions = [(Maze.Direction.North, "n"), (Maze.Direction.East, "e"),
                    (Maze.Direction.South, "s"), (Maze.Direction.West, "w"), (Maze.Direction.Wait, "wait")]
                labels = List.map(directions, |(direction, label)| {
                    result = match Maze.play(state, direction) {
                        Err(Maze.Failure.Blocked) => "blocked"
                        Err(_) => "unavailable"
                        Ok(next) => match next.status {
                            Maze.Status.Playing => "safe"
                            Maze.Status.Lost => "caught"
                            Maze.Status.Won => "clears"
                        }
                    }
                    Str.join_with([label, result], "=")
                })
                Str.join_with(List.prepend(labels, "MOVES"), " ")
            }
        }
        _ => "Round finished. Type restart or pick a board."
    }
}

move : Model, Maze.Direction -> Model
move = |model, direction| match model.state {
    Err(_) => { ..model, reply: "ERROR invalid built-in layout" }
    Ok(state) => match Maze.play(state, direction) {
        Err(Maze.Failure.Blocked) => { ..model, reply: "BLOCKED: no turn used" }
        Err(Maze.Failure.Finished) => { ..model, reply: "Round finished. Type restart or pick a board." }
        Err(_) => { ..model, reply: "ERROR invalid maze state" }
        Ok(next) => if List.len(model.turns) >= 512 {
            { ..model, reply: "Practice turn limit reached. Undo or restart." }
        } else {
            reply = match next.status {
                Maze.Status.Playing => "TURN"
                Maze.Status.Won => "CLEARED"
                Maze.Status.Lost => "CAUGHT"
            }
            { ..model, state: Ok(next), turns: List.append(model.turns, encode(direction)), reply }
        }
    }
}

encode : Maze.Direction -> Str
encode = |direction| match direction {
    Maze.Direction.North => "n"
    Maze.Direction.East => "e"
    Maze.Direction.South => "s"
    Maze.Direction.West => "w"
    Maze.Direction.Wait => "."
}

decode : Str -> Try(Maze.Direction, [Invalid])
decode = |token| match token {
    "n" => Ok(Maze.Direction.North)
    "e" => Ok(Maze.Direction.East)
    "s" => Ok(Maze.Direction.South)
    "w" => Ok(Maze.Direction.West)
    "." => Ok(Maze.Direction.Wait)
    _ => Err(Invalid)
}

stage_name : Stage -> Str
stage_name = |stage| match stage {
    Stage.Chase => "chase"
    Stage.Tutorial => "tutorial"
    Stage.PowerDrill => "power"
}

checkpoint : Model -> Str
checkpoint = |model| {
    history = if List.len(model.turns) == 0 { "-" } else { Str.join_with(model.turns, ",") }
    Str.join_with(["CM1", stage_name(model.stage), history], ":")
}

restore : Str -> Try(Model, [Invalid])
restore = |token| {
    if List.len(Str.to_utf8(token)) > 1036 { Err(Invalid) }
    else { match Str.split_on(token, ":") {
        ["CM1", stage, raw] => {
            turns = if raw == "-" { [] } else { Str.split_on(raw, ",") }
            match stage {
                "chase" => replay(Stage.Chase, turns)
                "tutorial" => replay(Stage.Tutorial, turns)
                "power" => replay(Stage.PowerDrill, turns)
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    } }
}

replay : Stage, List(Str) -> Try(Model, [Invalid])
replay = |stage, turns| {
    if List.len(turns) > 512 { Err(Invalid) }
    else { List.fold(turns, Ok(start(stage)), |acc, word| match (acc, decode(word)) {
        (Ok(model), Ok(direction)) => match model.state {
            Err(_) => Err(Invalid)
            Ok(state) => match Maze.play(state, direction) {
                Err(_) => Err(Invalid)
                Ok(next) => Ok({ ..model, state: Ok(next), turns: List.append(model.turns, word) })
            }
        }
        _ => Err(Invalid)
    }) }
}

undo : Model -> Model
undo = |model| {
    n = List.len(model.turns)
    if n == 0 { { ..model, reply: "No turn to undo." } }
    else { match replay(model.stage, List.take_first(model.turns, n - 1)) {
        Err(_) => { ..model, reply: "ERROR unable to replay the prior board" }
        Ok(next) => { ..next, reply: "UNDONE" }
    } }
}

view : Model -> Str
view = |model| match model.state {
    Err(_) => "ERROR invalid built-in layout"
    Ok(state) => {
        status = match state.status {
            Maze.Status.Playing => "playing"
            Maze.Status.Won => "won"
            Maze.Status.Lost => "lost"
        }
        header = Str.join_with(["CHOMPER MAZE ", stage_name(model.stage), " ", status, " score=", U64.to_str(state.points),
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
