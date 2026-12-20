app [program] { pf: platform "../roc-stdio/platform.roc" }

Peg : [A, B, C]
Model : { a : List(U64), b : List(U64), c : List(U64), size : U64, turns : U64, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(3)

start : U64 -> Model
start = |size| {
    disks = if size == 5 { [1, 2, 3, 4, 5] } else if size == 4 { [1, 2, 3, 4] } else { [1, 2, 3] }
    { a: disks, b: [], c: [], size, turns: 0, reply: "Move the stack from A to C. Type help." }
}

pile : Model, Peg -> List(U64)
pile = |model, peg| match peg {
    A => model.a
    B => model.b
    C => model.c
}

set_pile : Model, Peg, List(U64) -> Model
set_pile = |model, peg, disks| match peg {
    A => { ..model, a: disks }
    B => { ..model, b: disks }
    C => { ..model, c: disks }
}

move : Model, Peg, Peg -> Model
move = |model, from, to| {
    if List.len(model.c) == model.size { { ..model, reply: "Solved. Restart or choose 3, 4, or 5." } }
    else if model.turns >= 256 { { ..model, reply: "Turn limit reached. Restart to try again." } }
    else {
        source = pile(model, from)
        destination = pile(model, to)
        match List.first(source) {
            Err(_) => { ..model, reply: "Source peg is empty." }
            Ok(disk) => {
                top = List.first(destination) ?? 6
                if disk >= top { { ..model, reply: "A larger disk cannot sit on a smaller disk." } }
                else {
                    changed = set_pile(set_pile(model, from, List.drop_first(source, 1)), to,
                        List.prepend(destination, disk))
                    { ..changed, turns: model.turns + 1,
                        reply: if List.len(changed.c) == model.size { "SOLVED" } else { "MOVED" } }
                }
            }
        }
    }
}

update : Model, Str -> Model
update = |model, raw| match Str.trim(raw) {
    "ab" => move(model, A, B)
    "ac" => move(model, A, C)
    "ba" => move(model, B, A)
    "bc" => move(model, B, C)
    "ca" => move(model, C, A)
    "cb" => move(model, C, B)
    "3" => start(3)
    "4" => start(4)
    "5" => start(5)
    "restart" => start(model.size)
    "help" => { ..model, reply: "AB means A to B: type ab/ac/ba/bc/ca/cb. The first number on each peg is its top. Choose 3, 4, or 5 disks." }
    "quit" => { ..model, reply: "BYE tower-shift" }
    "" | "look" => model
    _ => { ..model, reply: "Unknown move. Type help." }
}

peg_line : Str, List(U64) -> Str
peg_line = |name, disks| {
    values = if List.len(disks) == 0 { "-" } else { Str.join_with(List.map(disks, |disk| U64.to_str(disk)), " ") }
    Str.join_with([name, ": ", values], "")
}

view : Model -> Str
view = |model| {
    target = if model.size == 5 { "31" } else if model.size == 4 { "15" } else { "7" }
    title = Str.join_with(["TOWER SHIFT disks=", U64.to_str(model.size), " turns=", U64.to_str(model.turns), " target=", target], "")
    Str.join_with([title, peg_line("A", model.a), peg_line("B", model.b), peg_line("C", model.c), model.reply], "\n")
}
