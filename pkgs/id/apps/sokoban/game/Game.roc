import lib.RocJson
import lib.Pointer
import replay.Overlay
import graph.Graph
import lib.RocList
import lib.RocText

## Sokoban Episodes: push every crate onto a goal. Walls block, crates can
## only be pushed (never pulled) and only one at a time.
##
## The warehouse is a grid of cells indexed row-major. The seed picks the
## starting episode; `episode <k>` switches to another. Every step counts as
## a move, and a step that shoves a crate also counts as a push. `undo` takes
## back the last step. When every crate sits on a goal the episode is
## cleared and its best (fewest moves) is kept for the rest of the session.
## A crate pressed into a corner off a goal can never move again; the view
## warns about it.
##
## Every command is a pure transition. An illegal command (a step into a
## wall, a push against a wall or another crate, nothing to undo, or a step
## after the episode is cleared) returns the state unchanged.

Level : { name : Str, rows : List(Str) }

Snap : { player : U64, boxes : List(U64), moves : U64, pushes : U64 }

Model : {
    seed : U64,
    episode : U64,
    width : U64,
    height : U64,
    walls : List(Bool),
    goals : List(Bool),
    boxes : List(U64),
    player : U64,
    moves : U64,
    pushes : U64,
    undo : List(Snap),
    history : List(Str),
    best : List(U64),
    won : Bool,
    inspect : Str,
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- episodes ------------------------------------------------------------------

## `#` wall, `.` goal, `$` crate, `*` crate on a goal, `@` player, `+` player
## on a goal, space floor. Every episode is solvable; the test oracle below
## replays a solution for each.
episodes : List(Level)
episodes = [
    { name: "Loading Dock", rows: ["########", "#.  $@ #", "########"] },
    { name: "Two Bays", rows: ["#######", "#  .  #", "# $@$ #", "#  .  #", "#######"] },
    { name: "Corner Office", rows: [" ######", " #    #", "##$## #", "#  @  #", "# $ # #", "#.  . #", "#######"] },
    { name: "Narrow Aisle", rows: ["########", "#. #   #", "#  $ $ #", "# #  # #", "#.  @  #", "########"] },
    { name: "Back Room", rows: ["  ##### ", "###   # ", "# . $ ##", "# #@ . #", "# $  $ #", "##.  ###", " #####  "] },
    { name: "Crossdock", rows: ["#########", "#   #   #", "# $   $ #", "##  .  ##", " # .@. # ", "##  $  ##", "#   #   #", "#########"] },
    { name: "Loft", rows: ["  #####", "###   #", "#.@$  #", "### $.#", "#.##$ #", "# # . ##", "#$ *$$.#", "#   .  #", "########"] },
]

episode_count : U64
episode_count = List.len(episodes)

## ---- setup ---------------------------------------------------------------------

## The seed picks the starting episode; no score is recorded yet.
init : U64 -> Model
init = |seed| {
    blank = {
        seed,
        episode: 0,
        width: 0,
        height: 0,
        walls: [],
        goals: [],
        boxes: [],
        player: 0,
        moves: 0,
        pushes: 0,
        undo: [],
        history: [],
        best: List.repeat(0, episode_count),
        won: Bool.False,
        inspect: "",
    }
    board(blank, seed % episode_count)
}

## Lay out episode `ep` and clear the counters, keeping the seed, history
## and best scores.
board : Model, U64 -> Model
board = |model, ep| {
    level = List.get(episodes, ep) ?? { name: "", rows: [] }
    bytes = List.map(level.rows, Str.to_utf8)
    h = List.len(bytes)
    w = List.fold(bytes, 0, |acc, row| if List.len(row) > acc { List.len(row) } else { acc })
    cells = List.map(RocList.range(0, w * h), |i| List.get(List.get(bytes, i / w) ?? [], i % w) ?? 32)
    spots = |wanted| List.keep_if(RocList.range(0, w * h), |i| List.contains(wanted, List.get(cells, i) ?? 32))
    {
        ..model,
        episode: ep,
        width: w,
        height: h,
        walls: List.map(cells, |b| b == 35),
        goals: List.map(cells, |b| b == 46 or b == 42 or b == 43),
        boxes: spots([36, 42]),
        player: List.get(spots([64, 43]), 0) ?? 0,
        moves: 0,
        pushes: 0,
        undo: [],
        won: Bool.False,
        inspect: "",
    }
}

## ---- grid helpers --------------------------------------------------------------

## The cell one step from `pos`, or an error at the edge of the grid.
neighbor : Model, U64, Str -> Try(U64, [Off])
neighbor = |model, pos, dir| {
    x = pos % model.width
    y = pos / model.width
    if dir == "u" and y > 0 {
        Ok(pos - model.width)
    } else if dir == "d" and y + 1 < model.height {
        Ok(pos + model.width)
    } else if dir == "l" and x > 0 {
        Ok(pos - 1)
    } else if dir == "r" and x + 1 < model.width {
        Ok(pos + 1)
    } else {
        Err(Off)
    }
}

is_wall : Model, U64 -> Bool
is_wall = |model, pos| List.get(model.walls, pos) ?? Bool.True

is_goal : Model, U64 -> Bool
is_goal = |model, pos| List.get(model.goals, pos) ?? Bool.False

## A wall or the edge of the grid lies one step from `pos`.
blocked : Model, U64, Str -> Bool
blocked = |model, pos, dir| match neighbor(model, pos, dir) {
    Ok(next) => is_wall(model, next)
    Err(_) => Bool.True
}

on_goals : Model -> U64
on_goals = |model| List.len(List.keep_if(model.boxes, |b| is_goal(model, b)))

## A crate off its goal with walls on two touching sides can never move.
deadlocked : Model -> Bool
deadlocked = |model| !(List.all(model.boxes, |b| {
    cornered = (blocked(model, b, "u") or blocked(model, b, "d")) and (blocked(model, b, "l") or blocked(model, b, "r"))
    is_goal(model, b) or !cornered
}))

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if List.len(args) == 1 and command == "trace" {
        { ..model, inspect: if model.inspect == "trace" { "" } else { "trace" } }
    } else if List.len(args) == 1 and command == "graph" {
        { ..model, inspect: if model.inspect == "graph" { "" } else { "graph" } }
    } else if command == "new" and List.len(args) == 2 {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(seed) => init(seed)
            Err(_) => model
        }
    } else if List.len(args) == 1 and (command == "up" or command == "down" or command == "left" or command == "right") {
        apply(model, if command == "up" { "u" } else if command == "down" { "d" } else if command == "left" { "l" } else { "r" })
    } else if List.len(args) == 1 and is_run(command) {
        apply(model, command)
    } else {
        apply(model, Str.join_with(List.map(args, RocText.lowercase), " "))
    }
}

## A run of step letters, such as `uurdl`.
is_run : Str -> Bool
is_run = |text| {
    bytes = Str.to_utf8(text)
    !(List.is_empty(bytes)) and List.all(bytes, |b| b == 117 or b == 100 or b == 108 or b == 114)
}

## Apply a canonical command and record it, or return the model unchanged.
## A run of steps applies whole or not at all, and records one letter per
## step.
apply : Model, Str -> Model
apply = |model, command| {
    if is_run(command) {
        letters = List.map(Str.to_utf8(command), |b| if b == 117 { "u" } else if b == 100 { "d" } else if b == 108 { "l" } else { "r" })
        done = List.fold(letters, Ok(model), |acc, dir| match acc {
            Ok(m) => step(m, dir)
            Err(e) => Err(e)
        })
        match done {
            Ok(m) => { ..m, inspect: "" }
            Err(_) => model
        }
    } else if command == "undo" {
        match List.last(model.undo) {
            Ok(prev) => {
                if model.won {
                    model
                } else {
                    {
                        ..model,
                        player: prev.player,
                        boxes: prev.boxes,
                        moves: prev.moves,
                        pushes: prev.pushes,
                        undo: List.drop_last(model.undo, 1),
                        history: List.append(model.history, "undo"),
                        inspect: "",
                    }
                }
            }
            Err(_) => model
        }
    } else if command == "next" {
        if !(model.won) {
            model
        } else {
            fresh = board(model, (model.episode + 1) % episode_count)
            { ..fresh, history: List.append(model.history, "episode ${(fresh.episode + 1).to_str()}"), inspect: "" }
        }
    } else if command == "restart" {
        if model.moves == 0 and List.is_empty(model.undo) {
            model
        } else {
            fresh = board(model, model.episode)
            { ..fresh, history: List.append(model.history, "restart"), inspect: "" }
        }
    } else {
        args = Str.split_on(command, " ")
        if List.len(args) == 2 and (List.get(args, 0) ?? "") == "episode" {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(k) => {
                    if k < 1 or k > episode_count {
                        model
                    } else if k - 1 == model.episode and model.moves == 0 and List.is_empty(model.undo) {
                        model
                    } else {
                        fresh = board(model, k - 1)
                        { ..fresh, history: List.append(model.history, "episode ${k.to_str()}"), inspect: "" }
                    }
                }
                Err(_) => model
            }
        } else {
            model
        }
    }
}

## One step of the player, pushing a crate when there is room behind it.
step : Model, Str -> Try(Model, [Illegal])
step = |model, dir| {
    if model.won {
        Err(Illegal)
    } else {
        match neighbor(model, model.player, dir) {
            Ok(next) => {
                if is_wall(model, next) {
                    Err(Illegal)
                } else if List.contains(model.boxes, next) {
                    match neighbor(model, next, dir) {
                        Ok(beyond) => {
                            if is_wall(model, beyond) or List.contains(model.boxes, beyond) {
                                Err(Illegal)
                            } else {
                                boxes = List.map(model.boxes, |b| if b == next { beyond } else { b })
                                Ok(moved(model, dir, next, boxes, model.pushes + 1))
                            }
                        }
                        Err(_) => Err(Illegal)
                    }
                } else {
                    Ok(moved(model, dir, next, model.boxes, model.pushes))
                }
            }
            Err(_) => Err(Illegal)
        }
    }
}

moved : Model, Str, U64, List(U64), U64 -> Model
moved = |model, dir, player, boxes, pushes| {
    prev = { player: model.player, boxes: model.boxes, moves: model.moves, pushes: model.pushes }
    moves = model.moves + 1
    next = { ..model, player, boxes, moves, pushes, undo: List.append(model.undo, prev), history: List.append(model.history, dir), inspect: "" }
    won = List.all(boxes, |b| is_goal(next, b))
    if won {
        old = List.get(model.best, model.episode) ?? 0
        record = if old == 0 or moves < old { moves } else { old }
        { ..next, won, best: set_u64(model.best, model.episode, record) }
    } else {
        next
    }
}

## A click on a cell next to the player steps toward it.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        valid = tap.release and tap.is_click and tap.button == "primary"
        x = tap.x
        y = tap.y
        if !valid or x >= model.width or y >= model.height {
            model
        } else {
            target = y * model.width + x
            match List.find_first(["u", "d", "l", "r"], |dir| neighbor(model, model.player, dir) == Ok(target)) {
                Ok(dir) => apply(model, dir)
                Err(_) => model
            }
        }
    }
    Err(_) => model
}

## ---- replay overlay & graph export ---------------------------------------------

frame_of : Model, U64, Str -> Overlay.Frame
frame_of = |m, tick, state| {
    tick: tick,
    x: U64.to_i64_wrap(m.player % m.width),
    y: U64.to_i64_wrap(m.player / m.width),
    state: state,
}

close_attempt : Model, U64, List(Overlay.Frame), U64, Str -> Overlay.Attempt
close_attempt = |m, num, frames, tick, fallback_cause| {
    outcome : Overlay.Outcome
    outcome = if m.won {
        Cleared
    } else {
        cause = if deadlocked(m) { "deadlock" } else { fallback_cause }
        Failed({
            tick: tick,
            x: U64.to_i64_wrap(m.player % m.width),
            y: U64.to_i64_wrap(m.player / m.width),
            cause: cause,
        })
    }
    {
        attempt_id: "sokoban-ep${(m.episode + 1).to_str()}-a${num.to_str()}",
        player_id: "p1",
        label: "Ep${(m.episode + 1).to_str()} #${num.to_str()}",
        seed: m.seed,
        frames: frames,
        outcome: outcome,
    }
}

build_timeline : Model -> Overlay.Timeline
build_timeline = |model| {
    start = init(model.seed)
    acc0 = {
        sim: start,
        timeline: Overlay.empty,
        attempt_num: 1,
        tick: 0,
        frames: [frame_of(start, 0, "spawn")],
    }
    done = List.fold(model.history, acc0, |acc, cmd| {
        if cmd == "restart" {
            finished = close_attempt(acc.sim, acc.attempt_num, acc.frames, acc.tick, "restart")
            next_sim = board(acc.sim, acc.sim.episode)
            {
                sim: next_sim,
                timeline: Overlay.add_attempt(acc.timeline, finished),
                attempt_num: acc.attempt_num + 1,
                tick: 0,
                frames: [frame_of(next_sim, 0, "spawn")],
            }
        } else if Str.starts_with(cmd, "episode ") {
            finished = close_attempt(acc.sim, acc.attempt_num, acc.frames, acc.tick, "episode_change")
            next_sim = apply(acc.sim, cmd)
            {
                sim: next_sim,
                timeline: Overlay.add_attempt(acc.timeline, finished),
                attempt_num: acc.attempt_num + 1,
                tick: 0,
                frames: [frame_of(next_sim, 0, "spawn")],
            }
        } else {
            next_sim = apply(acc.sim, cmd)
            next_tick = acc.tick + 1
            state =
                if cmd == "undo" { "undo" }
                else if next_sim.won { "cleared" }
                else if deadlocked(next_sim) { "deadlock" }
                else if next_sim.pushes > acc.sim.pushes { "push" }
                else { "move" }
            {
                ..acc,
                sim: next_sim,
                tick: next_tick,
                frames: List.append(acc.frames, frame_of(next_sim, next_tick, state)),
            }
        }
    })
    Overlay.add_attempt(done.timeline, close_attempt(done.sim, done.attempt_num, done.frames, done.tick, "in_progress"))
}

replay_trace_json : Model -> Str
replay_trace_json = |model| Overlay.encode_json(build_timeline(model))

graph_records_json : Model -> Str
graph_records_json = |model| {
    trace = replay_trace_json(model)
    ops : List(Graph.Operation)
    ops = [
        Document("sokoban:replay:ep${(model.episode + 1).to_str()}:seed${model.seed.to_str()}", trace),
        TextProperty("$0", "schema", "id.replay-overlay/v1"),
        TextProperty("$0", "app_id", "sokoban"),
        TextProperty("$0", "episode_name", episode_name(model.episode)),
        IntProperty("$0", "episode", U64.to_i64_wrap(model.episode + 1)),
        IntProperty("$0", "seed", U64.to_i64_wrap(model.seed)),
        BoolProperty("$0", "won", model.won),
        Link("$0", "produced_by", "sokoban", "attempt-trace", Bool.False),
    ]
    match Graph.plan(ops) {
        Ok(json) => json
        Err(_) => "{\"operations\":[]}"
    }
}

## ---- views -------------------------------------------------------------------

cell_char : Model, U64 -> Str
cell_char = |model, i| {
    goal = is_goal(model, i)
    if is_wall(model, i) {
        "#"
    } else if i == model.player {
        if goal { "+" } else { "@" }
    } else if List.contains(model.boxes, i) {
        if goal { "*" } else { "$" }
    } else if goal {
        "."
    } else {
        " "
    }
}

grid_rows : Model -> List(Str)
grid_rows = |model| List.map(RocList.range(0, model.height), |y| Str.join_with(List.map(RocList.range(0, model.width), |x| cell_char(model, y * model.width + x)), ""))

episode_name : U64 -> Str
episode_name = |ep| (List.get(episodes, ep) ?? { name: "", rows: [] }).name

## Live arcade score: 250 per crate parked, plus a clear bonus that
## shrinks with every move (floored at zero).
score : Model -> U64
score = |model| on_goals(model) * 250 + (if model.won and model.moves < 100 { (100 - model.moves) * 10 } else { 0 })

best_text : U64 -> Str
best_text = |v| if v == 0 { "-" } else { v.to_str() }

view : Model -> Str
view = |model| {
    if model.inspect == "trace" {
        replay_trace_json(model)
    } else if model.inspect == "graph" {
        graph_records_json(model)
    } else {
        title = "SOKOBAN episode ${(model.episode + 1).to_str()}/${episode_count.to_str()} ${episode_name(model.episode)} seed=${model.seed.to_str()}"
        counts = "Score ${score(model).to_str()} - moves ${model.moves.to_str()} - pushes ${model.pushes.to_str()} - crates on goals ${on_goals(model).to_str()}/${List.len(model.boxes).to_str()}"
        bests = "Best moves: ${Str.join_with(List.map_with_index(model.best, |v, i| "${(i + 1).to_str()}:${best_text(v)}"), " ")}"
        status =
            if model.won {
                if model.episode + 1 < episode_count {
                    "EPISODE CLEARED in ${model.moves.to_str()} moves - score ${score(model).to_str()}. Type next for episode ${(model.episode + 2).to_str()}."
                } else {
                    "EPISODE CLEARED in ${model.moves.to_str()} moves - score ${score(model).to_str()}. Campaign complete - type next to replay from episode 1."
                }
            } else if deadlocked(model) {
                "Stuck: a crate is pressed into a corner off its goal. Undo or restart."
            } else {
                "Push every crate ($) onto a goal (.)"
            }
        help = "[^][<][v][>] [Undo] [Restart] [Next] - u|d|l|r or a run like uurd, undo, restart, next, episode <1-${episode_count.to_str()}>, trace, graph, new <seed>"
        Str.join_with(List.concat(List.concat([title], grid_rows(model)), [counts, bests, status, help]), "\n")
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection. Sokoban has no hidden information: the whole
## warehouse is shown.
records : Model -> Str
records = |model| {
    trace_val = match RocJson.decode(replay_trace_json(model)) {
        Ok(v) => v
        Err(_) => RocJson.Object([])
    }
    graph_val = match RocJson.decode(graph_records_json(model)) {
        Ok(v) => v
        Err(_) => RocJson.Object([{ key: "operations", value: RocJson.Array([]) }])
    }
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("sokoban") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "episode", value: RocJson.Number((model.episode + 1).to_str()) },
            { key: "episodes", value: RocJson.Number(episode_count.to_str()) },
            { key: "name", value: RocJson.String(episode_name(model.episode)) },
            { key: "rows", value: RocJson.from_strings(grid_rows(model)) },
            { key: "width", value: RocJson.Number(model.width.to_str()) },
            { key: "height", value: RocJson.Number(model.height.to_str()) },
            { key: "moves", value: RocJson.Number(model.moves.to_str()) },
            { key: "pushes", value: RocJson.Number(model.pushes.to_str()) },
            { key: "on_goals", value: RocJson.Number(on_goals(model).to_str()) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "crates", value: RocJson.Number(List.len(model.boxes).to_str()) },
            { key: "deadlock", value: RocJson.Bool(deadlocked(model)) },
            { key: "best", value: RocJson.Array(List.map(model.best, |v| RocJson.Number(v.to_str()))) },
            { key: "won", value: RocJson.Bool(model.won) },
            { key: "replay_trace", value: trace_val },
            { key: "graph_records", value: graph_val },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("sokoban") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(if model.won { "won" } else { "in_progress" }) },
                    { key: "summary", value: RocJson.String("episode ${(model.episode + 1).to_str()} in ${model.moves.to_str()} moves, ${model.pushes.to_str()} pushes") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the start, and the history
## replays every step, undo, restart and episode change. The rest is kept as
## a check on the replay.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "episode", value: RocJson.Number((model.episode + 1).to_str()) },
        { key: "rows", value: RocJson.from_strings(grid_rows(model)) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
    "{}",
)

## Replay from the seed; any command that does not apply, or a field that
## disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) {
            init(0)
        } else {
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: init(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, command| {
                next = apply(acc.model, command)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and RocJson.get_number_u64_or(doc, "episode", 0) == m.episode + 1 and RocJson.get_strings_or(doc, "rows", []) == grid_rows(m) and RocJson.get_number_u64_or(doc, "moves", 0) == m.moves and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_u64 : List(U64), U64, U64 -> List(U64)
set_u64 = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

## ---- deterministic test oracle -------------------------------------------------

## A solution for each episode, found by breadth-first search over player
## and crate positions.
solutions : List(Str)
solutions = [
    "lll",
    "uldurrrdldlulldr",
    "ldldrruurruullldddrdl",
    "rruululddullrddlluurrrrrddllll",
    "ullddrdruurrrdlluruuldlddurddl",
    "ldruuululldrurddurrurrdluldrdldrddlu",
    "rurrddddldruuuulllrdrdrddlldlluudr",
]

## Pushes in each solution.
solution_pushes : List(U64)
solution_pushes = [3, 4, 7, 9, 10, 8, 12]

start_of : U64 -> Model
start_of = |ep| init(ep)

play : Model, List(Str) -> Model
play = |model, commands| List.fold(commands, model, |m, command| update(m, 0, command))

letters : Str -> List(Str)
letters = |run| List.map(Str.to_utf8(run), |b| if b == 117 { "u" } else if b == 100 { "d" } else if b == 108 { "l" } else { "r" })

click : U64, U64 -> Str
click = |x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

## Every episode parses with as many goals as crates, and its solution
## clears it with the recorded number of pushes.
expect List.all(RocList.range(0, episode_count), |ep| {
    g = start_of(ep)
    goals = List.len(List.keep_if(g.goals, |v| v))
    done = update(g, 0, List.get(solutions, ep) ?? "")
    goals == List.len(g.boxes) and goals > 0 and done.won and done.pushes == (List.get(solution_pushes, ep) ?? 0) and done.moves == List.len(Str.to_utf8(List.get(solutions, ep) ?? ""))
})

## No episode starts cleared or stuck, and every solution is minimal enough
## that dropping its last step does not clear the episode.
expect List.all(RocList.range(0, episode_count), |ep| {
    g = start_of(ep)
    sol = letters(List.get(solutions, ep) ?? "")
    !(g.won) and !(deadlocked(g)) and !(play(g, List.drop_last(sol, 1)).won)
})

## Deal determinism: the seed picks the episode.
expect init(3) == init(3) and init(3).episode == 3 and init(9).episode == 2 and init(7).episode == 0
expect init(0).history == [] and init(0).best == List.repeat(0, 7)

## Steps, pushes and the board.
expect {
    g = start_of(0)
    a = update(g, 0, "l")
    a.player == g.player - 1 and a.pushes == 1 and a.moves == 1 and a.history == ["l"] and grid_rows(a) == ["########", "#. $@  #", "########"]
}
expect update(start_of(0), 0, "LEFT").history == ["l"]
expect update(start_of(0), 0, "r").pushes == 0

## Illegal commands leave the state unchanged.
expect {
    g = start_of(0)
    List.all(["u", "d", "rr", "lllll", "undo", "restart", "episode 1", "episode 0", "episode 8", "episode x", "new", "new x", "jump", "up down", "{\"type\":\"pointer\"}"], |bad| update(g, 0, bad) == g)
}
expect {
    g = play(start_of(0), ["ll"])
    update(g, 0, "l") == play(start_of(0), ["lll"])
}

## A crate cannot be pushed into another crate or a wall.
expect {
    g = update(start_of(0), 0, "lll")
    g.won and update(g, 0, "r") == g
}
expect {
    g = start_of(1)
    pushed = update(g, 0, "l")
    pushed.pushes == 1 and update(pushed, 0, "l") == pushed
}

## A run applies whole or not at all.
expect update(start_of(2), 0, "lluuuuuu") == start_of(2)

## Undo, restart and episode select.
expect {
    g = start_of(2)
    a = update(g, 0, "ldl")
    b = update(a, 0, "undo")
    b.player == update(g, 0, "ld").player and b.moves == 2 and b.history == ["l", "d", "l", "undo"]
}
expect {
    g = update(start_of(2), 0, "ldl")
    r = update(g, 0, "restart")
    r.player == start_of(2).player and r.moves == 0 and r.undo == [] and List.last(r.history) == Ok("restart")
}
expect {
    g = update(start_of(0), 0, "episode 5")
    g.episode == 4 and g.history == ["episode 5"] and grid_rows(g) == grid_rows(start_of(4))
}

## Best scores: clearing records the move count, keeps the fewest, and
## survives episode changes; steps after the clear are refused.
expect {
    slow = play(start_of(0), ["r", "l", "lll"])
    fast = play(slow, ["restart", "lll"])
    again = play(fast, ["restart", "rllll"])
    away = update(again, 0, "episode 2")
    slow.won and slow.best == [5, 0, 0, 0, 0, 0, 0] and fast.best == [3, 0, 0, 0, 0, 0, 0] and again.best == [3, 0, 0, 0, 0, 0, 0] and away.best == again.best and !(away.won) and update(slow, 0, "undo") == slow and update(slow, 0, "l") == slow
}

## Corner deadlock warnings.
expect deadlocked(update(start_of(2), 0, "lu")) and Str.contains(view(update(start_of(2), 0, "lu")), "Stuck")
expect deadlocked(update(start_of(1), 0, "luld"))
expect deadlocked(update(start_of(3), 0, "uururdd"))
expect !(deadlocked(update(start_of(0), 0, "lll")))

## Pointer clicks step toward an adjacent cell only.
expect {
    g = start_of(0)
    x = g.player % g.width
    y = g.player / g.width
    update(g, 0, click(x - 1, y)) == update(g, 0, "l") and update(g, 0, click(x - 2, y)) == g and update(g, 0, click(x, y)) == g and update(g, 0, click(99, 0)) == g
}

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = start_of(5)
    commands = List.concat(["l", "undo", "l", "restart", "episode 7", "r", "episode 6"], letters(List.get(solutions, 5) ?? ""))
    steps = List.fold(commands, [g], |acc, command| List.append(acc, update(List.last(acc) ?? g, 0, command)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = start_of(6)
    sol = letters(List.get(solutions, 6) ?? "")
    half = play(g, List.take_first(sol, 15))
    rest = List.drop_first(sol, 15)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(start_of(4), 0, "u")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"moves\":1"), "\"moves\":2")
    restore(tampered) == init(0)
}
expect restore("{\"version\":1,\"seed\":0,\"history\":[\"u\"],\"episode\":1,\"rows\":[],\"moves\":1,\"won\":false}") == init(0)
expect update(update(start_of(4), 0, "u"), 0, "new 6") == init(6)

## The view and records show the board and the scores.
expect Str.contains(view(start_of(0)), "SOKOBAN episode 1/7 Loading Dock seed=0")
expect Str.contains(view(update(start_of(0), 0, "lll")), "EPISODE CLEARED in 3 moves")
expect Str.contains(records(update(start_of(0), 0, "lll")), "\"outcome\":\"won\"")
expect Str.contains(records(start_of(0)), "\"rows\":[\"########\",\"#.  $@ #\",\"########\"]")

## Replay overlay trace schema, failure/deadlock markers, and ID-graph export.
expect {
    g0 = play(start_of(1), ["luld", "restart", "episode 1", "lll"])
    trace = replay_trace_json(g0)
    gview = view(update(g0, 0, "graph"))
    rec = records(g0)
    Str.contains(trace, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(trace, "\"attemptId\":\"sokoban-ep2-a1\"") and
        Str.contains(trace, "\"cause\":\"deadlock\"") and
        Str.contains(trace, "\"attemptId\":\"sokoban-ep1-a3\"") and
        Str.contains(trace, "\"outcome\":{\"kind\":\"cleared\"}") and
        Str.contains(gview, "\"op\":\"document\"") and
        Str.contains(gview, "\"schema\"") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"graph_records\":{\"operations\":[")
}
expect {
    g = start_of(0)
    t_view = update(g, 0, "trace")
    Str.contains(view(t_view), "\"attempts\":[") and
        update(t_view, 0, "l").inspect == "" and
        view(update(t_view, 0, "trace")) == view(g)
}
expect {
    # Verify JSON escaping of special characters inside graph document ops.
    doc = Graph.plan([TextProperty("$0", "note", "a\"b\\c\nd")])
    match doc {
        Ok(json) => Str.contains(json, "a\\\"b\\\\c\\nd")
        Err(_) => Bool.False
    }
}


## Arcade flow: live score, button row, and `next` only after a clear.
expect update(start_of(0), 0, "next") == start_of(0)
expect {
    cleared = update(start_of(0), 0, "lll")
    nxt = update(cleared, 0, "next")
    score(cleared) == 250 + 970 and nxt.episode == 1 and nxt.moves == 0 and restore(snapshot(nxt)) == nxt and Str.contains(view(cleared), "[Next]") and Str.contains(records(cleared), "\"score\":1220")
}
expect {
    last = play(start_of(6), letters(List.get(solutions, 6) ?? ""))
    last.won and update(last, 0, "next").episode == 0
}
