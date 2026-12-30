app [program] {
    pf: platform "../roc-stdio/platform.roc",
    maze: "../../packages/id-chomper-maze/package.roc",
    input: "../../packages/id-directional-input/package.roc",
}

import maze.Maze
import input.DirectionInput
import input.Contacts

# Host ABI contract: targets `../roc-stdio/platform.roc` (native `x64musl`
# 3-callback stdio ABI: `roc_init`, `roc_update`, `roc_view`), driven by
# `../roc-stdio/host/src/stdio_host.zig` with escape-free stdout framing.
# Distinct from the 8-callback Wasm32 Plaza ABI v1 in `../roc-world/ABI.md`.

Stage := [Chase, Tutorial, PowerDrill].{}
Best : { points : U64, turns : U64 }
Record : Try(Best, [Unset])
Records : { chase : Record, tutorial : Record, power : Record }
Model : { state : Try(Maze.State, Maze.Failure), stage : Stage, turns : List(Str), records : Records, held : DirectionInput.State, fingers : Contacts.State, tracked : Bool, reply : Str }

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
    { state: Maze.from_map(Str.join_with(rows, "")), stage, turns: [], records: { chase: Err(Unset), tutorial: Err(Unset), power: Err(Unset) }, held: DirectionInput.start({}), fingers: Contacts.start({}), tracked: Bool.False, reply: "Eat the pellets; avoid the ghost. Type help." }
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "chase" => open_board(model, Stage.Chase)
    "tutorial" => open_board(model, Stage.Tutorial)
    "power" => open_board(model, Stage.PowerDrill)
    "boards" => { ..model, reply: "BOARDS tutorial: learn movement; power: practice timing a power pellet; chase: play the full maze." }
    "restart" => open_board(model, model.stage)
    "help" => { ..model, reply: "Use n/e/s/w or north/east/south/west; wait; press/release <key|pad|touch> <n|e|s|w>; contact <id> <n|e|s|w>; lift <id>; step; blur; moves; boards; tutorial; power; chase; restart; save; load <CM1 token>; records; record <CM1 token>; audit <CM1 token> [turn]; undo; look; quit." }
    "look" => model
    "step" => held_step(model)
    "blur" => { ..model, held: DirectionInput.start({}), fingers: Contacts.start({}), tracked: Bool.False, reply: "CLEARED held input" }
    "moves" => { ..model, reply: preview_moves(model) }
    "records" => { ..model, reply: show_records(model.records) }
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
            Ok(next) => { ..next, records: model.records, reply: "LOADED CM1" }
        }
        ["contact", id, direction] => match (read_id(id), read_direction(direction)) {
            (Ok(pointer), Ok(axis)) => match Contacts.hold(model.fingers, pointer, axis) {
                Err(_) => { ..model, reply: "ERROR too many contacts" }
                Ok(fingers) => { ..model, fingers, tracked: Bool.True,
                    held: Contacts.project(fingers, model.held), reply: "CONTACT HELD" }
            }
            _ => { ..model, reply: "ERROR invalid contact ID or direction" }
        }
        ["lift", id] => match read_id(id) {
            Err(_) => { ..model, reply: "ERROR invalid contact ID" }
            Ok(pointer) => if !model.tracked { { ..model, reply: "No tracked contacts." } }
                else {
                    fingers = Contacts.release(model.fingers, pointer)
                    { ..model, fingers, held: Contacts.project(fingers, model.held), reply: "CONTACT RELEASED" }
                }
        }
        ["audit", token, turn] => { ..model, reply: audit(token, turn) }
        [verb, source, direction] => if verb == "press" or verb == "release" {
            match (read_source(source), read_direction(direction)) {
                (Ok(device), Ok(axis)) => {
                    down = verb == "press"
                    reply = if down { "PRESSED" } else { "RELEASED" }
                    match device {
                        DirectionInput.Source.Touch => {
                            clean = if model.tracked { DirectionInput.cancel(model.held, device) } else { model.held }
                            { ..model, held: DirectionInput.set(clean, device, axis, down), fingers: Contacts.start({}),
                                tracked: Bool.False, reply }
                        }
                        _ => { ..model, held: DirectionInput.set(model.held, device, axis, down), reply }
                    }
                }
                _ => { ..model, reply: "ERROR unknown input source or direction" }
            }
        } else { { ..model, reply: "Unknown command. Type help." } }
        ["cancel", source] => match read_source(source) {
            Ok(DirectionInput.Source.Touch) => { ..model, fingers: Contacts.start({}), tracked: Bool.False,
                held: DirectionInput.cancel(model.held, DirectionInput.Source.Touch), reply: "CLEARED source" }
            Ok(device) => { ..model, held: DirectionInput.cancel(model.held, device), reply: "CLEARED source" }
            Err(_) => { ..model, reply: "ERROR unknown input source" }
        }
        ["record", token] => import_record(model, token)
        ["audit", token] => { ..model, reply: audit(token, "") }
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

read_id : Str -> Try(U64, [Invalid])
read_id = |value| {
    bytes = Str.to_utf8(value)
    if List.len(bytes) == 0 or List.len(bytes) > 10 { Err(Invalid) }
    else {
        parsed = List.fold(bytes, Ok(0.U64), |prior, byte| match prior {
            Err(_) => Err(Invalid)
            Ok(n) => if byte >= 48 and byte <= 57 { Ok(n * 10 + U8.to_u64(byte - 48)) } else { Err(Invalid) }
        })
        match parsed {
            Ok(n) => if n <= 4294967295 and U64.to_str(n) == value { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

read_source : Str -> Try(DirectionInput.Source, [Invalid])
read_source = |source| match source {
    "key" => Ok(DirectionInput.Source.Keyboard)
    "pad" => Ok(DirectionInput.Source.Pad)
    "touch" => Ok(DirectionInput.Source.Touch)
    _ => Err(Invalid)
}

read_direction : Str -> Try(DirectionInput.Direction, [Invalid])
read_direction = |direction| match direction {
    "n" => Ok(DirectionInput.Direction.North)
    "e" => Ok(DirectionInput.Direction.East)
    "s" => Ok(DirectionInput.Direction.South)
    "w" => Ok(DirectionInput.Direction.West)
    _ => Err(Invalid)
}

held_step : Model -> Model
held_step = |model| {
    axes = DirectionInput.axes(model.held)
    if axes.x != 0 and axes.y != 0 { { ..model, reply: "Diagonal held: choose one direction." } }
    else if axes.x > 0 { move(model, Maze.Direction.East) }
    else if axes.x < 0 { move(model, Maze.Direction.West) }
    else if axes.y > 0 { move(model, Maze.Direction.South) }
    else if axes.y < 0 { move(model, Maze.Direction.North) }
    else { { ..model, reply: "No direction held." } }
}

open_board : Model, Stage -> Model
open_board = |model, stage| {
    next = start(stage)
    { ..next, records: model.records }
}

better_record : Record, Best -> Record
better_record = |previous, next| match previous {
    Err(_) => Ok(next)
    Ok(old) => {
        if next.points > old.points or (next.points == old.points and next.turns < old.turns) { Ok(next) }
        else { previous }
    }
}

add_record : Records, Stage, Best -> Records
add_record = |records, stage, achieved| match stage {
    Stage.Chase => { ..records, chase: better_record(records.chase, achieved) }
    Stage.Tutorial => { ..records, tutorial: better_record(records.tutorial, achieved) }
    Stage.PowerDrill => { ..records, power: better_record(records.power, achieved) }
}

import_record : Model, Str -> Model
import_record = |model, token| match restore(token) {
    Err(_) => { ..model, reply: "ERROR invalid CM1 checkpoint" }
    Ok(replayed) => match replayed.state {
        Ok(state) => match state.status {
            Maze.Status.Won => {
                records = add_record(model.records, replayed.stage,
                    { points: state.points, turns: List.len(replayed.turns) })
                { ..model, records, reply: "RECORDED CM1 CLEAR" }
            }
            _ => { ..model, reply: "Not a cleared round." }
        }
        Err(_) => { ..model, reply: "ERROR invalid CM1 checkpoint" }
    }
}

record_text : Record -> Str
record_text = |entry| match entry {
    Err(_) => "-"
    Ok(best) => Str.join_with([U64.to_str(best.points), "/", U64.to_str(best.turns)], "")
}

show_records : Records -> Str
show_records = |entries| Str.join_with(["BEST points/turns tutorial=", record_text(entries.tutorial),
    " power=", record_text(entries.power), " chase=", record_text(entries.chase)], "")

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
            turns = List.append(model.turns, encode(direction))
            records = match next.status {
                Maze.Status.Won => add_record(model.records, model.stage, { points: next.points, turns: List.len(turns) })
                _ => model.records
            }
            { ..model, state: Ok(next), turns, records, reply }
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

audit : Str, Str -> Str
audit = |token, raw_turn| match restore(token) {
    Err(_) => "ERROR invalid CM1 checkpoint"
    Ok(full) => {
        total = List.len(full.turns)
        if raw_turn == "" { audit_text(full, total) }
        else { match audit_turn(raw_turn) {
            Err(_) => "ERROR expected a replay turn from 0 to 512"
            Ok(turn) => if turn > total { "ERROR turn exceeds checkpoint length" }
                else { match replay(full.stage, List.take_first(full.turns, turn)) {
                    Err(_) => "ERROR invalid CM1 checkpoint"
                    Ok(part) => audit_text(part, total)
                } }
        } }
    }
}

audit_turn : Str -> Try(U64, [Invalid])
audit_turn = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 3 { Err(Invalid) }
    else {
        parsed = List.fold(bytes, Ok(0.U64), |acc, byte| match acc {
            Err(_) => Err(Invalid)
            Ok(n) => if byte >= 48 and byte <= 57 { Ok(n * 10 + U8.to_u64(byte - 48)) } else { Err(Invalid) }
        })
        match parsed {
            Err(_) => Err(Invalid)
            Ok(n) => if n <= 512 and U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
        }
    }
}

audit_text : Model, U64 -> Str
audit_text = |model, total| match model.state {
    Err(_) => "ERROR invalid CM1 checkpoint"
    Ok(state) => {
        status = match state.status {
            Maze.Status.Playing => "playing"
            Maze.Status.Won => "won"
            Maze.Status.Lost => "lost"
        }
        Str.join_with(["AUDIT ", stage_name(model.stage), " turn=", U64.to_str(List.len(model.turns)),
            "/", U64.to_str(total), " ", status, " score=", U64.to_str(state.points),
            " power=", U64.to_str(state.power), " pellets=", U64.to_str(Maze.remaining(state)),
            " player=", U64.to_str(state.player), " ghost=", U64.to_str(state.ghost)], "")
    }
}

undo : Model -> Model
undo = |model| {
    n = List.len(model.turns)
    if n == 0 { { ..model, reply: "No turn to undo." } }
    else { match replay(model.stage, List.take_first(model.turns, n - 1)) {
        Err(_) => { ..model, reply: "ERROR unable to replay the prior board" }
        Ok(next) => { ..next, records: model.records, reply: "UNDONE" }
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
