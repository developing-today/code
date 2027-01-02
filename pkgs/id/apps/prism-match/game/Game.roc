import prism.Runs
import prism.Turn
import prism.Cascade
import prism.Refill
import prism.Round
import prism.Hint
import prism.Shuffle
import prism.Checkpoint
import lib.RocText
import primitives.Cohort

## Deterministic 6x6 match-3 cascade puzzle for all 8 pure-Roc platforms.
## Integrates all eight modules of id-prism-match: Runs, Turn, Cascade,
## Refill, Round, Hint, Shuffle, and Checkpoint.

UndoFrame : {
    board : List(U8),
    rng : U64,
    score : U64,
    stage : U64,
    stage_score : U64,
    moves_left : U64,
    best_combo : U64,
    last_combo : U64,
    last_points : U64,
    total_cleared : U64,
    total_waves : U64,
    shuffles : U64,
    pending : Bool,
    cursor_r : U64,
    cursor_c : U64,
    selected : Bool,
    sel_r : U64,
    sel_c : U64,
    hint_active : Bool,
    hint_from : U64,
    hint_to : U64,
    phase : Str,
}

Model : {
    difficulty : Str,
    seed : U64,
    rng : U64,
    board : List(U8),
    score : U64,
    stage : U64,
    stage_score : U64,
    moves_left : U64,
    best_combo : U64,
    last_combo : U64,
    last_points : U64,
    total_cleared : U64,
    total_waves : U64,
    shuffles : U64,
    undos : U64,
    hints_left : U64,
    undos_left : U64,
    debt : U64,
    pending : Bool,
    cursor_r : U64,
    cursor_c : U64,
    selected : Bool,
    sel_r : U64,
    sel_c : U64,
    hint_active : Bool,
    hint_from : U64,
    hint_to : U64,
    phase : Str,
    notice : Str,
    inspect : Str,
    undo_stack : List(UndoFrame),
    command_log : List(Str),
    practice : Bool,
    last_next_key : U64,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Stage Progression
# ---------------------------------------------------------------------------

board_cols : U64
board_cols = 6

board_rows : U64
board_rows = 6

board_len : U64
board_len = 36

bounds : Runs.Bounds
bounds = { columns: board_cols, rows: board_rows }

max_wave_budget : U64
max_wave_budget = 16

max_shuffle_budget : U64
max_shuffle_budget = 16

max_command_log : U64
max_command_log = 1200

max_undo_stack : U64
max_undo_stack = 32

seed_mod : U64
seed_mod = 1000000

move_bonus_points : U64
move_bonus_points = 25

# Hint/undo economy: capped per stage AND paid as point debt deducted from
# future wave/bonus points. Debt and spent allowances are never restored by
# undo and survive `next`/retry, so hint/undo/next loops cannot farm them;
# only a fresh run (reset/seed/load, score back to stage 1) clears debt.
hint_cost_points : U64
hint_cost_points = 15

undo_cost_points : U64
undo_cost_points = 20

hints_per_stage : U64
hints_per_stage = 3

undos_per_stage : U64
undos_per_stage = 3

stage_target : U64 -> U64
stage_target = |stage| {
    if stage <= 1 {
        150
    } else if stage == 2 {
        260
    } else if stage == 3 {
        400
    } else if stage == 4 {
        560
    } else if stage == 5 {
        750
    } else {
        750 + (stage - 5) * 220
    }
}

stage_moves : U64 -> U64
stage_moves = |stage| {
    if stage <= 1 {
        12
    } else if stage == 2 {
        11
    } else if stage == 3 {
        10
    } else if stage == 4 {
        9
    } else if stage == 5 {
        8
    } else {
        drop = (stage - 5) / 2
        if drop >= 2 { 6 } else { 8 - drop }
    }
}


# Grade feedback: live pace grade while playing, final letter at a terminal
# phase. S needs a clear with at least half the move budget unspent; a near
# miss (>=90% of target) grades D, anything else out of moves grades F.
# Loaded checkpoint boards are practice and ungraded (grade P).
grade_letter : Model -> Str
grade_letter = |m| {
    target = stage_target(m.stage)
    budget = stage_moves(m.stage)
    if m.practice {
        "P"
    } else if m.phase == "stage_clear" {
        if m.moves_left * 2 >= budget {
            "S"
        } else if m.moves_left * 10 >= budget * 3 {
            "A"
        } else if m.moves_left * 20 >= budget * 3 {
            "B"
        } else {
            "C"
        }
    } else if m.phase == "out_of_moves" {
        if m.stage_score * 10 >= target * 9 { "D" } else { "F" }
    } else {
        used = if m.moves_left >= budget { 0 } else { budget - m.moves_left }
        if used == 0 {
            "-"
        } else if m.stage_score * budget * 5 >= target * used * 6 {
            "S"
        } else if m.stage_score * budget >= target * used {
            "A"
        } else if m.stage_score * budget * 4 >= target * used * 3 {
            "B"
        } else if m.stage_score * budget * 2 >= target * used {
            "C"
        } else {
            "D"
        }
    }
}

grade_line : Model -> Str
grade_line = |m| {
    budget = stage_moves(m.stage)
    s_needs = (budget + 1) / 2
    if m.practice {
        "Grade: PRACTICE (loaded board, ungraded; reset/seed = graded run)"
    } else if m.phase == "stage_clear" {
        champ = if m.stage >= 5 { " CHAMPION" } else { "" }
        "Grade: ${grade_letter(m)} clear${champ} | [Next] escalates the goal"
    } else if m.phase == "out_of_moves" {
        "Grade: ${grade_letter(m)} | ${m.stage_score.to_str()}/${stage_target(m.stage).to_str()} pts; [Next] retries"
    } else {
        "Grade: ${grade_letter(m)} pace | S clear needs ${s_needs.to_str()}+ moves left"
    }
}

# ---------------------------------------------------------------------------
# Tile & Coordinate Helpers
# ---------------------------------------------------------------------------

cell_index : U64, U64 -> U64
cell_index = |r, c| r * board_cols + c

cell_row : U64 -> U64
cell_row = |idx| idx / board_cols

cell_col : U64 -> U64
cell_col = |idx| idx % board_cols

coord_str : U64 -> Str
coord_str = |idx| "(${cell_row(idx).to_str()},${cell_col(idx).to_str()})"

tile_glyph : U8 -> Str
tile_glyph = |tile| {
    if tile == 1 {
        "R"
    } else if tile == 2 {
        "A"
    } else if tile == 3 {
        "E"
    } else if tile == 4 {
        "C"
    } else if tile == 5 {
        "V"
    } else if tile == 6 {
        "P"
    } else {
        "."
    }
}

tile_at : List(U8), U64, U64 -> U8
tile_at = |board, r, c| List.get(board, cell_index(r, c)) ?? 0

is_pending_board : List(U8) -> Bool
is_pending_board = |board| match Runs.matched(bounds, board) {
    Ok(cells) => List.len(cells) > 0
    Err(_) => Bool.False
}

legal_move_count : List(U8) -> U64
legal_move_count = |board| match Hint.all(bounds, board) {
    Ok(moves) => List.len(moves)
    Err(_) => 0
}

is_adjacent_rc : U64, U64, U64, U64 -> Bool
is_adjacent_rc = |r1, c1, r2, c2| {
    dr = if r1 >= r2 { r1 - r2 } else { r2 - r1 }
    dc = if c1 >= c2 { c1 - c2 } else { c2 - c1 }
    dr + dc == 1
}

board_checkpoint : Model -> Str
board_checkpoint = |m| {
    local : Checkpoint.Local
    local = {
        board: m.board,
        seed: m.rng,
        start_seed: m.seed,
        cleared: m.total_cleared,
        pending: m.pending,
    }
    match Checkpoint.encode(local) {
        Ok(tok) => tok
        Err(_) => ""
    }
}

# ---------------------------------------------------------------------------
# Scoring
# ---------------------------------------------------------------------------

wave_points : U64, U64 -> U64
wave_points = |cleared_len, wave_num| {
    base = cleared_len * 10
    bonus = if cleared_len >= 4 { (cleared_len - 3) * 15 } else { 0 }
    (base + bonus) * wave_num
}

score_waves : List(List(U64)) -> { points : U64, cleared : U64, count : U64 }
score_waves = |waves| {
    List.fold(waves, { points: 0.U64, cleared: 0.U64, count: 0.U64 }, |acc, wave| {
        n = List.len(wave)
        wave_num = acc.count + 1
        pts = wave_points(n, wave_num)
        { points: acc.points + pts, cleared: acc.cleared + n, count: wave_num }
    })
}

# ---------------------------------------------------------------------------
# Deterministic Board Generation, Settling, & Deadlock Auto-Shuffle
# ---------------------------------------------------------------------------

settle_with_refill : List(U8), U64, U64 -> { board : List(U8), rng : U64, pending : Bool }
settle_with_refill = |board, rng, rounds_left| {
    if rounds_left == 0 {
        { board, rng, pending: is_pending_board(board) }
    } else {
        match Round.resolve(bounds, board, rng, max_wave_budget) {
            Ok(res) =>
                if res.pending {
                    settle_with_refill(res.tiles, res.seed, rounds_left - 1)
                } else {
                    { board: res.tiles, rng: res.seed, pending: Bool.False }
                }
            Err(_) => { board, rng, pending: is_pending_board(board) }
        }
    }
}

fresh_playable_board : U64, U64 -> { board : List(U8), rng : U64, shuffles : U64 }
fresh_playable_board = |seed, tries_left| {
    empty = List.repeat(0.U8, board_len)
    seed_in = if seed == 0 { 1 } else { seed }
    filled = match Refill.fill(bounds, empty, seed_in) {
        Ok(f) => f
        Err(_) => { tiles: List.repeat(1.U8, board_len), next_seed: seed_in, filled: 0 }
    }
    settled = settle_with_refill(filled.tiles, filled.next_seed, 4)
    if settled.pending {
        if tries_left <= 1 {
            { board: fallback_playable_board, rng: settled.rng, shuffles: 1 }
        } else {
            fresh_playable_board(seed_in + 7919, tries_left - 1)
        }
    } else {
        match Shuffle.recover(bounds, settled.board, settled.rng, max_shuffle_budget) {
            Ok(layout_res) => {
                board: layout_res.tiles,
                rng: layout_res.seed,
                shuffles: if layout_res.attempts > 0 { 1 } else { 0 },
            }
            Err(_) =>
                if tries_left <= 1 {
                    { board: fallback_playable_board, rng: settled.rng, shuffles: 1 }
                } else {
                    fresh_playable_board(seed_in + 7919, tries_left - 1)
                }
        }
    }
}

# Guaranteed settled 6x6 board with no runs and multiple legal swaps.
fallback_playable_board : List(U8)
fallback_playable_board = [
    1, 2, 1, 3, 4, 5,
    3, 1, 4, 5, 6, 2,
    2, 3, 5, 1, 2, 4,
    4, 5, 6, 2, 3, 1,
    5, 6, 1, 4, 5, 3,
    6, 4, 2, 6, 1, 2,
]

ensure_playable : List(U8), U64 -> { board : List(U8), rng : U64, shuffled : Bool }
ensure_playable = |board, rng| {
    if is_pending_board(board) {
        { board, rng, shuffled: Bool.False }
    } else {
        match Hint.first(bounds, board) {
            Ok(Hint.Choice.Found(_)) => { board, rng, shuffled: Bool.False }
            Ok(Hint.Choice.NoMove) => match Shuffle.recover(bounds, board, rng, max_shuffle_budget) {
                Ok(lay) => { board: lay.tiles, rng: lay.seed, shuffled: lay.attempts > 0 }
                Err(_) => {
                    rebuilt = fresh_playable_board(rng + 101, 6)
                    { board: rebuilt.board, rng: rebuilt.rng, shuffled: Bool.True }
                }
            }
            Err(_) => { board, rng, shuffled: Bool.False }
        }
    }
}

# ---------------------------------------------------------------------------
# Init & Undo Frame Helpers
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |raw_seed| {
    seed = raw_seed % seed_mod
    gen = fresh_playable_board(seed, 8)
    {
        difficulty: "normal",
        seed,
        rng: gen.rng,
        board: gen.board,
        score: 0,
        stage: 1,
        stage_score: 0,
        moves_left: stage_moves(1),
        best_combo: 0,
        last_combo: 0,
        last_points: 0,
        total_cleared: 0,
        total_waves: 0,
        shuffles: gen.shuffles,
        undos: 0,
        hints_left: hints_per_stage,
        undos_left: undos_per_stage,
        debt: 0,
        pending: Bool.False,
        cursor_r: 0,
        cursor_c: 0,
        selected: Bool.False,
        sel_r: 0,
        sel_c: 0,
        hint_active: Bool.False,
        hint_from: 0,
        hint_to: 0,
        phase: "playing",
        notice: "Goal 150 in 12 moves. Swap adjacent prisms, or w/a/s/d + 'pick'.",
        inspect: "",
        undo_stack: [],
        command_log: [],
        practice: Bool.False,
        last_next_key: 0,
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

capture_undo : Model -> UndoFrame
capture_undo = |m| {
    board: m.board,
    rng: m.rng,
    score: m.score,
    stage: m.stage,
    stage_score: m.stage_score,
    moves_left: m.moves_left,
    best_combo: m.best_combo,
    last_combo: m.last_combo,
    last_points: m.last_points,
    total_cleared: m.total_cleared,
    total_waves: m.total_waves,
    shuffles: m.shuffles,
    pending: m.pending,
    cursor_r: m.cursor_r,
    cursor_c: m.cursor_c,
    selected: m.selected,
    sel_r: m.sel_r,
    sel_c: m.sel_c,
    hint_active: m.hint_active,
    hint_from: m.hint_from,
    hint_to: m.hint_to,
    phase: m.phase,
}

push_undo : List(UndoFrame), UndoFrame -> List(UndoFrame)
push_undo = |stack, frame| {
    trimmed = if List.len(stack) >= max_undo_stack {
        List.drop_first(stack, 1)
    } else {
        stack
    }
    List.append(trimmed, frame)
}

apply_undo : Model, UndoFrame, List(UndoFrame) -> Model
apply_undo = |m, frame, rest| {
    ..m,
    board: frame.board,
    rng: frame.rng,
    score: frame.score,
    stage: frame.stage,
    stage_score: frame.stage_score,
    moves_left: frame.moves_left,
    best_combo: frame.best_combo,
    last_combo: frame.last_combo,
    last_points: frame.last_points,
    total_cleared: frame.total_cleared,
    total_waves: frame.total_waves,
    shuffles: frame.shuffles,
    undos: m.undos + 1,
    hints_left: m.hints_left,
    undos_left: if m.undos_left > 0 { m.undos_left - 1 } else { 0 },
    debt: m.debt + undo_cost_points,
    pending: frame.pending,
    cursor_r: frame.cursor_r,
    cursor_c: frame.cursor_c,
    selected: frame.selected,
    sel_r: frame.sel_r,
    sel_c: frame.sel_c,
    hint_active: frame.hint_active,
    hint_from: frame.hint_from,
    hint_to: frame.hint_to,
    phase: frame.phase,
    inspect: "",
    undo_stack: rest,
    notice: "Undid move (+${undo_cost_points.to_str()} debt). Stage ${frame.stage.to_str()}, moves ${frame.moves_left.to_str()}.",
}

# ---------------------------------------------------------------------------
# String & Command Parsing
# ---------------------------------------------------------------------------

sanitize_log_cmd : Str -> Str
sanitize_log_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(out) => out
        Err(_) => ""
    }
}

# Canonical verb for every alias/button/arrow spelling, so the snapshot
# tape only ever stores one spelling per command (legacy tapes that stored
# raw aliases are canonicalised again in `restore` before comparison).
canonical_verb : Str -> Str
canonical_verb = |verb| match verb {
    "up" => "w"
    "arrowup" => "w"
    "arrow-up" => "w"
    "^" => "w"
    "↑" => "w"
    "north" => "w"
    "down" => "s"
    "arrowdown" => "s"
    "arrow-down" => "s"
    "v" => "s"
    "↓" => "s"
    "south" => "s"
    "left" => "a"
    "arrowleft" => "a"
    "arrow-left" => "a"
    "<" => "a"
    "←" => "a"
    "west" => "a"
    "right" => "d"
    "arrowright" => "d"
    "arrow-right" => "d"
    ">" => "d"
    "→" => "d"
    "east" => "d"
    "p" => "pick"
    "select" => "pick"
    "space" => "pick"
    "enter" => "pick"
    "h" => "hint"
    "[hint]" => "hint"
    "moves" => "hints"
    "u" => "undo"
    "back" => "undo"
    "[undo]" => "undo"
    "n" => "next"
    "continue" => "next"
    "[next]" => "next"
    "restart" => "reset"
    "r" => "reset"
    "[reset]" => "reset"
    "sw" => "swap"
    "unselect" => "clear"
    "esc" => "clear"
    "cp" => "checkpoint"
    "?" => "help"
    "[w]" => "w"
    "[a]" => "a"
    "[s]" => "s"
    "[d]" => "d"
    "[pick]" => "pick"
    "[hints]" => "hints"
    "[shuffle]" => "shuffle"
    "[resolve]" => "resolve"
    "[settle]" => "settle"
    "[clear]" => "clear"
    "[help]" => "help"
    "[legend]" => "legend"
    "[records]" => "records"
    "[checkpoint]" => "checkpoint"
    "[swap]" => "swap"
    "[cascade]" => "cascade"
    other => other
}

canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    parts = List.keep_if(Str.split_on(RocText.lowercase(Str.trim(raw)), " "), |p| p != "")
    match List.get(parts, 0) {
        Ok(verb) => Str.join_with(List.concat([canonical_verb(verb)], List.drop_first(parts, 1)), " ")
        Err(_) => ""
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, raw| {
    clean = sanitize_log_cmd(canonical_cmd(raw))
    if clean == "" or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, clean) }
    }
}

# ---------------------------------------------------------------------------
# Core Turn Resolution
# ---------------------------------------------------------------------------

describe_turn_failure : Turn.Failure -> Str
describe_turn_failure = |reason| match reason {
    Turn.Failure.PendingMatches => "Pending matches remain! Type 'resolve' or 'settle'."
    Turn.Failure.Outside => "Coordinates out of bounds (use rows/cols 0..5)."
    Turn.Failure.NotAdjacent => "Tiles must be orthogonally adjacent (distance 1)."
    Turn.Failure.EmptyTile => "Cannot swap an empty cell. Run 'settle' to refill."
    Turn.Failure.NoMatch => "No 3+ match formed by that swap. No move spent."
    Turn.Failure.InvalidBoard(_) => "Board state invalid; cannot swap."
}

commit_waves : Model, List(U8), U64, List(List(U64)), Bool, Bool, Str -> Model
commit_waves = |m, next_board, next_rng, waves, still_pending, spend_move, mode_tag| {
    scored = score_waves(waves)
    paid = if m.debt < scored.points { m.debt } else { scored.points }
    eff_points = scored.points - paid
    debt_after = m.debt - paid
    debt_note = if paid > 0 { " (-${paid.to_str()} debt)" } else { "" }
    new_score = m.score + eff_points
    new_stage_score = m.stage_score + eff_points
    new_best = if scored.count > m.best_combo { scored.count } else { m.best_combo }
    new_cleared = m.total_cleared + scored.cleared
    new_waves = m.total_waves + scored.count
    moves_after = if spend_move and m.moves_left > 0 { m.moves_left - 1 } else { m.moves_left }
    prev_frame = capture_undo(m)
    combo_txt = if scored.count >= 2 { " COMBO x${scored.count.to_str()}!" } else { "" }

    if still_pending {
        {
            ..m,
            board: next_board,
            rng: next_rng,
            score: new_score,
            stage_score: new_stage_score,
            moves_left: moves_after,
            best_combo: new_best,
            last_combo: scored.count,
            last_points: eff_points,
            debt: debt_after,
            total_cleared: new_cleared,
            total_waves: new_waves,
            pending: Bool.True,
            selected: Bool.False,
            hint_active: Bool.False,
            inspect: "",
            undo_stack: push_undo(m.undo_stack, prev_frame),
            notice: "${mode_tag}Cleared ${scored.cleared.to_str()} (+${eff_points.to_str()}).${debt_note}${combo_txt} Pending: 'resolve'.",
        }
    } else {
        target = stage_target(m.stage)
        playable = ensure_playable(next_board, next_rng)
        shuf_add = if playable.shuffled { 1 } else { 0 }
        shuf_note = if playable.shuffled { " Auto-shuffled." } else { "" }

        if new_stage_score >= target {
            bonus_raw = moves_after * move_bonus_points
            bonus_paid = if debt_after < bonus_raw { debt_after } else { bonus_raw }
            bonus = bonus_raw - bonus_paid
            {
                ..m,
                board: playable.board,
                rng: playable.rng,
                score: new_score + bonus,
                stage: m.stage,
                stage_score: new_stage_score,
                moves_left: moves_after,
                best_combo: new_best,
                last_combo: scored.count,
                last_points: eff_points,
                debt: debt_after - bonus_paid,
                total_cleared: new_cleared,
                total_waves: new_waves,
                shuffles: m.shuffles + shuf_add,
                pending: Bool.False,
                selected: Bool.False,
                hint_active: Bool.False,
                phase: "stage_clear",
                inspect: "",
                undo_stack: push_undo(m.undo_stack, prev_frame),
                notice: "STAGE ${m.stage.to_str()} CLEAR! +${bonus.to_str()} bonus.${debt_note} Type 'next'.${shuf_note}",
            }
        } else if moves_after == 0 {
            {
                ..m,
                board: playable.board,
                rng: playable.rng,
                score: new_score,
                stage_score: new_stage_score,
                moves_left: 0,
                best_combo: new_best,
                last_combo: scored.count,
                last_points: eff_points,
                debt: debt_after,
                total_cleared: new_cleared,
                total_waves: new_waves,
                shuffles: m.shuffles + shuf_add,
                pending: Bool.False,
                selected: Bool.False,
                hint_active: Bool.False,
                phase: "out_of_moves",
                inspect: "",
                undo_stack: push_undo(m.undo_stack, prev_frame),
                notice: "Out of moves! Stage ${new_stage_score.to_str()}/${target.to_str()}.${debt_note} 'next' retries.",
            }
        } else {
            {
                ..m,
                board: playable.board,
                rng: playable.rng,
                score: new_score,
                stage_score: new_stage_score,
                moves_left: moves_after,
                best_combo: new_best,
                last_combo: scored.count,
                last_points: eff_points,
                debt: debt_after,
                total_cleared: new_cleared,
                total_waves: new_waves,
                shuffles: m.shuffles + shuf_add,
                pending: Bool.False,
                selected: Bool.False,
                hint_active: Bool.False,
                phase: "playing",
                inspect: "",
                undo_stack: push_undo(m.undo_stack, prev_frame),
                notice: "${mode_tag}Cleared ${scored.cleared.to_str()} in ${scored.count.to_str()} wave(s) +${eff_points.to_str()}.${debt_note}${combo_txt}${shuf_note}",
            }
        }
    }
}

execute_swap : Model, U64, U64, U64, U64 -> Model
execute_swap = |m, r1, c1, r2, c2| {
    if m.phase == "stage_clear" {
        { ..m, notice: "Stage clear! Type 'next' for the harder stage, or 'undo'." }
    } else if m.phase == "out_of_moves" {
        { ..m, notice: "Out of moves! Type 'next', 'undo', 'reset', or 'seed <n>'." }
    } else if m.pending {
        { ..m, notice: "Pending matches remain! Type 'resolve' or 'settle'." }
    } else if r1 >= board_rows or c1 >= board_cols or r2 >= board_rows or c2 >= board_cols {
        { ..m, notice: "Coordinates out of bounds (use rows/cols 0..5)." }
    } else {
        a = cell_index(r1, c1)
        b = cell_index(r2, c2)
        # Validate via Turn.swap for exact rejection diagnostics, then resolve via Round.play.
        match Turn.swap(bounds, m.board, a, b) {
            Err(reason) => { ..m, notice: describe_turn_failure(reason) }
            Ok(_) => match Round.play(bounds, m.board, m.rng, max_wave_budget, a, b) {
                Ok(res) => commit_waves(m, res.tiles, res.seed, res.waves, res.pending, Bool.True, "")
                Err(Round.Failure.BadSwap(reason)) => { ..m, notice: describe_turn_failure(reason) }
                Err(Round.Failure.BadBudget) => { ..m, notice: "Wave budget invalid." }
                Err(Round.Failure.BadBoard(_)) => { ..m, notice: "Board error during swap." }
            }
        }
    }
}

execute_cascade_swap : Model, U64, U64, U64, U64 -> Model
execute_cascade_swap = |m, r1, c1, r2, c2| {
    if m.phase == "stage_clear" {
        { ..m, notice: "Stage clear! Type 'next' for the harder stage, or 'undo'." }
    } else if m.phase == "out_of_moves" {
        { ..m, notice: "Out of moves! Type 'next', 'undo', 'reset', or 'seed <n>'." }
    } else if m.pending {
        { ..m, notice: "Pending matches remain! Type 'resolve' or 'settle'." }
    } else if r1 >= board_rows or c1 >= board_cols or r2 >= board_rows or c2 >= board_cols {
        { ..m, notice: "Coordinates out of bounds (use rows/cols 0..5)." }
    } else {
        a = cell_index(r1, c1)
        b = cell_index(r2, c2)
        match Cascade.swap(bounds, m.board, a, b) {
            Err(reason) => { ..m, notice: describe_turn_failure(reason) }
            Ok(done) => match Refill.fill(bounds, done.tiles, m.rng) {
                Err(_) => { ..m, notice: "Refill error after cascade." }
                Ok(filled) => {
                    next_pending = is_pending_board(filled.tiles)
                    commit_waves(m, filled.tiles, filled.next_seed, done.waves, next_pending, Bool.True, "[cascade] ")
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Command Handlers
# ---------------------------------------------------------------------------

cmd_swap_tokens : Model, List(Str), Bool -> Model
cmd_swap_tokens = |m, args, use_cascade| {
    match args {
        [r1s, c1s, r2s, c2s] =>
            match (RocText.canonical_u64(r1s), RocText.canonical_u64(c1s), RocText.canonical_u64(r2s), RocText.canonical_u64(c2s)) {
                (Ok(r1), Ok(c1), Ok(r2), Ok(c2)) =>
                    if use_cascade {
                        execute_cascade_swap(m, r1, c1, r2, c2)
                    } else {
                        execute_swap(m, r1, c1, r2, c2)
                    }
                _ => { ..m, notice: "Usage: swap r1 c1 r2 c2 (integers 0..5)." }
            }
        _ => { ..m, notice: "Usage: swap r1 c1 r2 c2 (integers 0..5)." }
    }
}

cmd_move_cursor : Model, Str -> Model
cmd_move_cursor = |m, dir| {
    next_r = if dir == "up" {
        if m.cursor_r > 0 { m.cursor_r - 1 } else { 0 }
    } else if dir == "down" {
        if m.cursor_r + 1 < board_rows { m.cursor_r + 1 } else { board_rows - 1 }
    } else {
        m.cursor_r
    }
    next_c = if dir == "left" {
        if m.cursor_c > 0 { m.cursor_c - 1 } else { 0 }
    } else if dir == "right" {
        if m.cursor_c + 1 < board_cols { m.cursor_c + 1 } else { board_cols - 1 }
    } else {
        m.cursor_c
    }
    edge_note = if next_r == m.cursor_r and next_c == m.cursor_c { "Edge! " } else { "" }
    {
        ..m,
        cursor_r: next_r,
        cursor_c: next_c,
        inspect: "",
        notice: "${edge_note}Cursor (${next_r.to_str()},${next_c.to_str()}) [${tile_glyph(tile_at(m.board, next_r, next_c))}]. 'pick' selects.",
    }
}

cmd_pick : Model -> Model
cmd_pick = |m| {
    if m.pending {
        { ..m, notice: "Pending matches remain! Type 'resolve' or 'settle'." }
    } else if m.phase != "playing" {
        { ..m, notice: "Stage over. Type 'next', 'undo', or 'reset'." }
    } else if !m.selected {
        {
            ..m,
            selected: Bool.True,
            sel_r: m.cursor_r,
            sel_c: m.cursor_c,
            inspect: "",
            notice: "Selected (${m.cursor_r.to_str()},${m.cursor_c.to_str()}). Move to neighbor and 'pick'.",
        }
    } else if m.sel_r == m.cursor_r and m.sel_c == m.cursor_c {
        { ..m, selected: Bool.False, inspect: "", notice: "Selection cleared." }
    } else if is_adjacent_rc(m.sel_r, m.sel_c, m.cursor_r, m.cursor_c) {
        execute_swap(m, m.sel_r, m.sel_c, m.cursor_r, m.cursor_c)
    } else {
        {
            ..m,
            sel_r: m.cursor_r,
            sel_c: m.cursor_c,
            inspect: "",
            notice: "Moved selection to (${m.cursor_r.to_str()},${m.cursor_c.to_str()}) (not adjacent).",
        }
    }
}

cmd_hint : Model -> Model
cmd_hint = |m| {
    if m.phase != "playing" {
        { ..m, notice: "Stage over. Type 'next', 'undo', or 'reset'." }
    } else if m.pending {
        { ..m, notice: "Pending matches exist; type 'resolve' or 'settle'." }
    } else if m.hints_left == 0 {
        { ..m, notice: "No hints left this stage (cap ${hints_per_stage.to_str()}, ${hint_cost_points.to_str()} pts each)." }
    } else {
        count = legal_move_count(m.board)
        match Hint.first(bounds, m.board) {
            Ok(Hint.Choice.Found(mv)) => {
                r1 = cell_row(mv.from_cell)
                c1 = cell_col(mv.from_cell)
                r2 = cell_row(mv.to_cell)
                c2 = cell_col(mv.to_cell)
                {
                    ..m,
                    cursor_r: r1,
                    cursor_c: c1,
                    hint_active: Bool.True,
                    hint_from: mv.from_cell,
                    hint_to: mv.to_cell,
                    hints_left: m.hints_left - 1,
                    debt: m.debt + hint_cost_points,
                    inspect: "",
                    notice: "Hint: swap ${r1.to_str()} ${c1.to_str()} ${r2.to_str()} ${c2.to_str()} (${count.to_str()} legal). Cost ${hint_cost_points.to_str()} debt; ${(m.hints_left - 1).to_str()} left.",
                }
            }
            Ok(Hint.Choice.NoMove) => {
                ..m,
                hint_active: Bool.False,
                notice: "No legal moves! Type 'shuffle' to recover the board.",
            }
            Err(_) => { ..m, notice: "Hint unavailable on current board." }
        }
    }
}

cmd_shuffle : Model -> Model
cmd_shuffle = |m| {
    if m.pending {
        { ..m, notice: "Pending matches remain! Type 'resolve' or 'settle'." }
    } else if m.phase != "playing" {
        { ..m, notice: "Stage over. Type 'next', 'undo', or 'reset'." }
    } else {
        match Shuffle.recover(bounds, m.board, m.rng, max_shuffle_budget) {
            Ok(lay) =>
                if lay.attempts == 0 {
                    count = legal_move_count(m.board)
                    { ..m, notice: "Board is already playable (${count.to_str()} moves); kept as-is." }
                } else {
                    prev = capture_undo(m)
                    {
                        ..m,
                        board: lay.tiles,
                        rng: lay.seed,
                        shuffles: m.shuffles + 1,
                        hint_active: Bool.False,
                        selected: Bool.False,
                        inspect: "",
                        undo_stack: push_undo(m.undo_stack, prev),
                        notice: "Shuffled deadlocked board in ${lay.attempts.to_str()} attempt(s).",
                    }
                }
            Err(Shuffle.Failure.Exhausted) => {
                prev = capture_undo(m)
                rebuilt = fresh_playable_board(m.rng + 101, 6)
                {
                    ..m,
                    board: rebuilt.board,
                    rng: rebuilt.rng,
                    shuffles: m.shuffles + 1,
                    hint_active: Bool.False,
                    selected: Bool.False,
                    inspect: "",
                    undo_stack: push_undo(m.undo_stack, prev),
                    notice: "Shuffle exhausted; dealt a fresh playable board.",
                }
            }
            Err(Shuffle.Failure.NotFull) => { ..m, notice: "Board has empty cells; run 'settle' first." }
            Err(Shuffle.Failure.BadBoard(_)) => { ..m, notice: "Resolve pending matches before shuffling." }
            Err(Shuffle.Failure.BadBudget) => { ..m, notice: "Invalid shuffle budget." }
        }
    }
}

cmd_resolve : Model -> Model
cmd_resolve = |m| {
    if m.phase != "playing" {
        { ..m, notice: "Stage over. Type 'next', 'undo', or 'reset'." }
    } else if !m.pending {
        { ..m, notice: "Board is already settled." }
    } else {
        match Round.resolve(bounds, m.board, m.rng, max_wave_budget) {
            Ok(res) =>
                if List.len(res.waves) == 0 {
                    { ..m, board: res.tiles, rng: res.seed, pending: res.pending, notice: "Board settled." }
                } else {
                    commit_waves(m, res.tiles, res.seed, res.waves, res.pending, Bool.False, "[resolve] ")
                }
            Err(_) => { ..m, notice: "Could not resolve pending waves." }
        }
    }
}

cmd_settle : Model -> Model
cmd_settle = |m| {
    if m.phase != "playing" {
        { ..m, notice: "Stage over. Type 'next', 'undo', or 'reset'." }
    } else {
        match Cascade.settle(bounds, m.board) {
            Err(_) => { ..m, notice: "Board invalid; cannot settle." }
            Ok(done) => match Refill.fill(bounds, done.tiles, m.rng) {
                Err(_) => { ..m, notice: "Refill failed during settle." }
                Ok(filled) =>
                    if List.len(done.waves) == 0 and filled.filled == 0 {
                        { ..m, pending: Bool.False, notice: "Board is already full and settled." }
                    } else if List.len(done.waves) == 0 {
                        next_p = is_pending_board(filled.tiles)
                        playable = ensure_playable(filled.tiles, filled.next_seed)
                        {
                            ..m,
                            board: playable.board,
                            rng: playable.rng,
                            pending: next_p,
                            shuffles: m.shuffles + if playable.shuffled { 1 } else { 0 },
                            inspect: "",
                            notice: if next_p { "Refilled ${filled.filled.to_str()} cell(s). Waves pending: 'resolve'." } else { "Refilled ${filled.filled.to_str()} empty cell(s)." },
                        }
                    } else {
                        next_p = is_pending_board(filled.tiles)
                        commit_waves(m, filled.tiles, filled.next_seed, done.waves, next_p, Bool.False, "[settle] ")
                    }
            }
        }
    }
}

cmd_undo : Model -> Model
cmd_undo = |m| {
    if m.undos_left == 0 {
        { ..m, notice: "No undos left this stage (cap ${undos_per_stage.to_str()}, ${undo_cost_points.to_str()} pts each)." }
    } else {
        match List.last(m.undo_stack) {
            Err(_) => { ..m, notice: "Nothing to undo." }
            Ok(frame) => {
                rest = List.take_first(m.undo_stack, List.len(m.undo_stack) - 1)
                apply_undo(m, frame, rest)
            }
        }
    }
}

# Opening the full legal-swap list costs the same as a hint (it is strictly
# more information); closing it is free. Guards never charge.
cmd_hints_list : Model -> Model
cmd_hints_list = |m| {
    if m.inspect == "hints" {
        { ..m, inspect: "", notice: "Closed hints." }
    } else if m.phase != "playing" {
        { ..m, notice: "Stage over. Type 'next', 'undo', or 'reset'." }
    } else if m.pending {
        { ..m, notice: "Pending matches remain! Type 'resolve' or 'settle'." }
    } else if legal_move_count(m.board) == 0 {
        { ..m, notice: "No legal swaps! Type 'shuffle' to recover the board." }
    } else if m.hints_left == 0 {
        { ..m, notice: "No hints left this stage (cap ${hints_per_stage.to_str()}, ${hint_cost_points.to_str()} pts each)." }
    } else {
        {
            ..m,
            inspect: "hints",
            hints_left: m.hints_left - 1,
            debt: m.debt + hint_cost_points,
            notice: "Legal swaps listed. Cost ${hint_cost_points.to_str()} debt; ${(m.hints_left - 1).to_str()} hint(s) left.",
        }
    }
}

# `next` is the arcade advance button: after a stage clear it deals a fresh
# board for the harder next stage (score kept); after running out of moves it
# retries the same stage on a fresh board, rolling back that stage's points.
# The seed never changes, so the recorded `next` replays exactly from the
# snapshot seed. Undoable like any other move.
cmd_next : Model -> Model
cmd_next = |m| {
    # Undo restores rng, so next->undo->next re-deals the identical board;
    # that re-deal must not refill hint/undo allowances (debt already
    # accumulates, and the marker survives undo since frames omit it).
    deal_key = (m.rng % 1000000007) * 128 + (m.stage % 128)
    redeal = deal_key == m.last_next_key and m.last_next_key != 0
    hints_after = if redeal { m.hints_left } else { hints_per_stage }
    undos_after = if redeal { m.undos_left } else { undos_per_stage }
    if m.phase == "stage_clear" {
        next_stage = m.stage + 1
        gen = fresh_playable_board((m.rng % seed_mod) + next_stage * 7919, 8)
        {
            ..m,
            board: gen.board,
            rng: gen.rng,
            stage: next_stage,
            stage_score: 0,
            moves_left: stage_moves(next_stage),
            hints_left: hints_after,
            undos_left: undos_after,
            last_next_key: deal_key,
            shuffles: m.shuffles + gen.shuffles,
            pending: Bool.False,
            cursor_r: 0,
            cursor_c: 0,
            selected: Bool.False,
            hint_active: Bool.False,
            phase: "playing",
            inspect: "",
            undo_stack: push_undo(m.undo_stack, capture_undo(m)),
            notice: "Stage ${next_stage.to_str()}: goal ${stage_target(next_stage).to_str()} in ${stage_moves(next_stage).to_str()} moves. Fresh board!",
        }
    } else if m.phase == "out_of_moves" {
        gen = fresh_playable_board((m.rng % seed_mod) + m.stage * 104729, 8)
        rolled = if m.score >= m.stage_score { m.score - m.stage_score } else { m.score }
        {
            ..m,
            board: gen.board,
            rng: gen.rng,
            score: rolled,
            stage_score: 0,
            moves_left: stage_moves(m.stage),
            hints_left: hints_after,
            undos_left: undos_after,
            last_next_key: deal_key,
            shuffles: m.shuffles + gen.shuffles,
            pending: Bool.False,
            cursor_r: 0,
            cursor_c: 0,
            selected: Bool.False,
            hint_active: Bool.False,
            phase: "playing",
            inspect: "",
            undo_stack: push_undo(m.undo_stack, capture_undo(m)),
            notice: "Retry Stage ${m.stage.to_str()}: goal ${stage_target(m.stage).to_str()} in ${stage_moves(m.stage).to_str()} moves. Fresh board!",
        }
    } else {
        remaining = if stage_target(m.stage) > m.stage_score { stage_target(m.stage) - m.stage_score } else { 0 }
        { ..m, notice: "Next unlocks at stage clear (${remaining.to_str()} pts to go) or out of moves." }
    }
}

# Snapshot tape entries are colon-free (sanitize_log_cmd strips ':'), so a
# recorded `load` stores its checkpoint token dotted + lowercased
# (`load pm1.<start>.<seed>.<cleared>.<flag>.<36>`); normalize accepts both
# that tape spelling and the raw `PM1:...` token typed by hand.
normalize_load_token : Str -> Str
normalize_load_token = |token| {
    dotted = Str.join_with(Str.split_on(token, "."), ":")
    match Str.split_on(dotted, ":") {
        ["pm1", a, b, c, d, e] => "PM1:${a}:${b}:${c}:${d}:${e}"
        _ => dotted
    }
}

dot_load_token : Str -> Str
dot_load_token = |token| RocText.lowercase(Str.join_with(Str.split_on(normalize_load_token(token), ":"), "."))

cmd_load_checkpoint : Model, Str -> Model
cmd_load_checkpoint = |m, token| {
    match Checkpoint.decode(normalize_load_token(token)) {
        Ok(local) => {
            s = local.start_seed % seed_mod
            if List.len(local.board) != board_len or !List.all(local.board, |t| t >= 1 and t <= 6) or local.pending or is_pending_board(local.board) {
                { ..m, notice: "Checkpoint rejected: load a full, settled board (no runs/empties)." }
            } else {
                {
                    ..init(s),
                    rng: local.seed,
                    board: local.board,
                    total_cleared: local.cleared,
                    pending: Bool.False,
                    practice: Bool.True,
                    notice: "Loaded PRACTICE board (seed ${s.to_str()}). Ungraded; Stage 1, score 0.",
                }
            }
        }
        Err(Checkpoint.Failure.BadFormat) => { ..m, notice: "Bad checkpoint format (expected PM1:start:seed:clr:flg:36)." }
        Err(Checkpoint.Failure.BadBoard) => { ..m, notice: "Checkpoint board invalid or pending flag mismatch." }
    }
}

toggle_inspect : Model, Str -> Model
toggle_inspect = |m, key| {
    if m.inspect == key {
        { ..m, inspect: "", notice: "Closed ${key}." }
    } else {
        { ..m, inspect: key, notice: "Showing ${key}. Type '${key}' to close." }
    }
}

# ---------------------------------------------------------------------------
# Update Entrypoints
# ---------------------------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    trimmed = Str.trim(raw)
    if trimmed == "" {
        { ..m, notice: "Type a command, or 'help' for the list." }
    } else {
        raw_parts = List.keep_if(Str.split_on(trimmed, " "), |p| p != "")
        parts = List.map(raw_parts, RocText.lowercase)
        verb = canonical_verb(List.get(parts, 0) ?? "")
        args = List.drop_first(parts, 1)

        if List.len(m.command_log) >= max_command_log and verb != "seed" and verb != "reset" and verb != "help" and verb != "legend" and verb != "records" and verb != "checkpoint" {
            # Tape full: refuse state-changing commands rather than silently
            # dropping them from the snapshot tape (restore would diverge).
            { ..m, notice: "Tape full (${max_command_log.to_str()} cmds): 'reset'/'seed <n>' for a fresh run." }
        } else if List.len(args) > 0 and verb != "seed" and verb != "load" and verb != "swap" and verb != "cascade" {
            record_cmd({ ..m, notice: "Usage: ${verb} (no arguments)." }, trimmed)
        } else if verb == "seed" {
            match args {
                [num_s] => match RocText.canonical_u64(num_s) {
                    Ok(n) => init(n)
                    Err(_) => { ..m, notice: "Usage: seed <non-negative integer>." }
                }
                _ => { ..m, notice: "Usage: seed <non-negative integer>." }
            }
        } else if verb == "reset" {
            fresh = init(m.seed)
            { ..fresh, notice: "Reset seed ${m.seed.to_str()}. New Stage 1 ready." }
        } else if verb == "load" {
            match raw_parts {
                [_, tok] => record_cmd(cmd_load_checkpoint(m, tok), "load ${dot_load_token(tok)}")
                _ => record_cmd({ ..m, notice: "Usage: load PM1:<start>:<seed>:<cleared>:<flag>:<36-digits>." }, "load")
            }
        } else {
            next = match verb {
                "swap" => cmd_swap_tokens(m, args, Bool.False)
                "cascade" => cmd_swap_tokens(m, args, Bool.True)
                "w" => cmd_move_cursor(m, "up")
                "s" => cmd_move_cursor(m, "down")
                "a" => cmd_move_cursor(m, "left")
                "d" => cmd_move_cursor(m, "right")
                "pick" => cmd_pick(m)
                "clear" => { ..m, selected: Bool.False, inspect: "", notice: if m.selected or m.inspect != "" { "Selection cleared." } else { "Nothing to clear." } }
                "hint" => cmd_hint(m)
                "hints" => cmd_hints_list(m)
                "shuffle" => cmd_shuffle(m)
                "resolve" => cmd_resolve(m)
                "settle" => cmd_settle(m)
                "undo" => cmd_undo(m)
                "next" => cmd_next(m)
                "checkpoint" => toggle_inspect(m, "checkpoint")
                "help" => toggle_inspect(m, "help")
                "legend" => toggle_inspect(m, "legend")
                "records" => toggle_inspect(m, "records")
                _ => { ..m, notice: "Unknown command. Type 'help'." }
            }
            record_cmd(next, trimmed)
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    if RocText.lowercase(Str.trim(line)) == "records" {
        toggle_inspect(m, "records")
    } else {
        update(m, 1, line)
    }
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII Views (0x1B-free, <= 78 cols)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "hints" {
        view_hints(m)
    } else if m.inspect == "checkpoint" {
        view_checkpoint(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

status_header : Model -> Str
status_header = |m| {
    target = stage_target(m.stage)
    banner = "=== PRISM MATCH ===  Seed ${m.seed.to_str()} | Stage ${m.stage.to_str()} | ${m.phase}${if m.practice { " PRACTICE" } else { "" }}"
    remaining = if target > m.stage_score { target - m.stage_score } else { 0 }
    stats = "Score ${m.score.to_str()} | Goal ${m.stage_score.to_str()}/${target.to_str()} (${remaining.to_str()} to go) | Moves ${m.moves_left.to_str()}/${stage_moves(m.stage).to_str()}"
    legal = legal_move_count(m.board)
    combo = "Combo best x${m.best_combo.to_str()} last x${m.last_combo.to_str()} | Cleared ${m.total_cleared.to_str()} | Legal ${legal.to_str()} | Hints ${m.hints_left.to_str()} Undos ${m.undos_left.to_str()} Debt ${m.debt.to_str()}"
    pace = if m.moves_left == 0 { remaining } else { (remaining + m.moves_left - 1) / m.moves_left }
    goal_line = if m.phase == "stage_clear" {
        "Goal met! [Next] Stage ${(m.stage + 1).to_str()}: ${stage_target(m.stage + 1).to_str()} pts in ${stage_moves(m.stage + 1).to_str()} moves."
    } else if m.phase == "out_of_moves" {
        "Goal missed by ${remaining.to_str()} pts. [Next] retries Stage ${m.stage.to_str()}; [Reset] restarts."
    } else if m.pending {
        "Pending waves! Type 'resolve' or 'settle' to finish the move."
    } else if legal == 0 {
        "DANGER: no legal swaps! Type 'shuffle' to recover (free)."
    } else if m.moves_left <= 3 {
        "DANGER: ${m.moves_left.to_str()} move(s) left, ${remaining.to_str()} pts to go (need ${pace.to_str()}/move)."
    } else {
        "Goal: ${target.to_str()} pts in ${stage_moves(m.stage).to_str()} moves; ${remaining.to_str()} to go, need ${pace.to_str()}/move."
    }
    "${banner}\n${stats}\n${goal_line}\n${grade_line(m)}\n${combo}"
}

format_cell : Model, U64, U64 -> Str
format_cell = |m, r, c| {
    idx = cell_index(r, c)
    g = tile_glyph(tile_at(m.board, r, c))
    is_cur = r == m.cursor_r and c == m.cursor_c
    is_sel = m.selected and r == m.sel_r and c == m.sel_c
    is_hint = m.hint_active and (idx == m.hint_from or idx == m.hint_to)
    if is_cur and is_sel {
        "{${g}}"
    } else if is_sel {
        "(${g})"
    } else if is_cur {
        "[${g}]"
    } else if is_hint {
        "<${g}>"
    } else {
        " ${g} "
    }
}

render_board : Model -> List(Str)
render_board = |m| {
    col_hdr = "     c0  c1  c2  c3  c4  c5"
    top = "   +------------------------+"
    row_nums = [0.U64, 1.U64, 2.U64, 3.U64, 4.U64, 5.U64]
    rows = List.map(row_nums, |r| {
        cells = List.map(row_nums, |c| format_cell(m, r, c))
        "r${r.to_str()} |${Str.join_with(cells, " ")}|"
    })
    List.concat([col_hdr, top], List.append(rows, top))
}

# Declared arcade controls, state-aware: only buttons that do something now
# are shown, and every label works verbatim as a typed command (any case),
# so button hosts, the text box, and the Quake terminal share one vocabulary.
buttons_row : Model -> Str
buttons_row = |m| {
    undo_btn = if List.len(m.undo_stack) > 0 and m.undos_left > 0 { " [Undo]" } else { "" }
    overlay_btn = match m.inspect {
        "legend" => " [Legend]"
        "hints" => " [Hints]"
        "checkpoint" => " [Checkpoint]"
        _ => " [Help]"
    }
    if m.phase == "stage_clear" or m.phase == "out_of_moves" {
        "Buttons: [Next]${undo_btn} [Reset]${overlay_btn}"
    } else if m.pending {
        "Buttons: [Resolve] [Settle]${undo_btn} [Reset]${overlay_btn}"
    } else if legal_move_count(m.board) == 0 {
        "Buttons: [Shuffle]${undo_btn} [Reset]${overlay_btn}"
    } else {
        hint_btn = if m.hints_left > 0 { " [Hint]" } else { "" }
        "Buttons: [W] [A] [S] [D] [Pick]${hint_btn}${undo_btn} [Reset]${overlay_btn}"
    }
}

view_main : Model -> Str
view_main = |m| {
    header = status_header(m)
    board_lines = render_board(m)
    note = "> ${m.notice}"
    buttons = buttons_row(m)
    keys1 = "Cmd: swap r1 c1 r2 c2 | w/a/s/d + pick | hint/hints 15pts x3/stage"
    keys2 = "     undo 20pts x3/stage | seed <n> | checkpoint | legend | help"
    Str.join_with(List.concat([header], List.concat(board_lines, [note, buttons, keys1, keys2])), "\n")
}

view_hints : Model -> Str
view_hints = |m| {
    header = status_header(m)
    body = match Hint.all(bounds, m.board) {
        Err(_) => ["  (resolve pending matches before listing hints)"]
        Ok(moves) =>
            if List.len(moves) == 0 {
                ["  (no legal swaps — type 'shuffle')"]
            } else {
                shown = List.take_first(moves, 12)
                lines = List.map_with_index(shown, |mv, i| {
                    "  ${(i + 1).to_str()}. swap ${cell_row(mv.from_cell).to_str()} ${cell_col(mv.from_cell).to_str()} ${cell_row(mv.to_cell).to_str()} ${cell_col(mv.to_cell).to_str()}"
                })
                extra = if List.len(moves) > 12 {
                    ["  ... and ${(List.len(moves) - 12).to_str()} more"]
                } else {
                    []
                }
                List.concat(lines, extra)
            }
    }
    Str.join_with(List.concat([header, "--- LEGAL SWAPS ---"], List.concat(body, ["> ${m.notice}", buttons_row(m), "Type 'hints' to close (free)."])), "\n")
}

view_checkpoint : Model -> Str
view_checkpoint = |m| {
    cp = board_checkpoint(m)
    snap = snapshot(m)
    # Wrap long replay snapshot lines to stay strictly <= 78 columns.
    snap_lines = wrap_str(snap, 70)
    lines = List.concat(
        [
            status_header(m),
            "--- CHECKPOINT & REPLAY ---",
            "Board checkpoint (id-prism-match):",
            "  ${cp}",
            "Replay snapshot (PM1:seed:count:tape):",
        ],
        List.concat(List.map(snap_lines, |ln| "  ${ln}"), ["> ${m.notice}", buttons_row(m), "Type 'checkpoint' to close, or 'load <board_cp>'."]),
    )
    Str.join_with(lines, "\n")
}

wrap_str : Str, U64 -> List(Str)
wrap_str = |text, width| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) == 0 {
        [""]
    } else {
        wrap_bytes(bytes, width, [])
    }
}

wrap_bytes : List(U8), U64, List(Str) -> List(Str)
wrap_bytes = |bytes, width, acc| {
    if List.len(bytes) == 0 {
        acc
    } else {
        chunk = List.take_first(bytes, width)
        rest = List.drop_first(bytes, width)
        line = match Str.from_utf8(chunk) {
            Ok(s) => s
            Err(_) => ""
        }
        wrap_bytes(rest, width, List.append(acc, line))
    }
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with([
        status_header(m),
        "--- COMMANDS ---",
        "  swap r1 c1 r2 c2  Swap adjacent tiles (0..5) via Round.play",
        "  cascade r1 c1 r2 c2  No-refill cascade wave then Refill.fill",
        "  w/a/s/d           Move cursor (also up/left/down/right)",
        "  pick / p          Select tile at cursor; pick neighbor to swap",
        "  clear             Clear selection and close overlay",
        "  hint / h          First legal swap; 15pt debt, max 3/stage",
        "  hints / moves     Legal swap list; same 15pt debt + cap",
        "  shuffle           Recover deadlock via Shuffle.recover",
        "  resolve / settle  Finish pending waves / refill empty cells",
        "  undo / u          Undo move; 20pt debt, max 3/stage",
        "  next / n          Harder next stage after clear; retry if out",
        "  reset | seed <n>  Restart current seed or load a new seed",
        buttons_row(m),
        "  Button labels above work verbatim as typed commands",
        "> ${m.notice}",
        "  checkpoint / cp   Show board Checkpoint and PM1 replay tape",
        "  load <token>      Load a settled Checkpoint board (PRACTICE, ungraded)",
        "  Grade: S/A/B/C clear, D near miss, F out; live pace while playing",
        "  Extra junk arguments are rejected, never executed",
        "  legend | records  Tile legend or JSON records export",
    ], "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    Str.join_with([
        status_header(m),
        "--- PRISM TILES & STAGES ---",
        "  R=Ruby(1) A=Amber(2) E=Emerald(3) C=Cyan(4) V=Violet(5) P=Pearl(6)",
        "  Markers: [X] cursor  (X) selected  {X} both  <X> hint  .=empty",
        "  Scoring: (cleared*10 + (cleared>=4 ? (cleared-3)*15 : 0)) * wave",
        "  Stage 1: 150 / 12 moves    Stage 2: 260 / 11 moves",
        "  Stage 3: 400 / 10 moves    Stage 4: 560 /  9 moves",
        "  Stage 5: 750 /  8 moves    Stage 6+: +220 goal, min 6 moves",
        "  Stage clear bonus: moves_left * 25, then 'next' deals fresh.",
        "  Hint/hints: 15pt debt, 3/stage. Undo: 20pt debt, 3/stage.",
        "  Debt is paid from future points; undo/next cannot erase it.",
        "  Grade S: clear with half the moves left; D near miss, F out.",
        "  Loaded checkpoint boards are PRACTICE and ungraded.",
        "> ${m.notice}",
        buttons_row(m),
        "Type 'legend' to close.",
    ], "\n")
}

# ---------------------------------------------------------------------------
# JSON Records Export
# ---------------------------------------------------------------------------

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 {
            List.concat(out, [92, 34])
        } else if b == 92 {
            List.concat(out, [92, 92])
        } else if b == 10 {
            List.concat(out, [92, 110])
        } else if b == 13 {
            List.concat(out, [92, 114])
        } else if b == 9 {
            List.concat(out, [92, 116])
        } else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    cp = board_checkpoint(m)
    legal = legal_move_count(m.board)
    target = stage_target(m.stage)
    summary = "Prism Match ${m.phase}, stage ${m.stage.to_str()}, score ${m.score.to_str()}, best combo x${m.best_combo.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"prism-match\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"prism-match\"",
        "\"seed\":${m.seed.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"live_score\":${m.score.to_str()}",
        "\"last_points\":${m.last_points.to_str()}",
        "\"stage\":${m.stage.to_str()}",
        "\"stage_score\":${m.stage_score.to_str()}",
        "\"stage_target\":${target.to_str()}",
        "\"stage_remaining\":${if target > m.stage_score { (target - m.stage_score).to_str() } else { "0" }}",
        "\"moves_left\":${m.moves_left.to_str()}",
        "\"best_combo\":${m.best_combo.to_str()}",
        "\"last_combo\":${m.last_combo.to_str()}",
        "\"total_cleared\":${m.total_cleared.to_str()}",
        "\"total_waves\":${m.total_waves.to_str()}",
        "\"shuffles\":${m.shuffles.to_str()}",
        "\"undos\":${m.undos.to_str()}",
        "\"hints_left\":${m.hints_left.to_str()}",
        "\"undos_left\":${m.undos_left.to_str()}",
        "\"debt\":${m.debt.to_str()}",
        "\"grade\":${json_quote(grade_letter(m))}",
        "\"practice\":${if m.practice { "true" } else { "false" }}",
        "\"legal_moves\":${legal.to_str()}",
        "\"pending\":${if m.pending { "true" } else { "false" }}",
        "\"phase\":${json_quote(m.phase)}",
        "\"board_checkpoint\":${json_quote(cp)}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (PM1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "PM1:${m.seed.to_str()}:${count.to_str()}:${tape}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    match Str.split_on(raw, ":") {
        ["PM1", seed_str, count_str, tape] =>
            match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_mod or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                            canonical_tape = Str.join_with(List.map(cmds, canonical_cmd), ";")
                            if snapshot(replayed) == "PM1:${seed.to_str()}:${count.to_str()}:${canonical_tape}" { replayed } else { init(0) }
                        }
                    }
                }
                _ => init(0)
            }
        _ => init(0)
    }
}

# ---------------------------------------------------------------------------
# Test Helpers
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.board == b.board and
        a.rng == b.rng and
        a.score == b.score and
        a.stage == b.stage and
        a.stage_score == b.stage_score and
        a.moves_left == b.moves_left and
        a.best_combo == b.best_combo and
        a.phase == b.phase and
        a.notice == b.notice
}

view_ok : Str -> Bool
view_ok = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    lines_ok = List.all(Str.split_on(text, "\n"), |ln| List.len(Str.to_utf8(ln)) <= 78)
    no_esc and lines_ok
}

first_hint_cmd : Model -> Str
first_hint_cmd = |m| match Hint.first(bounds, m.board) {
    Ok(Hint.Choice.Found(mv)) =>
        "swap ${cell_row(mv.from_cell).to_str()} ${cell_col(mv.from_cell).to_str()} ${cell_row(mv.to_cell).to_str()} ${cell_col(mv.to_cell).to_str()}"
    _ => "shuffle"
}

play_n_hints : Model, U64 -> Model
play_n_hints = |m, n| {
    if n == 0 or m.phase != "playing" {
        m
    } else {
        play_n_hints(update(m, 1, first_hint_cmd(m)), n - 1)
    }
}

# Deadlocked 6x6 board (no 3-runs and no legal adjacent swaps, all 6 colors present).
deadlock_board : List(U8)
deadlock_board = [
    1, 2, 3, 4, 5, 6,
    3, 4, 5, 6, 1, 2,
    5, 6, 1, 2, 3, 4,
    2, 3, 4, 5, 6, 1,
    4, 5, 6, 1, 2, 3,
    6, 1, 2, 3, 4, 5,
]

# Controlled settled 6x6 board where swapping (0,1) and (1,1) triggers a horizontal run of 1s.
setup_h_match : List(U8)
setup_h_match = [
    1, 2, 1, 3, 4, 5,
    3, 1, 4, 5, 6, 2,
    2, 3, 5, 1, 2, 4,
    4, 5, 6, 2, 3, 1,
    5, 6, 1, 4, 5, 3,
    6, 4, 2, 6, 1, 2,
]

# Controlled settled 6x6 board where swapping (1,0) and (1,1) triggers a vertical run of 1s in col 0.
setup_v_match : List(U8)
setup_v_match = [
    1, 2, 3, 4, 5, 6,
    2, 1, 4, 5, 6, 3,
    1, 3, 5, 2, 4, 6,
    3, 4, 6, 5, 1, 2,
    4, 5, 2, 6, 3, 1,
    5, 6, 1, 3, 2, 4,
]

# Controlled settled 6x6 board where swapping (3,1) and (4,1) triggers a 2-wave no-refill cascade.
# Wave 1 clears row 3 cols 0..2 (1s); cols 0..2 drop so row 3 becomes 5,2,2,2 -> Wave 2 clears cols 1..3 (2s).
setup_cascade_board : List(U8)
setup_cascade_board = [
    4, 3, 5, 6, 1, 2,
    6, 4, 3, 1, 2, 5,
    5, 2, 2, 3, 4, 6,
    1, 2, 1, 2, 5, 3,
    3, 1, 4, 5, 6, 2,
    2, 5, 6, 4, 3, 1,
]

matched_eq : Runs.Bounds, List(U8), List(U64) -> Bool
matched_eq = |b, tiles, expected| match Runs.matched(b, tiles) {
    Ok(found) => found == expected
    Err(_) => Bool.False
}

# ---------------------------------------------------------------------------
# Unit, Property & Integration Expect Tests (64 tests)
# ---------------------------------------------------------------------------

# 1. Init creates a full, settled, playable 6x6 board with valid checkpoint.
expect {
    s = init(0)
    List.len(s.board) == 36 and
        List.all(s.board, |t| t >= 1 and t <= 6) and
        matched_eq(bounds, s.board, []) and
        legal_move_count(s.board) >= 1 and
        !s.pending and
        s.stage == 1 and
        s.moves_left == 12 and
        s.score == 0 and
        s.phase == "playing" and
        Str.starts_with(board_checkpoint(s), "PM1:")
}

# 2. Seed determinism and normalization mod 1_000_000.
expect {
    same_model(init(42), init(42)) and
        init(1000007).seed == 7 and
        init(1).board != init(2).board
}

# 3. `seed <n>` resets to deterministic seed n.
expect {
    s0 = update(init(0), 1, "seed 17")
    s1 = init(17)
    same_model(s0, s1) and s0.seed == 17
}

# 4. Multiple seeds (0..9) all initialize settled and playable.
expect {
    seeds = [0.U64, 1.U64, 2.U64, 3.U64, 4.U64, 5.U64, 6.U64, 7.U64, 8.U64, 9.U64]
    List.all(seeds, |sd| {
        s = init(sd)
        List.len(s.board) == 36 and matched_eq(bounds, s.board, []) and legal_move_count(s.board) >= 1
    })
}

# 5. Horizontal match via `swap` clears tiles, scores points, spends 1 move, keeps board settled.
expect {
    s0 = { ..init(0), board: setup_h_match, rng: 123 }
    s1 = update(s0, 1, "swap 0 1 1 1")
    s1.score >= 30 and
        s1.total_cleared >= 3 and
        s1.total_waves >= 1 and
        s1.moves_left == s0.moves_left - 1 and
        s1.last_combo >= 1 and
        s1.best_combo >= 1
}

# 6. Vertical match via `swap` clears tiles and scores correctly.
expect {
    s0 = { ..init(0), board: setup_v_match, rng: 55 }
    s1 = update(s0, 1, "swap 1 0 1 1")
    s1.score >= 30 and s1.total_cleared >= 3 and s1.moves_left == s0.moves_left - 1
}

# 7. `Runs.matched` detects horizontal, vertical, and plus-shaped runs without duplicates.
expect {
    plus = [0.U8, 4, 0, 4, 4, 4, 0, 4, 0]
    matched_eq({ columns: 3, rows: 3 }, plus, [1, 3, 4, 5, 7])
}

# 8. `Runs.clear_and_drop` compacts surviving tiles downward preserving order.
expect {
    step_res = Runs.clear_and_drop({ columns: 3, rows: 4 }, [1, 0, 2, 3, 4, 5, 6, 0, 7, 9, 9, 9])
    match step_res {
        Ok(st) => st.cleared == [9, 10, 11] and st.tiles == [0, 0, 0, 1, 0, 2, 3, 0, 5, 6, 4, 7]
        Err(_) => Bool.False
    }
}

# 9. Invalid swap: out of bounds is rejected cleanly without spending a move.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "swap 0 0 0 6")
    s1.board == s0.board and s1.moves_left == s0.moves_left and Str.contains(s1.notice, "out of bounds")
}

# 10. Invalid swap: non-adjacent tiles rejected cleanly without spending a move.
expect {
    s0 = { ..init(0), board: setup_h_match }
    s1 = update(s0, 1, "swap 0 0 0 2")
    s1.board == s0.board and s1.moves_left == s0.moves_left and Str.contains(s1.notice, "adjacent")
}

# 11. Invalid swap: same cell rejected cleanly without spending a move.
expect {
    s0 = { ..init(0), board: setup_h_match }
    s1 = update(s0, 1, "swap 1 1 1 1")
    s1.board == s0.board and s1.moves_left == s0.moves_left and Str.contains(s1.notice, "adjacent")
}

# 12. Invalid swap: swap creating no match rejected cleanly without spending a move.
expect {
    s0 = { ..init(0), board: setup_h_match }
    s1 = update(s0, 1, "swap 5 0 5 1")
    s1.board == s0.board and s1.moves_left == s0.moves_left and Str.contains(s1.notice, "No 3+ match")
}

# 13. Invalid swap: empty tile rejected cleanly via Turn.swap diagnostics.
expect {
    with_empty = List.map_with_index(setup_h_match, |t, i| if i == 0 { 0.U8 } else { t })
    s0 = { ..init(0), board: with_empty }
    s1 = update(s0, 1, "swap 0 0 0 1")
    s1.moves_left == s0.moves_left and Str.contains(s1.notice, "empty")
}

# 14. Malformed `swap` arguments return usage notice without changing board.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "swap 0 1")
    s2 = update(s0, 1, "swap a b c d")
    s1.board == s0.board and s2.board == s0.board and Str.contains(s1.notice, "Usage:") and Str.contains(s2.notice, "Usage:")
}

# 15. Cursor navigation `w/a/s/d` clamps safely to 0..5.
expect {
    s1 = play(init(0), ["w", "a", "s", "d", "d"])
    s2 = play(s1, ["s", "s", "s", "s", "s", "s", "d", "d", "d", "d", "d", "d"])
    s1.cursor_r == 1 and s1.cursor_c == 2 and s2.cursor_r == 5 and s2.cursor_c == 5
}

# 16. Cursor `pick` selects, deselects on same cell, and swaps adjacent cells.
expect {
    s0 = { ..init(0), board: setup_h_match, rng: 42 }
    s_sel = play(s0, ["d", "pick"])
    s_desel = update(s_sel, 1, "pick")
    s_swapped = play(s_sel, ["s", "pick"])
    s_sel.selected and
        s_sel.sel_r == 0 and s_sel.sel_c == 1 and
        !s_desel.selected and
        s_swapped.score >= 30 and
        !s_swapped.selected
}

# 17. Combo multiplier formula scales strictly with wave index and 4+ tile length bonus.
expect {
    wave_points(3, 1) == 30 and
        wave_points(4, 1) == 55 and
        wave_points(3, 2) == 60 and
        wave_points(3, 3) == 90 and
        score_waves([[0, 1, 2], [3, 4, 5]]).points == 90 and
        score_waves([[0, 1, 2], [3, 4, 5], [6, 7, 8]]).points == 180
}

# 18. `cascade` command integrates `Cascade.swap` + `Refill.fill` and scores multiple waves.
expect {
    s0 = { ..init(0), board: setup_cascade_board, rng: 77 }
    s1 = update(s0, 1, "cascade 3 1 4 1")
    s1.score >= 90 and
        s1.total_waves >= 2 and
        s1.best_combo >= 2 and
        List.len(s1.board) == 36 and
        List.all(s1.board, |t| t >= 1 and t <= 6)
}

# 19. `settle` command resolves pending runs via `Cascade.settle` and refills empty cells via `Refill.fill`.
expect {
    with_run = [
        1, 1, 1, 2, 3, 4,
        2, 3, 4, 5, 6, 1,
        3, 4, 5, 6, 1, 2,
        4, 5, 6, 1, 2, 3,
        5, 6, 1, 2, 3, 4,
        6, 1, 2, 3, 4, 5,
    ]
    s0 = { ..init(0), board: with_run, pending: Bool.True, rng: 9 }
    s1 = update(s0, 1, "settle")
    s1.total_cleared >= 3 and s1.score >= 30 and List.all(s1.board, |t| t >= 1 and t <= 6)
}

# 20. `Refill.fill` fills only empty cells and is deterministic.
expect {
    r1 = Refill.fill({ columns: 3, rows: 2 }, [0, 2, 0, 4, 0, 6], 12)
    r2 = Refill.fill({ columns: 3, rows: 2 }, [0, 2, 0, 4, 0, 6], 12)
    match (r1, r2) {
        (Ok(a), Ok(b)) => a.tiles == b.tiles and a.filled == 3 and List.get(a.tiles, 1) == Ok(2) and List.get(a.tiles, 3) == Ok(4)
        _ => Bool.False
    }
}

# 21. `hint` highlights a valid swap via `Hint.first`, spends no move, but
# charges 15pt debt (paid from the hinted swap's >=30 points).
expect {
    s0 = init(0)
    s1 = update(s0, 1, "hint")
    s1.hint_active and
        s1.moves_left == s0.moves_left and
        s1.hints_left == 2 and
        s1.debt == 15 and
        Str.contains(s1.notice, "Hint: swap") and
        Str.contains(s1.notice, "Cost 15") and
        update(s1, 1, first_hint_cmd(s1)).score >= 15
}

# 22. `hints` toggles legal move listing via `Hint.all` within 78 columns.
expect {
    s1 = update(init(0), 1, "hints")
    v = view(s1)
    s2 = update(s1, 1, "hints")
    s1.inspect == "hints" and Str.contains(v, "LEGAL SWAPS") and view_ok(v) and s2.inspect == ""
}

# 23. `shuffle` leaves a playable board unchanged per `Shuffle.recover` contract.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "shuffle")
    s1.board == s0.board and s1.rng == s0.rng and s1.shuffles == s0.shuffles and Str.contains(s1.notice, "already playable")
}

# 24. `shuffle` recovers a deadlocked board into a playable permutation preserving tile count.
expect {
    s0 = { ..init(0), board: deadlock_board, rng: 42 }
    s1 = update(s0, 1, "shuffle")
    s1.shuffles == s0.shuffles + 1 and
        legal_move_count(s1.board) >= 1 and
        matched_eq(bounds, s1.board, []) and
        List.len(s1.board) == 36
}

# 25. `ensure_playable` automatically shuffles deadlocked boards after a move.
expect {
    res = ensure_playable(deadlock_board, 99)
    res.shuffled and legal_move_count(res.board) >= 1 and matched_eq(bounds, res.board, [])
}

# 26. Reaching the target wins the stage (`stage_clear`, move bonus paid);
# `next` then deals a fresh board for the harder stage 2, score kept.
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 140, score: 140, moves_left: 5, rng: 3 }
    s1 = update(s0, 1, "swap 0 1 1 1")
    s2 = update(s1, 1, "next")
    s1.phase == "stage_clear" and
        s1.stage == 1 and
        s1.score >= 140 + 30 + (4 * move_bonus_points) and
        Str.contains(s1.notice, "STAGE 1 CLEAR") and
        s2.phase == "playing" and
        s2.stage == 2 and
        s2.stage_score == 0 and
        s2.moves_left == stage_moves(2) and
        stage_target(s2.stage) > stage_target(1) and
        s2.score == s1.score and
        matched_eq(bounds, s2.board, []) and
        legal_move_count(s2.board) >= 1
}

# 27. Escalating stage targets strictly increase and move budgets tighten across stages 1..6.
expect {
    stage_target(1) < stage_target(2) and
        stage_target(2) < stage_target(3) and
        stage_target(3) < stage_target(4) and
        stage_target(4) < stage_target(5) and
        stage_target(5) < stage_target(6) and
        stage_moves(1) >= stage_moves(2) and
        stage_moves(2) >= stage_moves(3) and
        stage_moves(3) >= stage_moves(4) and
        stage_moves(4) >= stage_moves(5) and
        stage_moves(5) >= stage_moves(6)
}

# 28. Move exhaustion transitions to `out_of_moves` and blocks further swaps until undo/reset.
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 0, moves_left: 1, rng: 11 }
    s1 = update(s0, 1, "swap 0 1 1 1")
    s2 = update(s1, 1, first_hint_cmd(s1))
    s1.phase == "out_of_moves" and
        s1.moves_left == 0 and
        s2.phase == "out_of_moves" and
        s2.score == s1.score and
        Str.contains(s2.notice, "Out of moves")
}

# 29. `undo` restores prior board, score, moves, and phase (including recovering from `out_of_moves`).
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 0, moves_left: 1, rng: 11 }
    s1 = update(s0, 1, "swap 0 1 1 1")
    s2 = update(s1, 1, "undo")
    s1.phase == "out_of_moves" and
        s2.phase == "playing" and
        s2.board == s0.board and
        s2.score == s0.score and
        s2.moves_left == s0.moves_left and
        s2.undos == 1
}

# 30. `reset` restores initial state for the current seed cleanly.
expect {
    s0 = init(19)
    s1 = play(s0, [first_hint_cmd(s0), "d", "pick"])
    s2 = update(s1, 1, "reset")
    s2.seed == 19 and s2.score == 0 and s2.stage == 1 and s2.board == s0.board and s2.moves_left == s0.moves_left
}

# 31. `Checkpoint.encode` / `load` command round-trips the 6x6 board state cleanly.
expect {
    s0 = play(init(5), [first_hint_cmd(init(5))])
    tok = board_checkpoint(s0)
    loaded = update(init(0), 1, "load ${tok}")
    bad = update(init(0), 1, "load PM1:bad:token")
    loaded.board == s0.board and
        loaded.seed == s0.seed and
        loaded.total_cleared == s0.total_cleared and
        Str.contains(bad.notice, "Bad checkpoint")
}

# 32. Canonical `PM1:<seed>:<count>:<tape>` snapshot/restore round-trips initial and mid-game states.
expect {
    s0 = init(0)
    h1 = first_hint_cmd(init(23))
    s1 = play(init(23), [h1, "d", "s", "hint"])
    Str.starts_with(snapshot(s0), "PM1:0:0:") and
        Str.starts_with(snapshot(s1), "PM1:23:4:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 33. Malformed `PM1:` snapshots (including 6-field board checkpoints) fall back cleanly to `init(0)`.
expect {
    cp6 = board_checkpoint(init(7))
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("PM2:0:0:"), init(0)) and
        same_model(restore("PM1:01:0:"), init(0)) and
        same_model(restore("PM1:0:2:hint"), init(0)) and
        same_model(restore("PM1:0:0:extra"), init(0)) and
        same_model(restore("PM1:1000000:0:"), init(0)) and
        same_model(restore(cp6), init(0))
}

# 34. `records` JSON contains required keys, `board_checkpoint`, and `app_result` score schema.
expect {
    s = play_n_hints(init(3), 2)
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"prism-match\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"score\"") and
        Str.contains(rec, "\"score\":${s.score.to_str()}") and
        Str.contains(rec, "\"stage\":${s.stage.to_str()}") and
        Str.contains(rec, "\"best_combo\":${s.best_combo.to_str()}") and
        Str.contains(rec, "\"board_checkpoint\":\"PM1:")
}

# 35. `stdio_program` toggles JSON records on `"records"` and restores ASCII view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS") and
        view_ok(stdio_view(m2))
}

# 36. All views (`main`, `help`, `legend`, `hints`, `checkpoint`) are escape-free (`0x1B`-free) and <= 78 cols; layout & wants match.
expect {
    s0 = init(0)
    v_main = view(s0)
    v_help = view(update(s0, 1, "help"))
    v_legend = view(update(s0, 1, "legend"))
    v_hints = view(update(s0, 1, "hints"))
    v_cp = view(update(play(s0, [first_hint_cmd(s0), "hint", "d"]), 1, "checkpoint"))
    view_ok(v_main) and
        view_ok(v_help) and
        view_ok(v_legend) and
        view_ok(v_hints) and
        view_ok(v_cp) and
        layout(s0, 80, 24) == v_main and
        Str.starts_with(wants(s0), "{") and
        Str.contains(v_main, "PRISM MATCH")
}

# 37. Win flow end-to-end: swaps blocked at `stage_clear`, live score shown in
# view + records, button row present, `[Next]` button advances.
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 140, score: 140, moves_left: 5, rng: 3 }
    won = update(s0, 1, "swap 0 1 1 1")
    blocked = update(won, 1, first_hint_cmd(won))
    nxt = update(won, 1, "[Next]")
    won.phase == "stage_clear" and
        blocked.score == won.score and
        Str.contains(blocked.notice, "next") and
        Str.contains(view(won), "Buttons: [Next] [Undo] [Reset]") and
        Str.contains(view(won), "Score ${won.score.to_str()}") and
        Str.contains(records(won), "\"live_score\":${won.score.to_str()}") and
        Str.contains(records(won), "\"stage_remaining\":0") and
        nxt.stage == 2 and
        view_ok(view(nxt))
}

# 38. `next` is locked mid-stage; from `out_of_moves` it retries the same
# stage on a fresh board with the failed stage's points rolled back.
expect {
    locked = update(init(0), 1, "next")
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 0, score: 500, moves_left: 1, rng: 11 }
    out = update(s0, 1, "swap 0 1 1 1")
    retry = update(out, 1, "next")
    locked.stage == 1 and
        Str.contains(locked.notice, "unlocks") and
        out.phase == "out_of_moves" and
        retry.phase == "playing" and
        retry.stage == 1 and
        retry.stage_score == 0 and
        retry.moves_left == stage_moves(1) and
        retry.score == 500 and
        matched_eq(bounds, retry.board, []) and
        legal_move_count(retry.board) >= 1
}

# 39. Arrow/word/button aliases canonicalise onto one tape spelling.
expect {
    a = play(init(23), ["down", "right", "enter"])
    b = play(init(23), ["s", "d", "pick"])
    c = play(init(23), ["[Hint]", "[Undo]"])
    d = play(init(23), ["hint", "undo"])
    same_model(a, b) and
        snapshot(a) == "PM1:23:3:s;d;pick" and
        same_model(c, d) and
        snapshot(c) == "PM1:23:2:hint;undo" and
        canonical_cmd("  ArrowUp ") == "w" and
        canonical_cmd("SW 0 1 1 1") == "swap 0 1 1 1"
}

# 40. Legacy snapshot tapes with raw aliases / extra spaces still restore.
expect {
    legacy = restore("PM1:23:3:down;right;h")
    modern = play(init(23), ["s", "d", "hint"])
    spaced = restore("PM1:23:2:down;  right")
    same_model(legacy, modern) and
        spaced.cursor_r == 1 and
        spaced.cursor_c == 1 and
        snapshot(spaced) == "PM1:23:2:s;d"
}

# 41. Undo after `next` returns to the `stage_clear` win state; `next` again
# re-deals stage 2 deterministically.
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 140, score: 140, moves_left: 5, rng: 3 }
    won = update(s0, 1, "swap 0 1 1 1")
    nxt = update(won, 1, "next")
    back = update(nxt, 1, "undo")
    again = update(back, 1, "next")
    back.phase == "stage_clear" and
        back.stage == 1 and
        back.score == won.score and
        again.stage == 2 and
        again.board == nxt.board and
        again.score == nxt.score
}

# 42. Playing hint swaps to completion reaches a terminal phase (win or out
# of moves) within the stage move budget, with consistent live score.
expect {
    done = play_n_hints(init(0), 12)
    (done.phase == "stage_clear" or done.phase == "out_of_moves") and
        done.score >= done.stage_score and
        Str.contains(records(done), "\"live_score\":${done.score.to_str()}") and
        view_ok(view(done))
}

# 43. `hint` parks the cursor on the hinted tile so `pick` can act on it.
expect {
    s1 = update(init(0), 1, "hint")
    s1.hint_active and
        s1.cursor_r == cell_row(s1.hint_from) and
        s1.cursor_c == cell_col(s1.hint_from) and
        update(s1, 1, "pick").selected
}

# 44. Snapshot/restore round-trips a tape containing locked `next`, hint and
# undo; `[Reset]` button resets like `reset` and clears the tape.
expect {
    s1 = play(init(9), ["next", "hint", "undo", "down"])
    reset = update(s1, 1, "[Reset]")
    same_model(restore(snapshot(s1)), s1) and
        snapshot(s1) == "PM1:9:4:next;hint;undo;s" and
        reset.score == 0 and
        reset.stage == 1 and
        snapshot(reset) == "PM1:9:0:"
}

# 45. Win played to completion from a fresh seed: hint swaps (>=30 pts each)
# clear Stage 1 (150 pts) within 5 moves, bonus paid, [Next]-style `next`
# escalates to Stage 2 with a higher goal and a fresh goal line.
expect {
    done = play_n_hints(init(0), 12)
    nxt = update(done, 1, "next")
    done.phase == "stage_clear" and
        done.moves_left >= 7 and
        done.score > done.stage_score and
        Str.contains(view(done), "Goal met!") and
        nxt.phase == "playing" and
        nxt.stage == 2 and
        nxt.moves_left == stage_moves(2) and
        stage_target(nxt.stage) > stage_target(1) and
        Str.contains(view(nxt), "Goal: 260 pts in 11 moves") and
        Str.contains(view(nxt), "Buttons: [W] [A] [S] [D] [Pick] [Hint] [Undo] [Reset]") and
        view_ok(view(nxt))
}

# 46. Lose played to completion at an escalated stage: six real hint swaps
# cannot reach the Stage 100 goal, so the run ends out_of_moves and `next`
# retries the same stage with the failed stage's points rolled back.
expect {
    s0 = { ..init(0), stage: 100, score: 5000, stage_score: 0, moves_left: stage_moves(100) }
    done = play_n_hints(s0, 12)
    retry = update(done, 1, "next")
    done.phase == "out_of_moves" and
        done.moves_left == 0 and
        done.stage_score < stage_target(100) and
        Str.contains(view(done), "Goal missed by") and
        retry.phase == "playing" and
        retry.stage == 100 and
        retry.stage_score == 0 and
        retry.score == 5000 and
        retry.moves_left == stage_moves(100) and
        legal_move_count(retry.board) >= 1
}

# 47. DANGER feedback + pace on the goal line when moves run low; declared
# state-aware button row present in overlay views too; hint states its cost
# (no exact payoff preview).
expect {
    low = { ..init(0), moves_left: 2, stage_score: 0 }
    hinted = update(init(0), 1, "hint")
    Str.contains(view(low), "DANGER: 2 move(s) left") and
        Str.contains(view(low), "need 75/move") and
        Str.contains(view(update(low, 1, "hints")), "Buttons: [W] [A] [S] [D] [Pick] [Hint] [Reset]") and
        Str.contains(view(update(low, 1, "legend")), "Buttons: [W] [A] [S] [D] [Pick] [Hint] [Reset]") and
        Str.contains(view(update(low, 1, "checkpoint")), "Buttons: [W] [A] [S] [D] [Pick] [Hint] [Reset]") and
        view_ok(view(low)) and
        Str.contains(hinted.notice, "Cost 15") and
        hinted.debt == 15 and
        !Str.contains(hinted.notice, "clears")
}

# 48. `load` is recorded on the snapshot tape (dotted token), so
# snapshot/restore round-trips a checkpoint-loaded board; the dotted
# spelling also loads directly, and legacy alias tapes still restore.
expect {
    s0 = play(init(5), [first_hint_cmd(init(5))])
    tok = board_checkpoint(s0)
    loaded = update(init(0), 1, "load ${tok}")
    dotted = update(init(0), 1, "load ${dot_load_token(tok)}")
    same_model(restore(snapshot(loaded)), loaded) and
        Str.contains(snapshot(loaded), "load pm1.") and
        dotted.board == s0.board and
        same_model(restore("PM1:23:3:down;right;h"), play(init(23), ["s", "d", "hint"]))
}

# 49. Hint economy: 3 hints/stage at 15pt debt each, then capped; the full
# `hints` list charges the same (no free bypass), closing it is free.
expect {
    h = play(init(0), ["hint", "hint", "hint"])
    blocked = update(h, 1, "hint")
    list_blocked = update(h, 1, "hints")
    l1 = update(init(0), 1, "hints")
    l2 = update(l1, 1, "hints")
    l3 = update(l2, 1, "hints")
    h.hints_left == 0 and
        h.debt == 45 and
        h.moves_left == 12 and
        Str.contains(blocked.notice, "No hints left") and
        blocked.debt == 45 and
        list_blocked.inspect == "" and
        Str.contains(list_blocked.notice, "No hints left") and
        l1.inspect == "hints" and
        l1.hints_left == 2 and
        l1.debt == 15 and
        l2.inspect == "" and
        l2.hints_left == 2 and
        l2.debt == 15 and
        l3.hints_left == 1 and
        l3.debt == 30
}

# 50. Undo economy: 3 undos/stage at 20pt debt each; undo restores the board
# but never the spent allowance or the debt, so brute-force retry is capped.
expect {
    s0 = { ..init(0), board: setup_h_match, rng: 123 }
    u1 = play(s0, ["swap 0 1 1 1", "undo"])
    u2 = play(u1, ["swap 0 1 1 1", "undo"])
    u3 = play(u2, ["swap 0 1 1 1", "undo"])
    a4 = update(u3, 1, "swap 0 1 1 1")
    u4 = update(a4, 1, "undo")
    u1.board == s0.board and
        u1.score == 0 and
        u1.undos_left == 2 and
        u1.debt == 20 and
        u2.board == s0.board and
        u2.undos_left == 1 and
        u2.debt == 20 and
        u3.undos_left == 0 and
        u3.debt == 20 and
        Str.contains(u4.notice, "No undos left") and
        u4.board == a4.board and
        u4.score == a4.score
}

# 51. Forged checkpoint free-win blocked: a pending all-runs board (which
# `settle` would clear for huge free points) is rejected on `load`.
expect {
    forged = Checkpoint.encode({ board: List.repeat(1.U8, 36), seed: 1, start_seed: 0, cleared: 999, pending: Bool.True })
    match forged {
        Ok(tok) => {
            loaded = update(init(0), 1, "load ${tok}")
            loaded.board == init(0).board and
                loaded.score == 0 and
                loaded.total_cleared == 0 and
                Str.contains(loaded.notice, "rejected")
        }
        Err(_) => Bool.False
    }
}

# 52. State-aware declared Buttons rows; every label works verbatim as typed
# (cursor/pick to play, shuffle on deadlock, resolve when pending, next at
# stage clear), and locked buttons are not shown.
expect {
    dead = { ..init(0), board: deadlock_board, rng: 42 }
    with_run = [
        1, 1, 1, 2, 3, 4,
        2, 3, 4, 5, 6, 1,
        3, 4, 5, 6, 1, 2,
        4, 5, 6, 1, 2, 3,
        5, 6, 1, 2, 3, 4,
        6, 1, 2, 3, 4, 5,
    ]
    pend = { ..init(0), board: with_run, pending: Bool.True, rng: 9 }
    picked = play(init(0), ["[D]", "[Pick]"])
    shuffled = update(dead, 1, "[Shuffle]")
    resolved = update(pend, 1, "[Resolve]")
    Str.contains(view(init(0)), "Buttons: [W] [A] [S] [D] [Pick] [Hint] [Reset]") and
        picked.cursor_c == 1 and
        picked.selected and
        Str.contains(view(dead), "Buttons: [Shuffle] [Reset]") and
        legal_move_count(shuffled.board) >= 1 and
        shuffled.shuffles == dead.shuffles + 1 and
        Str.contains(view(pend), "Buttons: [Resolve] [Settle] [Reset]") and
        resolved.total_cleared >= 3 and
        resolved.score >= 30 and
        Str.contains(view({ ..init(0), phase: "stage_clear" }), "Buttons: [Next] [Reset]") and
        view_ok(view(dead)) and
        view_ok(view(pend))
}

# 53. WIN to completion: hint swaps clear Stage 1, the [Next] button deals
# the harder Stage 2 (score kept, allowances refilled, no debt carried).
expect {
    done = play_n_hints(init(0), 12)
    nxt = update(done, 1, "[Next]")
    done.phase == "stage_clear" and
        Str.contains(view(done), "Buttons: [Next] [Undo] [Reset]") and
        nxt.phase == "playing" and
        nxt.stage == 2 and
        nxt.score == done.score and
        nxt.hints_left == 3 and
        nxt.undos_left == 3 and
        nxt.debt == 0 and
        Str.contains(view(nxt), "Goal: 260 pts in 11 moves") and
        view_ok(view(nxt))
}

# 54. LOSE to completion: escalated Stage 100 runs out of moves, swaps are
# blocked with feedback, and [Next] retries the same stage preserving the
# pre-stage score and setup.
expect {
    s0 = { ..init(0), stage: 100, score: 5000, stage_score: 0, moves_left: stage_moves(100) }
    done = play_n_hints(s0, 12)
    blocked = update(done, 1, first_hint_cmd(done))
    retry = update(done, 1, "[Next]")
    done.phase == "out_of_moves" and
        done.moves_left == 0 and
        Str.contains(view(done), "Goal missed by") and
        Str.contains(view(done), "Buttons: [Next] [Undo] [Reset]") and
        blocked.score == done.score and
        Str.contains(blocked.notice, "Out of moves") and
        retry.phase == "playing" and
        retry.stage == 100 and
        retry.score == 5000 and
        retry.hints_left == 3 and
        retry.undos_left == 3 and
        retry.debt == 0 and
        retry.moves_left == stage_moves(100)
}

# 55. Tape cap is loud, not silent: at the cap, state-changing commands are
# refused (snapshot cannot diverge), overlays still open, [Reset] recovers;
# empty input gets feedback and is not recorded.
expect {
    full = { ..init(9), command_log: List.repeat("w", max_command_log) }
    blocked = update(full, 1, "hint")
    helped = update(full, 1, "help")
    reset = update(full, 1, "[Reset]")
    empty = update(init(0), 1, "   ")
    Str.contains(blocked.notice, "Tape full") and
        blocked.hints_left == 3 and
        blocked.debt == 0 and
        helped.inspect == "help" and
        snapshot(reset) == "PM1:9:0:" and
        reset.score == 0 and
        Str.contains(empty.notice, "help") and
        snapshot(empty) == snapshot(init(0)) and
        empty.board == init(0).board
}

# 56. No silent/dead controls: cursor edge, clear-with-nothing, and
# pick/hint/shuffle/resolve guards all answer without charging or mutating.
expect {
    pend = { ..init(0), pending: Bool.True }
    edge = update(init(0), 1, "w")
    clear0 = update(init(0), 1, "clear")
    pick_p = update(pend, 1, "pick")
    hint_p = update(pend, 1, "hint")
    shuffle_p = update(pend, 1, "shuffle")
    resolve_clear = update({ ..init(0), phase: "stage_clear" }, 1, "resolve")
    Str.contains(edge.notice, "Edge") and
        edge.cursor_r == 0 and
        Str.contains(clear0.notice, "Nothing to clear") and
        Str.contains(pick_p.notice, "resolve") and
        !pick_p.selected and
        Str.contains(hint_p.notice, "resolve") and
        hint_p.hints_left == 3 and
        hint_p.debt == 0 and
        Str.contains(shuffle_p.notice, "resolve") and
        shuffle_p.shuffles == pend.shuffles and
        Str.contains(resolve_clear.notice, "Stage over")
}

# 57. Snapshot/restore round-trips the hint/undo economy: hint debt is paid
# by the swap, undo debt remains, allowances stay spent after restore.
expect {
    s1 = play(init(23), ["hint", first_hint_cmd(init(23)), "undo"])
    restored = restore(snapshot(s1))
    same_model(restored, s1) and
        restored.debt == 20 and
        restored.hints_left == 2 and
        restored.undos_left == 2
}

# 58. Economy is visible: header and records expose hints/undos/debt, and
# the opening view states the goal line.
expect {
    s = update(init(0), 1, "hint")
    Str.contains(view(init(0)), "Goal: 150 pts in 12 moves") and
        Str.contains(view(s), "Hints 2 Undos 3 Debt 15") and
        Str.contains(records(s), "\"hints_left\":2") and
        Str.contains(records(s), "\"undos_left\":3") and
        Str.contains(records(s), "\"debt\":15") and
        view_ok(view(s))
}

# 59. Grade feedback: S clear played to completion, F lose played to
# completion, D near miss, and a live pace grade while playing.
expect {
    won = play_n_hints(init(0), 12)
    lost0 = { ..init(0), stage: 100, score: 5000, stage_score: 0, moves_left: stage_moves(100) }
    lost = play_n_hints(lost0, 12)
    near = { ..init(0), phase: "out_of_moves", stage_score: 140, moves_left: 0 }
    pace = { ..init(0), stage_score: 30, moves_left: 11 }
    won.phase == "stage_clear" and
        grade_letter(won) == "S" and
        Str.contains(view(won), "Grade: S clear") and
        Str.contains(records(won), "\"grade\":\"S\"") and
        Str.contains(records(won), "\"practice\":false") and
        lost.phase == "out_of_moves" and
        grade_letter(lost) == "F" and
        Str.contains(view(lost), "Grade: F") and
        grade_letter(near) == "D" and
        grade_letter(init(0)) == "-" and
        grade_letter(pace) == "S" and
        Str.contains(view(pace), "Grade: S pace") and
        view_ok(view(won)) and
        view_ok(view(lost))
}

# 60. A loaded checkpoint board is PRACTICE: ungraded in view/records,
# practice survives snapshot/restore, and reset/seed start a graded run.
expect {
    s0 = play(init(5), [first_hint_cmd(init(5))])
    loaded = update(init(0), 1, "load ${board_checkpoint(s0)}")
    restored = restore(snapshot(loaded))
    loaded.practice and
        grade_letter(loaded) == "P" and
        Str.contains(view(loaded), "PRACTICE") and
        Str.contains(view(loaded), "Grade: PRACTICE") and
        Str.contains(records(loaded), "\"practice\":true") and
        Str.contains(records(loaded), "\"grade\":\"P\"") and
        restored.practice and
        same_model(restored, loaded) and
        !update(loaded, 1, "reset").practice and
        !update(loaded, 1, "seed 5").practice and
        view_ok(view(loaded))
}

# 61. Junk input never executes and never closes a paid overlay: extra
# arguments are usage errors, unknown/malformed/rejected commands preserve
# inspect, and the recorded junk tape still restores exactly.
expect {
    played = update(init(0), 1, first_hint_cmd(init(0)))
    junk_reset = update(played, 1, "reset junk")
    junk_hint = update(init(0), 1, "hint junk")
    junk_next = update(init(0), 1, "next please")
    opened = update(init(0), 1, "hints")
    bogus = update(opened, 1, "bogus")
    malformed = update(opened, 1, "swap 0 0")
    setup = { ..init(0), board: setup_h_match, inspect: "hints" }
    rejected = update(setup, 1, "swap 5 0 5 1")
    junk_tape = play(init(0), ["hint junk", "bogus"])
    junk_reset.score == played.score and
        junk_reset.board == played.board and
        Str.contains(junk_reset.notice, "Usage: reset") and
        junk_hint.debt == 0 and
        junk_hint.hints_left == 3 and
        !junk_hint.hint_active and
        junk_next.stage == 1 and
        bogus.inspect == "hints" and
        malformed.inspect == "hints" and
        rejected.inspect == "hints" and
        rejected.moves_left == setup.moves_left and
        same_model(restore(snapshot(junk_tape)), junk_tape)
}

# 62. next -> hint -> undo -> next re-deals the identical board without
# refilling the spent hint/undo allowances.
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 1, stage_score: 140, score: 140, moves_left: 5, rng: 3 }
    won = update(s0, 1, "swap 0 1 1 1")
    nxt = update(won, 1, "next")
    hinted = update(nxt, 1, "hint")
    back = update(hinted, 1, "undo")
    again = update(back, 1, "next")
    nxt.hints_left == 3 and
        nxt.undos_left == 3 and
        hinted.hints_left == 2 and
        back.phase == "stage_clear" and
        back.hints_left == 2 and
        back.undos_left == 2 and
        again.stage == 2 and
        again.board == nxt.board and
        again.hints_left == 2 and
        again.undos_left == 2
}

# 63. Overlay-close buttons are declared and verbatim: [Help]/[Hints]/
# [Legend] close their overlay (hints close is free), main row ends [Help].
expect {
    help_open = update(init(0), 1, "help")
    hints_open = update(init(0), 1, "hints")
    hints_closed = update(hints_open, 1, "[Hints]")
    legend_open = update(init(0), 1, "legend")
    Str.contains(view(init(0)), "Buttons: [W] [A] [S] [D] [Pick] [Hint] [Reset] [Help]") and
        Str.contains(view(help_open), "[Reset] [Help]") and
        update(help_open, 1, "[Help]").inspect == "" and
        Str.contains(view(hints_open), "[Reset] [Hints]") and
        hints_closed.inspect == "" and
        hints_closed.hints_left == hints_open.hints_left and
        hints_closed.debt == hints_open.debt and
        Str.contains(view(legend_open), "[Reset] [Legend]") and
        update(legend_open, 1, "[Legend]").inspect == "" and
        view_ok(view(help_open)) and
        view_ok(view(hints_open))
}

# 64. Champion escalation: clearing Stage 5 grades CHAMPION and [Next]
# still escalates to Stage 6 (970 pts, 8 moves) with score kept.
expect {
    s0 = { ..init(0), board: setup_h_match, stage: 5, stage_score: 740, score: 3000, moves_left: 5, rng: 3 }
    won = update(s0, 1, "swap 0 1 1 1")
    nxt = update(won, 1, "[Next]")
    won.phase == "stage_clear" and
        Str.contains(view(won), "CHAMPION") and
        nxt.phase == "playing" and
        nxt.stage == 6 and
        stage_target(6) == 970 and
        nxt.moves_left == 8 and
        nxt.score == won.score and
        Str.contains(view(nxt), "Goal: 970 pts in 8 moves") and
        view_ok(view(nxt))
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
