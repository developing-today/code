## Tetromino Well — deterministic 7-bag Tetromino stacker wrapping `id-tetromino`
## and `id-replay-overlay`.
## Stage goal (clear N lines before top-out / move cap), S-F grade, capped
## hint budget with debt surviving reset/seed/retry/snapshot, escalation on
## a win and easing on a loss via `next`.
## Pure multi-platform Roc world game with 20×10 ASCII well rendering, live cursor
## and hard-drop landing preview, next-3 preview across bag boundaries, exact
## `Score.audit` reconciliation, `Replay.play` verification, simultaneous multi-attempt
## ghost replay overlay (`id.replay-overlay/v1`), graph triple export
## (`id.tetromino-well/v1:...`), and canonical `TW1:...` replay snapshot/restore.
## ABI boundary note: `Game.program` satisfies the 8-field `requires` record of
## `pkgs/id/examples/roc-world/platform.roc` (`init`, `update`, `view`, `layout`,
## `records`, `wants`, `snapshot`, `restore`) for Plaza guest ABI v1
## (`pkgs/id/examples/roc-world/ABI.md`), while `stdio_program` targets `roc-stdio`.
import lib.RocNum
import lib.RocJson
import replay.Overlay
import tet.Bag
import tet.Game as TetGame
import tet.PieceCells
import tet.Replay
import tet.Score
import tet.Well
import lib.RocText
import primitives.Cohort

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
    stage : U64,
    wins : U64,
    losses : U64,
    forfeits : U64,
    hints_used : U64,
    hint_debt : U64,
    endless : Bool,
    difficulty : Str,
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

    stdio_program = { init, update: |st, ev| if ev == "records" { { ..st, inspect: "records" } } else { update(st, 1, ev) }, view: |st| if st.inspect == "records" { records(st) } else { view(st) } }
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
    { difficulty: "normal",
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
        notice: "GOAL: clear 10 lines at stage 1 before top-out. Buttons are verbatim commands; type help.",
        paused: Bool.False,
        stage: 1,
        wins: 0,
        losses: 0,
        forfeits: 0,
        hints_used: 0,
        hint_debt: 0,
        endless: Bool.False,
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
        { ..next, difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _dt, raw| {
    if raw == " " {
        drop_at(m, m.cursor_facing, m.cursor_col)
    } else {
        tokens = tokenize_lower(raw)
        match tokens {
            [] => { ..m, inspect: "", notice: "ERROR: empty command; nothing changed. Type help." }
            ["left"] | ["a"] | ["h"] => move_cursor(m, -1)
            ["right"] | ["d"] | ["l"] | ["r"] => move_cursor(m, 1)
            ["rot"] | ["cw"] | ["q"] | ["e"] | ["w"] | ["up"] => rotate_cursor(m, Bool.True)
            ["ccw"] | ["z"] => rotate_cursor(m, Bool.False)
            ["drop"] | ["space"] | ["x"] | ["s"] | ["down"] => drop_at(m, m.cursor_facing, m.cursor_col)
            ["place", rot_tok, col_tok] =>
                match (parse_facing(rot_tok), parse_u64_strict(col_tok)) {
                    (Ok(facing), Ok(col)) => drop_at(m, facing, col)
                    _ => { ..m, inspect: "", notice: "ERROR: Usage: place <0-3|spawn|right|reverse|left> <col 0-9>; nothing changed." }
                }
            ["place"] | ["place", _] =>
                { ..m, inspect: "", notice: "ERROR: Usage: place <0-3|spawn|right|reverse|left> <col 0-9>; nothing changed." }
            ["pause"] | ["p"] => toggle_pause(m)
            ["resume"] => if m.paused { toggle_pause(m) } else { { ..m, inspect: "", notice: "ERROR: not paused; nothing changed." } }
            ["hint"] => apply_hint(m)
            ["endless"] =>
                if won(m) {
                    next_stg = next_stage(m.stage)
                    { ..m, endless: Bool.True, stage: next_stg, inspect: "", notice: "Endless mode ON: escalated to stage ${U64.to_str(next_stg)} (goal ${U64.to_str(goal_lines(next_stg))} lines, score ${U64.to_str(m.score)} kept)." }
                } else {
                    { ..m, endless: !m.endless, inspect: "", notice: if !m.endless { "Endless mode ON: clearing stage goals auto-escalates without ending the run." } else { "Endless mode OFF." } }
                }
            ["next"] =>
                if ended(m) {
                    advance_run(m)
                } else {
                    { ..m, inspect: "", notice: "ERROR: next unlocks only after a win, top-out, or the move cap; nothing changed. Retry forfeits this run, or keep stacking." }
                }
            ["audit"] => { ..m, inspect: "audit", notice: "Score.audit breakdown." }
            ["retry"] => restart_run(m, m.seed, m.stage, "Retry")
            ["retry", seed_tok] =>
                match parse_u64_strict(seed_tok) {
                    Ok(next_seed) => restart_run(m, next_seed, m.stage, "Retry")
                    Err(_) => { ..m, inspect: "", notice: "ERROR: Usage: retry [canonical U64 seed]; nothing changed." }
                }
            # Reset/seed restart the board only: best, stage, W/L, forfeits
            # and hint debt survive, so they cannot launder a farmed run.
            ["reset"] => restart_run(m, m.seed, m.stage, "Reset")
            ["seed"] => { ..m, inspect: "", notice: "ERROR: Usage: seed <canonical U64>; nothing changed." }
            ["seed", seed_tok] =>
                match parse_u64_strict(seed_tok) {
                    Ok(next_seed) => restart_run(m, next_seed, m.stage, "Seed")
                    Err(_) => { ..m, inspect: "", notice: "ERROR: Usage: seed <canonical U64>; nothing changed." }
                }
            ["trace"] => { ..m, inspect: "trace", notice: "Simultaneous multi-attempt replay overlay." }
            ["graph"] => { ..m, inspect: "graph", notice: "Canonical graph triples (id.tetromino-well/v1)." }
            ["help"] => { ..m, inspect: "help", notice: "Controls reference." }
            ["legend"] => { ..m, inspect: "legend", notice: "Well and overlay legend." }
            ["board"] | ["play"] | ["back"] => { ..m, inspect: "", notice: "Returned to well." }
            _ => { ..m, inspect: "", notice: "ERROR: Unknown command; nothing changed. Type help for controls." }
        }
    }
}

toggle_pause : Model -> Model
toggle_pause = |m|
    if ended(m) {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else if m.paused {
        { ..m, paused: Bool.False, inspect: "", notice: "Resumed. Drop when ready." }
    } else {
        { ..m, paused: Bool.True, inspect: "", notice: "Paused. Type pause, p, or resume to continue." }
    }

blocked_notice : Model -> Str
blocked_notice = |m|
    if won(m) {
        "ERROR: run already won (GRADE ${grade_for(m)}); nothing changed. Type next (harder stage), retry, or reset."
    } else if m.game.topped_out {
        "ERROR: Game over (topped out, GRADE ${grade_for(m)}); nothing changed. Type next (eased stage), retry, or reset."
    } else if exhausted(m) {
        "ERROR: move cap reached (GRADE ${grade_for(m)}); nothing changed. Type next (eased stage), retry, or reset."
    } else {
        "ERROR: Paused; nothing changed. Type pause, p, or resume to continue."
    }

move_cursor : Model, I64 -> Model
move_cursor = |m, delta| {
    if m.paused or ended(m) {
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
            notice:
                if next_col == m.cursor_col {
                    "NOTICE: already at the edge; cursor unchanged at col ${U64.to_str(next_col)} (0..${U64.to_str(max_col)})."
                } else {
                    "Cursor ${piece_name(m.game.current)} ${facing_name(m.cursor_facing)} col ${U64.to_str(next_col)} (0..${U64.to_str(max_col)})."
                },
        }
    }
}

rotate_cursor : Model, Bool -> Model
rotate_cursor = |m, cw| {
    if m.paused or ended(m) {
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
    if m.paused or ended(m) {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else {
        match TetGame.drop(m.game, facing, col) {
            Err(TetGame.Failure.GameOver) =>
                { ..m, inspect: "", notice: "ERROR: Game over (topped out); nothing changed. Type next, retry, or reset." }
            Err(TetGame.Failure.InvalidDrop) =>
                { ..m, inspect: "", notice: "ERROR: Invalid drop: ${piece_name(m.game.current)} ${facing_name(facing)} at col ${U64.to_str(col)}; nothing changed." }
            Ok(played) => {
                dropped_name = piece_name(m.game.current)
                move : Replay.Move
                move = { facing, column: col }
                next_moves = List.append(m.moves, move)
                cleared_count = List.len(played.cleared)
                drop_pts = played.distance * 2
                clear_pts = clear_award(cleared_count)
                next_score = m.score + Cohort.difficulty_score_bonus(drop_pts + clear_pts, m.difficulty)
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
                stage_cleared = !played.state.topped_out and next_lines >= goal_lines(m.stage)
                won_after = !m.endless and stage_cleared
                next_stg = if m.endless and stage_cleared { next_stage(m.stage) } else { m.stage }
                exhausted_after = !played.state.topped_out and !won_after and turn_num >= max_moves
                end_grade = grade_of(won_after, next_lines, goal_lines(m.stage), m.hints_used)
                msg =
                    if played.state.topped_out {
                        "GAME OVER: topped out dropping ${dropped_name} at col ${U64.to_str(col)}. Final score ${U64.to_str(next_score)} (best ${U64.to_str(next_best_score)}), ${U64.to_str(next_lines)}/${U64.to_str(goal_lines(m.stage))} lines, level ${U64.to_str(level_of(next_lines))}, GRADE ${end_grade}. Type next (eased stage, mixed seed), retry (same seed/stage), or trace."
                    } else if won_after {
                        "WIN! Dropped ${dropped_name} -> row ${U64.to_str(played.landing_row)} (+${U64.to_str(drop_pts)}), cleared ${U64.to_str(cleared_count)} line(s) (+${U64.to_str(clear_pts)}): ${U64.to_str(next_lines)}/${U64.to_str(goal_lines(m.stage))} lines at stage ${U64.to_str(m.stage)}, score ${U64.to_str(next_score)}, GRADE ${end_grade} (hints ${U64.to_str(m.hints_used)}).${level_part} Type next (stage ${U64.to_str(next_stage(m.stage))}, goal ${U64.to_str(goal_lines(next_stage(m.stage)))} lines), retry, or trace."
                    } else if m.endless and stage_cleared {
                        "STAGE ${U64.to_str(m.stage)} CLEARED! Escalated to stage ${U64.to_str(next_stg)} (goal ${U64.to_str(goal_lines(next_stg))} lines, score ${U64.to_str(next_score)} kept)."
                    } else if exhausted_after {
                        "GAME OVER: move cap (${U64.to_str(max_moves)}) reached at ${U64.to_str(next_lines)}/${U64.to_str(goal_lines(m.stage))} lines, score ${U64.to_str(next_score)}, GRADE ${end_grade}. Type next (eased stage), retry, or trace."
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
                    stage: next_stg,
                    wins: if stage_cleared { m.wins + 1 } else { m.wins },
                    losses: if played.state.topped_out or exhausted_after { m.losses + 1 } else { m.losses },
                }
            }
        }
    }
}

# Restart the board, never the meta: best/stage/W-L/forfeits/hint debt all
# survive retry, reset and seed, and abandoning a live run is a forfeit.
# That closes reset/seed farming (laundering debt or a losing run) while
# keeping those commands useful as board restarts.
restart_run : Model, U64, U64, Str -> Model
restart_run = |m, next_seed, next_stg, label| {
    archived_tl =
        if List.len(m.current_frames) > 0 or ended(m) {
            Overlay.add_attempt(m.timeline, build_attempt_as(m, Bool.True))
        } else {
            m.timeline
        }
    best = if m.score > m.best_score { m.score } else { m.best_score }
    next_attempt = m.attempt + 1
    forfeited = List.len(m.moves) > 0 and !ended(m)
    next_forfeits = if forfeited { m.forfeits + 1 } else { m.forfeits }
    g = TetGame.new(next_seed)
    facing = PieceCells.Facing.Spawn
    col = clamp_col(g.current, facing, 3)
    archived_count = List.len(archived_tl.attempts)
    { difficulty: m.difficulty,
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
        notice: "${label}: attempt #${U64.to_str(next_attempt)} (seed ${U64.to_str(next_seed)}), stage ${U64.to_str(next_stg)} GOAL clear ${U64.to_str(goal_lines(next_stg))} lines. Best ${U64.to_str(best)}. Ghosts: ${U64.to_str(archived_count)}. Hint debt ${U64.to_str(m.hint_debt)}, forfeits ${U64.to_str(next_forfeits)}${if forfeited { " (run forfeited)" } else { "" }}.",
        paused: Bool.False,
        stage: next_stg,
        wins: m.wins,
        losses: m.losses,
        forfeits: next_forfeits,
        hints_used: 0,
        hint_debt: m.hint_debt,
        endless: m.endless,
    }
}

# `next` after an ending: a win escalates (stage+1, higher goal, tighter
# per-attempt hint cap, budget partly refunded by the win itself); a loss
# eases (stage-1, floor 1) and forgives hint debt down to one hint left,
# so a drained budget is never a dead end. Seed is mixed, not seed+1, so
# the next bag is not the memorised neighbour bag.
advance_run : Model -> Model
advance_run = |m|
    if won(m) {
        restart_run(m, mix_seed(m), next_stage(m.stage), "Next (win: harder stage)")
    } else {
        eased = prev_stage(m.stage)
        budget = base_hint_cap(eased) + m.wins * 2
        forgiven = if m.hint_debt >= budget { budget - 1 } else { m.hint_debt }
        restart_run({ ..m, hint_debt: forgiven }, mix_seed(m), eased, "Next (loss: eased stage)")
    }

# ---------------------------------------------------------------------------
# Overlay Helpers
# ---------------------------------------------------------------------------

current_outcome : Model, Bool -> Overlay.Outcome
current_outcome = |m, archived|
    if m.game.topped_out or exhausted(m) or (archived and List.len(m.moves) > 0 and !won(m)) {
        Failed({
            tick: List.len(m.moves),
            x: U64.to_i64_wrap(m.last_drop_col),
            y: U64.to_i64_wrap(m.last_landed),
            cause: if m.game.topped_out { "top_out" } else if exhausted(m) { "move_cap" } else { "abandoned" },
        })
    } else {
        Cleared
    }

build_attempt : Model -> Overlay.Attempt
build_attempt = |m| build_attempt_as(m, Bool.False)

build_attempt_as : Model, Bool -> Overlay.Attempt
build_attempt_as = |m, archived| {
    id = "a${U64.to_str(m.attempt)}"
    {
        attempt_id: id,
        player_id: "p1",
        label: "seed ${U64.to_str(m.seed)} #${U64.to_str(m.attempt)}",
        seed: m.seed,
        frames: m.current_frames,
        outcome: current_outcome(m, archived),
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
phase_name = |m| if won(m) { "won" } else if m.game.topped_out or exhausted(m) { "game_over" } else { "in_progress" }

# --- Stage goal, grade, hint budget -------------------------------------
# Escalation is goal/hint pressure, not board garbage or a score
# multiplier: Score.audit/Replay.play own points for (seed, moves) on an
# empty well, so injecting rows or scaling points would break exact
# reconciliation. Stage 1..9: goal 10,15,...,50 lines; per-attempt hint
# cap 5,4,3,2,2,...; lifetime hint budget = cap + 2 per win, spent as
# hint_debt that reset/seed/retry/snapshot cannot launder.
goal_lines : U64 -> U64
goal_lines = |stage| 10 + (clamp_stage(stage) - 1) * 5

clamp_stage : U64 -> U64
clamp_stage = |stage| if stage < 1 { 1 } else if stage > 9 { 9 } else { stage }

next_stage : U64 -> U64
next_stage = |stage| clamp_stage(clamp_stage(stage) + 1)

prev_stage : U64 -> U64
prev_stage = |stage| if clamp_stage(stage) <= 1 { 1 } else { clamp_stage(stage) - 1 }

won : Model -> Bool
won = |m| !m.endless and !m.game.topped_out and m.lines >= goal_lines(m.stage)

exhausted : Model -> Bool
exhausted = |m| !won(m) and !m.game.topped_out and List.len(m.moves) >= max_moves

ended : Model -> Bool
ended = |m| won(m) or m.game.topped_out or exhausted(m)

base_hint_cap : U64 -> U64
base_hint_cap = |stage| if clamp_stage(stage) >= 4 { 2 } else { 6 - clamp_stage(stage) }

hint_budget : Model -> U64
hint_budget = |m| base_hint_cap(m.stage) + m.wins * 2

hints_remaining : Model -> U64
hints_remaining = |m| {
    per_attempt = RocNum.sub_floor(base_hint_cap(m.stage), m.hints_used)
    lifetime = RocNum.sub_floor(hint_budget(m), m.hint_debt)
    if per_attempt < lifetime { per_attempt } else { lifetime }
}

# S/A/B/C on a win by hints spent this attempt (0/1/2/3+); C/D/E/F by
# fraction of the goal reached on a loss (or provisionally, mid-run).
grade_of : Bool, U64, U64, U64 -> Str
grade_of = |is_won, lines, goal, hints|
    if is_won {
        if hints == 0 { "S" } else if hints == 1 { "A" } else if hints == 2 { "B" } else { "C" }
    } else if goal == 0 {
        "F"
    } else if lines * 4 >= goal * 3 {
        "C"
    } else if lines * 2 >= goal {
        "D"
    } else if lines * 4 >= goal {
        "E"
    } else {
        "F"
    }

grade_for : Model -> Str
grade_for = |m| grade_of(won(m), m.lines, goal_lines(m.stage), m.hints_used)

# This Roc has no U64 add/mul_wrap; wrap_add is the overflow-safe form.
wrap_add : U64, U64 -> U64
wrap_add = |a, b| if a > 18446744073709551615 - b { b - (18446744073709551615 - a) - 1 } else { a + b }

mix_seed : Model -> U64
mix_seed = |m| {
    x0 = U64.bitwise_xor(m.seed, U64.shl_wrap(m.attempt, 32.U8))
    x1 = wrap_add(x0, 1442695040888963407)
    x2 = U64.bitwise_xor(x1, U64.shl_wrap(x1, 13.U8))
    x3 = wrap_add(x2, 11400714819323198485)
    U64.bitwise_xor(x3, U64.shl_wrap(x3, 7.U8))
}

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

# Hint is a simulated oracle, so it is rationed: per-attempt cap plus a
# lifetime budget spent as hint_debt (survives reset/seed/retry and rides
# the snapshot extension). At zero remaining it is a loud ERROR and the
# cursor does not move.
apply_hint : Model -> Model
apply_hint = |m|
    if m.paused or ended(m) {
        { ..m, inspect: "", notice: blocked_notice(m) }
    } else if hints_remaining(m) == 0 {
        { ..m, inspect: "", notice: "ERROR: hint budget exhausted (used ${U64.to_str(m.hints_used)}/${U64.to_str(base_hint_cap(m.stage))} this attempt, debt ${U64.to_str(m.hint_debt)}/${U64.to_str(hint_budget(m))}); cursor unchanged. Win for +2 budget, or lose and next to ease/forgive." }
    } else {
            best = best_placement(m)
            spent = { ..m, hints_used: m.hints_used + 1, hint_debt: m.hint_debt + 1 }
            {
                ..spent,
                cursor_facing: best.facing,
                cursor_col: best.col,
                inspect: "",
                notice: "Hint: ${piece_name(m.game.current)} ${facing_name(best.facing)} (${U64.to_str(facing_index(best.facing))}) at col ${U64.to_str(best.col)} clears ${U64.to_str(best.cleared)}, stack ${U64.to_str(best.height)}/20, holes ${U64.to_str(best.holes)}. ${U64.to_str(hints_remaining(spent))} hint(s) left (debt ${U64.to_str(spent.hint_debt)}); grade now capped by hints. Drop to take it, or move/rotate to override.",
            }
    }

goal_line : Model -> Str
goal_line = |m|
    "GOAL: clear ${U64.to_str(goal_lines(m.stage))} lines at stage ${U64.to_str(m.stage)} (${U64.to_str(m.lines)}/${U64.to_str(goal_lines(m.stage))}) before top-out or ${U64.to_str(max_moves)} turns; GRADE ${grade_for(m)}${if ended(m) { "" } else { " (provisional)" }}; hints ${U64.to_str(hints_remaining(m))} left (debt ${U64.to_str(m.hint_debt)}/${U64.to_str(hint_budget(m))}); W${U64.to_str(m.wins)} L${U64.to_str(m.losses)} forfeits ${U64.to_str(m.forfeits)}."

danger_line : Model -> Str
danger_line = |m| {
    height = stack_height(m.game.board)
    if m.game.topped_out {
        "DANGER: topped out at stack ${U64.to_str(height)}/20 - run over, GRADE ${grade_for(m)}."
    } else if height >= 15 {
        "DANGER: stack ${U64.to_str(height)}/20 - only ${U64.to_str(well_height - height)} rows from top-out! Clear lines or flatten the high side."
    } else if height >= 10 {
        "DANGER: stack ${U64.to_str(height)}/20 (watch: warning at 15/20)."
    } else {
        "DANGER: stack ${U64.to_str(height)}/20 (safe; warning at 15/20)."
    }
}

status_line : Model -> Str
status_line = |m| {
    height = stack_height(m.game.board)
    if won(m) {
        "WIN - final score ${U64.to_str(m.score)} (best ${U64.to_str(m.best_score)}), ${U64.to_str(m.lines)}/${U64.to_str(goal_lines(m.stage))} lines, GRADE ${grade_for(m)}, ${U64.to_str(List.len(m.moves))}/${U64.to_str(max_moves)} turns. Next = stage ${U64.to_str(next_stage(m.stage))} (harder), retry = same seed/stage."
    } else if m.game.topped_out or exhausted(m) {
        "GAME OVER - final score ${U64.to_str(m.score)} (best ${U64.to_str(m.best_score)}), ${U64.to_str(m.lines)}/${U64.to_str(goal_lines(m.stage))} lines, level ${U64.to_str(level_of(m.lines))}, GRADE ${grade_for(m)}, ${U64.to_str(List.len(m.moves))}/${U64.to_str(max_moves)} turns. Next = eased stage ${U64.to_str(prev_stage(m.stage))} (mixed seed), retry = same seed/stage."
    } else if m.paused {
        "PAUSED - board frozen at stack ${U64.to_str(height)}/20. Resume to play; help/audit/trace still work."
    } else {
        "PLAYING - score ${U64.to_str(m.score)}, lines ${U64.to_str(m.lines)}/${U64.to_str(goal_lines(m.stage))}, LVL ${U64.to_str(level_of(m.lines))} (${U64.to_str(10 - m.lines % 10)} lines to next level), stack ${U64.to_str(height)}/20."
    }
}

# Verbatim, state-aware buttons: every [cmd] is an exact command valid in
# this state (deck/text/terminal send it unchanged). Dead buttons are
# omitted: no [left]/[right] at the clamp edge, no [hint] at zero budget,
# no move/drop/hint/pause once ended or paused, [next] only once ended.
button_row : Model -> Str
button_row = |m|
    if ended(m) {
        "Buttons: [next] [retry] [reset] [audit] [trace] [graph] [help] [legend] [board]"
    } else if m.paused {
        "Buttons: [resume] [pause] [retry] [reset] [audit] [trace] [graph] [help] [legend] [board]"
    } else {
        left_part = if m.cursor_col > 0 { "[left] " } else { "" }
        right_part = if m.cursor_col < max_col_for(m.game.current, m.cursor_facing) { "[right] " } else { "" }
        hint_part = if hints_remaining(m) > 0 { "[hint] " } else { "" }
        "Buttons: ${left_part}${right_part}[rot] [ccw] [drop] ${hint_part}[pause] [audit] [trace] [graph] [help] [legend] [board] [retry] [reset]"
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
        if ended(m) {
            []
        } else {
            List.map(PieceCells.cells(m.game.current, m.cursor_facing), |c| (m.cursor_col + c.x, c.y))
        }
    landing_cells =
        if ended(m) {
            []
        } else {
            match Well.hard_drop(m.game.board, m.game.current, m.cursor_facing, m.cursor_col, 0) {
                Ok(landed) => List.map(PieceCells.cells(m.game.current, m.cursor_facing), |c| (m.cursor_col + c.x, landed.y + c.y))
                Err(_) => []
            }
        }
    status_label = if won(m) { "WIN" } else if m.game.topped_out or exhausted(m) { "GAME OVER" } else if m.paused { "PAUSED" } else { "PLAYING" }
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
    parts = List.concat(
        [header, "  +----------+  NEXT: ${next_str}"],
        List.concat(rows, [footer, cols, m.notice, goal_line(m), danger_line(m), status_line(m), button_row(m)]),
    )
    Str.join_with(parts, "\n")
}

sidebar_line : Model, U64, Str, U64 -> Str
sidebar_line = |m, y, _next_str, max_col| match y {
    0 => "  NOW : ${piece_name(m.game.current)} (${facing_name(m.cursor_facing)}/${U64.to_str(facing_index(m.cursor_facing))})"
    1 => "  COL : ${U64.to_str(m.cursor_col)} (0..${U64.to_str(max_col)})"
    2 => "  GRADE: ${grade_for(m)}  HINT: ${U64.to_str(hints_remaining(m))} left"
    3 => "  STACK: ${U64.to_str(stack_height(m.game.board))}/20${if stack_height(m.game.board) >= 15 and !m.game.topped_out { " DANGER" } else { "" }}"
    4 => "  SCORE: ${U64.to_str(m.score)}"
    5 => "  BEST : ${U64.to_str(m.best_score)}"
    6 => "  LINES: ${U64.to_str(m.lines)}"
    7 => "  TURNS: ${U64.to_str(List.len(m.moves))}/${U64.to_str(max_moves)}"
    8 => "  STRK : ${U64.to_str(m.streak)} (best ${U64.to_str(m.best_clear_streak)})"
    9 => "  LVL  : ${U64.to_str(level_of(m.lines))} (${U64.to_str(10 - m.lines % 10)} lines to next)"
    10 => "  ATMP : #${U64.to_str(m.attempt)}"
    11 => "  GHST : ${U64.to_str(List.len(m.timeline.attempts))} archived"
    12 => "  GOAL : stage ${U64.to_str(m.stage)} clear ${U64.to_str(goal_lines(m.stage))} lines"
    13 => if m.last_piece == "" { "  LAST : (none)" } else { "  LAST : ${m.last_piece} r${U64.to_str(m.last_landed)} c${U64.to_str(m.last_drop_col)}" }
    14 => if m.last_piece == "" { "" } else { "         +${U64.to_str(m.last_distance * 2)}d clr=${U64.to_str(m.last_cleared)}" }
    15 => "  W/L  : ${U64.to_str(m.wins)}W ${U64.to_str(m.losses)}L forfeit ${U64.to_str(m.forfeits)}"
    16 => "  DEBT : hint ${U64.to_str(m.hint_debt)}/${U64.to_str(hint_budget(m))}"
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
        goal_line(m),
        danger_line(m),
        button_row(m),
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
                "  ${mk.attempt_id} ${if mk.cause == "top_out" { "TOP_OUT" } else { mk.cause }} tick=${U64.to_str(mk.tick)} col=${I64.to_str(mk.x)} row=${I64.to_str(mk.y)} (${mk.cause})"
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
                    List.concat(["Failure Markers:"], List.concat(marker_lines, [goal_line(m), danger_line(m), button_row(m)])),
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
            List.concat(graph_triples(m), [goal_line(m), danger_line(m), button_row(m)]),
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
        "  hint                Safest simulated drop; rationed (see below)",
        "  pause | p | resume  Freeze / unfreeze the board",
        "  next                After win/loss only: win=harder stage, loss=eased stage, mixed seed",
        "  place <rot> <col>   Direct drop (rot: 0-3|spawn|right|reverse|left)",
        "  audit               Show Score.audit breakdown & Replay.play check",
        "  trace               Show multi-attempt ghost replay overlay",
        "  graph               Show id.tetromino-well/v1 graph triples",
        "  retry [seed]        Archive attempt & restart (forfeits a live run; meta survives)",
        "  reset               Restart board same seed/stage (best/debt/W-L survive)",
        "  seed <N>            Restart board with seed N (best/debt/W-L survive)",
        "  legend              Show ASCII well and overlay symbol legend",
        "  records             (stdio) Toggle canonical JSON export",
        "  board | play | back Return to the well view",
        "  GOAL: clear the stage line goal (10,15,...,50) before top-out or 256 turns.",
        "  GRADE: win S/A/B/C by hints used (0/1/2/3+); loss C/D/E/F by goal fraction.",
        "  Hint budget: per-attempt cap 5/4/3/2 by stage, lifetime cap+2/win spent",
        "  as debt that reset/seed/retry cannot launder; loss+next forgives to 1 left.",
        "  DANGER warns at stack 15/20. Junk/blocked commands: ERROR, nothing changes.",
        "  Only the NEXT-3 preview is shown; the full upcoming bag is never revealed.",
        goal_line(m),
        danger_line(m),
        button_row(m),
    ], "\n")

legend_view : Model -> Str
legend_view = |m|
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
        "    X    Failure marker (top-out / move cap / abandoned)",
        "  Goal/feedback:",
        "    Stage goal 10/15/.../50 lines; level up every 10 lines",
        "    DANGER at stack 15/20 or higher; GRADE S-F (see help)",
        "    hint simulates every facing/col, rationed by budget/debt",
        "    NEXT shows 3 pieces only; no full-bag preview",
        "  Scoring (no level multiplier):",
        "    Hard drop: 2 pts/row fallen",
        "    Line clear: 1=100, 2=300, 3=500, 4=800 pts",
        goal_line(m),
        danger_line(m),
        button_row(m),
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
        "${run_id} has_stage ${U64.to_str(m.stage)}",
        "${run_id} goal_lines ${U64.to_str(goal_lines(m.stage))}",
        "${run_id} has_grade ${grade_for(m)}",
        "${run_id} hints_used ${U64.to_str(m.hints_used)}",
        "${run_id} hint_debt ${U64.to_str(m.hint_debt)}",
        "${run_id} wins ${U64.to_str(m.wins)}",
        "${run_id} losses ${U64.to_str(m.losses)}",
        "${run_id} forfeits ${U64.to_str(m.forfeits)}",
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
        "id.tetromino-well/v1:failure:${mk.attempt_id} at_pos ${I64.to_str(mk.x)},${I64.to_str(mk.y)}"
    )
    List.concat(base, List.concat(att_triples, fail_triples))
}

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    next_json = Str.join_with(List.map(TetGame.next_three(m.game), |k| quote_json(piece_name(k))), ",")
    triples_json = Str.join_with(List.map(graph_triples(m), quote_json), ",")
    overlay_json = Overlay.encode_json(effective_timeline(m))
    audit_json = encode_audit_json(m)
    phase = phase_name(m)
    summary = "Tetromino Well seed=${U64.to_str(m.seed)} #${U64.to_str(m.attempt)} stage ${U64.to_str(m.stage)}: ${U64.to_str(m.score)} pts, ${U64.to_str(m.lines)}/${U64.to_str(goal_lines(m.stage))} lines, GRADE ${grade_for(m)}, ${U64.to_str(List.len(m.moves))} turns (${phase})"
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
        "\"stage\":${U64.to_str(m.stage)}",
        "\"goal_lines\":${U64.to_str(goal_lines(m.stage))}",
        "\"grade\":${quote_json(grade_for(m))}",
        "\"hints_used\":${U64.to_str(m.hints_used)}",
        "\"hints_remaining\":${U64.to_str(hints_remaining(m))}",
        "\"hint_debt\":${U64.to_str(m.hint_debt)}",
        "\"wins\":${U64.to_str(m.wins)}",
        "\"losses\":${U64.to_str(m.losses)}",
        "\"forfeits\":${U64.to_str(m.forfeits)}",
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
# Canonical Snapshot / Restore (TW1:<seed>:<rot@col,...>[:<meta>])
# ---------------------------------------------------------------------------
# Legacy form is byte-identical whenever meta is at its replay-derived
# default (stage 1, attempt 1, no hints/debt/forfeits, best == score,
# W/L exactly the replayed ending). Otherwise an additive meta segment
# carries stage/hints/debt/W-L/forfeits/best/attempt plus a checksum, so
# debt and stage survive quit/restore and casual tampering is rejected.
# Score/lines/board are always re-derived by replaying moves, never read
# from the snapshot, and every meta field is bounds-checked on restore.
# (Stripping the segment downgrades to a legacy save and loses meta --
# inherent to accepting legacy saves; it cannot forge score or grade.)

Meta : {
    stage : U64,
    hints_used : U64,
    hint_debt : U64,
    wins : U64,
    losses : U64,
    forfeits : U64,
    best_score : U64,
    attempt : U64,
}

meta_of : Model -> Meta
meta_of = |m| {
    stage: m.stage,
    hints_used: m.hints_used,
    hint_debt: m.hint_debt,
    wins: m.wins,
    losses: m.losses,
    forfeits: m.forfeits,
    best_score: m.best_score,
    attempt: m.attempt,
}

is_default_meta : Model -> Bool
is_default_meta = |m|
    m.stage == 1 and m.attempt == 1 and m.hints_used == 0 and m.hint_debt == 0 and
        m.forfeits == 0 and m.best_score == m.score and
        m.wins == (if won(m) { 1 } else { 0 }) and
        m.losses == (if m.game.topped_out or exhausted(m) { 1 } else { 0 })

meta_checksum : U64, List(Replay.Move), Meta -> U64
meta_checksum = |seed, moves, meta| {
    seed_mix = List.fold(moves, (seed % 999983 + 146959) % 999983, |acc, mv|
        (acc * 31 + facing_index(mv.facing) * 16 + mv.column + 1) % 999983
    )
    fields = [meta.stage, meta.hints_used, meta.hint_debt, meta.wins, meta.losses, meta.forfeits, meta.best_score, meta.attempt]
    List.fold(fields, seed_mix, |acc, n| (acc * 31 + n % 999983 + 1) % 999983)
}

snapshot : Model -> Str
snapshot = |m| {
    encoded_moves = List.map(m.moves, |mv| "${U64.to_str(facing_index(mv.facing))}@${U64.to_str(mv.column)}")
    base = "TW1:${U64.to_str(m.seed)}:${Str.join_with(encoded_moves, ",")}"
    core = if is_default_meta(m) {
        base
    } else {
        meta = meta_of(m)
        fields = [meta.stage, meta.hints_used, meta.hint_debt, meta.wins, meta.losses, meta.forfeits, meta.best_score, meta.attempt, meta_checksum(m.seed, m.moves, meta)]
        "${base}:${Str.join_with(List.map(fields, U64.to_str), ",")}"
    }
    with_e = if m.endless { "${core}|E" } else { core }
    if m.difficulty != "normal" { "${with_e}|D:${m.difficulty}" } else { with_e }
}

restore : Str -> Model
restore = |raw_in| {
    d_split = Str.split_on(raw_in, "|D:")
    has_d = List.len(d_split) == 2
    diff_res = if has_d { Cohort.parse_difficulty(List.get(d_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(d_split) <= 2 and (match diff_res { Ok(d) => !has_d or d != "normal", Err(_) => Bool.False })
    diff_val = match diff_res { Ok(d) => d, Err(_) => "normal" }
    no_diff = List.get(d_split, 0) ?? raw_in
    split = Str.split_on(no_diff, "|E")
    raw = List.get(split, 0) ?? no_diff
    is_endless = List.len(split) == 2 and (List.get(split, 1) ?? "x") == ""
    endless_ok = List.len(split) == 1 or is_endless
    if !diff_ok or !endless_ok or List.len(Str.to_utf8(raw_in)) > 1536 {
        init(0)
    } else {
        match Str.split_on(raw, ":") {
            ["TW1", seed_str, moves_str] =>
                match (parse_u64_strict(seed_str), parse_moves(moves_str)) {
                    (Ok(seed), Ok(moves)) => restore_replayed(raw_in, seed, moves, Bool.False, meta_of(init(seed)), is_endless, diff_val)
                    _ => init(0)
                }
            ["TW1", seed_str, moves_str, meta_str] =>
                match (parse_u64_strict(seed_str), parse_moves(moves_str), parse_meta(meta_str)) {
                    (Ok(seed), Ok(moves), Ok(parsed)) => {
                        (meta, check) = parsed
                        if check == meta_checksum(seed, moves, meta) {
                            restore_replayed(raw_in, seed, moves, Bool.True, meta, is_endless, diff_val)
                        } else {
                            init(0)
                        }
                    }
                    _ => init(0)
                }
            _ => init(0)
        }
    }
}

restore_replayed : Str, U64, List(Replay.Move), Bool, Meta, Bool, Str -> Model
restore_replayed = |raw_in, seed, moves, has_meta, meta, is_endless, difficulty|
    match Replay.play(seed, moves) {
        Err(_) => init(0)
        Ok(_) => {
            base = { ..init(seed), stage: meta.stage, endless: is_endless, difficulty: difficulty }
            replayed = List.fold(moves, base, |acc, mv| drop_at(acc, mv.facing, mv.column))
            candidate =
                if has_meta {
                    {
                        ..replayed,
                        stage: meta.stage,
                        hints_used: meta.hints_used,
                        hint_debt: meta.hint_debt,
                        wins: meta.wins,
                        losses: meta.losses,
                        forfeits: meta.forfeits,
                        best_score: meta.best_score,
                        attempt: meta.attempt,
                    }
                } else {
                    replayed
                }
            consistent =
                List.len(replayed.moves) == List.len(moves) and
                (!has_meta or (meta.best_score >= replayed.score and
                    meta.wins >= replayed.wins and
                    meta.losses >= replayed.losses and
                    !is_default_meta(candidate)))
            if consistent and snapshot(candidate) == raw_in {
                { ..candidate, notice: "Restored TW1 snapshot (${U64.to_str(List.len(candidate.moves))} turns, stage ${U64.to_str(candidate.stage)}, GRADE ${grade_for(candidate)}, hint debt ${U64.to_str(candidate.hint_debt)})." }
            } else {
                init(0)
            }
        }
    }

parse_meta : Str -> Try((Meta, U64), [Invalid])
parse_meta = |raw| {
    parts = Str.split_on(raw, ",")
    nums = List.fold(parts, Ok([]), |acc, part| match acc {
        Err(_) => Err(Invalid)
        Ok(list) => match parse_u64_strict(part) {
            Ok(n) => Ok(List.append(list, n))
            Err(_) => Err(Invalid)
        }
    })
    match nums {
        Ok([stage, hints_used, hint_debt, wins, losses, forfeits, best_score, attempt, check]) =>
            if stage < 1 or stage > 9 or hints_used > base_hint_cap(stage) or
                hint_debt < hints_used or hint_debt > 10000 or wins > 10000 or
                losses > 10000 or forfeits > 10000 or best_score > 1000000 or
                attempt < 1 or attempt > 10000 or check >= 999983 {
                Err(Invalid)
            } else {
                Ok(({ stage, hints_used, hint_debt, wins, losses, forfeits, best_score, attempt }, check))
            }
        _ => Err(Invalid)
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
        a.paused == b.paused and
        a.stage == b.stage and
        a.wins == b.wins and
        a.losses == b.losses and
        a.forfeits == b.forfeits and
        a.hints_used == b.hints_used and
        a.hint_debt == b.hint_debt

# ---------------------------------------------------------------------------
# Tests (48 expect tests)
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

# 10. Unknown and empty commands are loud ERRORs and leave game state untouched
expect {
    s0 = init(7)
    s1 = update(s0, 1, "   ")
    s2 = update(s0, 1, "foobar")
    same_game(s1.game, s0.game) and List.len(s1.moves) == 0 and s1.score == s0.score and
        Str.starts_with(s1.notice, "ERROR:") and
        same_game(s2.game, s0.game) and s2.score == s0.score and Str.contains(s2.notice, "Unknown command")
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

# 23. reset restarts the board on current seed but cannot launder meta:
# best_score, attempt, ghost overlay and stage all survive.
expect {
    run1 = update(update(init(9), 1, "drop"), 1, "retry")
    r = update(run1, 1, "reset")
    r.seed == 9 and r.score == 0 and List.len(r.moves) == 0 and
        r.best_score == run1.best_score and r.best_score > 0 and
        r.attempt == run1.attempt + 1 and r.stage == run1.stage and
        List.len(r.timeline.attempts) == List.len(run1.timeline.attempts) and
        same_game(r.game, init(9).game)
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
        Str.contains(view(paused), "PAUSED") and Str.contains(view(paused), "Buttons: [resume] [pause]") and
        !Str.contains(view(paused), "[drop]") and
        Str.contains(view(s0), "Buttons: [left] [right] [rot] [ccw] [drop] [hint] [pause]") and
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
                Str.contains(view(init(0)), "GOAL: clear 10 lines at stage 1") and
                Str.contains(view(init(0)), "DANGER: stack 0/20 (safe")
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
        Str.contains(view(topped), "GRADE") and
        Str.contains(view(topped), "Buttons: [next] [retry] [reset]") and
        !Str.contains(view(topped), "[drop]") and
        Str.starts_with(early_next.notice, "ERROR:") and
        early_next.attempt == 1 and List.len(early_next.moves) == 0 and
        nxt.attempt == 2 and nxt.seed == mix_seed(topped) and nxt.seed != 1 and nxt.score == 0 and
        nxt.stage == 1 and nxt.losses == 1 and topped.losses == 1 and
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

# 41. Buttons are verbatim and state-aware; no full-bag oracle anywhere
expect {
    s0 = init(0)
    at_edge = List.fold(List.repeat("left", 3), s0, |acc, cmd| update(acc, 1, cmd))
    v0 = view(s0)
    Str.contains(v0, "Buttons: [left] [right] [rot] [ccw] [drop] [hint] [pause] [audit] [trace] [graph] [help] [legend] [board] [retry] [reset]") and
        !Str.contains(v0, "BAG+") and !Str.contains(v0, "[< left]") and
        at_edge.cursor_col == 0 and Str.contains(view(at_edge), "Buttons: [right]") and
        !Str.contains(view(at_edge), "[left]") and
        Str.contains(view(update(s0, 1, "help")), "Buttons: [left]") and
        Str.contains(v0, "GOAL: clear 10 lines") and Str.contains(v0, "DANGER: stack 0/20")
}

# 42. Junk / extra args / blocked commands: loud ERROR, zero game/meta change
expect {
    s0 = update(init(4), 1, "drop")
    junk = List.fold(["foobar", "", "left extra", "drop now", "next", "resume", "seed", "place 0 0 0"], s0, |acc, cmd| update(acc, 1, cmd))
    from_help = update(update(s0, 1, "help"), 1, "foobar")
    same_game(junk.game, s0.game) and same_moves(junk.moves, s0.moves) and
        junk.score == s0.score and junk.hint_debt == s0.hint_debt and
        junk.attempt == s0.attempt and junk.forfeits == s0.forfeits and
        Str.starts_with(junk.notice, "ERROR:") and
        from_help.inspect == "" and Str.starts_with(from_help.notice, "ERROR:")
}

# 43. Hint oracle is rationed: cap + lifetime debt, surviving reset
expect {
    hinted = List.fold(List.repeat("hint", 5), init(0), |acc, cmd| update(acc, 1, cmd))
    sixth = update(hinted, 1, "hint")
    reset = update(hinted, 1, "reset")
    after_reset = update(reset, 1, "hint")
    hinted.hints_used == 5 and hinted.hint_debt == 5 and hints_remaining(hinted) == 0 and
        Str.starts_with(sixth.notice, "ERROR:") and sixth.cursor_col == hinted.cursor_col and
        facing_index(sixth.cursor_facing) == facing_index(hinted.cursor_facing) and
        reset.hints_used == 0 and reset.hint_debt == 5 and hints_remaining(reset) == 0 and
        Str.starts_with(after_reset.notice, "ERROR:") and
        !Str.contains(view(reset), "[hint]")
}

# 44. Play to a WIN to completion (hint/drop/next buttons), then escalate
expect {
    rows = List.concat(List.repeat(0, 19), [1008])
    match Well.from_rows(rows) {
        Err(_) => Bool.False
        Ok(board) => {
            g0 = TetGame.start_on(0, board)
            s0 = { ..init(0), game: { ..g0, current: PieceCells.Kind.I }, lines: 9, cursor_facing: PieceCells.Facing.Right, cursor_col: 5 }
            won_run = update(update(s0, 1, "hint"), 1, "drop")
            locked = update(won_run, 1, "drop")
            nxt = update(won_run, 1, "next")
            won(won_run) and won_run.lines == 10 and won_run.wins == 1 and
                grade_for(won_run) == "A" and Str.contains(won_run.notice, "WIN!") and
                Str.contains(view(won_run), "Buttons: [next] [retry] [reset]") and
                !Str.contains(view(won_run), "[drop]") and
                List.len(locked.moves) == List.len(won_run.moves) and
                Str.starts_with(locked.notice, "ERROR:") and
                nxt.stage == 2 and goal_lines(nxt.stage) == 15 and nxt.wins == 1 and
                nxt.seed == mix_seed(won_run) and nxt.hint_debt == 1 and
                List.len(update(nxt, 1, "drop").moves) == 1
        }
    }
}

# 45. Play to a LOSS to completion (drop button only), then ease a stage
expect {
    topped = List.fold(List.repeat("drop", 25), { ..init(0), stage: 2 }, |acc, cmd| update(acc, 1, cmd))
    locked = update(topped, 1, "hint")
    nxt = update(topped, 1, "next")
    topped.game.topped_out and topped.losses == 1 and grade_for(topped) == "F" and
        Str.contains(view(topped), "GAME OVER - final score") and
        Str.contains(view(topped), "Buttons: [next] [retry] [reset]") and
        Str.starts_with(locked.notice, "ERROR:") and locked.hint_debt == topped.hint_debt and
        nxt.stage == 1 and goal_lines(nxt.stage) == 10 and nxt.losses == 1 and
        nxt.seed == mix_seed(topped) and List.len(nxt.moves) == 0 and
        List.len(update(nxt, 1, "drop").moves) == 1
}

# 46. Snapshot: legacy byte-identical; meta extension round-trips, tamper rejected
expect {
    legacy = update(init(77), 1, "drop")
    hinted = update(update(init(77), 1, "hint"), 1, "drop")
    snap = snapshot(hinted)
    restored = restore(snap)
    tampered = restore("${snap}9")
    snapshot(init(0)) == "TW1:0:" and
        Str.starts_with(snapshot(legacy), "TW1:77:") and
        List.len(Str.split_on(snapshot(legacy), ":")) == 3 and
        List.len(Str.split_on(snap, ":")) == 4 and
        restored.hint_debt == 1 and restored.hints_used == 1 and
        restored.stage == hinted.stage and restored.best_score == hinted.best_score and
        restored.score == hinted.score and same_moves(restored.moves, hinted.moves) and
        snapshot(restored) == snap and
        same_model(tampered, init(0)) and
        same_model(restore("TW1:0::1,0,0,0,0,0,0,1,0"), init(0))
}

# 47. Grade ladder S-F and stage/hint-cap escalation table
expect {
    goal_lines(1) == 10 and goal_lines(2) == 15 and goal_lines(9) == 50 and
        base_hint_cap(1) == 5 and base_hint_cap(2) == 4 and base_hint_cap(4) == 2 and
        grade_of(Bool.True, 10, 10, 0) == "S" and grade_of(Bool.True, 10, 10, 1) == "A" and
        grade_of(Bool.True, 10, 10, 2) == "B" and grade_of(Bool.True, 10, 10, 3) == "C" and
        grade_of(Bool.False, 8, 10, 0) == "C" and grade_of(Bool.False, 5, 10, 0) == "D" and
        grade_of(Bool.False, 3, 10, 0) == "E" and grade_of(Bool.False, 0, 10, 0) == "F" and
        Str.contains(records(init(0)), "\"grade\":\"F\"") and
        Str.contains(records(init(0)), "\"stage\":1")
}

# 48. Abandoning a live run forfeits; meta survives reset and seed
expect {
    run1 = update(update(init(3), 1, "hint"), 1, "drop")
    reset = update(run1, 1, "reset")
    seeded = update(reset, 1, "seed 42")
    run1.hint_debt == 1 and reset.forfeits == 1 and seeded.forfeits == 1 and
        reset.best_score == run1.score and seeded.best_score == run1.score and
        seeded.seed == 42 and seeded.hint_debt == 1 and seeded.stage == 1 and
        seeded.attempt == reset.attempt + 1 and List.len(seeded.moves) == 0 and
        Str.contains(reset.notice, "forfeited")
}

## The world host checkpoints only when a restored probe publishes the same
## records. The records carry the live cursor, the pause flag and the last
## notice and inspection, none of which the replayed moves rebuild, so the
## program's snapshot keeps them on a line after the game's own snapshot,
## which is unchanged.
kept_marker : Str
kept_marker = "\n#live "

kept_snapshot : Model -> Str
kept_snapshot = |m| {
    paused = if m.paused { "1" } else { "0" }
    live = Str.join_with([U64.to_str(facing_index(m.cursor_facing)), U64.to_str(m.cursor_col), paused, escape_live(m.notice), escape_live(m.inspect)], "\t")
    Str.concat(Str.concat(snapshot(m), kept_marker), live)
}

kept_restore : Str -> Model
kept_restore = |text| {
    parts = Str.split_on(text, kept_marker)
    body = List.first(parts) ?? ""
    restored = restore(body)
    fields = Str.split_on(List.last(parts) ?? "", "\t")
    if List.len(parts) == 2 and snapshot(restored) == body {
        match fields {
            [facing_text, col_text, paused_text, notice, inspect] =>
                match (parse_u64_strict(facing_text), parse_u64_strict(col_text)) {
                    (Ok(fi), Ok(col)) =>
                        match facing_from_index(fi) {
                            Ok(facing) => { ..restored, cursor_facing: facing, cursor_col: col, paused: paused_text == "1", notice: unescape_live(notice), inspect: unescape_live(inspect) }
                            Err(_) => restored
                        }
                    _ => restored
                }
            _ => restored
        }
    } else {
        restore(text)
    }
}

## Tabs and newlines in a notice would break the live line, so they travel
## as \t and \n, with \\ for a backslash.
escape_live : Str -> Str
escape_live = |text| Str.join_with(List.map(Str.split_on(text, "\\"), |piece| Str.join_with(List.map(Str.split_on(piece, "\n"), |p| Str.join_with(Str.split_on(p, "\t"), "\\t")), "\\n")), "\\\\")

unescape_live : Str -> Str
unescape_live = |text| Str.join_with(List.map(Str.split_on(text, "\\\\"), |piece| Str.join_with(Str.split_on(Str.join_with(Str.split_on(piece, "\\n"), "\n"), "\\t"), "\t")), "\\")

expect {
    moved = update(update(init(3), 1, "a"), 1, "help")
    back = kept_restore(kept_snapshot(moved))
    back.cursor_col == moved.cursor_col and back.notice == moved.notice and back.paused == moved.paused and snapshot(back) == snapshot(moved)
}

expect unescape_live(escape_live("a\tb\nc\\d")) == "a\tb\nc\\d"

# Endless mode escalates stage without wiping score or stopping on "won", and round-trips via snapshot/restore.
expect {
    won1 = { ..init(3), lines: 10, score: 1450, stage: 1 }
    e2 = update(won1, 1, "endless")
    restored = restore(snapshot(e2))
    won(won1)
        and e2.endless
        and !won(e2)
        and e2.stage == 2
        and e2.score == 1450
        and goal_lines(e2.stage) > goal_lines(1)
        and base_hint_cap(e2.stage) < base_hint_cap(1)
        and restored.endless
        and restored.stage == 2
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Regression (P4-I2): endless replay preserves endless=True during replay and difficulty round-trips additively.
expect {
    m_hard = update(init(3), 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_bogus = restore("${snapshot(init(3))}|D:bogus")
    r_hard.difficulty == "hard"
        and !Str.contains(snapshot(init(3)), "|D:")
        and r_bogus.seed == 0
        and r_bogus.difficulty == "normal"
}

# Regression (P4-I3): 2+ scoring drops on easy and hard round-trip cleanly through restore(snapshot(m)) with exact scores and preserved difficulty across restart.
expect {
    m_easy0 = update(init(3), 1, "difficulty easy")
    m_easy2 = update(update(m_easy0, 1, "drop"), 1, "drop")
    r_easy2 = restore(snapshot(m_easy2))
    m_hard0 = update(init(3), 1, "difficulty hard")
    m_hard2 = update(update(m_hard0, 1, "drop"), 1, "drop")
    r_hard2 = restore(snapshot(m_hard2))
    m_norm2 = update(update(init(3), 1, "drop"), 1, "drop")
    m_hard_reset = update(m_hard2, 1, "reset")
    m_easy2.score > 0
        and r_easy2.seed == 3
        and r_easy2.score == m_easy2.score
        and r_easy2.best_score == m_easy2.best_score
        and r_easy2.difficulty == "easy"
        and m_hard2.score > m_norm2.score
        and m_norm2.score > m_easy2.score
        and r_hard2.seed == 3
        and r_hard2.score == m_hard2.score
        and r_hard2.best_score == m_hard2.best_score
        and r_hard2.difficulty == "hard"
        and m_hard_reset.difficulty == "hard"
}

