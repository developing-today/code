app [program] {
    pf: platform "../roc-stdio/platform.roc",
    skill: "../../packages/id-skill-cooldown/package.roc",
}

import skill.Roster

# Host ABI contract: targets `../roc-stdio/platform.roc` (native `x64musl`
# 3-callback stdio ABI: `roc_init`, `roc_update`, `roc_view`), driven by
# `../roc-stdio/host/src/stdio_host.zig` with escape-free stdout framing.
# Distinct from the 8-callback Wasm32 Plaza ABI v1 in `../roc-world/ABI.md`.

Board : [Causeway, Sluice, Viaduct]
Scores : { causeway : U64, sluice : U64, viaduct : U64 }
Model : { board : Board, cell : I64, ticks : U64, window : U64, parcel : Bool, won : Bool,
    skills : Try(Roster.State, Roster.Failure), history : List(Str), best : Scores, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Causeway)

start : Board -> Model
start = |board| {
    dash : Roster.Spec
    dash = { id: "dash", capacity: 1, delay: 3 }
    pulse : Roster.Spec
    pulse = { id: "pulse", capacity: 1, delay: 4 }
    { board, cell: 0, ticks: 0, window: 0, parcel: Bool.False, won: Bool.False,
        skills: Roster.start([dash, pulse]), history: [], best: { causeway: 0, sluice: 0, viaduct: 0 }, reply: "Collect K and deliver it to G. Type help." }
}

route : Board -> List(Str)
route = |board| match board {
    Causeway => ["S", ".", "~", ".", "~", "K", ".", "G"]
    Sluice => ["S", ".", "=", "~", "K", ".", "G"]
    Viaduct => ["S", "~", ".", "=", "=", "K", ".", "G"]
}

label : Board -> Str
label = |board| match board {
    Causeway => "causeway"
    Sluice => "sluice"
    Viaduct => "viaduct"
}

tile : Board, I64 -> Str
tile = |board, index| {
    if index < 0 { "#" }
    else { List.get(route(board), I64.to_u64_wrap(index)) ?? "#" }
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "causeway" => reset(model, Causeway)
    "sluice" => reset(model, Sluice)
    "viaduct" => reset(model, Viaduct)
    "restart" => reset(model, model.board)
    "help" => { ..model, reply: "e/w; dash e/w leaps one gap; pulse opens = briefly; wait restores charges; undo; moves; scores; checkpoint; load|CC1|route|moves; restart; causeway/sluice/viaduct; quit." }
    "quit" => { ..model, reply: "BYE clockwork-courier" }
    "" | "look" => model
    "undo" => undo(model)
    "moves" => { ..model, reply: move_options(model) }
    "scores" => { ..model, reply: score_line(model.best) }
    "checkpoint" => { ..model, reply: checkpoint(model) }
    command => if command == "load" or Str.starts_with(command, "load|") {
        restore(model, command)
    } else { record(model, command) }
}

## Same transition as an actual command; the tentative next state is discarded.
move_options : Model -> Str
move_options = |model| {
    legal = List.keep_if(["e", "w", "dash e", "dash w", "pulse", "wait"], |command|
        turn(model, command).ticks > model.ticks)
    if List.len(legal) == 0 { "MOVES none" }
    else { Str.join_with(["MOVES ", Str.join_with(legal, ", ")], "") }
}

reset : Model, Board -> Model
reset = |model, board| {
    fresh = start(board)
    { ..fresh, best: model.best }
}

register : Scores, Board, U64 -> Scores
register = |best, board, turns| match board {
    Causeway => { ..best, causeway: lower(best.causeway, turns) }
    Sluice => { ..best, sluice: lower(best.sluice, turns) }
    Viaduct => { ..best, viaduct: lower(best.viaduct, turns) }
}

lower : U64, U64 -> U64
lower = |old, turns| if old == 0 or turns < old { turns } else { old }

score_text : U64 -> Str
score_text = |turns| if turns == 0 { "-" } else { U64.to_str(turns) }

score_line : Scores -> Str
score_line = |best| Str.join_with(["SCORES causeway=", score_text(best.causeway),
    " sluice=", score_text(best.sluice), " viaduct=", score_text(best.viaduct)], "")

checkpoint : Model -> Str
checkpoint = |model| {
    moves = if List.len(model.history) == 0 { "-" } else { Str.join_with(model.history, ",") }
    Str.join_with(["CC1", label(model.board), moves], "|")
}

restore : Model, Str -> Model
restore = |model, command| {
    rejected = { ..model, reply: "Invalid checkpoint. Current run unchanged." }
    if List.len(Str.to_utf8(command)) > 1500 { rejected }
    else { match Str.split_on(command, "|") {
        ["load", "CC1", name, moves] => {
            board = match name {
                "causeway" => Ok(Causeway)
                "sluice" => Ok(Sluice)
                "viaduct" => Ok(Viaduct)
                _ => Err("unknown route")
            }
            match board {
                Err(_) => rejected
                Ok(route_id) => {
                    commands = if moves == "-" { [] } else { Str.split_on(moves, ",") }
                    if List.len(commands) > 200 { rejected }
                    else { match replay(route_id, commands) {
                        Ok(restored) => { ..restored, best: model.best, reply: "CHECKPOINT restored" }
                        Err(_) => rejected
                    } }
                }
            }
        }
        _ => rejected
    } }
}

replay : Board, List(Str) -> Try(Model, Str)
replay = |board, commands| List.fold(commands, Ok(start(board)), |prior, command| match prior {
    Err(reason) => Err(reason)
    Ok(model) => {
        next = record(model, command)
        if next.ticks == model.ticks + 1 { Ok(next) } else { Err("rejected turn") }
    }
})

record : Model, Str -> Model
record = |model, command| {
    next = turn(model, command)
    if next.ticks > model.ticks {
        best = if next.won { register(next.best, next.board, next.ticks) } else { next.best }
        { ..next, history: List.append(model.history, command), best }
    } else { next }
}

undo : Model -> Model
undo = |model| {
    if model.ticks == 0 { { ..model, reply: "Nothing to undo." } }
    else {
        target = model.ticks - 1
        restored = List.fold(model.history, start(model.board), |acc, command|
            if acc.ticks < target { record(acc, command) } else { acc })
        { ..restored, best: model.best, reply: "UNDONE" }
    }
}

turn : Model, Str -> Model
turn = |model, command| {
    if model.won { { ..model, reply: "Delivery complete. Choose a board or restart." } }
        else if model.ticks >= 200 { { ..model, reply: "Turn budget reached. Restart the board." } }
        else { match command {
            "e" => move(model, 1, Bool.False)
            "w" => move(model, -1, Bool.False)
            "dash e" => move(model, 1, Bool.True)
            "dash w" => move(model, -1, Bool.True)
            "pulse" => match spend(model, "pulse") {
                Ok(armed) => step({ ..armed, window: 3, reply: "PULSE opened the gates briefly." })
                Err(_) => { ..model, reply: "Pulse is recharging." }
            }
            "wait" => step({ ..model, reply: "WAIT" })
            _ => { ..model, reply: "Unknown command. Type help." }
        } }
}

spend : Model, Str -> Try(Model, Roster.Failure)
spend = |model, ability| match model.skills {
    Err(reason) => Err(reason)
    Ok(skills) => match Roster.spend(skills, ability) {
        Err(reason) => Err(reason)
        Ok(next) => Ok({ ..model, skills: Ok(next) })
    }
}

move : Model, I64, Bool -> Model
move = |model, direction, dash| {
    middle = tile(model.board, model.cell + direction)
    distance : I64
    distance = if dash { 2 } else { 1 }
    destination = model.cell + direction * distance
    finish = tile(model.board, destination)
    if finish == "#" or finish == "~" or ((finish == "=" or (dash and middle == "=")) and model.window == 0) {
        { ..model, reply: "BLOCKED: no turn used." }
    } else if dash { match spend(model, "dash") {
        Ok(armed) => arrive(armed, destination, finish)
        Err(_) => { ..model, reply: "Dash is recharging." }
    } } else { arrive(model, destination, finish) }
}

arrive : Model, I64, Str -> Model
arrive = |model, cell, finish| {
    parcel = model.parcel or finish == "K"
    won = parcel and finish == "G"
    reply = if won { "DELIVERED" } else if parcel and !model.parcel { "PARCEL collected" } else { "MOVED" }
    step({ ..model, cell, parcel, won, reply })
}

step : Model -> Model
step = |model| {
    if model.ticks >= 200 { { ..model, reply: "Turn budget reached. Restart the board." } }
    else { match model.skills {
        Err(_) => { ..model, reply: "ERROR invalid skill state." }
        Ok(skills) => match Roster.advance(skills, 1) {
            Err(_) => { ..model, reply: "ERROR invalid skill state." }
            Ok(next) => { ..model, ticks: model.ticks + 1, skills: Ok(next),
                window: if model.window > 0 { model.window - 1 } else { 0 } }
        }
    } }
}

timer : Model, Str -> Str
timer = |model, id| match model.skills {
    Err(_) => "?"
    Ok(skills) => match Roster.status(skills, id) {
        Ok(charge) => if charge.ready > 0 { "ready" } else { U64.to_str(charge.remaining) }
        Err(_) => "?"
    }
}

view : Model -> Str
view = |model| {
    title = Str.join_with(["COURIER ", label(model.board), " turns=", U64.to_str(model.ticks)], "")
    line = List.map_with_index(route(model.board), |symbol, index|
        if I64.to_u64_wrap(model.cell) == index { "@" }
        else if symbol == "K" and model.parcel { "." } else { symbol })
    info = Str.join_with(["dash=", timer(model, "dash"), " pulse=", timer(model, "pulse"), " gate=",
        U64.to_str(model.window), " parcel=", if model.parcel { "yes" } else { "no" }], "")
    Str.join_with([title, Str.join_with(line, ""), info, model.reply], "\n")
}
