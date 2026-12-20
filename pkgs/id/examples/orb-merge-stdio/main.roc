app [program] {
    pf: platform "../roc-stdio/platform.roc",
    orb: "../../packages/id-orb-merge/package.roc",
}

import orb.Contact
import orb.Game

Model : { start_seed : U64, state : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| { start_seed: seed, state: Game.new(seed), reply: "Drop numbered orbs into the bin. Match tiers to make larger orbs. Type help." }

update : Model, Str -> Model
update = |model, raw| {
    parts = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    match parts {
        ["drop", value] => match read_number(value) {
            Err(_) => { ..model, reply: "ERROR column must be an integer from 0 to 800" }
            Ok(x) => drop(model, x)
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
        ["help"] => { ..model, reply: "drop <0–800>; next; orbs; seed <integer>; restart; look; quit. Largest tier is A." }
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
    Ok(turn) => {
        text = match turn.outcome {
            Game.Outcome.Placed => "DROPPED"
            Game.Outcome.Joined(tier) => Str.join_with(["MERGED tier=", U64.to_str(tier)], "")
            Game.Outcome.Blocked => "TOP OUT: the bin cannot accept this drop."
        }
        { ..model, state: turn.state, reply: text }
    }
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
