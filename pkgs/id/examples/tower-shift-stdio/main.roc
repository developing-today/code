app [program] {
    pf: platform "../roc-stdio/platform.roc",
    game: "../../packages/id-tower-shift/package.roc",
}

import game.Tower

Model : { state : Tower.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(Tower.Size.Three)

start : Tower.Size -> Model
start = |size| { state: Tower.start(size), reply: "Move the stack from A to C. Type help." }

move : Model, Tower.Peg, Tower.Peg -> Model
move = |model, from, to| match Tower.play(model.state, from, to) {
    Err(Tower.Failure.EmptySource) => { ..model, reply: "Source peg is empty." }
    Err(Tower.Failure.Blocked) => { ..model, reply: "A larger disk cannot sit on a smaller disk." }
    Err(Tower.Failure.Finished) => { ..model, reply: "Solved. Restart or choose 3, 4, or 5." }
    Err(Tower.Failure.TurnLimit) => { ..model, reply: "Turn limit reached. Restart to try again." }
    Err(Tower.Failure.SamePeg) => { ..model, reply: "Choose two different pegs." }
    Ok(state) => { state, reply: if Tower.solved(state) { "SOLVED" } else { "MOVED" } }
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
    "moves" => { ..model, reply: choices(model.state) }
    "help" => { ..model, reply: "AB means A to B: type ab/ac/ba/bc/ca/cb. Type moves for legal moves. The first number on each peg is its top. Choose 3, 4, or 5 disks." }
    "quit" => { ..model, reply: "BYE tower-shift" }
    "" | "look" => model
    _ => { ..model, reply: "Unknown move. Type help." }
}

peg_key : Tower.Peg -> Str
peg_key = |peg| match peg {
    Tower.Peg.A => "a"
    Tower.Peg.B => "b"
    Tower.Peg.C => "c"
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
