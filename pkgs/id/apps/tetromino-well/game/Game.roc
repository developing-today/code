## Tetromino Well — deterministic 7-bag Tetromino stacker wrapping `id-tetromino`
## and `id-replay-overlay`.
## Pure multi-platform Roc world game with 20×10 ASCII well rendering, live cursor
## and hard-drop landing preview, next-3 preview across bag boundaries, exact
## `Score.audit` reconciliation, `Replay.play` verification, simultaneous multi-attempt
## ghost replay overlay (`id.replay-overlay/v1`), graph triple export
## (`id.tetromino-well/v1:...`), and canonical `TW1:...` replay snapshot/restore.
import lib.RocJson
import replay.Overlay
import tet.Bag
import tet.Game as TetGame
import tet.PieceCells
import tet.Replay
import tet.Score
import tet.Well
import lib.RocText

Model : {
    seed : U64,
    game : TetGame.State,
    moves : List(Replay.Move),
    cursor_facing : PieceCells.Facing,
    cursor_col : U64,
    attempt : U64,
    best_score : U64,
    score : U64,
    lines : U64,
    streak : U64,
    best_clear_streak : U64,
    last_cleared : U64,
    last_distance : U64,
    last_landed : U64,
    last_drop_col : U64,
    last_piece : Str,
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    inspect : Str,
    notice : Str,
    paused : Bool,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init,
        update: |m, line|
            if Str.trim(line) == "records" {
                { ..m, inspect: "records" }
            } else {
                update(m, 1, line)
            },
        view: |m|
            if m.inspect == "records" {
                records(m)
            } else {
                view(m)
            },
    }
}

max_moves : U64
max_moves = 256

well_width : U64
well_width = 10

well_height : U64
well_height = 20

# ---------------------------------------------------------------------------
# Initialization & Update
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    g = TetGame.new(seed)
    facing = PieceCells.Facing.Spawn
    col = clamp_col(g.current, facing, 3)
    {
        seed,
        game: g,
        moves: [],
        cursor_facing: facing,
        cursor_col: col,
        attempt: 1,
        best_score: 0,
        score: 0,
        lines: 0,
        streak: 0,
        best_clear_streak: 0,
        last_cleared: 0,
        last_distance: 0,
        last_landed: 0,
        last_drop_col: col,
        last_piece: "",
        current_frames: [],
        timeline: Overlay.empty,
        inspect: "",
        notice: "[<][>] a/d or h/l move, [ROT] w/up/q/e, [DROP] s/down/x/space. Type help.",
        paused: Bool.False,
    }
}

update : Model, U64, Str -> Model
update = |m, _dt, raw| {
    if raw == " " {
        drop_at(m, m.cursor_facing, m.cursor_col)
    } else {
        tokens = tokenize_lower(raw)
        match tokens {
            [] => m
            ["left"] | ["a"] | ["h"] => move_cursor(m, -1)
            ["right"] | ["d"] | ["l"] | ["r"] => move_cursor(m, 1)
            ["rot"] | ["cw"] | ["q"] | ["e"] | ["w"] | ["up"] => rotate_cursor(m, Bool.True)
            ["ccw"] | ["z"] => rotate_cursor(m, Bool.False)
            ["drop"] | ["space"] | ["x"] | ["s"] | ["down"] => drop_at(m, m.cursor_facing, m.cursor_col)
            ["place", rot_tok, col_tok] =>
                match (parse_facing(rot_tok), parse_u64_strict(col_tok)) {
                    (Ok(facing), Ok(col)) => drop_at(m, facing, col)
                    _ => { ..m, inspect: "", notice: "Usage: place <0-3|spawn|right|reverse|left> <col 0-9>." }
                }
            ["place"] | ["place", _] =>
                { ..m, inspect: "", notice: "Usage: place <0-3|spawn|right|reverse|left> <col 0-9>." }
            ["pause"] | ["p"] => toggle_pause(m)
            ["resume"] => if m.paused { toggle_pause(m) } else { { ..m, inspect: "", notice: "Not paused." } }
            ["hint"] => apply_hint(m)
            ["next"] =>
                if m.game.topped_out {
                    retry_run(m, if m.seed == 18446744073709551615 { 0 } else { m.seed + 1 })
                } else {
                    { ..m, inspect: "", notice: "Next unlocks after top-out. Retry restarts now, or keep stacking." }
                }
            ["audit"] => { ..m, inspect: "audit", notice: "Score.audit breakdown." }
            ["retry"] => retry_run(m, m.seed)
            ["retry", seed_tok] =>
                match parse_u64_strict(seed_tok) {
                    Ok(next_seed) => retry_run(m, next_seed)
                    Err(_) => { ..m, inspect: "", notice: "Usage: retry [canonical U64 seed]." }
                }
            ["reset"] => init(m.seed)
            ["seed", seed_tok] =>
                match parse_u64_strict(seed_tok) {
                    Ok(next_seed) => { ..init(next_seed), notice: "Started fresh run with seed ${U64.to_str(next_seed)}." }
                    Err(_) => { ..m, inspect: "", notice: "Usage: seed <canonical U64>." }
                }
            ["trace"] => { ..m, inspect: "trace", notice: "Simultaneous multi-attempt replay overlay." }
            ["graph"] => { ..m, inspect: "graph", notice: "Canonical graph triples (id.tetromino-well/v1)." }
            ["help"] => { ..m, inspect: "help", notice: "Controls reference." }
            ["legend"] => { ..m, inspect: "legend", notice: "Well and overlay legend." }
            ["board"] | ["play"] | ["back"] => { ..m, inspect: "", notice: "Returned to well." }
            _ => { ..m, notice: "Unknown command. Type help for controls." }
        }
    }
}

toggle_pause : Model -> Model
toggle_pause = |m|
    if m.game.topped_out {
        { ..m, inspect: "", notice: "Game over (topped out). Type retry, next, or reset." }
    } else if m.paused {
        { ..m, paused: Bool.False, inspect: "", notice: "Resumed. Drop when ready." }
    } else {
        { ..m, paused: Bool.True, inspect: "", notice: "Paused. Type pause, p, or resume to continue." }
    }

blocked_notice : Model -> Str
blocked_notice = |m|
    if m.game.topped_out {
        "Game over (topped out). Type retry, next, or reset."
    } else {
        "Paused. Type pause, p, or resume to continue."
    }

move_cursor : Model, I64 -> Model
move_cursor = |m, delta| {
    if m.paused or m.game.topped_out {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else {
        max_col = max_col_for(m.game.current, m.cursor_facing)
        next_col =
            if delta < 0 {
                if m.cursor_col == 0 { 0 } else { m.cursor_col - 1 }
            } else if m.cursor_col >= max_col {
                max_col
            } else {
                m.cursor_col + 1
            }
        {
            ..m,
            cursor_col: next_col,
            inspect: "",
            notice: "Cursor ${piece_name(m.game.current)} ${facing_name(m.cursor_facing)} col ${U64.to_str(next_col)} (0..${U64.to_str(max_col)}).",
        }
    }
}

rotate_cursor : Model, Bool -> Model
rotate_cursor = |m, cw| {
    if m.paused or m.game.topped_out {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else {
        next_facing =
            if cw {
                PieceCells.clockwise(m.cursor_facing)
            } else {
                PieceCells.clockwise(PieceCells.clockwise(PieceCells.clockwise(m.cursor_facing)))
            }
        max_col = max_col_for(m.game.current, next_facing)
        next_col = if m.cursor_col > max_col { max_col } else { m.cursor_col }
        {
            ..m,
            cursor_facing: next_facing,
            cursor_col: next_col,
            inspect: "",
            notice: "Rotated ${piece_name(m.game.current)} to ${facing_name(next_facing)} (${U64.to_str(facing_index(next_facing))}), col ${U64.to_str(next_col)}.",
        }
    }
}

drop_at : Model, PieceCells.Facing, U64 -> Model
drop_at = |m, facing, col| {
    if m.paused or m.game.topped_out {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else if List.len(m.moves) >= max_moves {
        { ..m, inspect: "", notice: "Move limit (256) reached. Type retry or reset." }
    } else {
        match TetGame.drop(m.game, facing, col) {
            Err(TetGame.Failure.GameOver) =>
                { ..m, inspect: "", notice: "Game over (topped out). Type retry, next, or reset." }
            Err(TetGame.Failure.InvalidDrop) =>
                { ..m, inspect: "", notice: "Invalid drop: ${piece_name(m.game.current)} ${facing_name(facing)} at col ${U64.to_str(col)}." }
            Ok(played) => {
                dropped_name = piece_name(m.game.current)
                move : Replay.Move
                move = { facing, column: col }
                next_moves = List.append(m.moves, move)
                cleared_count = List.len(played.cleared)
                drop_pts = played.distance * 2
                clear_pts = clear_award(cleared_count)
                next_score = m.score + drop_pts + clear_pts
                next_lines = m.lines + cleared_count
                next_streak = if cleared_count == 0 { 0 } else { m.streak + 1 }
                next_best_streak = if next_streak > m.best_clear_streak { next_streak } else { m.best_clear_streak }
                next_best_score = if next_score > m.best_score { next_score } else { m.best_score }
                turn_num = List.len(next_moves)
                frame : Overlay.Frame
                frame = {
                    tick: turn_num,
                    x: U64.to_i64_wrap(col),
                    y: U64.to_i64_wrap(played.landing_row),
                    state: "${dropped_name}:${U64.to_str(facing_index(facing))}:c${U64.to_str(cleared_count)}",
                }
                next_frames = List.append(m.current_frames, frame)
                next_col = clamp_col(played.state.current, m.cursor_facing, m.cursor_col)
                level_part =
                    if level_of(next_lines) > level_of(m.lines) {
                        " LEVEL UP! Now level ${U64.to_str(level_of(next_lines))} - next level at ${U64.to_str(level_of(next_lines) * 10)} lines."
                    } else {
                        ""
                    }
                msg =
                    if played.state.topped_out {
                        "GAME OVER: topped out dropping ${dropped_name} at col ${U64.to_str(col)}. Final score ${U64.to_str(next_score)} (best ${U64.to_str(next_best_score)}), ${U64.to_str(next_lines)} lines, level ${U64.to_str(level_of(next_lines))}. Type retry (same seed), next (new seed), or trace."
                    } else if cleared_count == 4 {
                        "TETRIS! Dropped ${dropped_name} -> row ${U64.to_str(played.landing_row)} (+${U64.to_str(drop_pts)}), cleared 4 lines (+${U64.to_str(clear_pts)}), streak ${U64.to_str(next_streak)}!${level_part}"
                    } else if cleared_count > 0 {
                        "Dropped ${dropped_name} -> row ${U64.to_str(played.landing_row)} (+${U64.to_str(drop_pts)}), cleared ${U64.to_str(cleared_count)} line(s) (+${U64.to_str(clear_pts)}), streak ${U64.to_str(next_streak)}!${level_part}"
                    } else {
                        "Dropped ${dropped_name} -> row ${U64.to_str(played.landing_row)} (+${U64.to_str(drop_pts)})."
                    }
                {
                    ..m,
                    game: played.state,
                    moves: next_moves,
                    cursor_col: next_col,
                    best_score: next_best_score,
                    score: next_score,
                    lines: next_lines,
                    streak: next_streak,
                    best_clear_streak: next_best_streak,
                    last_cleared: cleared_count,
                    last_distance: played.distance,
                    last_landed: played.landing_row,
                    last_drop_col: col,
                    last_piece: dropped_name,
                    current_frames: next_frames,
                    inspect: "",
                    notice: msg,
                }
            }
        }
    }
}

retry_run : Model, U64 -> Model
retry_run = |m, next_seed| {
    archived_tl =
        if List.len(m.current_frames) > 0 or m.game.topped_out {
            Overlay.add_attempt(m.timeline, build_attempt(m))
        } else {
            m.timeline
        }
    best = if m.score > m.best_score { m.score } else { m.best_score }
    next_attempt = m.attempt + 1
    g = TetGame.new(next_seed)
    facing = PieceCells.Facing.Spawn
    col = clamp_col(g.current, facing, 3)
    archived_count = List.len(archived_tl.attempts)
    {
        seed: next_seed,
        game: g,
        moves: [],
        cursor_facing: facing,
        cursor_col: col,
        attempt: next_attempt,
        best_score: best,
        score: 0,
        lines: 0,
        streak: 0,
        best_clear_streak: 0,
        last_cleared: 0,
        last_distance: 0,
        last_landed: 0,
        last_drop_col: col,
        last_piece: "",
        current_frames: [],
        timeline: archived_tl,
        inspect: "",
        notice: "Attempt #${U64.to_str(next_attempt)} (seed ${U64.to_str(next_seed)}). Best ${U64.to_str(best)}. Ghosts: ${U64.to_str(archived_count)}.",
        paused: Bool.False,
    }
}

# ---------------------------------------------------------------------------
# Overlay Helpers
# ---------------------------------------------------------------------------

current_outcome : Model -> Overlay.Outcome
current_outcome = |m|
    if m.game.topped_out {
        Failed({
            tick: List.len(m.moves),
            x: U64.to_i64_wrap(m.last_drop_col),
            y: U64.to_i64_wrap(m.last_landed),
            cause: "top_out",
        })
    } else {
        Cleared
    }

build_attempt : Model -> Overlay.Attempt
build_attempt = |m| {
    id = "a${U64.to_str(m.attempt)}"
    {
        attempt_id: id,
        player_id: "p1",
        label: "seed ${U64.to_str(m.seed)} #${U64.to_str(m.attempt)}",
        seed: m.seed,
        frames: m.current_frames,
        outcome: current_outcome(m),
    }
}

effective_timeline : Model -> Overlay.Timeline
effective_timeline = |m|
    if List.len(m.current_frames) > 0 or m.game.topped_out {
        Overlay.add_attempt(m.timeline, build_attempt(m))
    } else {
        m.timeline
    }

# ---------------------------------------------------------------------------
# Piece & Geometry Helpers
# ---------------------------------------------------------------------------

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

facing_name : PieceCells.Facing -> Str
facing_name = |facing| match facing {
    PieceCells.Facing.Spawn => "spawn"
    PieceCells.Facing.Right => "right"
    PieceCells.Facing.Reverse => "reverse"
    PieceCells.Facing.Left => "left"
}

facing_index : PieceCells.Facing -> U64
facing_index = |facing| match facing {
    PieceCells.Facing.Spawn => 0
    PieceCells.Facing.Right => 1
    PieceCells.Facing.Reverse => 2
    PieceCells.Facing.Left => 3
}

facing_from_index : U64 -> Try(PieceCells.Facing, [Invalid])
facing_from_index = |idx| match idx {
    0 => Ok(PieceCells.Facing.Spawn)
    1 => Ok(PieceCells.Facing.Right)
    2 => Ok(PieceCells.Facing.Reverse)
    3 => Ok(PieceCells.Facing.Left)
    _ => Err(Invalid)
}

parse_facing : Str -> Try(PieceCells.Facing, [Invalid])
parse_facing = |raw| match raw {
    "0" | "spawn" | "n" => Ok(PieceCells.Facing.Spawn)
    "1" | "right" | "e" => Ok(PieceCells.Facing.Right)
    "2" | "reverse" | "rev" | "s" => Ok(PieceCells.Facing.Reverse)
    "3" | "left" | "w" => Ok(PieceCells.Facing.Left)
    _ => Err(Invalid)
}

max_col_for : PieceCells.Kind, PieceCells.Facing -> U64
max_col_for = |kind, facing| {
    max_x = List.fold(PieceCells.cells(kind, facing), 0.U64, |best, cell| if cell.x > best { cell.x } else { best })
    if max_x >= 9 { 0 } else { 9 - max_x }
}

clamp_col : PieceCells.Kind, PieceCells.Facing, U64 -> U64
clamp_col = |kind, facing, col| {
    max_col = max_col_for(kind, facing)
    if col > max_col { max_col } else { col }
}

clear_award : U64 -> U64
clear_award = |lines| match lines {
    1 => 100
    2 => 300
    3 => 500
    4 => 800
    _ => 0
}

phase_name : Model -> Str
phase_name = |m| if m.game.topped_out { "game_over" } else { "in_progress" }

# Level is a milestone ladder (every 10 lines), not a score multiplier:
# Score.audit owns the points formula, so escalation is goal/feedback only
# in this turn-based (no gravity clock) well.
level_of : U64 -> U64
level_of = |lines| lines / 10 + 1

stack_height : Well.Board -> U64
stack_height = |board|
    List.fold_with_index(Well.row_masks(board), 0, |best, mask, y|
        if mask != 0 and well_height - y > best { well_height - y } else { best }
    )

hole_count : Well.Board -> U64
hole_count = |board| {
    masks = Well.row_masks(board)
    List.fold(List.map_with_index(List.repeat(0.U8, well_width), |_, x| x), 0, |total, x| {
        bit = U64.shl_wrap(1.U64, U64.to_u8_wrap(x))
        col = List.fold(masks, (Bool.False, 0.U64), |acc, mask| {
            (seen, holes) = acc
            if U64.bitwise_and(mask, bit) != 0 {
                (Bool.True, holes)
            } else if seen {
                (seen, holes + 1)
            } else {
                acc
            }
        })
        (_seen, holes) = col
        total + holes
    })
}

Placement : { facing : PieceCells.Facing, col : U64, cleared : U64, height : U64, holes : U64, value : I64 }

# Best hard-drop by simulation: most clears, then lowest stack, fewest
# buried holes; a topping-out drop is always worst. Pure: never mutates.
best_placement : Model -> Placement
best_placement = |m| {
    facings = [PieceCells.Facing.Spawn, PieceCells.Facing.Right, PieceCells.Facing.Reverse, PieceCells.Facing.Left]
    cols = List.map_with_index(List.repeat(0.U8, well_width), |_, x| x)
    seed_best : Placement
    seed_best = { facing: m.cursor_facing, col: m.cursor_col, cleared: 0, height: stack_height(m.game.board), holes: 0, value: -1000000 }
    List.fold(facings, seed_best, |best, facing|
        List.fold(cols, best, |acc, col|
            if col > max_col_for(m.game.current, facing) {
                acc
            } else {
                match TetGame.drop(m.game, facing, col) {
                    Err(_) => acc
                    Ok(played) => {
                        cleared = List.len(played.cleared)
                        height = stack_height(played.state.board)
                        holes = hole_count(played.state.board)
                        value =
                            if played.state.topped_out {
                                -500000 + U64.to_i64_wrap(cleared) * 10000
                            } else {
                                U64.to_i64_wrap(cleared) * 10000 - U64.to_i64_wrap(height) * 100 - U64.to_i64_wrap(holes) * 10
                            }
                        if value > acc.value {
                            { facing, col, cleared, height, holes, value }
                        } else {
                            acc
                        }
                    }
                }
            }
        )
    )
}

apply_hint : Model -> Model
apply_hint = |m|
    if m.paused or m.game.topped_out {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else {
            best = best_placement(m)
            {
                ..m,
                cursor_facing: best.facing,
                cursor_col: best.col,
                inspect: "",
                notice: "Hint: ${piece_name(m.game.current)} ${facing_name(best.facing)} (${U64.to_str(facing_index(best.facing))}) at col ${U64.to_str(best.col)} clears ${U64.to_str(best.cleared)}, stack ${U64.to_str(best.height)}/20, holes ${U64.to_str(best.holes)}. Drop to take it, or move/rotate to override.",
            }
    }

status_line : Model -> Str
status_line = |m| {
    height = stack_height(m.game.board)
    if m.game.topped_out {
        "GAME OVER - final score ${U64.to_str(m.score)} (best ${U64.to_str(m.best_score)}), ${U64.to_str(m.lines)} lines, level ${U64.to_str(level_of(m.lines))}, ${U64.to_str(List.len(m.moves))}/${U64.to_str(max_moves)} turns. Retry = same seed, Next = seed+1, Trace = ghosts."
    } else if m.paused {
        "PAUSED - board frozen at stack ${U64.to_str(height)}/20. Resume to play; help/audit/trace still work."
    } else if height >= 15 {
        "DANGER: stack ${U64.to_str(height)}/20 - only ${U64.to_str(well_height - height)} rows from top-out! Clear lines or flatten the high side (hint finds the safest drop)."
    } else {
        "Goal: clear lines, level up every 10 (LVL ${U64.to_str(level_of(m.lines))}, ${U64.to_str(10 - m.lines % 10)} to next), do not top out. Stack ${U64.to_str(height)}/20."
    }
}

button_row : Model -> Str
button_row = |m|
    if m.game.topped_out {
        "[Retry retry] [Next next] [Trace trace] [Audit audit] [Reset reset]"
    } else if m.paused {
        "[Resume pause] [Retry retry] [Reset reset] [Help help]"
    } else {
        "[< left] [> right] [Rot rot] [CCW ccw] [Drop drop] [Hint hint] [Pause pause]"
    }

next_bag_head : Model -> Str
next_bag_head = |m| {
    draw = Bag.draw(m.game.seed)
    Str.join_with(List.map(draw.pieces, piece_name), "")
}

# ---------------------------------------------------------------------------
# Views
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m|
    if m.inspect == "audit" {
        audit_view(m)
    } else if m.inspect == "trace" {
        trace_view(m)
    } else if m.inspect == "graph" {
        graph_view(m)
    } else if m.inspect == "help" {
        help_view(m)
    } else if m.inspect == "legend" {
        legend_view(m)
    } else {
        board_view(m)
    }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

board_view : Model -> Str
board_view = |m| {
    next_list = TetGame.next_three(m.game)
    next_str = if List.is_empty(next_list) { "(none)" } else { Str.join_with(List.map(next_list, piece_name), " ") }
    max_col = max_col_for(m.game.current, m.cursor_facing)
    cursor_cells =
        if m.game.topped_out {
            []
        } else {
            List.map(PieceCells.cells(m.game.current, m.cursor_facing), |c| (m.cursor_col + c.x, c.y))
        }
    landing_cells =
        if m.game.topped_out {
            []
        } else {
            match Well.hard_drop(m.game.board, m.game.current, m.cursor_facing, m.cursor_col, 0) {
                Ok(landed) => List.map(PieceCells.cells(m.game.current, m.cursor_facing), |c| (m.cursor_col + c.x, landed.y + c.y))
                Err(_) => []
            }
        }
    status_label = if m.game.topped_out { "GAME OVER" } else if m.paused { "PAUSED" } else { "PLAYING" }
    header = "TETROMINO WELL  seed=${U64.to_str(m.seed)}  #${U64.to_str(m.attempt)}  ${status_label}"
    rows = List.map_with_index(Well.row_masks(m.game.board), |mask, y| {
        row_label = if y < 10 { "0${U64.to_str(y)}" } else { U64.to_str(y) }
        cells = List.map_with_index(List.repeat(0.U8, well_width), |_, x| {
            bit = U64.shl_wrap(1.U64, U64.to_u8_wrap(x))
            if U64.bitwise_and(mask, bit) != 0 {
                "#"
            } else if has_coord(cursor_cells, x, y) {
                "@"
            } else if has_coord(landing_cells, x, y) {
                ":"
            } else {
                "."
            }
        })
        side = sidebar_line(m, y, next_str, max_col)
        "${row_label}|${Str.join_with(cells, "")}|${side}"
    })
    footer = "  +----------+  @ piece  : drop"
    cols = "   0123456789   # locked . empty"
    hint =
        if m.game.topped_out {
            "retry | next | retry <seed> | reset | trace | audit | graph"
        } else {
            "[<][>] a/d,h/l  [ROT] w,up,q/e/z  [DROP] s,down,x,space  place <r> <c>  help"
        }
    parts = List.concat(
        [header, "  +----------+  NEXT: ${next_str}"],
        List.concat(rows, [footer, cols, m.notice, status_line(m), button_row(m), hint]),
    )
    Str.join_with(parts, "\n")
}

sidebar_line : Model, U64, Str, U64 -> Str
sidebar_line = |m, y, _next_str, max_col| match y {
    0 => "  NOW : ${piece_name(m.game.current)} (${facing_name(m.cursor_facing)}/${U64.to_str(facing_index(m.cursor_facing))})"
    1 => "  COL : ${U64.to_str(m.cursor_col)} (0..${U64.to_str(max_col)})"
    2 => "  BAG+: ${next_bag_head(m)}"
    3 => "  STACK: ${U64.to_str(stack_height(m.game.board))}/20${if stack_height(m.game.board) >= 15 and !m.game.topped_out { " DANGER" } else { "" }}"
    4 => "  SCORE: ${U64.to_str(m.score)}"
    5 => "  BEST : ${U64.to_str(m.best_score)}"
    6 => "  LINES: ${U64.to_str(m.lines)}"
    7 => "  TURNS: ${U64.to_str(List.len(m.moves))}/${U64.to_str(max_moves)}"
    8 => "  STRK : ${U64.to_str(m.streak)} (best ${U64.to_str(m.best_clear_streak)})"
    9 => "  LVL  : ${U64.to_str(level_of(m.lines))} (${U64.to_str(10 - m.lines % 10)} lines to next)"
    10 => "  ATMP : #${U64.to_str(m.attempt)}"
    11 => "  GHST : ${U64.to_str(List.len(m.timeline.attempts))} archived"
    12 => "  GOAL : LVL ${U64.to_str(level_of(m.lines) + 1)} @ ${U64.to_str(level_of(m.lines) * 10)} lines"
    13 => if m.last_piece == "" { "  LAST : (none)" } else { "  LAST : ${m.last_piece} r${U64.to_str(m.last_landed)} c${U64.to_str(m.last_drop_col)}" }
    14 => if m.last_piece == "" { "" } else { "         +${U64.to_str(m.last_distance * 2)}d clr=${U64.to_str(m.last_cleared)}" }
    _ => ""
}

has_coord : List((U64, U64)), U64, U64 -> Bool
has_coord = |coords, tx, ty|
    List.any(coords, |pair| {
        (x, y) = pair
        x == tx and y == ty
    })

audit_view : Model -> Str
audit_view = |m| {
    replay_status = match Replay.play(m.seed, m.moves) {
        Ok(proof) => "VERIFIED (${U64.to_str(List.len(proof.turns))} turns, topped_out=${if proof.final.topped_out { "true" } else { "false" }})"
        Err(Replay.Failure.TooManyMoves) => "FAILED (TooManyMoves)"
        Err(Replay.Failure.InvalidAt(info)) => "FAILED (InvalidAt ${U64.to_str(info.index)})"
    }
    body = match Score.audit(m.seed, m.moves) {
        Err(_) => "Score.audit failed for current replay."
        Ok(detail) => {
            reconciled =
                detail.summary.points == m.score and
                detail.summary.lines == m.lines and
                detail.summary.turns == List.len(m.moves) and
                detail.best_clear_streak == m.best_clear_streak and
                detail.drop_points + detail.clear_points == detail.summary.points
            Str.join_with([
                "  points           : ${U64.to_str(detail.summary.points)}",
                "  drop_points      : ${U64.to_str(detail.drop_points)}",
                "  clear_points     : ${U64.to_str(detail.clear_points)}",
                "  lines            : ${U64.to_str(detail.summary.lines)}",
                "  turns            : ${U64.to_str(detail.summary.turns)}",
                "  singles          : ${U64.to_str(detail.singles)}",
                "  doubles          : ${U64.to_str(detail.doubles)}",
                "  triples          : ${U64.to_str(detail.triples)}",
                "  quads            : ${U64.to_str(detail.quads)}",
                "  best_clear_streak: ${U64.to_str(detail.best_clear_streak)}",
                "  reconciled       : ${if reconciled { "MATCH" } else { "MISMATCH" }}",
            ], "\n")
        }
    }
    Str.join_with([
        "TETROMINO WELL  SCORE AUDIT  seed=${U64.to_str(m.seed)}  #${U64.to_str(m.attempt)}",
        "Replay.play: ${replay_status}",
        body,
        "board | trace | graph | help | legend",
    ], "\n")
}

trace_view : Model -> Str
trace_view = |m| {
    tl = effective_timeline(m)
    dur = Overlay.duration_ticks(tl)
    samples = Overlay.sample_at(tl, dur)
    markers = Overlay.failure_markers(tl, dur)
    grid_rows = List.map_with_index(List.repeat(0.U8, well_height), |_, y| {
        row_label = if y < 10 { "0${U64.to_str(y)}" } else { U64.to_str(y) }
        cells = List.map_with_index(List.repeat(0.U8, well_width), |_, x| {
            ix = U64.to_i64_wrap(x)
            iy = U64.to_i64_wrap(y)
            is_fail = List.any(markers, |mk| mk.x == ix and mk.y == iy)
            if is_fail {
                "X"
            } else {
                hits = List.fold_with_index(tl.attempts, [], |acc, att, idx| {
                    if List.any(att.frames, |f| f.x == ix and f.y == iy) {
                        List.append(acc, idx)
                    } else {
                        acc
                    }
                })
                match List.len(hits) {
                    0 => "."
                    1 => U64.to_str(((List.get(hits, 0) ?? 0) % 9) + 1)
                    _ => "*"
                }
            }
        })
        "${row_label}|${Str.join_with(cells, "")}|"
    })
    sample_lines =
        if List.is_empty(samples) {
            ["  (no drop frames recorded yet)"]
        } else {
            List.map(samples, |s| {
                cause_part = if s.cause == "" { "" } else { " cause=${s.cause}" }
                "  ${s.attempt_id} [${Overlay.status_label(s.status)}] tick=${U64.to_str(s.tick)} col=${I64.to_str(s.x)} row=${I64.to_str(s.y)} ${s.state}${cause_part}"
            })
        }
    marker_lines =
        if List.is_empty(markers) {
            ["  (no top-out markers)"]
        } else {
            List.map(markers, |mk|
                "  ${mk.attempt_id} TOP_OUT tick=${U64.to_str(mk.tick)} col=${I64.to_str(mk.x)} row=${I64.to_str(mk.y)} (${mk.cause})"
            )
        }
    parts = List.concat(
        [
            "TETROMINO WELL  REPLAY OVERLAY (id.replay-overlay/v1)",
            "Attempts: ${U64.to_str(List.len(tl.attempts))} (archived ${U64.to_str(List.len(m.timeline.attempts))}/${U64.to_str(tl.max_attempts)})  Duration: ${U64.to_str(dur)} ticks",
            "  +----------+",
        ],
        List.concat(
            grid_rows,
            List.concat(
                ["  +----------+", "   0123456789  (1-9 attempt, * overlap, X top-out)", "Ghost Samples @ tick ${U64.to_str(dur)}:"],
                List.concat(
                    sample_lines,
                    List.concat(["Top-Out Markers:"], List.concat(marker_lines, ["board | audit | graph | help | legend"])),
                ),
            ),
        ),
    )
    Str.join_with(parts, "\n")
}

graph_view : Model -> Str
graph_view = |m|
    Str.join_with(
        List.concat(
            ["TETROMINO WELL  GRAPH TRIPLES (id.tetromino-well/v1)"],
            List.concat(graph_triples(m), ["board | audit | trace | help | legend"]),
        ),
        "\n",
    )

help_view : Model -> Str
help_view = |m|
    Str.join_with([
        "TETROMINO WELL  CONTROLS (seed=${U64.to_str(m.seed)})",
        "  left | a | h        Move cursor left (clamped at 0)",
        "  right | d | l | r   Move cursor right (clamped to piece width)",
        "  rot|cw|q|e|w|up     Rotate clockwise (clamps column)",
        "  ccw | z             Rotate counter-clockwise (clamps column)",
        "  drop|space|x|s|down Hard drop current piece at cursor",
        "  hint                Move cursor to safest simulated drop",
        "  pause | p | resume  Freeze / unfreeze the board",
        "  next                After top-out: archive & start seed+1",
        "  place <rot> <col>   Direct drop (rot: 0-3|spawn|right|reverse|left)",
        "  audit               Show Score.audit breakdown & Replay.play check",
        "  trace               Show multi-attempt ghost replay overlay",
        "  graph               Show id.tetromino-well/v1 graph triples",
        "  retry [seed]        Archive attempt to overlay & restart (keeps best)",
        "  reset               Reset board, best score, and overlay on same seed",
        "  seed <N>            Start fresh run with seed N",
        "  legend              Show ASCII well and overlay symbol legend",
        "  records             (stdio) Toggle canonical JSON export",
        "  board | play | back Return to the well view",
        "  Goal: clear lines, level up every 10, do not top out.",
        "  DANGER warns at stack 15/20; buttons: [< left] [> right]",
        "  [Rot rot] [CCW ccw] [Drop drop] [Hint hint] [Pause pause]",
    ], "\n")

legend_view : Model -> Str
legend_view = |_m|
    Str.join_with([
        "TETROMINO WELL  LEGEND",
        "  Well (20x10):",
        "    @  Active piece positioned at top-left spawn cursor",
        "    :  Projected hard-drop landing preview (ghost shadow)",
        "    #  Locked settled tetromino block",
        "    .  Empty cell",
        "  Overlay (trace):",
        "    1-9  Single attempt drop landing coordinate",
        "    *    Multiple attempts dropped at same (col, row)",
        "    X    Top-out failure marker",
        "  Goal/feedback:",
        "    Level up every 10 lines; DANGER at stack 15/20 or higher",
        "    hint simulates every facing/col and picks the safest drop",
        "  Scoring (no level multiplier):",
        "    Hard drop: 2 pts/row fallen",
        "    Line clear: 1=100, 2=300, 3=500, 4=800 pts",
        "board | audit | trace | graph | help",
    ], "\n")

# ---------------------------------------------------------------------------
# Graph Triples & Canonical JSON Records
# ---------------------------------------------------------------------------

graph_triples : Model -> List(Str)
graph_triples = |m| {
    run_id = "id.tetromino-well/v1:run:${U64.to_str(m.seed)}:a${U64.to_str(m.attempt)}"
    base = [
        "${run_id} has_seed ${U64.to_str(m.seed)}",
        "${run_id} has_score ${U64.to_str(m.score)}",
        "${run_id} has_best_score ${U64.to_str(m.best_score)}",
        "${run_id} cleared_lines ${U64.to_str(m.lines)}",
        "${run_id} played_turns ${U64.to_str(List.len(m.moves))}",
        "${run_id} best_clear_streak ${U64.to_str(m.best_clear_streak)}",
        "${run_id} has_status ${phase_name(m)}",
        "${run_id} has_level ${U64.to_str(level_of(m.lines))}",
        "${run_id} stack_height ${U64.to_str(stack_height(m.game.board))}",
    ]
    tl = effective_timeline(m)
    att_triples = List.map(tl.attempts, |att| {
        outcome = match att.outcome {
            Cleared => "cleared"
            Failed(info) => info.cause
        }
        "id.tetromino-well/v1:attempt:${att.attempt_id} has_outcome ${outcome}"
    })
    fail_triples = List.map(Overlay.failure_markers(tl, Overlay.duration_ticks(tl)), |mk|
        "id.tetromino-well/v1:top_out:${mk.attempt_id} at_pos ${I64.to_str(mk.x)},${I64.to_str(mk.y)}"
    )
    List.concat(base, List.concat(att_triples, fail_triples))
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    next_json = Str.join_with(List.map(TetGame.next_three(m.game), |k| quote_json(piece_name(k))), ",")
    triples_json = Str.join_with(List.map(graph_triples(m), quote_json), ",")
    overlay_json = Overlay.encode_json(effective_timeline(m))
    audit_json = encode_audit_json(m)
    phase = phase_name(m)
    summary = "Tetromino Well seed=${U64.to_str(m.seed)} #${U64.to_str(m.attempt)}: ${U64.to_str(m.score)} pts, ${U64.to_str(m.lines)} lines, ${U64.to_str(List.len(m.moves))} turns (${phase})"
    app_result = Str.join_with([
        "{\"app_id\":\"tetromino-well\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${U64.to_str(m.score)}",
        "\"outcome\":${quote_json(phase)}",
        "\"summary\":${quote_json(summary)}}",
    ], ",")
    cursor_json = "{\"facing\":${quote_json(facing_name(m.cursor_facing))},\"rot\":${U64.to_str(facing_index(m.cursor_facing))},\"column\":${U64.to_str(m.cursor_col)}}"
    Str.join_with([
        "{\"app_id\":\"tetromino-well\"",
        "\"seed\":${U64.to_str(m.seed)}",
        "\"attempt\":${U64.to_str(m.attempt)}",
        "\"score\":${U64.to_str(m.score)}",
        "\"best_score\":${U64.to_str(m.best_score)}",
        "\"lines\":${U64.to_str(m.lines)}",
        "\"level\":${U64.to_str(level_of(m.lines))}",
        "\"paused\":${if m.paused { "true" } else { "false" }}",
        "\"stack_height\":${U64.to_str(stack_height(m.game.board))}",
        "\"turns\":${U64.to_str(List.len(m.moves))}",
        "\"topped_out\":${if m.game.topped_out { "true" } else { "false" }}",
        "\"phase\":${quote_json(phase)}",
        "\"current_piece\":${quote_json(piece_name(m.game.current))}",
        "\"next_three\":[${next_json}]",
        "\"cursor\":${cursor_json}",
        "\"app_result\":${app_result}",
        "\"score_audit\":${audit_json}",
        "\"graph_records\":[${triples_json}]",
        "\"replay_trace\":${overlay_json}}",
    ], ",")
}

encode_audit_json : Model -> Str
encode_audit_json = |m| match Score.audit(m.seed, m.moves) {
    Ok(d) =>
        Str.join_with([
            "{\"points\":${U64.to_str(d.summary.points)}",
            "\"lines\":${U64.to_str(d.summary.lines)}",
            "\"turns\":${U64.to_str(d.summary.turns)}",
            "\"drop_points\":${U64.to_str(d.drop_points)}",
            "\"clear_points\":${U64.to_str(d.clear_points)}",
            "\"singles\":${U64.to_str(d.singles)}",
            "\"doubles\":${U64.to_str(d.doubles)}",
            "\"triples\":${U64.to_str(d.triples)}",
            "\"quads\":${U64.to_str(d.quads)}",
            "\"best_clear_streak\":${U64.to_str(d.best_clear_streak)}",
            "\"verified\":true}",
        ], ",")
    Err(_) =>
        "{\"points\":0,\"lines\":0,\"turns\":0,\"drop_points\":0,\"clear_points\":0,\"singles\":0,\"doubles\":0,\"triples\":0,\"quads\":0,\"best_clear_streak\":0,\"verified\":false}"
}

# ---------------------------------------------------------------------------
# Canonical Snapshot / Restore (TW1:<seed>:<rot@col,...>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    encoded_moves = List.map(m.moves, |mv| "${U64.to_str(facing_index(mv.facing))}@${U64.to_str(mv.column)}")
    "TW1:${U64.to_str(m.seed)}:${Str.join_with(encoded_moves, ",")}"
}

restore : Str -> Model
restore = |raw| {
    if List.len(Str.to_utf8(raw)) > 1536 {
        init(0)
    } else {
        match Str.split_on(raw, ":") {
            ["TW1", seed_str, moves_str] =>
                match (parse_u64_strict(seed_str), parse_moves(moves_str)) {
                    (Ok(seed), Ok(moves)) =>
                        match Replay.play(seed, moves) {
                            Err(_) => init(0)
                            Ok(_) => {
                                replayed = List.fold(moves, init(seed), |acc, mv| drop_at(acc, mv.facing, mv.column))
                                if snapshot(replayed) == raw {
                                    { ..replayed, notice: "Restored TW1 snapshot (${U64.to_str(List.len(replayed.moves))} turns)." }
                                } else {
                                    init(0)
                                }
                            }
                        }
                    _ => init(0)
                }
            _ => init(0)
        }
    }
}

parse_moves : Str -> Try(List(Replay.Move), [Invalid])
parse_moves = |raw| {
    if raw == "" {
        Ok([])
    } else {
        parts = Str.split_on(raw, ",")
        if List.len(parts) > max_moves {
            Err(Invalid)
        } else {
            List.fold(parts, Ok([]), |acc, entry| match acc {
                Err(_) => Err(Invalid)
                Ok(list) => match Str.split_on(entry, "@") {
                    [rot_str, col_str] =>
                        match (parse_u64_strict(rot_str), parse_u64_strict(col_str)) {
                            (Ok(rot), Ok(col)) =>
                                if col > 9 {
                                    Err(Invalid)
                                } else {
                                    match facing_from_index(rot) {
                                        Err(_) => Err(Invalid)
                                        Ok(facing) => {
                                            mv : Replay.Move
                                            mv = { facing, column: col }
                                            Ok(List.append(list, mv))
                                        }
                                    }
                                }
                            _ => Err(Invalid)
                        }
                    _ => Err(Invalid)
                }
            })
        }
    }
}

# ---------------------------------------------------------------------------
# String / Parsing Utilities
# ---------------------------------------------------------------------------

tokenize_lower : Str -> List(Str)
tokenize_lower = |raw| {
    lower = RocText.lowercase(Str.trim(raw))
    # Normalize tabs/newlines/CR to spaces before splitting.
    spaced = RocText.text_of(List.map(Str.to_utf8(lower), |b| if b == 9 or b == 10 or b == 13 { 32 } else { b }))
    List.keep_if(Str.split_on(spaced, " "), |tok| tok != "")
}

parse_u64_strict : Str -> Try(U64, [Invalid])
parse_u64_strict = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 {
        Err(Invalid)
    } else {
        res = List.fold(bytes, Ok(0.U64), |acc, b| match acc {
            Err(_) => Err(Invalid)
            Ok(n) =>
                if b < 48 or b > 57 {
                    Err(Invalid)
                } else {
                    digit = U8.to_u64(b - 48)
                    if n > (18446744073709551615 - digit) / 10 {
                        Err(Invalid)
                    } else {
                        Ok(n * 10 + digit)
                    }
                }
        })
        match res {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    RocText.text_of(List.append(escaped, 34))
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

# ---------------------------------------------------------------------------
# Test Equality Helpers (for nominal types without derived is_eq)
# ---------------------------------------------------------------------------

same_kind : PieceCells.Kind, PieceCells.Kind -> Bool
same_kind = |a, b| piece_name(a) == piece_name(b)

same_kinds : List(PieceCells.Kind), List(PieceCells.Kind) -> Bool
same_kinds = |a, b|
    List.len(a) == List.len(b) and
        List.all(List.map_with_index(a, |k, i| (k, i)), |pair| {
            (k, i) = pair
            match List.get(b, i) {
                Ok(other) => same_kind(k, other)
                Err(_) => Bool.False
            }
        })

same_move : Replay.Move, Replay.Move -> Bool
same_move = |a, b| facing_index(a.facing) == facing_index(b.facing) and a.column == b.column

same_moves : List(Replay.Move), List(Replay.Move) -> Bool
same_moves = |a, b|
    List.len(a) == List.len(b) and
        List.all(List.map_with_index(a, |mv, i| (mv, i)), |pair| {
            (mv, i) = pair
            match List.get(b, i) {
                Ok(other) => same_move(mv, other)
                Err(_) => Bool.False
            }
        })

same_game : TetGame.State, TetGame.State -> Bool
same_game = |a, b|
    Well.row_masks(a.board) == Well.row_masks(b.board) and
        same_kind(a.current, b.current) and
        same_kinds(a.queue, b.queue) and
        a.seed == b.seed and
        a.topped_out == b.topped_out

same_model : Model, Model -> Bool
same_model = |a, b|
    a.seed == b.seed and
        same_game(a.game, b.game) and
        same_moves(a.moves, b.moves) and
        facing_index(a.cursor_facing) == facing_index(b.cursor_facing) and
        a.cursor_col == b.cursor_col and
        a.attempt == b.attempt and
        a.best_score == b.best_score and
        a.score == b.score and
        a.lines == b.lines and
        a.streak == b.streak and
        a.best_clear_streak == b.best_clear_streak and
        a.last_cleared == b.last_cleared and
        a.last_distance == b.last_distance and
        a.last_landed == b.last_landed and
        a.last_drop_col == b.last_drop_col and
        a.last_piece == b.last_piece and
        List.len(a.current_frames) == List.len(b.current_frames) and
        List.len(a.timeline.attempts) == List.len(b.timeline.attempts) and
        a.inspect == b.inspect and
        a.notice == b.notice and
        a.paused == b.paused

# ---------------------------------------------------------------------------
# Tests (40 expect tests)
# ---------------------------------------------------------------------------

# 1. Initial state defaults
expect {
    s = init(0)
    s.seed == 0 and s.attempt == 1 and s.score == 0 and s.best_score == 0 and
        s.lines == 0 and List.len(s.moves) == 0 and s.cursor_col == 3 and
        facing_index(s.cursor_facing) == 0 and !s.game.topped_out and
        Well.row_masks(s.game.board) == List.repeat(0, 20)
}

# 2. Cursor left moves and clamps at 0
expect {
    s0 = init(0)
    s1 = update(s0, 1, "left")
    s2 = update(s1, 1, "a")
    s3 = update(s2, 1, "h")
    s4 = update(s3, 1, "left")
    s1.cursor_col == 2 and s2.cursor_col == 1 and s3.cursor_col == 0 and s4.cursor_col == 0 and update(s4, 1, "l").cursor_col == 1
}

# 3. Cursor right moves and clamps at piece width max column
expect {
    s0 = init(0)
    max_c = max_col_for(s0.game.current, PieceCells.Facing.Spawn)
    moved = List.fold(List.repeat(0, 12), s0, |acc, _| update(acc, 1, "right"))
    moved_d = update(moved, 1, "d")
    moved_r = update(moved_d, 1, "r")
    moved.cursor_col == max_c and moved_d.cursor_col == max_c and moved_r.cursor_col == max_c
}

# 4. Clockwise rotation aliases (rot, cw, q, e) cycle cleanly back to Spawn
expect {
    s0 = init(0)
    s1 = update(s0, 1, "rot")
    s2 = update(s1, 1, "cw")
    s3 = update(s2, 1, "q")
    s4 = update(s3, 1, "e")
    facing_index(s1.cursor_facing) == 1 and
        facing_index(s2.cursor_facing) == 2 and
        facing_index(s3.cursor_facing) == 3 and
        facing_index(s4.cursor_facing) == 0
}

# 5. Counter-clockwise rotation aliases (ccw, z) cycle cleanly
expect {
    s0 = init(0)
    s1 = update(s0, 1, "ccw")
    s2 = update(s1, 1, "z")
    facing_index(s1.cursor_facing) == 3 and facing_index(s2.cursor_facing) == 2
}

# 6. Rotating clamps cursor column inward when switching to wider facing
expect {
    # All non-O pieces have Left max_col=8 and Spawn max_col<=7; I has Spawn max_col=6.
    s0 = init(0)
    s_i = { ..s0, game: { ..s0.game, current: PieceCells.Kind.I }, cursor_facing: PieceCells.Facing.Left, cursor_col: 8 }
    rotated = update(s_i, 1, "rot")
    facing_index(rotated.cursor_facing) == 0 and rotated.cursor_col == 6
}

# 7. Hard drop via drop / space / " " / x advances turns and awards distance*2 points
expect {
    s0 = init(0)
    s1 = update(s0, 1, "drop")
    s2 = update(s1, 1, "space")
    s3 = update(s2, 1, " ")
    s4 = update(s3, 1, "x")
    List.len(s4.moves) == 4 and s1.score == s1.last_distance * 2 + clear_award(s1.last_cleared) and s4.score > 0
}

# 8. Direct deterministic place with numeric and named facings
expect {
    s0 = init(0)
    a = update(s0, 1, "place 0 2")
    b = update(s0, 1, "place spawn 2")
    c = update(s0, 1, "place right 3")
    d = update(s0, 1, "place 1 3")
    same_game(a.game, b.game) and a.score == b.score and same_game(c.game, d.game) and c.score == d.score
}

# 9. Invalid place syntax or out-of-bounds col refuses drop without altering state
expect {
    s0 = init(0)
    bad1 = update(s0, 1, "place 4 3")
    bad2 = update(s0, 1, "place 0 9")
    bad3 = update(s0, 1, "place foo 3")
    bad4 = update(s0, 1, "place 0")
    List.len(bad1.moves) == 0 and List.len(bad2.moves) == 0 and
        List.len(bad3.moves) == 0 and List.len(bad4.moves) == 0 and
        same_game(bad1.game, s0.game) and same_game(bad2.game, s0.game) and
        Str.contains(bad2.notice, "Invalid drop")
}

# 10. Unknown and empty commands leave game state untouched
expect {
    s0 = init(7)
    s1 = update(s0, 1, "   ")
    s2 = update(s0, 1, "foobar")
    same_model(s1, s0) and same_game(s2.game, s0.game) and s2.score == s0.score and Str.contains(s2.notice, "Unknown command")
}

# 11. Case-insensitive command handling
expect {
    s0 = init(0)
    a = update(update(s0, 1, "RIGHT"), 1, "ROT")
    b = update(update(s0, 1, "right"), 1, "rot")
    a.cursor_col == b.cursor_col and facing_index(a.cursor_facing) == facing_index(b.cursor_facing)
}

# 12. Score.audit reconciliation on a multi-drop sequence
expect {
    s = List.fold(["place 0 0", "place 0 3", "place 0 6", "place 1 2", "place 3 5"], init(12), |acc, cmd| update(acc, 1, cmd))
    match Score.audit(s.seed, s.moves) {
        Ok(d) =>
            d.summary.points == s.score and
            d.summary.lines == s.lines and
            d.summary.turns == List.len(s.moves) and
            d.best_clear_streak == s.best_clear_streak and
            d.drop_points + d.clear_points == d.summary.points
        Err(_) => Bool.False
    }
}

# 13. Replay.play exact agreement with live state
expect {
    s = List.fold(["place 0 0", "place 1 4", "place 2 6", "place 3 1", "drop", "drop"], init(3), |acc, cmd| update(acc, 1, cmd))
    match Replay.play(s.seed, s.moves) {
        Ok(proof) =>
            same_game(proof.final, s.game) and List.len(proof.turns) == List.len(s.moves)
        Err(_) => Bool.False
    }
}

# 14. Clear award formula matches Score.roc contract
expect clear_award(0) == 0 and clear_award(1) == 100 and clear_award(2) == 300 and clear_award(3) == 500 and clear_award(4) == 800

# 15. Line clear and streak tracking verified via a full-row scenario board + Score.audit
expect {
    # Build a board with bottom row almost full (all except cols 0..3 -> 0b1111110000 = 1008)
    rows = List.concat(List.repeat(0, 19), [1008])
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => {
            g0 = TetGame.start_on(0, board)
            g_i = { ..g0, current: PieceCells.Kind.I }
            s0 = { ..init(0), game: g_i, cursor_facing: PieceCells.Facing.Spawn, cursor_col: 0 }
            s1 = drop_at(s0, PieceCells.Facing.Spawn, 0)
            s1.lines == 1 and s1.last_cleared == 1 and s1.streak == 1 and
                s1.best_clear_streak == 1 and
                s1.score == s1.last_distance * 2 + 100
        }
    }
}

# 16. Streak increments on consecutive clears and resets on non-clearing drop
expect {
    rows = List.concat(List.repeat(0, 18), [1008, 1008])
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => {
            g0 = TetGame.start_on(0, board)
            g_i = { ..g0, current: PieceCells.Kind.I }
            s0 = { ..init(0), game: g_i }
            s1 = drop_at(s0, PieceCells.Facing.Spawn, 0)
            s1_i = { ..s1, game: { ..s1.game, current: PieceCells.Kind.I } }
            s2 = drop_at(s1_i, PieceCells.Facing.Spawn, 0)
            s3 = drop_at(s2, PieceCells.Facing.Spawn, 0)
            s1.streak == 1 and s2.streak == 2 and s2.best_clear_streak == 2 and
                s3.streak == 0 and s3.best_clear_streak == 2
        }
    }
}

# 17. Bag.draw yields 7 distinct pieces deterministically
expect {
    d1 = Bag.draw(0)
    d2 = Bag.draw(0)
    d3 = Bag.draw(d1.next_seed)
    List.len(d1.pieces) == 7 and same_kinds(d1.pieces, d2.pieces) and
        List.len(d3.pieces) == 7 and
        List.all([PieceCells.Kind.I, PieceCells.Kind.J, PieceCells.Kind.L, PieceCells.Kind.O, PieceCells.Kind.S, PieceCells.Kind.T, PieceCells.Kind.Z], |k|
            List.any(d1.pieces, |p| same_kind(p, k))
        )
}

# 18. Game.next_three crosses a 7-piece bag boundary cleanly without mutating state
expect {
    # After 5 drops, piece #6 is current and queue has 1 piece left (#7), so next_three pulls 2 from next bag.
    s5 = List.fold(["place 0 0", "place 0 3", "place 0 6", "place 0 0", "place 0 3"], init(5), |acc, cmd| update(acc, 1, cmd))
    p5 = TetGame.next_three(s5.game)
    next_bag5 = Bag.draw(s5.game.seed).pieces
    expected5 = List.take_first(List.concat(s5.game.queue, next_bag5), 3)
    # After 6 drops, queue is empty, so next_three pulls all 3 from next bag.
    s6 = update(s5, 1, "place 0 6")
    p6 = TetGame.next_three(s6.game)
    expected6 = List.take_first(Bag.draw(s6.game.seed).pieces, 3)
    List.len(s5.game.queue) == 1 and List.len(p5) == 3 and same_kinds(p5, expected5) and
        List.len(s6.game.queue) == 0 and List.len(p6) == 3 and same_kinds(p6, expected6)
}

# 19. Top-out achieved via repeated center drops sets topped_out and refuses more drops
expect {
    final = List.fold(List.repeat("drop", 25), init(0), |acc, cmd| update(acc, 1, cmd))
    after = update(final, 1, "drop")
    final.game.topped_out and same_game(after.game, final.game) and
        List.len(after.moves) == List.len(final.moves) and
        Str.contains(after.notice, "Game over")
}

# 20. retry archives current attempt into Overlay.Timeline and preserves best_score
expect {
    run1 = List.fold(["place 0 0", "place 0 3", "drop"], init(0), |acc, cmd| update(acc, 1, cmd))
    retried = update(run1, 1, "retry")
    retried.attempt == 2 and retried.score == 0 and retried.best_score == run1.score and
        List.len(retried.moves) == 0 and retried.seed == 0 and
        List.len(retried.timeline.attempts) == 1 and
        Str.contains(view(retried), "1 archived")
}

# 21. retry <new_seed> archives previous attempt, switches seed, and keeps best_score
expect {
    run1 = List.fold(["drop", "drop", "drop"], init(0), |acc, cmd| update(acc, 1, cmd))
    retried = update(run1, 1, "retry 42")
    retried.seed == 42 and retried.attempt == 2 and retried.best_score == run1.score and
        List.len(retried.timeline.attempts) == 1
}

# 22. retry after top-out archives Failed(top_out) marker in overlay
expect {
    topped = List.fold(List.repeat("drop", 25), init(0), |acc, cmd| update(acc, 1, cmd))
    retried = update(topped, 1, "retry")
    dur = Overlay.duration_ticks(retried.timeline)
    markers = Overlay.failure_markers(retried.timeline, dur)
    List.len(markers) == 1 and
        match List.get(markers, 0) {
            Ok(mk) => mk.cause == "top_out" and mk.attempt_id == "a1"
            Err(_) => Bool.False
        }
}

# 23. reset clears board, score, best_score, and overlay on current seed
expect {
    run1 = update(update(init(9), 1, "drop"), 1, "retry")
    r = update(run1, 1, "reset")
    same_model(r, init(9))
}

# 24. seed <N> starts fresh run on N; invalid seed leaves state unchanged
expect {
    s0 = init(0)
    s1 = update(s0, 1, "seed 123")
    bad = update(s1, 1, "seed nope")
    s1.seed == 123 and s1.score == 0 and bad.seed == 123 and Str.contains(bad.notice, "Usage:")
}

# 25. Multi-attempt ghost replay overlay trace view shows samples & markers
expect {
    r1 = List.fold(List.repeat("drop", 25), init(0), |acc, cmd| update(acc, 1, cmd))
    r2 = update(update(r1, 1, "retry"), 1, "drop")
    traced = update(r2, 1, "trace")
    txt = view(traced)
    Str.contains(txt, "id.replay-overlay/v1") and
        Str.contains(txt, "Attempts: 2") and
        Str.contains(txt, "a1 [failed]") and
        Str.contains(txt, "a2 [") and
        Str.contains(txt, "TOP_OUT") and
        Str.contains(txt, "X")
}

# 26. audit view displays Score.audit fields and MATCH
expect {
    s = update(update(init(0), 1, "place 0 1"), 1, "audit")
    txt = view(s)
    Str.contains(txt, "SCORE AUDIT") and
        Str.contains(txt, "Replay.play: VERIFIED") and
        Str.contains(txt, "drop_points") and
        Str.contains(txt, "best_clear_streak") and
        Str.contains(txt, "MATCH")
}

# 27. help, legend, and graph views render and board returns
expect {
    s0 = init(0)
    h = view(update(s0, 1, "help"))
    lg = view(update(s0, 1, "legend"))
    g = view(update(s0, 1, "graph"))
    b = view(update(update(s0, 1, "help"), 1, "board"))
    Str.contains(h, "CONTROLS") and Str.contains(lg, "LEGEND") and
        Str.contains(g, "id.tetromino-well/v1:") and Str.contains(b, "NEXT:")
}

# 28. ASCII 20x10 well view includes cursor preview (@), landing shadow (:), and locked (#)
expect {
    s0 = init(0)
    v0 = view(s0)
    s1 = update(s0, 1, "drop")
    v1 = view(s1)
    Str.contains(v0, "@") and Str.contains(v0, ":") and Str.contains(v0, "00|") and
        Str.contains(v0, "19|") and Str.contains(v1, "#") and layout(s1, 80, 24) == v1
}

# 29. records emits valid JSON (checked via RocJson.decode) with required schemas
expect {
    r1 = List.fold(["place 0 0", "place 0 3", "drop"], init(0), |acc, cmd| update(acc, 1, cmd))
    r2 = update(update(r1, 1, "retry"), 1, "drop")
    json = records(r2)
    valid = match RocJson.decode(json) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    valid and
        Str.contains(json, "\"app_result\"") and
        Str.contains(json, "\"result_kind\":\"score\"") and
        Str.contains(json, "\"score_audit\"") and
        Str.contains(json, "\"graph_records\"") and
        Str.contains(json, "id.tetromino-well/v1:") and
        Str.contains(json, "\"replay_trace\"") and
        Str.contains(json, "\"schema\":\"id.replay-overlay/v1\"")
}

# 30. wants emits valid JSON
expect match RocJson.decode(wants(init(0))) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

# 31. snapshot/restore TW1 round-trip on empty and multi-move runs
expect {
    s0 = init(0)
    s_moves = List.fold(["place 0 0", "place 1 4", "place 2 6", "place 3 1", "drop"], init(77), |acc, cmd| update(acc, 1, cmd))
    snap0 = snapshot(s0)
    snap_m = snapshot(s_moves)
    r0 = restore(snap0)
    rm = restore(snap_m)
    snap0 == "TW1:0:" and Str.starts_with(snap_m, "TW1:77:0@0,1@4,2@6,3@1,") and
        r0.seed == 0 and same_moves(r0.moves, []) and same_game(r0.game, s0.game) and
        rm.seed == 77 and same_moves(rm.moves, s_moves.moves) and
        same_game(rm.game, s_moves.game) and rm.score == s_moves.score and
        rm.lines == s_moves.lines and rm.best_clear_streak == s_moves.best_clear_streak and
        snapshot(rm) == snap_m
}

# 32. snapshot/restore malformed inputs safely fall back to init(0)
expect {
    bad_inputs = [
        "",
        "TW0:0:",
        "TW1:0",
        "TW1:00:",
        "TW1:abc:",
        "TW1:0:4@3",
        "TW1:0:0@9",
        "TW1:0:0@3,",
        "TW1:0:0@3,extra",
        "TW1:0:0@03",
        "garbage",
    ]
    List.all(bad_inputs, |raw| same_model(restore(raw), init(0)))
}

# 33. stdio_program "records" toggle returns JSON and gameplay move returns to board view
expect {
    m0 = (Game.stdio_program.init)(0)
    m1 = (Game.stdio_program.update)(m0, "drop")
    m2 = (Game.stdio_program.update)(m1, "records")
    m3 = (Game.stdio_program.update)(m2, "left")
    rec = (Game.stdio_program.view)(m2)
    valid = match RocJson.decode(rec) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    valid and Str.contains(rec, "\"app_result\"") and
        Str.contains((Game.stdio_program.view)(m3), "TETROMINO WELL")
}

# Lane QU: arcade mapping w/up rotate, s/down drop, h/l vim move.
expect {
    s0 = init(0)
    facing_index(update(s0, 1, "w").cursor_facing) == 1
        and facing_index(update(s0, 1, "up").cursor_facing) == 1
        and List.len(update(s0, 1, "s").moves) == 1
        and List.len(update(s0, 1, "down").moves) == 1
        and update(s0, 1, "h").cursor_col == 2
        and update(s0, 1, "l").cursor_col == 4
        and Str.contains(view(s0), "LVL")
}

# 35. Pause freezes move/rotate/drop; resume restores play; button row declared
expect {
    s0 = init(0)
    paused = update(s0, 1, "pause")
    frozen_drop = update(paused, 1, "drop")
    frozen_move = update(paused, 1, "left")
    resumed = update(paused, 1, "p")
    paused.paused and !resumed.paused and
        List.len(frozen_drop.moves) == 0 and frozen_move.cursor_col == s0.cursor_col and
        Str.contains(frozen_drop.notice, "Paused") and
        Str.contains(view(paused), "PAUSED") and Str.contains(view(paused), "[Resume pause]") and
        Str.contains(view(s0), "[< left] [> right] [Rot rot] [CCW ccw] [Drop drop] [Hint hint] [Pause pause]") and
        List.len(update(resumed, 1, "drop").moves) == 1
}

# 36. Hint simulates placements, moves only the cursor, and finds the clear
expect {
    rows = List.concat(List.repeat(0, 19), [1008])
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => {
            g0 = TetGame.start_on(0, board)
            s0 = { ..init(0), game: { ..g0, current: PieceCells.Kind.I }, cursor_facing: PieceCells.Facing.Right, cursor_col: 5 }
            hinted = update(s0, 1, "hint")
            dropped = update(hinted, 1, "drop")
            facing_index(hinted.cursor_facing) == 0 and hinted.cursor_col == 0 and
                List.len(hinted.moves) == 0 and hinted.score == 0 and
                same_game(hinted.game, s0.game) and Str.contains(hinted.notice, "Hint:") and
                dropped.lines == 1 and dropped.last_cleared == 1
        }
    }
}

# 37. DANGER feedback at stack 15/20; goal line instead on an empty well
expect {
    rows = List.concat(List.repeat(0, 5), List.repeat(1, 15))
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => {
            s = { ..init(0), game: TetGame.start_on(0, board) }
            stack_height(s.game.board) == 15 and
                Str.contains(view(s), "DANGER: stack 15/20") and
                Str.contains(view(init(0)), "Goal: clear lines") and
                !Str.contains(view(init(0)), "DANGER")
        }
    }
}

# 38. Level up: the 10th line crosses to level 2 with LEVEL UP feedback
expect {
    rows = List.concat(List.repeat(0, 19), [1008])
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => {
            g0 = TetGame.start_on(0, board)
            s0 = { ..init(0), game: { ..g0, current: PieceCells.Kind.I }, lines: 9 }
            s1 = drop_at(s0, PieceCells.Facing.Spawn, 0)
            level_of(0) == 1 and level_of(9) == 1 and level_of(10) == 2 and
                s1.lines == 10 and Str.contains(s1.notice, "LEVEL UP! Now level 2") and
                Str.contains(records(s1), "\"level\":2")
        }
    }
}

# 39. Play to completion: top-out locks the cursor, Next archives and restarts
expect {
    topped = List.fold(List.repeat("drop", 25), init(0), |acc, cmd| update(acc, 1, cmd))
    locked = update(topped, 1, "left")
    early_next = update(init(0), 1, "next")
    nxt = update(topped, 1, "next")
    topped.game.topped_out and locked.cursor_col == topped.cursor_col and
        Str.contains(view(topped), "GAME OVER - final score") and
        Str.contains(view(topped), "[Retry retry] [Next next]") and
        early_next.attempt == 1 and List.len(early_next.moves) == 0 and
        nxt.attempt == 2 and nxt.seed == 1 and nxt.score == 0 and
        List.len(nxt.moves) == 0 and nxt.best_score == topped.score and
        List.len(nxt.timeline.attempts) == 1 and !nxt.game.topped_out and
        List.len(update(nxt, 1, "drop").moves) == 1
}

# 40. Help lists the real aliases (vim/wasd) plus pause/hint/next
expect {
    h = view(update(init(0), 1, "help"))
    Str.contains(h, "left | a | h") and Str.contains(h, "right | d | l | r") and
        Str.contains(h, "w|up") and Str.contains(h, "s|down") and
        Str.contains(h, "pause | p | resume") and Str.contains(h, "hint") and
        Str.contains(h, "next")
}
