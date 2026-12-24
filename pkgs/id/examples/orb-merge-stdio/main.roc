app [program] {
    pf: platform "../roc-stdio/platform.roc",
    orb: "../../packages/id-orb-merge/package.roc",
}

import orb.Contact
import orb.Game

# Host ABI contract: targets `../roc-stdio/platform.roc` (native `x64musl`
# 3-callback stdio ABI: `roc_init`, `roc_update`, `roc_view`), driven by
# `../roc-stdio/host/src/stdio_host.zig` with escape-free stdout framing.
# Distinct from the 8-callback Wasm32 Plaza ABI v1 in `../roc-world/ABI.md`.

Model : { start_seed : U64, state : Game.State, moves : List(U64), last_block : List(U64), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| { start_seed: seed, state: Game.new(seed), moves: [], last_block: [], reply: "Drop numbered orbs into the bin. Match tiers to make larger orbs. Type help." }

update : Model, Str -> Model
update = |model, raw| {
    parts = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    match parts {
        ["drop", value] => match read_number(value) {
            Err(_) => { ..model, reply: "ERROR column must be an integer from 0 to 800" }
            Ok(x) => drop(model, x)
        }
        ["scout", value] => match read_number(value) {
            Err(_) => { ..model, reply: "SCOUT: ERROR column must be an integer from 0 to 800" }
            Ok(x) => scout(model, x)
        }
        ["seed", value] => match read_number(value) {
            Err(_) => { ..model, reply: "ERROR invalid seed" }
            Ok(seed) => init(seed)
        }
        ["next"] => {
            tiers = Game.preview(model.state)
            text = if List.len(tiers) == 0 { "NEXT unavailable" }
                else { Str.join_with(["NEXT", Str.join_with(List.map(tiers, U64.to_str), " ")], " ") }
            { ..model, reply: text }
        }
        ["orbs"] => {
            bodies = List.map(model.state.orbs, describe)
            { ..model, reply: if List.len(bodies) == 0 { "ORBS empty" }
                else { Str.join_with(["ORBS", Str.join_with(bodies, " ")], " ") } }
        }
        ["help"] => { ..model, reply: "drop <0–800>; scout <0–800>; next; orbs; seed <integer>; save; load <checkpoint>; undo; restart; look; quit. Largest tier is A." }
        ["save"] => { ..model, reply: Str.join_with(["SAVE ", checkpoint(model)], "") }
        ["load", token] => restore(model, token)
        ["undo"] => undo(model)
        ["restart"] => init(model.start_seed)
        ["look"] => model
        ["quit"] => { ..model, reply: "BYE orb-merge" }
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

drop : Model, U64 -> Model
drop = |model, x| match Game.play(model.state, x) {
    Err(Game.Failure.BadColumn) => { ..model, reply: "ERROR column must be an integer from 0 to 800" }
    Err(Game.Failure.Ended) => { ..model, reply: "ERROR run ended; use restart" }
    Err(Game.Failure.TurnLimit) => { ..model, reply: "ERROR turn limit; use restart" }
    Err(Game.Failure.BadState) => { ..model, reply: "ERROR invalid run state" }
    Ok(turn) => match turn.outcome {
        Game.Outcome.Placed => { ..model, state: turn.state, moves: List.append(model.moves, x), reply: "DROPPED" }
        Game.Outcome.Joined(tier) => { ..model, state: turn.state, moves: List.append(model.moves, x),
            reply: Str.join_with(["MERGED tier=", U64.to_str(tier)], "") }
        Game.Outcome.Blocked => { ..model, state: turn.state, last_block: [x], reply: "TOP OUT: the bin cannot accept this drop." }
    }
}

scout : Model, U64 -> Model
scout = |model, x| {
    trial = drop(model, x)
    scored = if trial.state.turns != model.state.turns {
        gain = if trial.state.points >= model.state.points { trial.state.points - model.state.points } else { 0 }
        Str.join_with(["; points +", U64.to_str(gain)], "")
    } else { "" }
    { ..model, reply: Str.join_with(["SCOUT: ", trial.reply, scored], "") }
}

describe : Contact.Orb -> Str
describe = |body| Str.join_with([U64.to_str(body.id), ":t", U64.to_str(body.tier),
    "@", U64.to_str(body.x), ",", U64.to_str(body.y)], "")

view : Model -> Str
view = |model| {
    state = model.state
    status = if state.over { "top_out" } else if state.turns >= 256 { "turn_limit" } else { "playing" }
    best = List.fold(state.orbs, 0.U64, |highest, body| if body.tier > highest { body.tier } else { highest })
    header = Str.join_with(["ORB MERGE ", status, " turns=", U64.to_str(state.turns), " score=",
        U64.to_str(state.points), " best=", U64.to_str(best)], "")
    rows = List.map_with_index(List.repeat(0.U64, 15), |_, row| {
        cells = List.map_with_index(List.repeat(0.U64, 20), |_, col| glyph_at(state.orbs, col * 40 + 20, row * 60 + 30))
        Str.join_with(["|", Str.join_with(cells, ""), "|"], "")
    })
    Str.join_with(List.append(List.prepend(rows, header), model.reply), "\n")
}

glyph_at : List(Contact.Orb), U64, U64 -> Str
glyph_at = |orbs, x, y| {
    tier = List.fold(orbs, 0.U64, |highest, body| {
        dx = gap(x, body.x)
        dy = gap(y, body.y)
        radius = Contact.radius(body.tier) ?? 0
        if dx * dx + dy * dy <= radius * radius and body.tier > highest { body.tier } else { highest }
    })
    if tier == 0 { "." } else if tier == 10 { "A" } else { U64.to_str(tier) }
}

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

read_number : Str -> Try(U64, [Invalid])
read_number = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 { Err(Invalid) }
    else {
        value = List.fold(bytes, Ok(0.U64), |acc, byte| match acc {
            Err(_) => Err(Invalid)
            Ok(n) =>
                if byte < 48 or byte > 57 { Err(Invalid) }
                else {
                    digit = U8.to_u64(byte - 48)
                    if n > (18446744073709551615 - digit) / 10 { Err(Invalid) }
                    else { Ok(n * 10 + digit) }
                }
        })
        match value {
            Err(_) => Err(Invalid)
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
        }
    }
}

checkpoint : Model -> Str
checkpoint = |model| {
    moves = if List.len(model.moves) == 0 { "-" } else { Str.join_with(List.map(model.moves, U64.to_str), ",") }
    ending = match List.get(model.last_block, 0) {
        Err(_) => "-"
        Ok(x) => U64.to_str(x)
    }
    Str.join_with(["OM1", U64.to_str(model.start_seed), moves, ending], ":")
}

restore : Model, Str -> Model
restore = |model, token| {
    if List.len(Str.to_utf8(token)) > 1100 { invalid(model) }
    else { match Str.split_on(token, ":") {
        ["OM1", raw_seed, raw_moves, end] => match (read_number(raw_seed), read_moves(raw_moves)) {
            (Ok(seed), Ok(moves)) => match replay(seed, moves) {
                Err(_) => invalid(model)
                Ok(state) => {
                    if end == "-" { { start_seed: seed, state, moves, last_block: [], reply: "RESTORED" } }
                    else { match read_number(end) {
                        Err(_) => invalid(model)
                        Ok(x) => match Game.play(state, x) {
                            Err(_) => invalid(model)
                            Ok(turn) => match turn.outcome {
                                Game.Outcome.Blocked => { start_seed: seed, state: turn.state, moves, last_block: [x], reply: "RESTORED" }
                                _ => invalid(model)
                            }
                        }
                    } }
                }
            }
            _ => invalid(model)
        }
        _ => invalid(model)
    } }
}

invalid : Model -> Model
invalid = |model| { ..model, reply: "ERROR invalid checkpoint" }

read_moves : Str -> Try(List(U64), [Invalid])
read_moves = |raw| {
    if raw == "-" { Ok([]) }
    else {
        fields = Str.split_on(raw, ",")
        if List.len(fields) > 256 { Err(Invalid) }
        else { List.fold(fields, Ok([]), |acc, field| match (acc, read_number(field)) {
            (Ok(entries), Ok(x)) => if x <= 800 { Ok(List.append(entries, x)) } else { Err(Invalid) }
            _ => Err(Invalid)
        }) }
    }
}

replay : U64, List(U64) -> Try(Game.State, [Invalid])
replay = |seed, moves| List.fold(moves, Ok(Game.new(seed)), |acc, x| match acc {
    Err(_) => Err(Invalid)
    Ok(state) => match Game.play(state, x) {
        Err(_) => Err(Invalid)
        Ok(turn) => if turn.state.over or turn.state.turns != state.turns + 1 { Err(Invalid) }
            else { Ok(turn.state) }
    }
})

undo : Model -> Model
undo = |model| {
    count = List.len(model.moves)
    if count == 0 and List.len(model.last_block) == 0 { { ..model, reply: "Nothing to undo." } }
    else {
        blocked = List.len(model.last_block) != 0
        moves = if blocked { model.moves } else { List.take_first(model.moves, count - 1) }
        match replay(model.start_seed, moves) {
            Err(_) => { ..model, reply: "ERROR cannot rewind replay" }
            Ok(state) => { ..model, state, moves, last_block: [],
                reply: if blocked { "UNDID top-out." } else { "UNDID last drop." } }
        }
    }
}
