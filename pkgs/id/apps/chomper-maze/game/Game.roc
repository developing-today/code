import lib.RocJson
import maze.Maze
import replay.Overlay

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
        init : U64 -> StdioModel,
        update : StdioModel, Str -> StdioModel,
        view : StdioModel -> Str,
    }
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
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

max_of : U64, U64 -> U64
max_of = |a, b| if a >= b { a } else { b }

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
total_score = |m|
    if m.phase == "stage_clear" or m.phase == "won" {
        m.banked_score
    } else {
        sat_add(m.banked_score, m.maze.points)
    }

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
        best_score: 0,
        turns: 0,
        phase: "playing",
        notice: "Eat pellets, avoid G. O frightens G for 4 turns.",
        inspect: "",
        history: "",
        maze: ms,
        start_player: ms.player,
        timeline: Overlay.empty_with_cap(max_attempts_cap),
        attempt_num: 1,
        attempt_tick: 0,
        attempt_frames: [initial_frame(ms)],
        attempt_open: Bool.True,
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

is_space : U8 -> Bool
is_space = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_start : List(U8), U64 -> U64
trim_start = |bytes, i|
    match List.get(bytes, i) {
        Err(_) => i
        Ok(b) => if is_space(b) { trim_start(bytes, i + 1) } else { i }
    }

trim_end : List(U8), U64 -> U64
trim_end = |bytes, len|
    if len == 0 {
        0
    } else {
        match List.get(bytes, len - 1) {
            Err(_) => len
            Ok(b) => if is_space(b) { trim_end(bytes, len - 1) } else { len }
        }
    }

collapse_spaces : List(U8), U64, U64, Bool, List(U8) -> List(U8)
collapse_spaces = |bytes, i, end, prev_space, acc|
    if i >= end {
        acc
    } else {
        b = List.get(bytes, i) ?? 32
        if is_space(b) {
            if prev_space {
                collapse_spaces(bytes, i + 1, end, Bool.True, acc)
            } else {
                collapse_spaces(bytes, i + 1, end, Bool.True, List.append(acc, 32))
            }
        } else {
            collapse_spaces(bytes, i + 1, end, Bool.False, List.append(acc, ascii_lower(b)))
        }
    }

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes|
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }

normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    bytes = Str.to_utf8(raw)
    start = trim_start(bytes, 0)
    end = trim_end(bytes, List.len(bytes))
    if start >= end {
        ""
    } else {
        bytes_to_str(collapse_spaces(bytes, start, end, Bool.False, []))
    }
}

parse_stage_cmd : Str -> Try(U64, [NoMatch])
parse_stage_cmd = |cmd| {
    bytes = Str.to_utf8(cmd)
    if List.len(bytes) < 7 {
        Err(NoMatch)
    } else {
        prefix = bytes_to_str(List.sublist(bytes, { start: 0, len: 6 }))
        if prefix != "stage " {
            Err(NoMatch)
        } else {
            rest = bytes_to_str(List.drop_first(bytes, 6))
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

apply_move : Model, Maze.Direction -> Model
apply_move = |m, dir|
    if m.phase != "playing" {
        m
    } else {
        match Maze.play(m.maze, dir) {
            Err(_) => m
            Ok(next_maze) => {
                next_tick = m.attempt_tick + 1
                next_turns = m.turns + 1
                tok = direction_token(dir)
                next_history = "${m.history}${tok}"
                px = cell_x(next_maze.player)
                py = cell_y(next_maze.player)
                match next_maze.status {
                    Maze.Status.Playing => {
                        state_label = if next_maze.power > 0 { "powered" } else { "alive" }
                        frame = { tick: next_tick, x: px, y: py, state: state_label }
                        cur_total = sat_add(m.banked_score, next_maze.points)
                        notice =
                            if next_maze.power > 0 {
                                "Power active: ${U64.to_str(next_maze.power)} turn(s) left. Chase g for +200!"
                            } else if next_maze.points > m.maze.points {
                                "Scored +${U64.to_str(next_maze.points - m.maze.points)}!"
                            } else {
                                "Moved. ${U64.to_str(Maze.remaining(next_maze))} pellet(s) left."
                            }
                        {
                            ..m,
                            maze: next_maze,
                            turns: next_turns,
                            best_score: max_of(m.best_score, cur_total),
                            notice,
                            inspect: "",
                            history: next_history,
                            attempt_tick: next_tick,
                            attempt_frames: append_frame(m.attempt_frames, frame),
                            attempt_open: Bool.True,
                        }
                    }
                    Maze.Status.Won => {
                        bonus = stage_bonus(m.stage, m.seed)
                        new_banked = sat_add(sat_add(m.banked_score, next_maze.points), bonus)
                        frame = { tick: next_tick, x: px, y: py, state: "cleared" }
                        committed = commit_attempt(
                            { ..m, attempt_frames: append_frame(m.attempt_frames, frame) },
                            Cleared,
                        )
                        is_final = m.stage >= stage_count
                        next_phase = if is_final { "won" } else { "stage_clear" }
                        notice =
                            if is_final {
                                "Victory! Cleared all ${U64.to_str(stage_count)} stages (+${U64.to_str(bonus)} bonus)."
                            } else {
                                "Stage ${U64.to_str(m.stage)} cleared! +${U64.to_str(bonus)} bonus. Enter next."
                            }
                        {
                            ..m,
                            maze: next_maze,
                            banked_score: new_banked,
                            best_score: max_of(m.best_score, new_banked),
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
                        }
                    }
                    Maze.Status.Lost => {
                        frame = { tick: next_tick, x: px, y: py, state: "caught" }
                        committed = commit_attempt(
                            { ..m, attempt_frames: append_frame(m.attempt_frames, frame) },
                            Failed({ tick: next_tick, x: px, y: py, cause: "caught" }),
                        )
                        next_lives = if m.lives > 0 { m.lives - 1 } else { 0 }
                        cur_total = sat_add(m.banked_score, next_maze.points)
                        if next_lives == 0 {
                            {
                                ..m,
                                maze: next_maze,
                                lives: 0,
                                best_score: max_of(m.best_score, cur_total),
                                turns: next_turns,
                                phase: "lost",
                                notice: "Caught by ghost! Out of lives. Use retry or reset.",
                                inspect: "",
                                history: next_history,
                                timeline: committed.timeline,
                                attempt_num: committed.attempt_num,
                                attempt_tick: next_tick,
                                attempt_frames: append_frame(m.attempt_frames, frame),
                                attempt_open: Bool.False,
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
                                best_score: max_of(m.best_score, cur_total),
                                turns: next_turns,
                                phase: "playing",
                                notice: "Caught! ${U64.to_str(next_lives)} life/lives left. Respawned.",
                                inspect: "",
                                history: next_history,
                                timeline: committed.timeline,
                                attempt_num: committed.attempt_num,
                                attempt_tick: 0,
                                attempt_frames: [initial_frame(respawned)],
                                attempt_open: Bool.True,
                            }
                        }
                    }
                }
            }
        }
    }

load_fresh_stage : Model, U64, Str, Str, Str, Bool -> Model
load_fresh_stage = |m, stage_num, cause, hist_tok, notice, reset_turns| {
    committed = commit_failed_if_open(m, cause)
    ms = load_maze(m.seed, stage_num)
    {
        ..m,
        stage: stage_num,
        lives: max_lives,
        banked_score: 0,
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
    if m.phase == "won" {
        # Continue into a fresh loop, banked score kept (a quarter buys
        # another run, not a dead end). History token X replays this.
        ms = load_maze(m.seed, 1)
        def = stage_def(m.seed, 1)
        {
            ..m,
            stage: 1,
            lives: max_lives,
            phase: "playing",
            notice: "New loop: ${def.name}. Score kept. Go!",
            inspect: "",
            history: "${m.history}X",
            maze: ms,
            start_player: ms.player,
            attempt_tick: 0,
            attempt_frames: [initial_frame(ms)],
            attempt_open: Bool.True,
        }
    } else if m.phase != "stage_clear" or m.stage >= stage_count {
        m
    } else {
        next_stage = m.stage + 1
        ms = load_maze(m.seed, next_stage)
        def = stage_def(m.seed, next_stage)
        {
            ..m,
            stage: next_stage,
            phase: "playing",
            notice: "Stage ${U64.to_str(next_stage)}: ${def.name}. Go!",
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

update : Model, U64, Str -> Model
update = |m, _player_id, raw| {
    cmd = normalize_cmd(raw)
    match cmd {
        "" => m
        "retry" =>
            load_fresh_stage(m, m.stage, "retry", "R", "Retried stage ${U64.to_str(m.stage)}. Best score kept.", Bool.False)
        "reset" =>
            load_fresh_stage(m, 1, "retry", "Z", "Reset to Stage 1. Best score kept.", Bool.True)
        "next" => advance_stage(m)
        "trace" => toggle_panel(m, "trace", "t")
        "graph" => toggle_panel(m, "graph", "g")
        "help" => toggle_panel(m, "help", "h")
        "legend" => toggle_panel(m, "legend", "l")
        "play" => if m.inspect == "" { m } else { { ..m, inspect: "", history: "${m.history}p" } }
        "back" => if m.inspect == "" { m } else { { ..m, inspect: "", history: "${m.history}p" } }
        _ =>
            match parse_stage_cmd(cmd) {
                Ok(n) => {
                    def = stage_def(m.seed, n)
                    load_fresh_stage(m, n, "switch", U64.to_str(n), "Switched to Stage ${U64.to_str(n)}: ${def.name}.", Bool.False)
                }
                Err(_) =>
                    match parse_direction(cmd) {
                        Ok(dir) => apply_move(m, dir)
                        Err(_) => m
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

render_hud : Model -> Str
render_hud = |m| {
    def = stage_def(m.seed, m.stage)
    title = "CHOMPER MAZE  S${U64.to_str(m.stage)}/${U64.to_str(stage_count)} ${def.name}  [${phase_label(m.phase)}]"
    stats = "Score: ${U64.to_str(total_score(m))}  Best: ${U64.to_str(m.best_score)}  Lives: ${U64.to_str(m.lives)}  Power: ${U64.to_str(m.maze.power)}  Pellets: ${U64.to_str(Maze.remaining(m.maze))}"
    "${title}\n${stats}"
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
    "${render_hud(m)}\n[REPLAY TRACE]  attempts=${attempt_count}  duration=${U64.to_str(dur)}  live=${live_state} t=${U64.to_str(m.attempt_tick)}\n${grid}\nMarkers (X=failure, g=ghost, +=overlap):\n${marker_block}\ntrace to return | retry | reset | graph"
}

view_graph : Model -> Str
view_graph = |m| {
    lines = List.map(graph_triples(m), |t| "${t.subject} | ${t.predicate} | ${t.object}")
    body = Str.join_with(lines, "\n")
    "${render_hud(m)}\n[GRAPH RECORDS]\n${body}\ngraph to return | trace | help | legend"
}

view_help : Model -> Str
view_help = |m| {
    "${render_hud(m)}\n[HELP]\n  Move: w/a/s/d, up/down/left/right, n/e/s/west (w=North)\n  Wait: . or wait (ghost still takes a turn)\n  Stage: stage 1..${U64.to_str(stage_count)} (switches stage, records \"switch\")\n  Flow: retry (restart stage) | next (after clear) | reset (stage 1)\n  Panels: trace | graph | help | legend | play\n  Scoring: pellet +10, power +50, ghost +200, clear bonus +100..+324\nhelp to return"
}

view_legend : Model -> Str
view_legend = |m| {
    "${render_hud(m)}\n[LEGEND]\n  #  Wall (closed border)\n  @  Player (Chomper)\n  G  Ghost (chasing - fatal without power)\n  g  Ghost (frightened - catch for +200)\n  X  Collision / failure marker\n  .  Pellet (+10)\n  O  Power pellet (+50, 4 power turns)\n     Open floor\nlegend to return"
}

view : Model -> Str
view = |m|
    match m.inspect {
        "trace" => view_trace(m)
        "graph" => view_graph(m)
        "help" => view_help(m)
        "legend" => view_legend(m)
        _ => {
            footer =
                if m.phase == "stage_clear" {
                    "next to advance | retry | reset | trace | graph"
                } else if m.phase == "won" {
                    "[Next] new loop (score kept) | [Retry] | [Reset]"
                } else if m.phase == "lost" {
                    "[Retry] | [Reset] | stage 1-${U64.to_str(stage_count)}"
                } else {
                    "[^][<][v][>] move | [.] wait | [Next] | [Retry] | [Reset] | [Help]"
                }
            dx = cell_x(m.maze.player) - cell_x(m.maze.ghost)
            dy = cell_y(m.maze.player) - cell_y(m.maze.ghost)
            ghost_gap = (if dx < 0 { 0 - dx } else { dx }) + (if dy < 0 { 0 - dy } else { dy })
            warn = if m.phase == "playing" and m.maze.power == 0 and ghost_gap <= 2 { "\nGHOST CLOSE!" } else { "" }
            "${render_hud(m)}\n${render_board(m)}\n${m.notice}${warn}\n${footer}"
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
    bytes_to_str(List.append(escaped, 34))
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
records = |m| {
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
        "\"attempts\":${U64.to_str(List.len(m.timeline.attempts))}",
        "\"phase\":${json_quote(m.phase)}",
        "\"graph_records\":[${triples_json}]",
        "\"replay_trace\":${replay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

snapshot : Model -> Str
snapshot = |m| "CM1:${U64.to_str(m.seed)}:${m.history}"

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
restore = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    if len < 5 or len > max_snapshot_bytes {
        init(0)
    } else {
        prefix = bytes_to_str(List.sublist(bytes, { start: 0, len: 4 }))
        if prefix != "CM1:" {
            init(0)
        } else {
            match find_byte(bytes, 58, 4) {
                Err(NotFound) => init(0)
                Ok(sep) => {
                    seed_str = bytes_to_str(List.sublist(bytes, { start: 4, len: sep - 4 }))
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

same_model : Model, Model -> Bool
same_model = |a, b|
    a.seed == b.seed and
        a.stage == b.stage and
        a.lives == b.lives and
        a.banked_score == b.banked_score and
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

# --- Tests (28 expect blocks) ---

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

# 8. Oracle: blocked move into a wall and unknown/empty commands leave state strictly untouched.
expect {
    s = init(0)
    same_model(update(s, 1, "w"), s) and same_model(update(s, 1, "a"), s) and
        same_model(update(s, 1, "unknown"), s) and same_model(update(s, 1, ""), s) and
        same_model(update(s, 1, "   "), s) and same_model(update(s, 1, "stage 9"), s) and same_model(update(s, 1, "stage 0"), s)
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

# 14. Oracle: losing all 3 lives ends the run in "lost" phase with 3 "caught" attempts and ignores further moves.
expect {
    m = run_cmds(init(0), [".", ".", ".", ".", ".", ".", ".", ".", ".", ".", ".", "."])
    after_lost = update(m, 1, "d")
    m.lives == 0 and m.phase == "lost" and !m.attempt_open and
        List.len(m.timeline.attempts) == 3 and same_model(after_lost, m) and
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
    same_model(ignored, base) and s2.stage == 2 and s2.phase == "playing" and
        s2.banked_score == 110 and total_score(s2) == 110 and s2.lives == 3 and
        s2.attempt_open and s2.attempt_tick == 0 and List.len(s2.timeline.attempts) == 1
}

# 17. Oracle: clearing the final stage (Stage 5) enters "won" phase and awards final bonus.
expect {
    base = update(init(0), 1, "stage 5")
    cleared_tiles = List.map_with_index(base.maze.tiles, |t, i| if i == 24 { 46 } else if t == 46 or t == 111 { 32 } else { t })
    near_win = { ..base, maze: { ..base.maze, tiles: cleared_tiles } }
    victory = apply_move(near_win, Maze.Direction.East)
    victory.stage == 5 and victory.phase == "won" and victory.banked_score == 310 and
        total_score(victory) == 310 and update(victory, 1, "next").phase == "playing" and update(victory, 1, "next").stage == 1 and total_score(update(victory, 1, "next")) == 310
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

# 29. Oracle: won + next continues into a new loop keeping banked score;
# forged next while playing is a no-op; snapshot replays the continue.
expect {
    won = { ..init(0), phase: "won", stage: stage_count, banked_score: 1234, best_score: 1234 }
    looped = update(won, 1, "next")
    looped.phase == "playing" and looped.stage == 1 and looped.lives == 3 and
    total_score(looped) == 1234 and Str.contains(view(won), "[Next] new loop") and
    same_model(update(init(0), 1, "next"), init(0))
}
