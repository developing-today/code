app [program] {
    pf: platform "../roc-stdio/platform.roc",
    tetromino: "../../packages/id-tetromino/package.roc",
}

import tetromino.Game
import tetromino.PieceCells
import tetromino.Well
import tetromino.Replay
import tetromino.Score

# ABI reference: targets `../roc-stdio/platform.roc` (3-callback native `x64musl`
# host ABI in `../roc-stdio/host/src/stdio_host.zig`: `init`, `update`, `view`),
# distinct from the 16-export `plaza_*` Wasm ABI in `../roc-world/ABI.md`.

Model : { game : Game.State, seed : U64, moves : List(Replay.Move), ghost : List(U64), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| { game: Game.new(seed), seed, moves: [], ghost: [], reply: "Type help for drop commands." }

help : Str
help = "COMMANDS: drop <column 0-9> <spawn|right|reverse|left>; preview <column> <facing>; hide; next; undo; score; breakdown; audit <checkpoint>; seed; challenge <seed>; save; load <checkpoint>; restart; quit."

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        [action, column, facing] => if action != "drop" and action != "preview" { { ..model, reply: help } }
        else { match (Str.to_utf8(column), parse_facing(facing)) {
            ([byte], Ok(direction)) =>
                if byte < 48 or byte > 57 { { ..model, reply: "ERROR invalid column" } }
                else if action == "preview" { preview(model, U8.to_u64(byte - 48), direction) }
                else { play(model, U8.to_u64(byte - 48), direction) }
            _ => { ..model, reply: "ERROR invalid drop syntax" }
        } }
        ["undo"] => undo(model)
        ["hide"] => { ..model, ghost: [], reply: "HIDDEN" }
        ["restart"] => { ..model, game: Game.new(model.seed), moves: [], ghost: [], reply: "RESTARTED" }
        ["next"] => {
            pieces = Game.next_three(model.game)
            if List.len(pieces) == 0 { { ..model, reply: "NEXT unavailable; game over" } }
            else {
                label = Str.join_with(List.map(pieces, piece_name), " ")
                { ..model, reply: "NEXT ${label}" }
            }
        }
        ["breakdown"] => {
            ..model, reply: breakdown("BREAKDOWN", model.seed, model.moves),
        }
        ["audit", token] => match parse_checkpoint(token) {
            Err(_) => { ..model, reply: "ERROR invalid checkpoint" }
            Ok((seed, moves)) => { ..model, reply: breakdown("AUDIT", seed, moves) }
        }
        ["score"] => match Score.evaluate(model.seed, model.moves) {
            Err(_) => { ..model, reply: "ERROR current replay cannot be scored" }
            Ok(total) => { ..model, reply: "SCORE points=${U64.to_str(total.points)} lines=${U64.to_str(total.lines)} turns=${U64.to_str(total.turns)}" }
        }
        ["seed"] => { ..model, reply: "CHALLENGE ${U64.to_str(model.seed)}" }
        ["challenge", raw_seed] => match read_seed(raw_seed) {
            Err(_) => { ..model, reply: "ERROR expected a canonical unsigned 64-bit seed" }
            Ok(seed) => { ..init(seed), reply: "STARTED challenge ${U64.to_str(seed)}" }
        }
        ["save"] => { ..model, reply: "SAVE ${checkpoint(model)}" }
        ["load", saved] => restore(model, saved)
        ["help"] => { ..model, reply: help }
        ["quit"] => { ..model, reply: "BYE tetromino" }
        [] => model
        _ => { ..model, reply: help }
    }
}

play : Model, U64, PieceCells.Facing -> Model
play = |model, column, facing| {
    if List.len(model.moves) >= 256 { { ..model, reply: "ERROR checkpoint turn limit; type restart" } }
    else { match Game.drop(model.game, facing, column) {
        Err(Game.Failure.GameOver) => { ..model, reply: "ERROR game over; type restart" }
        Err(Game.Failure.InvalidDrop) => { ..model, reply: "ERROR invalid placement" }
        Ok(turn) => {
            accepted : Replay.Move
            accepted = { column, facing }
            { ..model, game: turn.state, moves: List.append(model.moves, accepted), ghost: [],
                reply: "LOCK row=${U64.to_str(turn.landing_row)} cleared=${U64.to_str(List.len(turn.cleared))}" }
        }
    } }
}

undo : Model -> Model
undo = |model| {
    length = List.len(model.moves)
    if length == 0 { { ..model, reply: "No accepted drop to undo." } }
    else {
        prefix = List.take_first(model.moves, length - 1)
        match Replay.play(model.seed, prefix) {
            Err(_) => { ..model, reply: "ERROR current replay cannot be rewound" }
            Ok(proof) => { ..model, game: proof.final, moves: prefix, ghost: [], reply: "UNDID last drop." }
        }
    }
}

parse_facing : Str -> Try(PieceCells.Facing, [Invalid])
parse_facing = |face| match face {
    "spawn" => Ok(PieceCells.Facing.Spawn)
    "right" => Ok(PieceCells.Facing.Right)
    "reverse" => Ok(PieceCells.Facing.Reverse)
    "left" => Ok(PieceCells.Facing.Left)
    _ => Err(Invalid)
}


preview : Model, U64, PieceCells.Facing -> Model
preview = |model, column, facing| {
    if model.game.topped_out { { ..model, reply: "ERROR game over; type restart" } }
    else { match Well.hard_drop(model.game.board, model.game.current, facing, column, 0) {
        Err(_) => { ..model, reply: "ERROR invalid placement" }
        Ok(landing) => {
            shape = PieceCells.cells(model.game.current, facing)
            ghost = List.map(shape, |cell| (landing.y + cell.y) * 10 + column + cell.x)
            clears = Well.clear_full(landing.board)
            { ..model, ghost,
                reply: "PREVIEW row=${U64.to_str(landing.y)} clears=${U64.to_str(List.len(clears.rows))}" }
        }
    } }
}

piece_name : PieceCells.Kind -> Str
piece_name = |kind| match kind {
    PieceCells.Kind.I => "I"
    PieceCells.Kind.J => "J"
    PieceCells.Kind.L => "L"
    PieceCells.Kind.O => "O"
    PieceCells.Kind.S => "S"
    PieceCells.Kind.T => "T"
    PieceCells.Kind.Z => "Z"
}

show_row : U64, U64, List(U64) -> Str
show_row = |row, y, ghost| {
    cells = List.map_with_index(List.repeat(0.U8, 10), |_, i| {
        bit = U64.shl_wrap(1.U64, U64.to_u8_wrap(i))
        if U64.bitwise_and(row, bit) != 0 { "#" } else if List.any(ghost, |cell| cell == y * 10 + i) { "o" } else { "." }
    })
    Str.join_with(cells, "")
}

view : Model -> Str
view = |model| {
    outcome = if model.game.topped_out { "game_over" } else { "playing" }
    title = "TETROMINO piece=${piece_name(model.game.current)} ${outcome}"
    rows = List.map_with_index(Well.row_masks(model.game.board), |row, y| show_row(row, y, model.ghost))
    Str.join_with(List.append(List.prepend(rows, title), model.reply), "\n")
}

checkpoint : Model -> Str
checkpoint = |model| {
    entries = List.map(model.moves, |move| {
        direction = match move.facing {
            PieceCells.Facing.Spawn => "s"
            PieceCells.Facing.Right => "r"
            PieceCells.Facing.Reverse => "b"
            PieceCells.Facing.Left => "l"
        }
        "${U64.to_str(move.column)}${direction}"
    })
    moves = if List.len(entries) == 0 { "-" } else { Str.join_with(entries, ",") }
    "TET1:${U64.to_str(model.seed)}:${moves}"
}

breakdown : Str, U64, List(Replay.Move) -> Str
breakdown = |title, seed, moves| match Score.audit(seed, moves) {
    Err(_) => "ERROR checkpoint replay refused"
    Ok(detail) => Str.join_with([title, " points=", U64.to_str(detail.summary.points),
        " drop=", U64.to_str(detail.drop_points), " clear=", U64.to_str(detail.clear_points),
        " lines=", U64.to_str(detail.summary.lines), " turns=", U64.to_str(detail.summary.turns),
        " singles=", U64.to_str(detail.singles), " doubles=", U64.to_str(detail.doubles),
        " triples=", U64.to_str(detail.triples), " quads=", U64.to_str(detail.quads),
        " streak=", U64.to_str(detail.best_clear_streak)], "")
}

parse_checkpoint : Str -> Try((U64, List(Replay.Move)), [Invalid])
parse_checkpoint = |saved| {
    if List.len(Str.to_utf8(saved)) > 794 { Err(Invalid) }
    else { match Str.split_on(saved, ":") {
        ["TET1", raw_seed, raw_moves] => match (read_seed(raw_seed), read_moves(raw_moves)) {
            (Ok(seed), Ok(moves)) => Ok((seed, moves))
            _ => Err(Invalid)
        }
        _ => Err(Invalid)
    } }
}

restore : Model, Str -> Model
restore = |model, saved| match parse_checkpoint(saved) {
    Err(_) => { ..model, reply: "ERROR invalid checkpoint" }
    Ok((seed, moves)) => match Replay.play(seed, moves) {
        Err(_) => { ..model, reply: "ERROR checkpoint replay refused" }
        Ok(proof) => { game: proof.final, seed, moves, ghost: [], reply: "RESTORED" }
    }
}

read_seed : Str -> Try(U64, [Invalid])
read_seed = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 { Err(Invalid) }
    else {
        number = List.fold(bytes, Ok(0.U64), |acc, digit| match acc {
            Err(_) => Err(Invalid)
            Ok(n) =>
                if digit < 48 or digit > 57 { Err(Invalid) }
                else {
                    value = U8.to_u64(digit - 48)
                    if n > (18446744073709551615 - value) / 10 { Err(Invalid) }
                    else { Ok(n * 10 + value) }
                }
        })
        match number {
            Err(_) => Err(Invalid)
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
        }
    }
}

read_moves : Str -> Try(List(Replay.Move), [Invalid])
read_moves = |raw| {
    if raw == "-" { Ok([]) }
    else {
        entries = Str.split_on(raw, ",")
        if List.len(entries) > 256 { Err(Invalid) }
        else {
            List.fold(entries, Ok([]), |acc, entry| match acc {
                Err(_) => Err(Invalid)
                Ok(current) => match Str.to_utf8(entry) {
                    [digit, face] =>
                        if digit < 48 or digit > 57 { Err(Invalid) }
                        else {
                            facing_str = match face {
                                115 => "spawn"
                                114 => "right"
                                98 => "reverse"
                                108 => "left"
                                _ => ""
                            }
                            match parse_facing(facing_str) {
                                Err(_) => Err(Invalid)
                                Ok(facing) => {
                                    move : Replay.Move
                                    move = { column: U8.to_u64(digit - 48), facing }
                                    Ok(List.append(current, move))
                                }
                            }
                        }
                    _ => Err(Invalid)
                }
            })
        }
    }
}
