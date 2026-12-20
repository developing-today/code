app [program] {
    pf: platform "../roc-stdio/platform.roc",
    tetromino: "../../packages/id-tetromino/package.roc",
}

import tetromino.Game
import tetromino.PieceCells
import tetromino.Well

Model : { game : Game.State, seed : U64, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| { game: Game.new(seed), seed, reply: "Type help for drop commands." }

help : Str
help = "COMMANDS: drop <column 0-9> <spawn|right|reverse|left>; restart; quit."

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        ["drop", column, facing] => match (Str.to_utf8(column), parse_facing(facing)) {
            ([byte], Ok(direction)) =>
                if byte >= 48 and byte <= 57 { play(model, U8.to_u64(byte - 48), direction) }
                else { { ..model, reply: "ERROR invalid column" } }
            _ => { ..model, reply: "ERROR invalid drop syntax" }
        }
        ["restart"] => { ..model, game: Game.new(model.seed), reply: "RESTARTED" }
        ["help"] => { ..model, reply: help }
        ["quit"] => { ..model, reply: "BYE tetromino" }
        [] => model
        _ => { ..model, reply: help }
    }
}

play : Model, U64, PieceCells.Facing -> Model
play = |model, column, facing| match Game.drop(model.game, facing, column) {
    Err(Game.Failure.GameOver) => { ..model, reply: "ERROR game over; type restart" }
    Err(Game.Failure.InvalidDrop) => { ..model, reply: "ERROR invalid placement" }
    Ok(turn) => { ..model, game: turn.state,
        reply: "LOCK row=${U64.to_str(turn.landing_row)} cleared=${U64.to_str(List.len(turn.cleared))}" }
}

parse_facing : Str -> Try(PieceCells.Facing, [Invalid])
parse_facing = |face| match face {
    "spawn" => Ok(PieceCells.Facing.Spawn)
    "right" => Ok(PieceCells.Facing.Right)
    "reverse" => Ok(PieceCells.Facing.Reverse)
    "left" => Ok(PieceCells.Facing.Left)
    _ => Err(Invalid)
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

show_row : U64 -> Str
show_row = |row| {
    cells = List.map_with_index(List.repeat(0.U8, 10), |_, i| {
        bit = U64.shl_wrap(1.U64, U64.to_u8_wrap(i))
        if U64.bitwise_and(row, bit) != 0 { "#" } else { "." }
    })
    Str.join_with(cells, "")
}

view : Model -> Str
view = |model| {
    outcome = if model.game.topped_out { "game_over" } else { "playing" }
    title = "TETROMINO piece=${piece_name(model.game.current)} ${outcome}"
    rows = List.map(Well.row_masks(model.game.board), show_row)
    Str.join_with(List.append(List.prepend(rows, title), model.reply), "\n")
}
