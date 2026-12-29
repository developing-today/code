app [program] {
    pf: platform "../roc-stdio/platform.roc",
    game: "../../packages/id-tower-shift/package.roc",
}

import game.Tower

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Starts with 3 disks (ignoring the host `U64` seed/mode code), bounds `TS1`
## checkpoints to 778 UTF-8 bytes / 256 moves, and emits plain text from `view`.

Model : { state : Tower.State, history : List(Str), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Tower.Size.Three)

start : Tower.Size -> Model
start = |size| { state: Tower.start(size), history: [], reply: "Move the stack from A to C. Type help." }

move : Model, Tower.Peg, Tower.Peg -> Model
move = |model, from, to| match Tower.play(model.state, from, to) {
    Err(Tower.Failure.EmptySource) => { ..model, reply: "Source peg is empty." }
    Err(Tower.Failure.Blocked) => { ..model, reply: "A larger disk cannot sit on a smaller disk." }
    Err(Tower.Failure.Finished) => { ..model, reply: "Solved. Restart or choose 3, 4, or 5." }
    Err(Tower.Failure.TurnLimit) => { ..model, reply: "Turn limit reached. Restart to try again." }
    Err(Tower.Failure.SamePeg) => { ..model, reply: "Choose two different pegs." }
    Ok(state) => { state, history: List.append(model.history, move_key(from, to)), reply: if Tower.solved(state) { solved_reply(state) } else { "MOVED" } }
}

## Quarter-test feedback: stars and score against the optimal target.
solved_reply : Tower.State -> Str
solved_reply = |state| {
    target = Tower.target(state.size)
    over = if state.turns > target { state.turns - target } else { 0 }
    stars = if over == 0 { "***" } else if state.turns <= target + target / 2 { "**" } else { "*" }
    base = Tower.disks(state.size) * 300
    score = if base > over * 10 + 100 { base - over * 10 } else { 100 }
    next = if Tower.disks(state.size) < 5 { " Type ${(Tower.disks(state.size) + 1).to_str()} for the next tower, or restart to chase ***." } else { " Restart to chase ***." }
    "SOLVED ${stars} score=${score.to_str()} turns=${state.turns.to_str()}/${target.to_str()}.${next}"
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "ab" => move(model, Tower.Peg.A, Tower.Peg.B)
    "ac" => move(model, Tower.Peg.A, Tower.Peg.C)
    "ba" => move(model, Tower.Peg.B, Tower.Peg.A)
    "bc" => move(model, Tower.Peg.B, Tower.Peg.C)
    "ca" => move(model, Tower.Peg.C, Tower.Peg.A)
    "cb" => move(model, Tower.Peg.C, Tower.Peg.B)
    "3" => start(Tower.Size.Three)
    "4" => start(Tower.Size.Four)
    "5" => start(Tower.Size.Five)
    "restart" => start(model.state.size)
    "hint" => { ..model, reply: match Tower.hint(model.state) {
        Ok(action) => Str.join_with(["HINT ", move_key(action.from, action.to)], "")
        Err(Tower.Failure.TurnLimit) => "HINT none: turn limit reached"
        Err(_) => "HINT none: stack is already on C"
    } }
    "moves" => { ..model, reply: choices(model.state) }
    "undo" => undo(model)
    "checkpoint" => { ..model, reply: checkpoint(model) }
    "help" => { ..model, reply: "AB means A to B: type ab/ac/ba/bc/ca/cb. Type moves for legal moves, hint for a suggestion, or undo to go back one accepted turn. The first number on each peg is its top. Choose 3, 4, or 5 disks. Type checkpoint, then paste load|TS1|size|moves to restore." }
    "quit" => { ..model, reply: "BYE tower-shift" }
    "" | "look" => model
    command => if command == "load" or Str.starts_with(command, "load|") { restore(model, command) }
        else { { ..model, reply: "Unknown move. Type help." } }
}

peg_key : Tower.Peg -> Str
peg_key = |peg| match peg {
    Tower.Peg.A => "a"
    Tower.Peg.B => "b"
    Tower.Peg.C => "c"
}

move_key : Tower.Peg, Tower.Peg -> Str
move_key = |from, to| Str.join_with([peg_key(from), peg_key(to)], "")

decode_move : Str -> Try(Tower.Move, Str)
decode_move = |token| match token {
    "ab" => Ok({ from: Tower.Peg.A, to: Tower.Peg.B })
    "ac" => Ok({ from: Tower.Peg.A, to: Tower.Peg.C })
    "ba" => Ok({ from: Tower.Peg.B, to: Tower.Peg.A })
    "bc" => Ok({ from: Tower.Peg.B, to: Tower.Peg.C })
    "ca" => Ok({ from: Tower.Peg.C, to: Tower.Peg.A })
    "cb" => Ok({ from: Tower.Peg.C, to: Tower.Peg.B })
    _ => Err("unknown move")
}

checkpoint : Model -> Str
checkpoint = |model| {
    history = if List.len(model.history) == 0 { "-" } else { Str.join_with(model.history, ",") }
    Str.join_with(["TS1", U64.to_str(Tower.disks(model.state.size)), history], "|")
}

replay_history : Tower.Size, List(Str) -> Try(Tower.State, Str)
replay_history = |size, history| {
    if List.len(history) > 256 { Err("too many moves") }
    else {
        decoded = List.fold(history, Ok([]), |acc, token| match acc {
            Err(reason) => Err(reason)
            Ok(moves) => match decode_move(token) {
                Err(reason) => Err(reason)
                Ok(action) => Ok(List.append(moves, action))
            }
        })
        match decoded {
            Err(reason) => Err(reason)
            Ok(moves) => match Tower.replay(size, moves) {
                Err(_) => Err("illegal move transcript")
                Ok(state) => Ok(state)
            }
        }
    }
}

undo : Model -> Model
undo = |model| {
    count = List.len(model.history)
    if count == 0 { { ..model, reply: "Nothing to undo." } }
    else {
        history = List.take_first(model.history, count - 1)
        match replay_history(model.state.size, history) {
            Err(_) => { ..model, reply: "Cannot undo. Current run unchanged." }
            Ok(state) => { state, history, reply: "UNDONE" }
        }
    }
}

restore : Model, Str -> Model
restore = |model, command| {
    rejected = { ..model, reply: "Invalid checkpoint. Current run unchanged." }
    if List.len(Str.to_utf8(command)) > 778 { rejected }
    else { match Str.split_on(command, "|") {
        ["load", "TS1", size_key, payload] => {
            size = match size_key {
                "3" => Ok(Tower.Size.Three)
                "4" => Ok(Tower.Size.Four)
                "5" => Ok(Tower.Size.Five)
                _ => Err("unknown size")
            }
            match size {
                Err(_) => rejected
                Ok(disks) => {
                    history = if payload == "-" { [] } else { Str.split_on(payload, ",") }
                    match replay_history(disks, history) {
                        Err(_) => rejected
                        Ok(state) => { state, history, reply: "CHECKPOINT restored" }
                    }
                }
            }
        }
        _ => rejected
    } }
}

choices : Tower.State -> Str
choices = |state| {
    legal = Tower.legal(state)
    if List.len(legal) == 0 { "MOVES none" }
    else {
        tokens = List.map(legal, |action| Str.join_with([peg_key(action.from), peg_key(action.to)], ""))
        Str.join_with(["MOVES ", Str.join_with(tokens, ", ")], "")
    }
}

peg_line : Str, List(U64) -> Str
peg_line = |name, disks| {
    values = if List.len(disks) == 0 { "-" } else { Str.join_with(List.map(disks, |disk| U64.to_str(disk)), " ") }
    Str.join_with([name, ": ", values], "")
}

view : Model -> Str
view = |model| {
    s = model.state
    title = Str.join_with(["TOWER SHIFT disks=", U64.to_str(Tower.disks(s.size)),
        " turns=", U64.to_str(s.turns), " target=", U64.to_str(Tower.target(s.size))], "")
    Str.join_with([title, peg_line("A", s.a), peg_line("B", s.b), peg_line("C", s.c), model.reply], "\n")
}
