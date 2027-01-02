import lib.RocNum
import lib.RocText
import lib.RocJson
import maze.Maze
import replay.Overlay
import primitives.Cohort

## Multi-stage pure 7x7 maze-chase game wrapping `id-chomper-maze` and
## `id-replay-overlay`. Deterministic seed rotates stages and scales stage
## clear bonuses; all moves, retries, resets, and stage switches are recorded
## canonically for `CM1:` snapshots and simultaneous ghost replay traces.

StageDef : {
    name : Str,
    raw : Str,
}

GraphTriple : {
    subject : Str,
    predicate : Str,
    object : Str,
}

Model : {
    seed : U64,
    stage : U64,
    lives : U64,
    banked_score : U64,
    stage_banked : U64,
    hints_used : U64,
    penalty : U64,
    best_score : U64,
    turns : U64,
    phase : Str,
    notice : Str,
    inspect : Str,
    history : Str,
    maze : Maze.State,
    start_player : U64,
    timeline : Overlay.Timeline,
    attempt_num : U64,
    attempt_tick : U64,
    attempt_frames : List(Overlay.Frame),
    attempt_open : Bool,
    heat : U64,
    grace : U64,
    continues : U64,
    practice : Bool,
    difficulty : Str,
}

StdioModel : {
    state : Model,
    inspect : Bool,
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

    stdio_program = { init, update: |st, ev| update(st, 1, ev), view }
}

stage_count : U64
stage_count = 5

max_lives : U64
max_lives = 3

max_u64 : U64
max_u64 = 18446744073709551615

max_attempts_cap : U64
max_attempts_cap = 24

max_frames_per_attempt : U64
max_frames_per_attempt = 128

max_snapshot_bytes : U64
max_snapshot_bytes = 4096

hint_cost : U64
hint_cost = 25

hint_cap : U64
hint_cap = 6

max_history_bytes : U64
max_history_bytes = 4000

continue_cost : U64
continue_cost = 50

stage_catalog : List(StageDef)
stage_catalog = [
    {
        name: "Pebble Hall",
        raw: Str.join_with([
            "#######",
            "#P...G#",
            "#.###.#",
            "#o....#",
            "#.###.#",
            "#.....#",
            "#######",
        ], ""),
    },
    {
        name: "Twin Pillars",
        raw: Str.join_with([
            "#######",
            "#P..o.#",
            "#.#.#.#",
            "#..G..#",
            "#.#.#.#",
            "#.o...#",
            "#######",
        ], ""),
    },
    {
        name: "Crossroads",
        raw: Str.join_with([
            "#######",
            "#..o..#",
            "#.#.#.#",
            "#P#G..#",
            "#.#.#.#",
            "#...o.#",
            "#######",
        ], ""),
    },
    {
        name: "Vault Loop",
        raw: Str.join_with([
            "#######",
            "#P.#..#",
            "#..#o.#",
            "#.G...#",
            "#.##.##",
            "#.....#",
            "#######",
        ], ""),
    },
    {
        name: "Citadel Ring",
        raw: Str.join_with([
            "#######",
            "#o...G#",
            "#.#.#.#",
            "#.P.#.#",
            "#.#...#",
            "#....o#",
            "#######",
        ], ""),
    },
]

fallback_stage : StageDef
fallback_stage = {
    name: "Pebble Hall",
    raw: "########P...G##.###.##o....##.###.##.....########",
}

fallback_maze : Maze.State
fallback_maze = {
    tiles: List.repeat(35, 49),
    player: 8,
    ghost: 12,
    spawn: 12,
    power: 0,
    points: 0,
    status: Maze.Status.Playing,
}

sat_add : U64, U64 -> U64
sat_add = |a, b| if a > max_u64 - b { max_u64 } else { a + b }

cell_x : U64 -> I64
cell_x = |cell| U64.to_i64_wrap(cell % 7)

cell_y : U64 -> I64
cell_y = |cell| U64.to_i64_wrap(cell / 7)

stage_index : U64, U64 -> U64
stage_index = |seed, stage_num| {
    base = if stage_num == 0 { 0 } else { stage_num - 1 }
    (base + (seed % stage_count)) % stage_count
}

stage_def : U64, U64 -> StageDef
stage_def = |seed, stage_num|
    match List.get(stage_catalog, stage_index(seed, stage_num)) {
        Ok(def) => def
        Err(_) => fallback_stage
    }

stage_bonus : U64, U64 -> U64
stage_bonus = |stage_num, seed| {
    base = if stage_num == 0 { 0 } else { (stage_num - 1) * 50 }
    100 + base + (seed % 25)
}

load_maze : U64, U64 -> Maze.State
load_maze = |seed, stage_num|
    match Maze.from_map(stage_def(seed, stage_num).raw) {
        Ok(m) => m
        Err(_) => fallback_maze
    }

total_score : Model -> U64
total_score = |m| {
    gross =
        if m.phase == "stage_clear" or m.phase == "won" {
            m.banked_score
        } else {
            sat_add(m.banked_score, m.maze.points)
        }
    if gross >= m.penalty { gross - m.penalty } else { 0 }
}

grade_of : Model -> Str
grade_of = |m| {
    score = total_score(m)
    raw =
        if score >= 1800 { "S" }
        else if score >= 1200 { "A" }
        else if score >= 800 { "B" }
        else if score >= 400 { "C" }
        else if score >= 100 { "D" }
        else { "F" }
    # A stage-select practice run can finish, but never out-grades C:
    # skipping stages is not a ranked clear.
    if m.practice and (raw == "S" or raw == "A" or raw == "B") { "C" } else { raw }
}

hint_cost_of : Model -> U64
hint_cost_of = |m| hint_cost + m.heat * 5

initial_frame : Maze.State -> Overlay.Frame
initial_frame = |ms| {
    tick: 0,
    x: cell_x(ms.player),
    y: cell_y(ms.player),
    state: "alive",
}

init : U64 -> Model
init = |seed| {
    ms = load_maze(seed, 1)
    {
        seed,
        stage: 1,
        lives: max_lives,
        banked_score: 0,
        stage_banked: 0,
        hints_used: 0,
        penalty: 0,
        best_score: 0,
        turns: 0,
        phase: "playing",
        notice: "Eat every pellet to clear the stage. Avoid G; O frightens G for 4 turns.",
        inspect: "",
        history: "",
        maze: ms,
        start_player: ms.player,
        timeline: Overlay.empty_with_cap(max_attempts_cap),
        attempt_num: 1,
        attempt_tick: 0,
        attempt_frames: [initial_frame(ms)],
        attempt_open: Bool.True,
        heat: 0,
        grace: 0,
        continues: 0,
        practice: Bool.False,
        difficulty: "normal",
    }
}

stdio_init : U64 -> StdioModel
stdio_init = |seed| { state: init(seed), inspect: Bool.False }

stdio_update : StdioModel, Str -> StdioModel
stdio_update = |m, line|
    if normalize_cmd(line) == "records" {
        { ..m, inspect: Bool.True }
    } else {
        { state: update(m.state, 1, line), inspect: Bool.False }
    }

stdio_view : StdioModel -> Str
stdio_view = |m|
    if m.inspect { records(m.state) } else { view(m.state) }

append_frame : List(Overlay.Frame), Overlay.Frame -> List(Overlay.Frame)
append_frame = |frames, frame|
    if List.len(frames) >= max_frames_per_attempt {
        frames
    } else {
        List.append(frames, frame)
    }

commit_attempt : Model, Overlay.Outcome -> { timeline : Overlay.Timeline, attempt_num : U64 }
commit_attempt = |m, outcome| {
    if !m.attempt_open {
        { timeline: m.timeline, attempt_num: m.attempt_num }
    } else {
        attempt : Overlay.Attempt
        attempt = {
            attempt_id: "a${U64.to_str(m.attempt_num)}",
            player_id: "p1",
            label: "S${U64.to_str(m.stage)}#${U64.to_str(m.attempt_num)}",
            seed: m.seed,
            frames: m.attempt_frames,
            outcome,
        }
        {
            timeline: Overlay.add_attempt(m.timeline, attempt),
            attempt_num: m.attempt_num + 1,
        }
    }
}

commit_failed_if_open : Model, Str -> { timeline : Overlay.Timeline, attempt_num : U64 }
commit_failed_if_open = |m, cause|
    commit_attempt(
        m,
        Failed({
            tick: m.attempt_tick,
            x: cell_x(m.maze.player),
            y: cell_y(m.maze.player),
            cause,
        }),
    )

ascii_lower : U8 -> U8
ascii_lower = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

trim_start : List(U8), U64 -> U64
trim_start = |bytes, i|
    match List.get(bytes, i) {
        Err(_) => i
        Ok(b) => if RocText.is_space(b) { trim_start(bytes, i + 1) } else { i }
    }

trim_end : List(U8), U64 -> U64
trim_end = |bytes, len|
    if len == 0 {
        0
    } else {
        match List.get(bytes, len - 1) {
            Err(_) => len
            Ok(b) => if RocText.is_space(b) { trim_end(bytes, len - 1) } else { len }
        }
    }

collapse_spaces : List(U8), U64, U64, Bool, List(U8) -> List(U8)
collapse_spaces = |bytes, i, end, prev_space, acc|
    if i >= end {
        acc
    } else {
        b = List.get(bytes, i) ?? 32
        if RocText.is_space(b) {
            if prev_space {
                collapse_spaces(bytes, i + 1, end, Bool.True, acc)
            } else {
                collapse_spaces(bytes, i + 1, end, Bool.True, List.append(acc, 32))
            }
        } else {
            collapse_spaces(bytes, i + 1, end, Bool.False, List.append(acc, ascii_lower(b)))
        }
    }

normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    bytes = Str.to_utf8(raw)
    start = trim_start(bytes, 0)
    end = trim_end(bytes, List.len(bytes))
    if start >= end {
        ""
    } else {
        RocText.text_of(collapse_spaces(bytes, start, end, Bool.False, []))
    }
}

parse_stage_cmd : Str -> Try(U64, [NoMatch])
parse_stage_cmd = |cmd| {
    bytes = Str.to_utf8(cmd)
    if List.len(bytes) < 7 {
        Err(NoMatch)
    } else {
        prefix = RocText.text_of(List.sublist(bytes, { start: 0, len: 6 }))
        if prefix != "stage " {
            Err(NoMatch)
        } else {
            rest = RocText.text_of(List.drop_first(bytes, 6))
            match U64.from_str(rest) {
                Ok(n) => if n >= 1 and n <= stage_count { Ok(n) } else { Err(NoMatch) }
                Err(_) => Err(NoMatch)
            }
        }
    }
}

parse_direction : Str -> Try(Maze.Direction, [NoMatch])
parse_direction = |cmd|
    match cmd {
        "^" => Ok(Maze.Direction.North)
        "v" => Ok(Maze.Direction.South)
        "<" => Ok(Maze.Direction.West)
        ">" => Ok(Maze.Direction.East)
        "w" => Ok(Maze.Direction.North)
        "up" => Ok(Maze.Direction.North)
        "n" => Ok(Maze.Direction.North)
        "north" => Ok(Maze.Direction.North)
        "s" => Ok(Maze.Direction.South)
        "down" => Ok(Maze.Direction.South)
        "south" => Ok(Maze.Direction.South)
        "a" => Ok(Maze.Direction.West)
        "left" => Ok(Maze.Direction.West)
        "west" => Ok(Maze.Direction.West)
        "d" => Ok(Maze.Direction.East)
        "right" => Ok(Maze.Direction.East)
        "e" => Ok(Maze.Direction.East)
        "east" => Ok(Maze.Direction.East)
        "." => Ok(Maze.Direction.Wait)
        "wait" => Ok(Maze.Direction.Wait)
        _ => Err(NoMatch)
    }

direction_token : Maze.Direction -> Str
direction_token = |dir|
    match dir {
        Maze.Direction.North => "N"
        Maze.Direction.East => "E"
        Maze.Direction.South => "S"
        Maze.Direction.West => "W"
        Maze.Direction.Wait => "."
    }

# Rejected input (junk / mistimed / blocked): an ERROR notice + a canonical
# tape token, but zero gameplay or navigation change -- no turn, no ghost
# move, no resource change, and the open panel stays open. The token replays
# to the same rejection from the same state, so snapshots stay exact and
# legacy tapes (which only recorded accepted commands) still restore.
reject : Model, Str, Str -> Model
reject = |m, tok, notice| { ..m, notice: "ERROR: ${notice}", history: "${m.history}${tok}" }

rejected_move_token : Maze.Direction -> Str
rejected_move_token = |dir|
    match dir {
        Maze.Direction.North => "^"
        Maze.Direction.East => ">"
        Maze.Direction.South => "v"
        Maze.Direction.West => "<"
        Maze.Direction.Wait => ","
    }

direction_word : Maze.Direction -> Str
direction_word = |dir|
    match dir {
        Maze.Direction.North => "north (w)"
        Maze.Direction.East => "east (d)"
        Maze.Direction.South => "south (s)"
        Maze.Direction.West => "west (a)"
        Maze.Direction.Wait => "wait (.)"
    }

# Hint reads only the visible board (tiles, actor cells, power): it never
# simulates Maze.play, so it cannot leak the ghost's next move or outcome.
hint_value : Model, Maze.Direction -> U64
hint_value = |m, dir| {
    px = m.maze.player % 7
    py = m.maze.player / 7
    target =
        match dir {
            Maze.Direction.North => if py == 0 { 49 } else { m.maze.player - 7 }
            Maze.Direction.South => if py == 6 { 49 } else { m.maze.player + 7 }
            Maze.Direction.West => if px == 0 { 49 } else { m.maze.player - 1 }
            Maze.Direction.East => if px == 6 { 49 } else { m.maze.player + 1 }
            Maze.Direction.Wait => m.maze.player
        }
    tile = if target >= 49 { 35 } else { List.get(m.maze.tiles, target) ?? 35 }
    if tile == 35 {
        0
    } else {
        dx = if target % 7 >= m.maze.ghost % 7 { target % 7 - m.maze.ghost % 7 } else { m.maze.ghost % 7 - target % 7 }
        dy = if target / 7 >= m.maze.ghost / 7 { target / 7 - m.maze.ghost / 7 } else { m.maze.ghost / 7 - target / 7 }
        dist = dx + dy
        if dist == 0 and m.maze.power == 0 {
            0
        } else {
            tile_pts = if tile == 46 { 30 } else if tile == 111 { 60 } else { 0 }
            move_pts =
                match dir {
                    Maze.Direction.Wait => 0
                    _ => 10
                }
            catch_pts = if dist == 0 and m.maze.power > 0 { 80 } else { 0 }
            if dist == 1 and m.maze.power == 0 {
                20
            } else {
                100 + tile_pts + move_pts + catch_pts + dist * 5
            }
        }
    }
}

hint_choice : Model -> Str
hint_choice = |m| {
    dirs = [Maze.Direction.North, Maze.Direction.East, Maze.Direction.South, Maze.Direction.West, Maze.Direction.Wait]
    best = List.fold(dirs, { dir: Maze.Direction.Wait, value: 0 }, |acc, dir| {
        value = hint_value(m, dir)
        if value > acc.value { { dir, value } } else { acc }
    })
    direction_word(best.dir)
}

apply_hint : Model -> Model
apply_hint = |m|
    if m.phase != "playing" {
        reject(m, "?", "Hint unavailable now: the stage is not in play. Use next, retry, or reset.")
    } else if m.hints_used >= hint_cap {
        reject(m, "?", "No hints left (${U64.to_str(hint_cap)} per session; retry/reset/restore do not refill them). No turn taken.")
    } else {
        used = m.hints_used + 1
        cost = hint_cost_of(m)
        {
            ..m,
            hints_used: used,
            penalty: sat_add(m.penalty, cost),
            notice: "Hint ${U64.to_str(used)}/${U64.to_str(hint_cap)} (-${U64.to_str(cost)} pts): try ${hint_choice(m)} next. Ghost moves after you.",
            inspect: "",
            history: "${m.history}?",
        }
    }

apply_move : Model, Maze.Direction -> Model
apply_move = |m, dir|
    if m.phase != "playing" {
        reject(
            m,
            rejected_move_token(dir),
            if m.phase == "stage_clear" {
                "Stage already clear: press next to advance, or retry/reset. No turn taken."
            } else if m.phase == "won" {
                "You already won: reset starts a new run. No turn taken."
            } else {
                "Out of lives: retry this stage or reset for a new run. No turn taken."
            },
        )
    } else {
        match Maze.play(m.maze, dir) {
            Err(_) => reject(m, rejected_move_token(dir), "Wall that way: blocked, no turn taken and the ghost did not move.")
            Ok(next_maze) => {
                next_tick = m.attempt_tick + 1
                next_turns = m.turns + 1
                tok = direction_token(dir)
                next_history = "${m.history}${tok}"
                px = cell_x(next_maze.player)
                py = cell_y(next_maze.player)
                match next_maze.status {
                    Maze.Status.Playing => {
                        # Loss eases: the first move after a respawn holds the
                        # ghost in place (grace), unless that move caught it.
                        gained_pts = if next_maze.points >= m.maze.points { next_maze.points - m.maze.points } else { 0 }
                        moved_maze =
                            if m.grace > 0 and gained_pts < 200 {
                                { ..next_maze, ghost: m.maze.ghost }
                            } else {
                                next_maze
                            }
                        state_label = if moved_maze.power > 0 { "powered" } else { "alive" }
                        frame = { tick: next_tick, x: px, y: py, state: state_label }
                        cur_total = if sat_add(m.banked_score, moved_maze.points) >= m.penalty { sat_add(m.banked_score, moved_maze.points) - m.penalty } else { 0 }
                        notice =
                            if m.grace > 0 {
                                "Grace turn: ghost held after respawn. ${U64.to_str(Maze.remaining(moved_maze))} pellet(s) left."
                            } else if moved_maze.power > 0 {
                                "Power active: ${U64.to_str(moved_maze.power)} turn(s) left. Chase g for +200!"
                            } else if moved_maze.points > m.maze.points {
                                "Scored +${U64.to_str(moved_maze.points - m.maze.points)}!"
                            } else {
                                "Moved. ${U64.to_str(Maze.remaining(moved_maze))} pellet(s) left."
                            }
                        {
                            ..m,
                            maze: moved_maze,
                            grace: 0,
                            turns: next_turns,
                            best_score: RocNum.max_u64(m.best_score, cur_total),
                            notice,
                            inspect: "",
                            history: next_history,
                            attempt_tick: next_tick,
                            attempt_frames: append_frame(m.attempt_frames, frame),
                            attempt_open: Bool.True,
                        }
                    }
                    Maze.Status.Won => {
                        # Win escalates: heat raises the clear bonus (and hint
                        # cost / danger radius); lives no longer refill.
                        bonus = stage_bonus(m.stage, m.seed) + m.heat * 25
                        heat_next = if m.heat < 5 { m.heat + 1 } else { 5 }
                        new_banked = sat_add(sat_add(m.banked_score, next_maze.points), bonus)
                        frame = { tick: next_tick, x: px, y: py, state: "cleared" }
                        committed = commit_attempt(
                            { ..m, attempt_frames: append_frame(m.attempt_frames, frame) },
                            Cleared,
                        )
                        is_loop_clear = m.stage % stage_count == 0
                        next_loop = m.stage / stage_count + 1
                        next_phase = "stage_clear"
                        notice =
                            if is_loop_clear and m.practice {
                                "Practice loop clear! Cleared stage ${U64.to_str(m.stage)} (+${U64.to_str(bonus)} bonus); grade capped at C. Next for Loop ${U64.to_str(next_loop)} or reset for ranked."
                            } else if is_loop_clear {
                                "Loop clear! Cleared stage ${U64.to_str(m.stage)} (+${U64.to_str(bonus)} bonus). Grade ${grade_of({ ..m, banked_score: new_banked, phase: "stage_clear" })}. Next for endless Loop ${U64.to_str(next_loop)}!"
                            } else {
                                "Stage ${U64.to_str(m.stage)} cleared! +${U64.to_str(bonus)} bonus. Heat ${U64.to_str(heat_next)}: stakes up, lives carry over. Enter next."
                            }
                        {
                            ..m,
                            maze: next_maze,
                            banked_score: new_banked,
                            best_score: RocNum.max_u64(m.best_score, if new_banked >= m.penalty { new_banked - m.penalty } else { 0 }),
                            turns: next_turns,
                            phase: next_phase,
                            notice,
                            inspect: "",
                            history: next_history,
                            timeline: committed.timeline,
                            attempt_num: committed.attempt_num,
                            attempt_tick: next_tick,
                            attempt_frames: append_frame(m.attempt_frames, frame),
                            attempt_open: Bool.False,
                            heat: heat_next,
                            grace: 0,
                        }
                    }
                    Maze.Status.Lost => {
                        frame = { tick: next_tick, x: px, y: py, state: "caught" }
                        committed = commit_attempt(
                            { ..m, attempt_frames: append_frame(m.attempt_frames, frame) },
                            Failed({ tick: next_tick, x: px, y: py, cause: "caught" }),
                        )
                        next_lives = if m.lives > 0 { m.lives - 1 } else { 0 }
                        heat_eased = if m.heat > 0 { m.heat - 1 } else { 0 }
                        cur_total = if sat_add(m.banked_score, next_maze.points) >= m.penalty { sat_add(m.banked_score, next_maze.points) - m.penalty } else { 0 }
                        if next_lives == 0 {
                            {
                                ..m,
                                maze: next_maze,
                                lives: 0,
                                best_score: RocNum.max_u64(m.best_score, cur_total),
                                turns: next_turns,
                                phase: "lost",
                                notice: "Caught by ghost! Out of lives (grade ${grade_of({ ..m, phase: "lost" })}). Retry continues for +${U64.to_str(continue_cost)} pts debt, or reset.",
                                inspect: "",
                                history: next_history,
                                timeline: committed.timeline,
                                attempt_num: committed.attempt_num,
                                attempt_tick: next_tick,
                                attempt_frames: append_frame(m.attempt_frames, frame),
                                attempt_open: Bool.False,
                                heat: heat_eased,
                                grace: 0,
                            }
                        } else {
                            respawned : Maze.State
                            respawned = {
                                ..next_maze,
                                player: m.start_player,
                                ghost: next_maze.spawn,
                                power: 0,
                                status: Maze.Status.Playing,
                            }
                            {
                                ..m,
                                maze: respawned,
                                lives: next_lives,
                                best_score: RocNum.max_u64(m.best_score, cur_total),
                                turns: next_turns,
                                phase: "playing",
                                notice: "Caught! ${U64.to_str(next_lives)} life/lives left. Respawned with a grace turn; heat eased to ${U64.to_str(heat_eased)}.",
                                inspect: "",
                                history: next_history,
                                timeline: committed.timeline,
                                attempt_num: committed.attempt_num,
                                attempt_tick: 0,
                                attempt_frames: [initial_frame(respawned)],
                                attempt_open: Bool.True,
                                heat: heat_eased,
                                grace: 1,
                            }
                        }
                    }
                }
            }
        }
    }

# banked: score carried into the fresh stage. Retry keeps what earlier
# stages banked (stage_banked); reset and stage-select start banking from
# 0, so replaying a cleared stage can never farm banked score. Assist
# debt (hints_used/penalty) and continues survive retry, reset (even after
# won/lost -- deliberately losing cannot launder hint debt), stage-select,
# and restore. Heat survives retry only; reset/stage-select cool it.
load_fresh_stage : Model, U64, Str, Str, Str, Bool, U64, Bool -> Model
load_fresh_stage = |m, stage_num, cause, hist_tok, notice, reset_turns, banked, practice| {
    committed = commit_failed_if_open(m, cause)
    ms = load_maze(m.seed, stage_num)
    {
        ..m,
        stage: stage_num,
        lives: max_lives,
        banked_score: banked,
        stage_banked: banked,
        hints_used: m.hints_used,
        penalty: m.penalty,
        heat: if hist_tok == "R" { m.heat } else { 0 },
        grace: 0,
        practice,
        turns: if reset_turns { 0 } else { m.turns },
        phase: "playing",
        notice,
        inspect: "",
        history: "${m.history}${hist_tok}",
        maze: ms,
        start_player: ms.player,
        timeline: committed.timeline,
        attempt_num: committed.attempt_num,
        attempt_tick: 0,
        attempt_frames: [initial_frame(ms)],
        attempt_open: Bool.True,
    }
}

advance_stage : Model -> Model
advance_stage = |m|
    if m.phase != "stage_clear" {
        reject(
            m,
            "x",
            if m.phase == "playing" {
                "Next unlocks after clearing this stage: ${U64.to_str(Maze.remaining(m.maze))} pellet(s) left. No turn taken."
            } else if m.phase == "won" {
                "Already won all ${U64.to_str(stage_count)} stages: reset starts a new run (same seed). No turn taken."
            } else {
                "Out of lives: retry this stage or reset for a new run. No turn taken."
            },
        )
    } else {
        next_stage = m.stage + 1
        ms = load_maze(m.seed, next_stage)
        def = stage_def(m.seed, next_stage)
        loop_tag = if next_stage > stage_count { " [Loop ${U64.to_str((next_stage - 1) / stage_count + 1)}]" } else { "" }
        {
            ..m,
            stage: next_stage,
            stage_banked: m.banked_score,
            lives: m.lives,
            grace: 0,
            phase: "playing",
            notice: "Stage ${U64.to_str(next_stage)}${loop_tag}: ${def.name}. Go! Heat ${U64.to_str(m.heat)}; lives carry over (no refill).",
            inspect: "",
            history: "${m.history}X",
            maze: ms,
            start_player: ms.player,
            attempt_tick: 0,
            attempt_frames: [initial_frame(ms)],
            attempt_open: Bool.True,
        }
    }

toggle_panel : Model, Str, Str -> Model
toggle_panel = |m, panel, tok|
    {
        ..m,
        inspect: if m.inspect == panel { "" } else { panel },
        history: "${m.history}${tok}",
    }

is_stage_attempt : Str -> Bool
is_stage_attempt = |cmd| {
    bytes = Str.to_utf8(cmd)
    List.len(bytes) >= 5 and RocText.text_of(List.sublist(bytes, { start: 0, len: 5 })) == "stage"
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _player_id, raw|
    # Tape bound: history can never outgrow the 4096-byte snapshot, so a
    # live state is always restorable. At the cap every command is an
    # ERROR with zero change (not even a tape token).
    if List.len(Str.to_utf8(m.history)) >= max_history_bytes {
        { ..m, notice: "ERROR: command tape full (${U64.to_str(max_history_bytes)}); snapshot now or start a new session. No change made." }
    } else {
        update_cmd(m, raw)
    }

update_cmd : Model, Str -> Model
update_cmd = |m, raw| {
    # Aliases/case are canonicalised here, before anything is recorded on
    # the snapshot tape: only the canonical token ever reaches history.
    cmd = normalize_cmd(raw)
    match cmd {
        "" => reject(m, "_", "No command entered: tap a button below or type help. No turn taken.")
        "retry" | "restart" => {
            continued = m.phase == "lost" or m.phase == "won"
            fresh = load_fresh_stage(m, m.stage, "retry", "R", if continued { "Continued stage ${U64.to_str(m.stage)} after ${m.phase}: +${U64.to_str(continue_cost)} pts debt, heat kept, assist debt stands." } else { "Retried stage ${U64.to_str(m.stage)}. Earlier banked score and best kept; hint penalty stands." }, Bool.False, m.stage_banked, m.practice)
            if continued {
                { ..fresh, penalty: sat_add(fresh.penalty, continue_cost), continues: fresh.continues + 1 }
            } else {
                fresh
            }
        }
        "reset" =>
            load_fresh_stage(m, 1, "retry", "Z", "Reset to Stage 1 (same seed, ranked). Best kept; hint/continue debt stands, heat cooled.", Bool.True, 0, Bool.False)
        "next" | "continue" => advance_stage(m)
        "hint" => apply_hint(m)
        "trace" => toggle_panel(m, "trace", "t")
        "graph" => toggle_panel(m, "graph", "g")
        "help" | "commands" => toggle_panel(m, "help", "h")
        "legend" => toggle_panel(m, "legend", "l")
        "play" | "back" =>
            if m.inspect == "" {
                reject(m, "P", "Already on the board: move with w/a/s/d or tap a button below. No turn taken.")
            } else {
                { ..m, inspect: "", history: "${m.history}p" }
            }
        _ =>
            match parse_stage_cmd(cmd) {
                Ok(n) => {
                    def = stage_def(m.seed, n)
                    load_fresh_stage(m, n, "switch", U64.to_str(n), "Practice stage ${U64.to_str(n)}: ${def.name}. Banking restarts at 0, grade capped at C; best and assist debt kept.", Bool.False, 0, Bool.True)
                }
                Err(_) =>
                    match parse_direction(cmd) {
                        Ok(dir) => apply_move(m, dir)
                        Err(_) =>
                            if is_stage_attempt(cmd) {
                                reject(m, ":", "Stage must be stage 1 to stage ${U64.to_str(stage_count)}. No turn taken.")
                            } else {
                                reject(m, "!", "Unknown command: tap a button below or type help. No turn taken.")
                            }
                    }
            }
    }
}

tile_glyph : Model, U64 -> Str
tile_glyph = |m, idx|
    if idx == m.maze.player and idx == m.maze.ghost {
        "X"
    } else if idx == m.maze.player {
        "@"
    } else if idx == m.maze.ghost {
        if m.maze.power > 0 { "g" } else { "G" }
    } else {
        b = List.get(m.maze.tiles, idx) ?? 35
        if b == 35 { "#" }
        else if b == 46 { "." }
        else if b == 111 { "O" }
        else { " " }
    }

render_row : Model, U64 -> Str
render_row = |m, y|
    Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6], |x| tile_glyph(m, y * 7 + x)), "")

render_board : Model -> Str
render_board = |m|
    Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6], |y| render_row(m, y)), "\n")

phase_label : Str -> Str
phase_label = |phase|
    match phase {
        "playing" => "PLAYING"
        "stage_clear" => "STAGE CLEAR"
        "won" => "WON"
        "lost" => "LOST"
        _ => phase
    }

ghost_adjacent : Model -> Bool
ghost_adjacent = |m| {
    px = m.maze.player % 7
    py = m.maze.player / 7
    gx = m.maze.ghost % 7
    gy = m.maze.ghost / 7
    dx = if px >= gx { px - gx } else { gx - px }
    dy = if py >= gy { py - gy } else { gy - py }
    dx + dy <= 1
}

ghost_distance : Model -> U64
ghost_distance = |m| {
    px = m.maze.player % 7
    py = m.maze.player / 7
    gx = m.maze.ghost % 7
    gy = m.maze.ghost / 7
    dx = if px >= gx { px - gx } else { gx - px }
    dy = if py >= gy { py - gy } else { gy - py }
    dx + dy
}

danger_label : Model -> Str
danger_label = |m|
    if m.phase != "playing" {
        "NONE"
    } else if m.maze.power > 0 and ghost_adjacent(m) {
        "POWERED"
    } else if m.maze.power == 0 and ghost_adjacent(m) {
        "HIGH"
    } else if m.heat >= 2 and ghost_distance(m) <= 2 {
        "WATCH"
    } else {
        "LOW"
    }

render_hud : Model -> Str
render_hud = |m| {
    def = stage_def(m.seed, m.stage)
    title = "CHOMPER MAZE  S${U64.to_str(m.stage)}/${U64.to_str(stage_count)} ${def.name}  [${phase_label(m.phase)}]"
    stats = "Score: ${U64.to_str(total_score(m))}  Best: ${U64.to_str(m.best_score)}  Lives: ${U64.to_str(m.lives)}  Power: ${U64.to_str(m.maze.power)}  Pellets: ${U64.to_str(Maze.remaining(m.maze))}"
    summary = "GOAL: ${U64.to_str(Maze.remaining(m.maze))} pellets left | SCORE: ${U64.to_str(total_score(m))} | GRADE: ${grade_of(m)} | DANGER: ${danger_label(m)} | Seed: ${U64.to_str(m.seed)} | Heat: ${U64.to_str(m.heat)} | Grace: ${U64.to_str(m.grace)}${if m.practice { " | PRACTICE" } else { "" }}"
    "${title}\n${stats}\n${summary}"
}

has_marker_at : List(Overlay.FailureMarker), I64, I64 -> Bool
has_marker_at = |markers, x, y|
    List.any(markers, |mk| mk.x == x and mk.y == y)

ghost_count_at : List(Overlay.GhostSample), I64, I64 -> U64
ghost_count_at = |samples, x, y|
    List.len(List.keep_if(samples, |s| s.x == x and s.y == y))

render_trace_row : Model, List(Overlay.GhostSample), List(Overlay.FailureMarker), U64 -> Str
render_trace_row = |m, samples, markers, y|
    Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6], |x| {
        idx = y * 7 + x
        ix = U64.to_i64_wrap(x)
        iy = U64.to_i64_wrap(y)
        b = List.get(m.maze.tiles, idx) ?? 35
        if b == 35 {
            "#"
        } else if has_marker_at(markers, ix, iy) {
            "X"
        } else if idx == m.maze.player {
            "@"
        } else {
            cnt = ghost_count_at(samples, ix, iy)
            if cnt >= 2 { "+" }
            else if cnt == 1 { "g" }
            else if b == 46 { "." }
            else if b == 111 { "O" }
            else { " " }
        }
    }), "")

view_trace : Model -> Str
view_trace = |m| {
    dur = Overlay.duration_ticks(m.timeline)
    samples = Overlay.sample_at(m.timeline, m.attempt_tick)
    markers = Overlay.failure_markers(m.timeline, dur)
    grid = Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6], |y| render_trace_row(m, samples, markers, y)), "\n")
    marker_lines = List.map(List.take_first(markers, 6), |mk|
        "  ${mk.label} [${mk.cause}] t=${U64.to_str(mk.tick)} (${I64.to_str(mk.x)},${I64.to_str(mk.y)})"
    )
    marker_block = if List.is_empty(marker_lines) {
        "  (No failure markers yet.)"
    } else {
        Str.join_with(marker_lines, "\n")
    }
    attempt_count = U64.to_str(List.len(m.timeline.attempts))
    live_state = if m.attempt_open { "open" } else { "closed" }
    "${render_hud(m)}\n${m.notice}\n[REPLAY TRACE]  attempts=${attempt_count}  duration=${U64.to_str(dur)}  live=${live_state} t=${U64.to_str(m.attempt_tick)}\n${grid}\nMarkers (X=failure, g=ghost, +=overlap):\n${marker_block}\n${buttons_row(m)} [play]\nButtons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]"
}

view_graph : Model -> Str
view_graph = |m| {
    lines = List.map(graph_triples(m), |t| "${t.subject} | ${t.predicate} | ${t.object}")
    body = Str.join_with(lines, "\n")
    "${render_hud(m)}\n${m.notice}\n[GRAPH RECORDS]\n${body}\n${buttons_row(m)} [play]\nButtons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]"
}

view_help : Model -> Str
view_help = |m| {
    "${render_hud(m)}\n${m.notice}\n[HELP]\nGoal: eat every pellet in all ${U64.to_str(stage_count)} stages. G is fatal unless you ate O (power); then catch g for +200.\n  Move: w/a/s/d, up/down/left/right, n/e/s/west, ^/v/</> (w=North)\n  Wait: . or wait (ghost still takes a turn, except a grace turn after respawn)\n  Hint: hint suggests a move from the visible board, -(25+5*heat) pts, max ${U64.to_str(hint_cap)} per session (debt survives retry/reset/restore)\n  Stage: stage 1..${U64.to_str(stage_count)} (practice jump; banking restarts at 0, grade capped at C)\n  Flow: retry (restart stage; after won/lost a +${U64.to_str(continue_cost)} pts continue) | next (after clear; heat up, lives carry over) | reset (stage 1, same seed, ranked; debt stands)\n  Panels: trace | graph | help | legend | play\n  Scoring: pellet +10, power +50, ghost +200, clear bonus +100..+424 with heat, grade F/D/C/B/A/S at 0/100/400/800/1200/1800\n  Blocked/unknown input is an ERROR and changes nothing (no turn, panel stays).\n${buttons_row(m)} [play]\nButtons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]"
}

view_legend : Model -> Str
view_legend = |m| {
    "${render_hud(m)}\n${m.notice}\n[LEGEND]\n  #  Wall (closed border)\n  @  Player (Chomper)\n  G  Ghost (chasing - fatal without power)\n  g  Ghost (frightened - catch for +200)\n  X  Collision / failure marker\n  .  Pellet (+10)\n  O  Power pellet (+50, 4 power turns)\n     Open floor\n${buttons_row(m)} [play]\nButtons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]"
}

buttons_row : Model -> Str
buttons_row = |m|
    if m.phase == "stage_clear" {
        "Buttons: [next] [retry] [reset] [trace] [graph] [help] [legend]"
    } else if m.phase == "won" or m.phase == "lost" {
        "Buttons: [retry] [reset] [trace] [graph] [help] [legend]"
    } else {
        "Buttons: [w] [a] [s] [d] [.] [hint] [retry] [reset] [help] [legend] [trace] [graph]"
    }

view : Model -> Str
view = |m|
    match m.inspect {
        "trace" => view_trace(m)
        "graph" => view_graph(m)
        "help" => view_help(m)
        "legend" => view_legend(m)
        _ => {
            danger =
                if m.phase == "playing" and m.maze.power == 0 and ghost_adjacent(m) {
                    "DANGER: ghost beside you! Move away or it catches you next turn.\n"
                } else if m.phase == "playing" and m.maze.power > 0 and ghost_adjacent(m) {
                    "Powered: catch g now for +200!\n"
                } else {
                    ""
                }
            goal = "Goal: eat all ${U64.to_str(Maze.remaining(m.maze))} pellet(s) left on stage ${U64.to_str(m.stage)}/${U64.to_str(stage_count)}, then next. Avoid G unless powered by O."
            status = "Grade: ${grade_of(m)}  Turns: ${U64.to_str(m.turns)}  Hints: ${U64.to_str(m.hints_used)}/${U64.to_str(hint_cap)} (-${U64.to_str(hint_cost_of(m))} pts each)  Continues: ${U64.to_str(m.continues)}  Tape: ${U64.to_str(List.len(Str.to_utf8(m.history)))}/${U64.to_str(max_history_bytes)}"
            "${render_hud(m)}\n${goal}\n${render_board(m)}\n${danger}${m.notice}\n${status}\n${buttons_row(m)}\nButtons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]"
        }
    }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

json_quote : Str -> Str
json_quote = |text| {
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

graph_triples : Model -> List(GraphTriple)
graph_triples = |m| {
    subj = "id.chomper-maze/v1:seed:${U64.to_str(m.seed)}:state"
    def = stage_def(m.seed, m.stage)
    base = [
        { subject: subj, predicate: "phase", object: m.phase },
        { subject: subj, predicate: "stage", object: U64.to_str(m.stage) },
        { subject: subj, predicate: "stage_name", object: def.name },
        { subject: subj, predicate: "score", object: U64.to_str(total_score(m)) },
        { subject: subj, predicate: "best_score", object: U64.to_str(m.best_score) },
        { subject: subj, predicate: "lives", object: U64.to_str(m.lives) },
        { subject: subj, predicate: "power", object: U64.to_str(m.maze.power) },
        { subject: subj, predicate: "pellets_left", object: U64.to_str(Maze.remaining(m.maze)) },
        { subject: subj, predicate: "turns", object: U64.to_str(m.turns) },
        { subject: subj, predicate: "hints_used", object: U64.to_str(m.hints_used) },
        { subject: subj, predicate: "penalty", object: U64.to_str(m.penalty) },
        { subject: subj, predicate: "grade", object: grade_of(m) },
        { subject: subj, predicate: "heat", object: U64.to_str(m.heat) },
        { subject: subj, predicate: "grace", object: U64.to_str(m.grace) },
        { subject: subj, predicate: "continues", object: U64.to_str(m.continues) },
        { subject: subj, predicate: "practice", object: if m.practice { "true" } else { "false" } },
    ]
    List.fold(m.timeline.attempts, base, |acc, attempt| {
        a_subj = "id.chomper-maze/v1:seed:${U64.to_str(m.seed)}:attempt:${attempt.attempt_id}"
        outcome_str =
            match attempt.outcome {
                Cleared => "cleared"
                Failed(info) => "failed:${info.cause}@${U64.to_str(info.tick)}:(${I64.to_str(info.x)},${I64.to_str(info.y)})"
            }
        List.concat(acc, [
            { subject: a_subj, predicate: "label", object: attempt.label },
            { subject: a_subj, predicate: "frames", object: U64.to_str(List.len(attempt.frames)) },
            { subject: a_subj, predicate: "outcome", object: outcome_str },
        ])
    })
}

encode_triple_json : GraphTriple -> Str
encode_triple_json = |t|
    "{\"subject\":${json_quote(t.subject)},\"predicate\":${json_quote(t.predicate)},\"object\":${json_quote(t.object)}}"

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
    pts = U64.to_str(total_score(m))
    def = stage_def(m.seed, m.stage)
    summary = "Chomper Maze ${m.phase}, stage ${U64.to_str(m.stage)} (${def.name}), ${pts} points, best ${U64.to_str(m.best_score)}"
    app_result = Str.join_with([
        "{\"app_id\":\"chomper-maze\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(List.map(graph_triples(m), encode_triple_json), ",")
    replay_json = Overlay.encode_json(m.timeline)
    Str.join_with([
        "{\"app_id\":\"chomper-maze\"",
        "\"seed\":${U64.to_str(m.seed)}",
        "\"stage\":${U64.to_str(m.stage)}",
        "\"stage_count\":${U64.to_str(stage_count)}",
        "\"stage_name\":${json_quote(def.name)}",
        "\"score\":${pts}",
        "\"best_score\":${U64.to_str(m.best_score)}",
        "\"lives\":${U64.to_str(m.lives)}",
        "\"power\":${U64.to_str(m.maze.power)}",
        "\"pellets_left\":${U64.to_str(Maze.remaining(m.maze))}",
        "\"turns\":${U64.to_str(m.turns)}",
        "\"hints_used\":${U64.to_str(m.hints_used)}",
        "\"penalty\":${U64.to_str(m.penalty)}",
        "\"grade\":${json_quote(grade_of(m))}",
        "\"heat\":${U64.to_str(m.heat)}",
        "\"grace\":${U64.to_str(m.grace)}",
        "\"continues\":${U64.to_str(m.continues)}",
        "\"practice\":${if m.practice { "true" } else { "false" }}",
        "\"attempts\":${U64.to_str(List.len(m.timeline.attempts))}",
        "\"phase\":${json_quote(m.phase)}",
        "\"graph_records\":[${triples_json}]",
        "\"replay_trace\":${replay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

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
id_raw_snapshot = |m| "CM1:${U64.to_str(m.seed)}:${m.history}"

find_byte : List(U8), U8, U64 -> Try(U64, [NotFound])
find_byte = |bytes, target, idx|
    match List.get(bytes, idx) {
        Err(_) => Err(NotFound)
        Ok(b) => if b == target { Ok(idx) } else { find_byte(bytes, target, idx + 1) }
    }

replay_history_cmd : U8 -> Try(Str, [BadToken])
replay_history_cmd = |b|
    match b {
        78 => Ok("w")
        69 => Ok("d")
        83 => Ok("s")
        87 => Ok("a")
        46 => Ok(".")
        82 => Ok("retry")
        88 => Ok("next")
        90 => Ok("reset")
        49 => Ok("stage 1")
        50 => Ok("stage 2")
        51 => Ok("stage 3")
        52 => Ok("stage 4")
        53 => Ok("stage 5")
        63 => Ok("hint")
        33 => Ok("!")
        95 => Ok(" ")
        58 => Ok("stage 9")
        120 => Ok("next")
        80 => Ok("play")
        94 => Ok("^")
        62 => Ok(">")
        118 => Ok("v")
        60 => Ok("<")
        44 => Ok("wait")
        116 => Ok("trace")
        103 => Ok("graph")
        104 => Ok("help")
        108 => Ok("legend")
        112 => Ok("play")
        _ => Err(BadToken)
    }

replay_bytes : Model, List(U8), U64 -> Try(Model, [BadToken])
replay_bytes = |m, bytes, idx|
    match List.get(bytes, idx) {
        Err(_) => Ok(m)
        Ok(b) =>
            match replay_history_cmd(b) {
                Err(BadToken) => Err(BadToken)
                Ok(cmd) => replay_bytes(update(m, 1, cmd), bytes, idx + 1)
            }
    }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    if len < 5 or len > max_snapshot_bytes {
        init(0)
    } else {
        prefix = RocText.text_of(List.sublist(bytes, { start: 0, len: 4 }))
        if prefix != "CM1:" {
            init(0)
        } else {
            match find_byte(bytes, 58, 4) {
                Err(NotFound) => init(0)
                Ok(sep) => {
                    seed_str = RocText.text_of(List.sublist(bytes, { start: 4, len: sep - 4 }))
                    match U64.from_str(seed_str) {
                        Err(_) => init(0)
                        Ok(seed) => {
                            hist_bytes = List.drop_first(bytes, sep + 1)
                            match replay_bytes(init(seed), hist_bytes, 0) {
                                Err(BadToken) => init(0)
                                Ok(replayed) => if snapshot(replayed) == raw { replayed } else { init(0) }
                            }
                        }
                    }
                }
            }
        }
    }
}

# --- Test helpers ---

run_cmds : Model, List(Str) -> Model
run_cmds = |start, cmds| List.fold(cmds, start, |m, c| update(m, 1, c))

flood_reach : List(U8), List(U64), U64, Dict(U64, Bool) -> Dict(U64, Bool)
flood_reach = |tiles, queue, head, seen|
    match List.get(queue, head) {
        Err(_) => seen
        Ok(cell) => {
            row = cell / 7
            col = cell - row * 7
            cands = [
                if row > 0 { cell - 7 } else { 49 },
                if col < 6 { cell + 1 } else { 49 },
                if row < 6 { cell + 7 } else { 49 },
                if col > 0 { cell - 1 } else { 49 },
            ]
            next = List.fold(cands, { q: queue, s: seen }, |acc, c|
                if c < 49 and (List.get(tiles, c) ?? 35) != 35 and !Dict.contains(acc.s, c) {
                    { q: List.append(acc.q, c), s: Dict.insert(acc.s, c, Bool.True) }
                } else {
                    acc
                }
            )
            flood_reach(tiles, next.q, head + 1, next.s)
        }
    }

all_open_reachable : Maze.State -> Bool
all_open_reachable = |ms| {
    seen = flood_reach(ms.tiles, [ms.player], 0, Dict.insert(Dict.empty(), ms.player, Bool.True))
    List.all(List.map_with_index(ms.tiles, |t, i| { t, i }), |e|
        e.t == 35 or Dict.contains(seen, e.i)
    )
}

has_json_ok : Str -> Bool
has_json_ok = |s| RocJson.decode(s).is_ok()

same_status : Maze.Status, Maze.Status -> Bool
same_status = |a, b|
    match (a, b) {
        (Maze.Status.Playing, Maze.Status.Playing) => Bool.True
        (Maze.Status.Won, Maze.Status.Won) => Bool.True
        (Maze.Status.Lost, Maze.Status.Lost) => Bool.True
        _ => Bool.False
    }

win_cmds : List(Str)
win_cmds = [
        "s", "s", "d", "d", "d", "d", "s", "s", "a", "a", "a", "a", "w", "w", "w", "w", "d", "d", "d", "d", "s", "next",
        "d", "a", "s", "s", "s", "s", "d", "d", "d", "d", "w", "w", "a", "d", "w", "w", "a", "a", "s", "s", "s", "w", "a", "next",
        "s", "w", "w", "w", "d", "d", "s", "w", "d", "d", "s", "s", "a", "d", "s", "s", "a", "a", "w", "s", "a", "a", "next",
        "s", "s", "s", "s", "d", "d", "d", "w", "w", "w", "w", "d", "s", "s", "a", "a", "a", "w", "w", "a", "s", "s", "s", "s", "d", "d", "d", "d", "next",
        "d", "s", "d", "s", "a", "a", "a", "w", "w", "w", "w", "d", "d", "s", "w", "d", "d", "s", "s", "s", "s",
    ]

same_model : Model, Model -> Bool
same_model = |a, b|
    a.seed == b.seed and
        a.stage == b.stage and
        a.lives == b.lives and
        a.banked_score == b.banked_score and
        a.stage_banked == b.stage_banked and
        a.hints_used == b.hints_used and
        a.penalty == b.penalty and
        a.best_score == b.best_score and
        a.turns == b.turns and
        a.phase == b.phase and
        a.notice == b.notice and
        a.inspect == b.inspect and
        a.history == b.history and
        a.start_player == b.start_player and
        a.attempt_num == b.attempt_num and
        a.attempt_tick == b.attempt_tick and
        a.attempt_open == b.attempt_open and
        a.heat == b.heat and
        a.grace == b.grace and
        a.continues == b.continues and
        a.practice == b.practice and
        a.maze.tiles == b.maze.tiles and
        a.maze.player == b.maze.player and
        a.maze.ghost == b.maze.ghost and
        a.maze.spawn == b.maze.spawn and
        a.maze.power == b.maze.power and
        a.maze.points == b.maze.points and
        same_status(a.maze.status, b.maze.status) and
        List.len(a.attempt_frames) == List.len(b.attempt_frames) and
        snapshot(a) == snapshot(b) and
        view(a) == view(b) and
        records(a) == records(b)

# --- Tests (45 expect blocks) ---

# 1. Oracle: every handcrafted stage in the catalog is valid under Maze.from_map.
expect List.all(stage_catalog, |def|
    match Maze.from_map(def.raw) {
        Ok(ms) => List.len(ms.tiles) == 49 and Maze.remaining(ms) >= 1 and ms.player != ms.ghost
        Err(_) => Bool.False
    }
)

# 2. Oracle: every handcrafted stage has full connectivity (all pellets and ghost reachable from P).
expect List.all(stage_catalog, |def|
    match Maze.from_map(def.raw) {
        Ok(ms) => all_open_reachable(ms)
        Err(_) => Bool.False
    }
)

# 3. Oracle: every stage catalog entry has a closed '#' border and non-empty unique name.
expect {
    closed = List.all(stage_catalog, |def| {
        bytes = Str.to_utf8(def.raw)
        List.len(bytes) == 49 and List.all(List.map_with_index(bytes, |b, i| { b, i }), |e| {
            r = e.i / 7
            c = e.i - r * 7
            if r == 0 or r == 6 or c == 0 or c == 6 { e.b == 35 } else { Bool.True }
        })
    })
    closed and List.len(stage_catalog) == stage_count and List.len(stage_catalog) >= 4
}

# 4. Oracle: init(0) starts on Stage 1 (Pebble Hall) with 3 lives, 17 pellets, score 0, open attempt.
expect {
    m = init(0)
    m.seed == 0 and m.stage == 1 and stage_def(m.seed, m.stage).name == "Pebble Hall" and
        m.lives == 3 and total_score(m) == 0 and m.best_score == 0 and
        Maze.remaining(m.maze) == 17 and m.phase == "playing" and m.attempt_open and
        m.maze.player == 8 and m.maze.ghost == 12
}

# 5. Oracle: seeded stage rotation maps seeds deterministically across all 5 stages without loss.
expect {
    s0 = stage_def(0, 1).name
    s1 = stage_def(1, 1).name
    s2 = stage_def(2, 1).name
    s0 == "Pebble Hall" and s1 == "Twin Pillars" and s2 == "Crossroads" and
        stage_def(5, 1).name == s0 and stage_def(1, 5).name == s0
}

# 6. Oracle: stage clear bonus grows monotonically with stage number and varies by seed % 25.
expect {
    stage_bonus(1, 0) == 100 and stage_bonus(2, 0) == 150 and stage_bonus(5, 0) == 300 and
        stage_bonus(1, 7) == 107 and stage_bonus(1, 25) == 100
}

# 7. Oracle: movement aliases (w/up/n/north, d/right/e/east, s/down/south, a/left/west) produce identical positions.
expect {
    s = init(0)
    m_e1 = update(s, 1, "d")
    m_e2 = update(s, 1, "right")
    m_e3 = update(s, 1, "e")
    m_e4 = update(s, 1, "EAST")
    m_s1 = update(s, 1, "s")
    m_s2 = update(s, 1, "down")
    m_s3 = update(s, 1, "south")
    m_e1.maze.player == 9 and m_e2.maze.player == 9 and m_e3.maze.player == 9 and m_e4.maze.player == 9 and
        m_s1.maze.player == 15 and m_s2.maze.player == 15 and m_s3.maze.player == 15 and
        update(m_s1, 1, "w").maze.player == 8 and update(m_s1, 1, "up").maze.player == 8 and
        update(m_s1, 1, "n").maze.player == 8 and update(m_e1, 1, "a").maze.player == 8 and
        update(m_e1, 1, "left").maze.player == 8 and update(m_e1, 1, "west").maze.player == 8
}

# 8. Oracle: blocked/unknown/empty/bad-stage input gives a feedback notice, takes no turn,
# moves neither actor, and records a canonical rejection token that snapshots round-trip.
expect {
    s = init(0)
    blocked = update(s, 1, "w")
    unknown = update(s, 1, "unknown")
    empty = update(s, 1, "   ")
    bad_stage = update(s, 1, "stage 9")
    blocked.turns == 0 and blocked.maze.player == 8 and blocked.maze.ghost == 12 and
        Str.contains(blocked.notice, "ERROR: Wall that way") and blocked.history == "^" and
        Str.contains(unknown.notice, "Unknown command") and unknown.history == "!" and unknown.turns == 0 and
        Str.contains(empty.notice, "No command") and empty.history == "_" and
        Str.contains(bad_stage.notice, "Stage must be") and bad_stage.history == ":" and
        same_model(restore(snapshot(blocked)), blocked) and
        same_model(restore(snapshot(unknown)), unknown) and
        same_model(restore(snapshot(bad_stage)), bad_stage)
}

# 9. Oracle: eating a normal pellet awards 10 points and decrements pellets left; ghost moves one step closer.
expect {
    m = update(init(0), 1, "d")
    m.maze.player == 9 and m.maze.ghost == 11 and m.maze.points == 10 and
        total_score(m) == 10 and m.best_score == 10 and Maze.remaining(m.maze) == 16 and
        m.turns == 1 and m.attempt_tick == 1 and List.len(m.attempt_frames) == 2
}

# 10. Oracle: wait ('.' and 'wait') leaves player in place while ghost still advances shortest path.
expect {
    m1 = update(init(0), 1, ".")
    m2 = update(m1, 1, "wait")
    m1.maze.player == 8 and m1.maze.ghost == 11 and m1.turns == 1 and
        m2.maze.player == 8 and m2.maze.ghost == 10 and m2.turns == 2
}

# 11. Oracle: power pellet awards +50, sets power to 3 remaining after pickup turn, and shows 'g' frightened ghost in view.
expect {
    m = run_cmds(init(0), ["s", "s"])
    rendered = view(m)
    m.maze.player == 22 and m.maze.points == 60 and m.maze.power == 3 and
        Str.contains(rendered, "Power: 3") and Str.contains(rendered, "g")
}

# 12. Oracle: catching a frightened ghost awards +200 and respawns ghost at spawn without losing a life.
expect {
    base = init(0)
    setup = { ..base, maze: { ..base.maze, ghost: 9, power: 2 } }
    caught = apply_move(setup, Maze.Direction.East)
    caught.lives == 3 and caught.phase == "playing" and caught.maze.points == 210 and
        caught.maze.ghost == 12 and caught.maze.power == 1 and caught.attempt_open
}

# 13. Oracle: unpowered ghost contact deducts a life, records "caught" failure marker, preserves eaten pellets, and respawns.
expect {
    m = run_cmds(init(0), ["d", "d"])
    markers = Overlay.failure_markers(m.timeline, 100)
    m.lives == 2 and m.phase == "playing" and m.maze.player == 8 and m.maze.ghost == 12 and
        m.maze.points == 20 and Maze.remaining(m.maze) == 15 and m.best_score == 20 and
        List.len(m.timeline.attempts) == 1 and List.len(markers) == 1 and
        match List.get(markers, 0) {
            Ok(mk) => mk.cause == "caught" and mk.tick == 2 and mk.x == 3 and mk.y == 1
            Err(_) => Bool.False
        }
}

# 14. Oracle: losing all 3 lives (grace turn after each respawn) ends in "lost" with 3 "caught" attempts; further moves are ERRORs.
expect {
    m = run_cmds(init(0), [".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", "."])
    after_lost = update(m, 1, "d")
    m.lives == 0 and m.phase == "lost" and !m.attempt_open and
        List.len(m.timeline.attempts) == 3 and after_lost.phase == "lost" and
        after_lost.turns == m.turns and Str.contains(after_lost.notice, "Out of lives") and
        List.all(m.timeline.attempts, |a| match a.outcome {
            Failed(info) => info.cause == "caught"
            Cleared => Bool.False
        })
}

# 15. Oracle: clearing a stage via last pellet enters "stage_clear", adds bonus, commits Cleared attempt, and preserves best score.
expect {
    base = init(0)
    cleared_tiles = List.map_with_index(base.maze.tiles, |t, i| if i == 9 { 46 } else if t == 46 or t == 111 { 32 } else { t })
    near_win = { ..base, maze: { ..base.maze, tiles: cleared_tiles } }
    won_stage = apply_move(near_win, Maze.Direction.East)
    won_stage.phase == "stage_clear" and won_stage.banked_score == 110 and
        total_score(won_stage) == 110 and won_stage.best_score == 110 and
        !won_stage.attempt_open and List.len(won_stage.timeline.attempts) == 1 and
        match List.get(won_stage.timeline.attempts, 0) {
            Ok(a) => match a.outcome {
                Cleared => Bool.True
                Failed(_) => Bool.False
            }
            Err(_) => Bool.False
        }
}

# 16. Oracle: "next" advances from stage_clear to the next stage keeping score, lives, and timeline; ignored when playing.
expect {
    base = init(0)
    ignored = update(base, 1, "next")
    cleared_tiles = List.map_with_index(base.maze.tiles, |t, i| if i == 9 { 46 } else if t == 46 or t == 111 { 32 } else { t })
    near_win = { ..base, maze: { ..base.maze, tiles: cleared_tiles } }
    s1_clear = apply_move(near_win, Maze.Direction.East)
    s2 = update(s1_clear, 1, "next")
    Str.contains(ignored.notice, "Next unlocks") and ignored.turns == 0 and ignored.history == "x" and
        s2.stage == 2 and s2.phase == "playing" and
        s2.banked_score == 110 and total_score(s2) == 110 and s2.lives == 3 and
        s2.attempt_open and s2.attempt_tick == 0 and List.len(s2.timeline.attempts) == 1
}

# 17. Oracle: clearing stage 5 enters "stage_clear", awards bonus, and next continues into endless Loop 2 (stage 6).
expect {
    base = update(init(0), 1, "stage 5")
    cleared_tiles = List.map_with_index(base.maze.tiles, |t, i| if i == 24 { 46 } else if t == 46 or t == 111 { 32 } else { t })
    near_win = { ..base, maze: { ..base.maze, tiles: cleared_tiles } }
    cleared5 = apply_move(near_win, Maze.Direction.East)
    stage6 = update(cleared5, 1, "next")
    cleared5.stage == 5 and cleared5.phase == "stage_clear" and cleared5.banked_score == 310 and
        total_score(cleared5) == 310 and stage6.stage == 6 and stage6.phase == "playing" and
        Str.contains(stage6.notice, "Loop 2") and
        Str.contains(view(cleared5), "Buttons: [next] [retry] [reset]")
}

# 18. Oracle: "retry" commits active attempt with cause "retry", resets stage lives/pellets, preserves best_score and timeline.
expect {
    m1 = run_cmds(init(0), ["s", "s"])
    m2 = update(m1, 1, "retry")
    markers = Overlay.failure_markers(m2.timeline, 100)
    m2.stage == 1 and m2.lives == 3 and m2.maze.points == 0 and m2.best_score == 60 and
        Maze.remaining(m2.maze) == 17 and List.len(markers) == 1 and
        match List.get(markers, 0) {
            Ok(mk) => mk.cause == "retry" and mk.tick == 2
            Err(_) => Bool.False
        }
}

# 19. Oracle: "stage <N>" commits active attempt with cause "switch" and keeps best_score and timeline across switch.
expect {
    m1 = update(init(0), 1, "d")
    m2 = update(m1, 1, "stage 3")
    markers = Overlay.failure_markers(m2.timeline, 100)
    m2.stage == 3 and stage_def(m2.seed, 3).name == "Crossroads" and m2.best_score == 10 and
        m2.lives == 3 and List.len(markers) == 1 and
        match List.get(markers, 0) {
            Ok(mk) => mk.cause == "switch"
            Err(_) => Bool.False
        }
}

# 20. Oracle: "reset" returns to Stage 1 with turns 0 while preserving best_score and replay timeline.
expect {
    m1 = run_cmds(init(0), ["stage 2", "d", "reset"])
    m1.stage == 1 and m1.turns == 0 and m1.lives == 3 and m1.best_score == 10 and
        List.len(m1.timeline.attempts) == 2 and m1.attempt_open
}

# 21. Oracle: multi-attempt replay overlay samples simultaneous ghosts across distinct attempts.
expect {
    m = run_cmds(init(0), ["d", "d", "retry", "s", "retry"])
    samples = Overlay.sample_at(m.timeline, 1)
    List.len(m.timeline.attempts) == 3 and List.len(samples) == 3 and
        Overlay.duration_ticks(m.timeline) == 2
}

# 22. Oracle: view renders clean ASCII maze legend glyphs (#, @, G, ., O) and HUD stats.
expect {
    v = view(init(0))
    Str.contains(v, "CHOMPER MAZE") and Str.contains(v, "Score: 0") and Str.contains(v, "Best: 0") and
        Str.contains(v, "Lives: 3") and Str.contains(v, "Power: 0") and Str.contains(v, "Pellets: 17") and
        Str.contains(v, "#######") and Str.contains(v, "#@...G#") and Str.contains(v, "#O....#")
}

# 23. Oracle: trace, graph, help, and legend panels toggle on and back off cleanly.
expect {
    s = init(0)
    t_on = update(s, 1, "trace")
    t_off = update(t_on, 1, "trace")
    g_on = update(s, 1, "graph")
    h_on = update(s, 1, "help")
    l_on = update(s, 1, "legend")
    Str.contains(view(t_on), "[REPLAY TRACE]") and t_off.inspect == "" and
        Str.contains(view(g_on), "id.chomper-maze/v1:seed:0:state") and
        Str.contains(view(h_on), "[HELP]") and Str.contains(view(l_on), "[LEGEND]")
}

# 24. Oracle: records emits valid JSON containing app_result (completion), graph_records (id.chomper-maze/v1:), and replay_trace (id.replay-overlay/v1).
expect {
    m = run_cmds(init(0), ["d", "d", "stage 2", "d", "retry"])
    rec = records(m)
    has_json_ok(rec) and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"app_result\":{") and
        Str.contains(rec, "\"graph_records\":[") and
        Str.contains(rec, "id.chomper-maze/v1:seed:0:state") and
        Str.contains(rec, "id.chomper-maze/v1:seed:0:attempt:a1") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"cause\":\"caught\"") and
        Str.contains(rec, "\"cause\":\"switch\"") and
        Str.contains(rec, "\"cause\":\"retry\"")
}

# 25. Oracle: json_quote escapes quotes, backslashes, newlines, tabs, and control bytes into valid JSON strings.
expect {
    q = json_quote("a\"b\\c\nd\re\tf")
    q == "\"a\\\"b\\\\c\\nd\\re\\tf\"" and has_json_ok(q) and has_json_ok(wants(init(0)))
}

# 26. Oracle: snapshot/restore round-trips initial, active, multi-attempt, and panel states with exact equality.
expect {
    m0 = init(0)
    m1 = run_cmds(init(42), ["d", "s", ".", "retry", "stage 3", "d", "trace"])
    m2 = run_cmds(init(7), ["d", "d", "d", "d", "graph"])
    snapshot(m0) == "CM1:0:" and
        same_model(restore(snapshot(m0)), m0) and
        same_model(restore(snapshot(m1)), m1) and
        same_model(restore(snapshot(m2)), m2)
}

# 27. Oracle: restore rejects malformed, truncated, wrong-version, bad-seed, non-canonical, and bad-token snapshots by returning init(0).
expect {
    z = init(0)
    same_model(restore(""), z) and
        same_model(restore("R10000002"), z) and
        same_model(restore("CM2:0:"), z) and
        same_model(restore("CM1:0"), z) and
        same_model(restore("CM1:abc:"), z) and
        same_model(restore("CM1:00:"), z) and
        same_model(restore("CM1:0:Q"), z) and
        same_model(restore("CM1:0:9"), z) and
        same_model(restore("CM1:0:N"), z)
}

# 28. Oracle: stdio_program toggles JSON records view on "records" and restores board view on next command.
expect {
    s0 = stdio_init(0)
    s1 = stdio_update(s0, "d")
    s2 = stdio_update(s1, "records")
    s3 = stdio_update(s2, "s")
    Str.contains(stdio_view(s1), "Score: 10") and
        has_json_ok(stdio_view(s2)) and
        Str.contains(stdio_view(s2), "\"app_result\"") and
        Str.contains(stdio_view(s3), "CHOMPER MAZE") and
        layout(s3.state, 80, 24) == view(s3.state)
}

# 29. Oracle: declared Buttons rows are verbatim and state-aware; goal, grade, and hint status show.
expect {
    v = view(init(0))
    Str.contains(v, "Goal: eat all 17 pellet(s) left on stage 1/5") and
        Str.contains(v, "Grade: F") and Str.contains(v, "GRADE: F") and Str.contains(v, "Hints: 0/6") and
        Str.contains(v, "Buttons: [w] [a] [s] [d] [.] [hint] [retry] [reset] [help] [legend] [trace] [graph]") and
        Str.contains(v, "Buttons: [stage 1] [stage 2] [stage 3] [stage 4] [stage 5]") and
        !Str.contains(v, "[Retry]") and !Str.contains(v, "[<][^][v][>]")
}

# 30. Oracle: every playing-state button label works exactly as typed (records a canonical token,
# never an unknown-command notice).
expect List.all(
    ["w", "a", "s", "d", ".", "hint", "retry", "reset", "help", "legend", "trace", "graph", "stage 1", "stage 2", "stage 3", "stage 4", "stage 5"],
    |label| {
        m = update(init(0), 1, label)
        List.len(Str.to_utf8(m.history)) == 1 and !Str.contains(m.notice, "Unknown command")
    }
)

# 31. Oracle: aliases/case canonicalise before tape recording, so snapshots stay canonical.
expect {
    a = update(init(0), 1, "  EAST ")
    b = update(init(0), 1, ">")
    c = update(init(0), 1, "restart")
    d = update(init(0), 1, "RETRY")
    a.history == "E" and b.history == "E" and snapshot(a) == snapshot(b) and
        c.history == "R" and d.history == "R" and snapshot(c) == snapshot(d)
}

# 32. Oracle: hint is costly and capped, and retry/reset/stage-select never refund or refill it.
expect {
    m1 = run_cmds(init(0), ["d", "hint"])
    m2 = update(m1, 1, "retry")
    m3 = update(m2, 1, "reset")
    capped = run_cmds(init(0), ["hint", "hint", "hint", "hint", "hint", "hint", "hint"])
    m1.hints_used == 1 and m1.penalty == 25 and total_score(m1) == 0 and
        Str.contains(m1.notice, "Hint 1/6 (-25 pts): try") and m1.turns == 1 and
        m2.hints_used == 1 and m2.penalty == 25 and m3.hints_used == 1 and m3.penalty == 25 and
        capped.hints_used == 6 and capped.penalty == 150 and
        Str.contains(capped.notice, "No hints left") and
        same_model(restore(snapshot(capped)), capped)
}

# 33. Oracle: DANGER shows when the unpowered ghost is beside the player.
expect {
    base = init(0)
    danger = { ..base, maze: { ..base.maze, ghost: 9 } }
    Str.contains(view(danger), "DANGER: ghost beside you!")
}

# 34. Oracle: retry on a later stage keeps earlier banked score (no wipe, no re-farm of the clear).
expect {
    base = init(0)
    cleared_tiles = List.map_with_index(base.maze.tiles, |t, i| if i == 9 { 46 } else if t == 46 or t == 111 { 32 } else { t })
    near_win = { ..base, maze: { ..base.maze, tiles: cleared_tiles } }
    s2 = update(apply_move(near_win, Maze.Direction.East), 1, "next")
    retried = update(s2, 1, "retry")
    s2.stage_banked == 110 and retried.stage == 2 and retried.banked_score == 110 and
        total_score(retried) == 110 and retried.lives == 3
}

# 35. Oracle: a full legitimate seed-0 run clears all five stages to "stage_clear" with no lives lost, unlocking endless Loop 2.
expect {
    m = run_cmds(init(0), win_cmds)
    m6 = update(m, 1, "next")
    m.phase == "stage_clear" and m.stage == 5 and m.lives == 3 and m.heat == 5 and !m.practice and total_score(m) >= 1200 and
        m6.stage == 6 and m6.phase == "playing" and Str.contains(m6.notice, "Loop 2") and
        Str.contains(view(m), "Grade:") and Str.contains(view(m), "Buttons: [next] [retry] [reset]")
}

# 36. Oracle: losing to completion, then reset starts a ranked run but assist
# debt survives (deliberately losing cannot launder hint debt); seed/best kept.
expect {
    lost = run_cmds(init(0), ["hint", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", "."])
    fresh = update(lost, 1, "reset")
    lost.phase == "lost" and lost.lives == 0 and grade_of(lost) == "F" and Str.contains(view(lost), "Buttons: [retry] [reset]") and
        fresh.phase == "playing" and fresh.stage == 1 and fresh.seed == 0 and !fresh.practice and
        fresh.hints_used == 1 and fresh.penalty == 25 and fresh.lives == 3 and
        same_model(restore(snapshot(fresh)), fresh)
}

# 37. Oracle: legacy CM1 snapshots still restore (idle byte-identical, accepted-move tape),
# and a legacy tape whose move would now be rejected is still refused as non-canonical.
expect {
    snapshot(init(0)) == "CM1:0:" and
        restore("CM1:0:E").maze.player == 9 and
        restore("CM1:0:ER").stage == 1 and
        same_model(restore("CM1:0:N"), init(0))
}

# 38. Closure: stage 5 clear stays stage_clear so next enters endless Loop 2;
# legacy "won" snapshots remain terminal with ERROR guards and paid continue.
expect {
    cleared5 = run_cmds(init(0), win_cmds)
    won = { ..cleared5, phase: "won" }
    move_err = update(won, 1, "d")
    hint_err = update(won, 1, "hint")
    next_err = update(won, 1, "next")
    continued = update(won, 1, "retry")
    stage6 = update(cleared5, 1, "next")
    cleared5.phase == "stage_clear" and stage6.phase == "playing" and stage6.stage == 6 and
        won.phase == "won" and move_err.phase == "won" and move_err.turns == won.turns and
        Str.contains(move_err.notice, "ERROR:") and Str.contains(hint_err.notice, "ERROR:") and
        Str.contains(next_err.notice, "ERROR:") and total_score(move_err) == total_score(won) and
        continued.phase == "playing" and continued.stage == 5 and continued.continues == 1 and
        continued.penalty == won.penalty + 50 and
        same_model(restore(snapshot(cleared5)), cleared5)
}

# 39. Closure: LOSE completion is terminal -- grade F, moves/hint/next are
# ERRORs, retry continues at +50 debt with heat eased, snapshot round-trips.
expect {
    lost39 = run_cmds(init(0), [".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", "."])
    move39 = update(lost39, 1, "d")
    hint39 = update(lost39, 1, "hint")
    next39 = update(lost39, 1, "next")
    cont39 = update(lost39, 1, "retry")
    lost39.phase == "lost" and lost39.lives == 0 and grade_of(lost39) == "F" and
        Str.contains(move39.notice, "ERROR:") and move39.turns == lost39.turns and
        Str.contains(hint39.notice, "ERROR:") and Str.contains(next39.notice, "ERROR:") and
        cont39.phase == "playing" and cont39.lives == 3 and cont39.continues == 1 and
        cont39.penalty == 50 and cont39.heat == 0 and
        same_model(restore(snapshot(cont39)), cont39)
}

# 40. Closure: junk is an ERROR with zero gameplay/navigation change, even
# from an open panel (panel stays open, actors/resources untouched).
expect {
    panel40 = update(init(0), 1, "help")
    junk40 = update(panel40, 1, "frobnicate")
    wall40 = update(panel40, 1, "w")
    empty40 = update(panel40, 1, "   ")
    stage40 = update(panel40, 1, "stage 9")
    junk40.inspect == "help" and junk40.turns == 0 and junk40.maze.player == 8 and
        junk40.maze.ghost == 12 and junk40.lives == 3 and junk40.hints_used == 0 and
        junk40.penalty == 0 and Str.contains(junk40.notice, "ERROR: Unknown command") and
        Str.contains(view(junk40), "ERROR:") and wall40.inspect == "help" and
        Str.contains(wall40.notice, "ERROR: Wall") and Str.contains(empty40.notice, "ERROR:") and
        Str.contains(stage40.notice, "ERROR:") and empty40.turns == 0 and stage40.stage == 1
}

# 41. Closure: every panel declares the verbatim state-aware core buttons
# plus [play] and the stage row, and every such label is exactly accepted
# from inside a panel (nav + core are button-drivable everywhere).
expect {
    trace41 = update(init(0), 1, "trace")
    labels41 = ["w", "a", "s", "d", ".", "hint", "retry", "reset", "help", "legend", "trace", "graph", "play", "stage 1", "stage 2", "stage 3", "stage 4", "stage 5"]
    Str.contains(view(trace41), "Buttons: [w] [a] [s] [d] [.] [hint] [retry] [reset] [help] [legend] [trace] [graph] [play]") and
        Str.contains(view(update(init(0), 1, "graph")), "[play]") and
        Str.contains(view(update(init(0), 1, "legend")), "Buttons: [stage 1]") and
        List.all(labels41, |label41| {
            after41 = update(trace41, 1, label41)
            List.len(Str.to_utf8(after41.history)) == 2 and !Str.contains(after41.notice, "Unknown command")
        })
}

# 42. Closure: assist debt survives reset and restore; a practice stage-jump
# finish is capped at grade C however large the banked score.
expect {
    debt42 = run_cmds(init(0), ["hint", "reset"])
    prac42 = update(init(0), 1, "stage 5")
    tiles42 = List.map_with_index(prac42.maze.tiles, |t42, i42| if i42 == 24 { 46 } else if t42 == 46 or t42 == 111 { 32 } else { t42 })
    rich42 = { ..prac42, banked_score: 5000, maze: { ..prac42.maze, tiles: tiles42 } }
    fin42 = apply_move(rich42, Maze.Direction.East)
    debt42.hints_used == 1 and debt42.penalty == 25 and
        same_model(restore(snapshot(debt42)), debt42) and
        fin42.phase == "stage_clear" and fin42.practice and grade_of(fin42) == "C" and
        Str.contains(fin42.notice, "Practice loop clear")
}

# 43. Closure: win escalates (heat up, hint cost up, lives do not refill on
# next) and loss eases (heat down, grace turn holds the ghost).
expect {
    base43 = init(0)
    tiles43 = List.map_with_index(base43.maze.tiles, |t43, i43| if i43 == 9 { 46 } else if t43 == 46 or t43 == 111 { 32 } else { t43 })
    hurt43 = { ..base43, lives: 2, maze: { ..base43.maze, tiles: tiles43 } }
    clear43 = apply_move(hurt43, Maze.Direction.East)
    next43 = update(clear43, 1, "next")
    hint43 = update(next43, 1, "hint")
    caught43 = run_cmds({ ..init(0), heat: 3 }, ["d", "d"])
    grace43 = update(caught43, 1, ".")
    chase43 = update(grace43, 1, ".")
    clear43.heat == 1 and next43.lives == 2 and next43.heat == 1 and
        hint43.penalty == 30 and caught43.heat == 2 and caught43.grace == 1 and
        grace43.maze.ghost == 12 and grace43.grace == 0 and chase43.maze.ghost == 11
}

# 44. Closure: forgery bounds -- oversize tapes, overflowing seeds, and a
# full live tape are refused; the live tape cap is a zero-change ERROR.
expect {
    big44 = "CM1:0:${RocText.text_of(List.repeat(69, 5000))}"
    full44 = { ..init(0), history: RocText.text_of(List.repeat(69, 4000)) }
    capped44 = update(full44, 1, "d")
    same_model(restore(big44), init(0)) and
        same_model(restore("CM1:18446744073709551616:"), init(0)) and
        Str.contains(capped44.notice, "ERROR: command tape full") and
        capped44.history == full44.history and capped44.turns == 0 and
        capped44.maze.player == 8
}

# 45. Closure: seed is visible and grade spans S..F at the stated thresholds.
expect {
    base45 = { ..init(0), phase: "stage_clear" }
    Str.contains(view(init(7)), "Seed: 7") and
        Str.contains(view(init(7)), "GOAL:") and Str.contains(view(init(7)), "SCORE:") and
        Str.contains(view(init(7)), "DANGER:") and
        grade_of({ ..base45, banked_score: 1800 }) == "S" and
        grade_of({ ..base45, banked_score: 1200 }) == "A" and
        grade_of({ ..base45, banked_score: 800 }) == "B" and
        grade_of({ ..base45, banked_score: 400 }) == "C" and
        grade_of({ ..base45, banked_score: 100 }) == "D" and
        grade_of({ ..base45, banked_score: 99 }) == "F"
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
