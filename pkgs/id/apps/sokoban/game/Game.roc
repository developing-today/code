import midway.HistorySave
import lib.RocJson
import lib.Pointer
import replay.Overlay
import graph.Graph
import lib.RocList
import lib.RocText
import primitives.Cohort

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
## after the episode is cleared or given up) is free: moves, pushes and
## history are unchanged, and `notice` says why it was refused. Button
## labels work exactly as typed, case-insensitively and with or without
## their brackets; every alias is canonicalised before it reaches the
## history tape, so snapshots only ever hold `u`/`d`/`l`/`r`, `undo`,
## `restart`, `episode <k>`, `hint`, `giveup` and `next`.
##
## Legacy direction letters win their collisions: `d` is down and `l` is
## left (the `u`/`d`/`l`/`r` run scheme), so WASD contributes W/A/S and
## vim contributes H/J/K, with Right/`>` for right. `hint` is capped at
## three per episode and each hint (and each undo) costs grade points;
## hints and undos survive a reset of the same episode so neither can be
## farmed away. `give up` loses the episode; `next` then (or after a
## clear) advances, wrapping from the last episode back to the first.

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
    lost : Bool,
    hints : U64,
    undos : U64,
    notice : Str,
    inspect : Str,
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
    blank = { difficulty: "normal",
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
        lost: Bool.False,
        hints: 0,
        undos: 0,
        notice: "",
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
        lost: Bool.False,
        hints: 0,
        undos: 0,
        notice: "",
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

## A crate off its goal is stuck in a corner, flat against a wall run
## that contains no goal and no opening before the next corner (it can
## only slide along that wall forever), or locked in a solid 2x2 block
## of walls and crates with any crate in the block off its goal.
scan_wall : Model, U64, Str, Str -> Bool
scan_wall = |model, pos, wall_dir, along|
    match neighbor(model, pos, along) {
        Err(_) => Bool.True
        Ok(next) =>
            if is_wall(model, next) or is_goal(model, next) {
                is_wall(model, next)
            } else if !blocked(model, next, wall_dir) {
                Bool.False
            } else {
                scan_wall(model, next, wall_dir, along)
            }
    }

wall_line_dead : Model, U64, Str, Str, Str -> Bool
wall_line_dead = |model, b, wall_dir, along_a, along_b|
    blocked(model, b, wall_dir)
    and scan_wall(model, b, wall_dir, along_a)
    and scan_wall(model, b, wall_dir, along_b)

deadlocked : Model -> Bool
deadlocked = |model| {
    cornered = !(List.all(model.boxes, |b| {
        corner = (blocked(model, b, "u") or blocked(model, b, "d")) and (blocked(model, b, "l") or blocked(model, b, "r"))
        lined = wall_line_dead(model, b, "u", "l", "r") or wall_line_dead(model, b, "d", "l", "r")
            or wall_line_dead(model, b, "l", "u", "d") or wall_line_dead(model, b, "r", "u", "d")
        is_goal(model, b) or !(corner or lined)
    }))
    solid = |pos| is_wall(model, pos) or List.contains(model.boxes, pos)
    blocked_block = List.any(RocList.range(0, model.width * model.height), |i| {
        x = i % model.width
        y = i / model.width
        cells = [i, i + 1, i + model.width, i + model.width + 1]
        x + 1 < model.width and y + 1 < model.height and List.all(cells, solid) and List.any(cells, |c| List.contains(model.boxes, c) and !(is_goal(model, c)))
    })
    cornered or blocked_block
}

## A crate off its goal already hugging a wall: one careless push from a
## corner, so the view flags it before it is fatal.
wall_hug : Model -> Bool
wall_hug = |model| List.any(model.boxes, |b| !(is_goal(model, b)) and (blocked(model, b, "u") or blocked(model, b, "d") or blocked(model, b, "l") or blocked(model, b, "r")))

## Par is the recorded solution length per episode; stars rate a clear.
pars : List(U64)
pars = [3, 16, 21, 30, 30, 36, 34]

par_of : U64 -> U64
par_of = |ep| List.get(pars, ep) ?? 0

stars : Model -> Str
stars = |model|
    if !model.won { "" }
    else if model.moves <= par_of(model.episode) { "***" }
    else if model.moves <= par_of(model.episode) * 3 / 2 { "**" }
    else { "*" }

cleared_all : Model -> Bool
cleared_all = |model| List.all(model.best, |v| v > 0)

## ---- moves -------------------------------------------------------------------

## Refuse a command for free, saying why. Moves, pushes, board and
## history are untouched; only the notice (and any trace/graph overlay)
## changes.
reject : Model, Str -> Model
reject = |model, message| { ..model, notice: message, inspect: "" }

dir_word : Str -> Str
dir_word = |dir| if dir == "u" { "Up" } else if dir == "d" { "Down" } else if dir == "l" { "Left" } else { "Right" }

## Every typed direction alias, canonicalised to one tape letter. `d`
## stays down and `l` stays left (legacy runs); WASD adds w/a/s, vim
## adds h/j/k, and `>`/Right covers right.
dir_alias : Str -> Str
dir_alias = |word|
    if List.contains(["u", "up", "w", "k", "^", "north", "n", "arrowup", "↑"], word) {
        "u"
    } else if List.contains(["d", "down", "s", "j", "v", "south", "arrowdown", "↓"], word) {
        "d"
    } else if List.contains(["l", "left", "a", "h", "<", "west", "arrowleft", "←"], word) {
        "l"
    } else if List.contains(["r", "right", ">", "east", "e", "arrowright", "→"], word) {
        "r"
    } else {
        ""
    }

## Strip button brackets and trailing punctuation from one typed word,
## so `[Give Up]`, `(undo)` and `Hint!` all mean what the button says.
strip_token : Str -> Str
strip_token = |word| {
    kept = List.keep_if(Str.to_utf8(word), |b| !(List.contains([91, 93, 40, 41, 44, 46, 33, 59, 58], b)))
    RocText.lowercase(Str.from_utf8(kept) ?? "")
}

help_text : Str
help_text = "Commands: Up/Left/Down/Right or u/d/l/r (runs like uurd, or words in a row), Undo, Reset, Hint (max 3), Give Up, Next (after a clear or give-up), episode <1-7>, new <seed>, trace, graph. Brackets and case do not matter."

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    trimmed = Str.trim(raw)
    args = List.keep_if(List.map(List.keep_if(Str.split_on(trimmed, " "), |part| part != ""), strip_token), |part| part != "")
    command = List.get(args, 0) ?? ""
    single = List.len(args) == 1
    if trimmed == "" {
        reject(model, "Nothing typed. ${help_text}")
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if trimmed == "\u(1b)[A" or trimmed == "\u(1b)[B" or trimmed == "\u(1b)[C" or trimmed == "\u(1b)[D" {
        apply(model, if trimmed == "\u(1b)[A" { "u" } else if trimmed == "\u(1b)[B" { "d" } else if trimmed == "\u(1b)[D" { "l" } else { "r" })
    } else if single and command == "trace" {
        { ..model, notice: "", inspect: if model.inspect == "trace" { "" } else { "trace" } }
    } else if single and command == "graph" {
        { ..model, notice: "", inspect: if model.inspect == "graph" { "" } else { "graph" } }
    } else if single and (command == "help" or command == "?") {
        reject(model, help_text)
    } else if command == "new" {
        if List.len(args) != 2 {
            reject(model, "Usage: new <seed> starts a fresh session (best scores cleared). Nothing changed.")
        } else {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(seed) => { ..init(seed), notice: "New session, seed ${seed.to_str()}: episode ${((seed % episode_count) + 1).to_str()}. Best scores cleared." }
                Err(_) => reject(model, "new needs a whole-number seed, not '${List.get(args, 1) ?? ""}'. Nothing changed.")
            }
        }
    } else if args == ["give", "up"] or args == ["next", "episode"] {
        apply(model, if command == "give" { "giveup" } else { "next" })
    } else if command == "episode" or command == "level" or command == "ep" {
        if List.len(args) != 2 {
            reject(model, "Usage: episode <1-${episode_count.to_str()}>. Nothing changed.")
        } else {
            apply(model, "episode ${List.get(args, 1) ?? ""}")
        }
    } else if single and dir_alias(command) != "" {
        apply(model, dir_alias(command))
    } else if single and is_run(command) {
        apply(model, command)
    } else if single and List.contains(["undo", "back", "takeback"], command) {
        apply(model, "undo")
    } else if single and List.contains(["reset", "restart", "retry"], command) {
        apply(model, "restart")
    } else if single and command == "hint" {
        apply(model, "hint")
    } else if single and List.contains(["giveup", "surrender", "concede", "quit"], command) {
        apply(model, "giveup")
    } else if single and List.contains(["next", "continue", "x"], command) {
        apply(model, "next")
    } else if !(List.is_empty(args)) and List.all(args, |word| dir_alias(word) != "" or is_run(word)) {
        apply(model, Str.join_with(List.map(args, |word| if is_run(word) { word } else { dir_alias(word) }), ""))
    } else if List.contains(["undo", "reset", "restart", "hint", "giveup", "next", "trace", "graph", "help"], command) {
        reject(model, "'${command}' takes no extra words. Nothing changed. ${help_text}")
    } else {
        reject(model, "Unknown command '${command}'. Nothing changed. ${help_text}")
    }
}

## A run of step letters, such as `uurdl`.
is_run : Str -> Bool
is_run = |text| {
    bytes = Str.to_utf8(text)
    !(List.is_empty(bytes)) and List.all(bytes, |b| b == 117 or b == 100 or b == 108 or b == 114)
}

## Par for the current episode, from the recorded solution.
par_moves : Model -> U64
par_moves = |model| List.len(Str.to_utf8(List.get(solutions, model.episode) ?? ""))

par_pushes : Model -> U64
par_pushes = |model| List.get(solution_pushes, model.episode) ?? 0

## Grade a clear by moves and pushes against par, with each hint costing
## three points and each undo one, so neither can be farmed for a grade.
grade : Model -> Str
grade = |model| {
    score = model.moves + model.pushes + 3 * model.hints + model.undos
    par = par_moves(model) + par_pushes(model)
    if score <= par {
        "S"
    } else if score <= par + 2 + par / 4 {
        "A"
    } else if score <= par + 2 + par / 2 {
        "B"
    } else if score <= 2 * par + 4 {
        "C"
    } else {
        "D"
    }
}

hint_cap : U64
hint_cap = 3

## A hint names the next step of the known solution when the board is
## still on that line; off the line it says so instead of guessing.
hint_text : Model -> Str
hint_text = |model| {
    start = board(model, model.episode)
    run = letters(List.get(solutions, model.episode) ?? "")
    found = List.fold(run, { sim: start, answer: "" }, |acc, dir| {
        answer = if acc.answer == "" and acc.sim.player == model.player and acc.sim.boxes == model.boxes { dir } else { acc.answer }
        next_sim = match step(acc.sim, dir) {
            Ok(m) => m
            Err(_) => acc.sim
        }
        { sim: next_sim, answer }
    })
    if found.answer != "" {
        "Hint: go ${dir_word(found.answer)} next; you are on the known solution line."
    } else {
        off = List.len(model.boxes) - on_goals(model)
        "Hint: ${off.to_str()} crate(s) still off a goal and you are off the known solution line. Undo or Reset to rejoin it, or push toward the nearest goal; never push a crate into a corner off its goal."
    }
}

## Apply a canonical command and record it, or refuse it for free with a
## notice. A run of steps applies whole or not at all, and records one
## letter per step.
apply : Model, Str -> Model
apply = |model, command| {
    if is_run(command) {
        indexed = List.map_with_index(letters(command), |dir, i| { dir, i })
        done = List.fold(indexed, Ok(model), |acc, entry| match acc {
            Ok(m) => match step(m, entry.dir) {
                Ok(next_m) => Ok(next_m)
                Err(reason) => Err({ at: entry.i, dir: entry.dir, reason })
            }
            Err(e) => Err(e)
        })
        match done {
            Ok(m) => { ..m, inspect: "" }
            Err(e) => reject(model, if List.len(indexed) == 1 {
                "Not applied: ${dir_word(e.dir)} ${e.reason}. Nothing changed."
            } else {
                "Run not applied: step ${(e.at + 1).to_str()} (${dir_word(e.dir)}) ${e.reason}. No steps were taken."
            })
        }
    } else if command == "undo" {
        if model.won {
            reject(model, "Episode already cleared; Undo is closed. Next, or Reset to beat your best.")
        } else if model.lost {
            reject(model, "Episode already lost; Undo is closed. Next, or Reset to try it again.")
        } else {
            match List.last(model.undo) {
                Ok(prev) => {
                    ..model,
                    player: prev.player,
                    boxes: prev.boxes,
                    moves: prev.moves,
                    pushes: prev.pushes,
                    undo: List.drop_last(model.undo, 1),
                    undos: model.undos + 1,
                    history: List.append(model.history, "undo"),
                    notice: "Undid one step (undo ${(model.undos + 1).to_str()}; each undo costs a grade point). Moves ${prev.moves.to_str()}.",
                    inspect: "",
                }
                Err(_) => reject(model, "Nothing to undo yet. Nothing changed.")
            }
        }
    } else if command == "restart" {
        if model.moves == 0 and List.is_empty(model.undo) and model.hints == 0 and model.undos == 0 and !(model.won) and !(model.lost) {
            reject(model, "Already at the start of episode ${(model.episode + 1).to_str()}; Reset changed nothing.")
        } else {
            fresh = board(model, model.episode)
            {
                ..fresh,
                hints: model.hints,
                undos: model.undos,
                history: List.append(model.history, "restart"),
                notice: "Reset episode ${(model.episode + 1).to_str()} ${episode_name(model.episode)}: level, seed and best kept; hints and undos kept for grading.",
                inspect: "",
            }
        }
    } else if command == "hint" {
        if model.won {
            reject(model, "Episode already cleared; no hint needed. Next or Reset.")
        } else if model.lost {
            reject(model, "Episode already lost; hints are closed. Next or Reset.")
        } else if deadlocked(model) {
            reject(model, "No hint can save a cornered crate. Undo or Reset (free to ask; this cost no hint).")
        } else if model.hints >= hint_cap {
            reject(model, "Hints exhausted (${hint_cap.to_str()}/${hint_cap.to_str()} this episode). Nothing changed.")
        } else {
            {
                ..model,
                hints: model.hints + 1,
                history: List.append(model.history, "hint"),
                notice: "${hint_text(model)} (Hint ${(model.hints + 1).to_str()}/${hint_cap.to_str()}; each hint costs three grade points.)",
                inspect: "",
            }
        }
    } else if command == "giveup" {
        if model.won {
            reject(model, "Episode already cleared; nothing to give up. Next or Reset.")
        } else if model.lost {
            reject(model, "Episode already lost. Next, or Reset to try it again.")
        } else {
            {
                ..model,
                lost: Bool.True,
                history: List.append(model.history, "giveup"),
                notice: "EPISODE LOST: gave up on episode ${(model.episode + 1).to_str()} after ${model.moves.to_str()} moves and ${model.pushes.to_str()} pushes. Next for the next episode, or Reset to retry this one.",
                inspect: "",
            }
        }
    } else if command == "next" {
        if !(model.won) and !(model.lost) {
            reject(model, "Next unlocks after a clear or a give-up; episode ${(model.episode + 1).to_str()} is still in play. Nothing changed.")
        } else {
            target = if model.episode + 1 < episode_count { model.episode + 1 } else { 0 }
            fresh = board(model, target)
            wrapped = if target == 0 { " That was the last episode, so play wraps to the first." } else { "" }
            {
                ..fresh,
                history: List.append(model.history, "next"),
                notice: "Next: episode ${(target + 1).to_str()}/${episode_count.to_str()} ${episode_name(target)}.${wrapped} Best scores kept.",
                inspect: "",
            }
        }
    } else {
        args = Str.split_on(command, " ")
        if List.len(args) == 2 and (List.get(args, 0) ?? "") == "episode" {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(k) => {
                    if k < 1 or k > episode_count {
                        reject(model, "Episodes run 1-${episode_count.to_str()}; there is no episode ${k.to_str()}. Nothing changed.")
                    } else if k - 1 == model.episode and model.moves == 0 and List.is_empty(model.undo) and !(model.lost) {
                        reject(model, "Already at the start of episode ${k.to_str()}. Nothing changed.")
                    } else {
                        fresh = board(model, k - 1)
                        {
                            ..fresh,
                            hints: if k - 1 == model.episode { model.hints } else { 0 },
                            undos: if k - 1 == model.episode { model.undos } else { 0 },
                            history: List.append(model.history, "episode ${k.to_str()}"),
                            notice: "Episode ${k.to_str()}/${episode_count.to_str()} ${episode_name(k - 1)}. Best scores kept.",
                            inspect: "",
                        }
                    }
                }
                Err(_) => reject(model, "episode needs a number 1-${episode_count.to_str()}, not '${List.get(args, 1) ?? ""}'. Nothing changed.")
            }
        } else {
            model
        }
    }
}

## One step of the player, pushing a crate when there is room behind it.
## A refusal names what blocks the step.
step : Model, Str -> Try(Model, Str)
step = |model, dir| {
    if model.won {
        Err("is refused: the episode is already cleared (Next or Reset)")
    } else if model.lost {
        Err("is refused: the episode is already lost (Next or Reset)")
    } else {
        match neighbor(model, model.player, dir) {
            Ok(next) => {
                if is_wall(model, next) {
                    Err("is blocked by a wall")
                } else if List.contains(model.boxes, next) {
                    match neighbor(model, next, dir) {
                        Ok(beyond) => {
                            if is_wall(model, beyond) {
                                Err("cannot push: a wall is behind the crate")
                            } else if List.contains(model.boxes, beyond) {
                                Err("cannot push: another crate is behind it")
                            } else {
                                boxes = List.map(model.boxes, |b| if b == next { beyond } else { b })
                                Ok(moved(model, dir, next, boxes, model.pushes + 1))
                            }
                        }
                        Err(_) => Err("cannot push: the edge of the warehouse is behind the crate")
                    }
                } else {
                    Ok(moved(model, dir, next, model.boxes, model.pushes))
                }
            }
            Err(_) => Err("is blocked by the edge of the warehouse")
        }
    }
}

moved : Model, Str, U64, List(U64), U64 -> Model
moved = |model, dir, player, boxes, pushes| {
    prev = { player: model.player, boxes: model.boxes, moves: model.moves, pushes: model.pushes }
    moves = model.moves + 1
    stepped = { ..model, player, boxes, moves, pushes, undo: List.append(model.undo, prev), history: List.append(model.history, dir), inspect: "" }
    won = List.all(boxes, |b| is_goal(stepped, b))
    base = if pushes > model.pushes {
        "Pushed a crate ${dir_word(dir)}: ${on_goals(stepped).to_str()}/${List.len(boxes).to_str()} crates on goals."
    } else {
        "Moved ${dir_word(dir)}."
    }
    if won {
        old = List.get(model.best, model.episode) ?? 0
        record = if old == 0 or moves < old { moves } else { old }
        cleared = { ..stepped, won, best: set_u64(model.best, model.episode, record) }
        { ..cleared, notice: "EPISODE CLEARED in ${moves.to_str()} moves and ${pushes.to_str()} pushes (par ${par_moves(model).to_str()}/${par_pushes(model).to_str()}). Grade ${grade(cleared)}. Next for the next episode, or Reset to beat your best." }
    } else if deadlocked(stepped) {
        { ..stepped, notice: "${base} DANGER: a crate is now cornered off its goal and can never move again. Undo or Reset, or Give Up." }
    } else {
        { ..stepped, notice: base }
    }
}

## A click on a cell next to the player steps toward it; any other click
## is refused for free, saying why.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        valid = tap.release and tap.is_click and tap.button == "primary"
        x = tap.x
        y = tap.y
        if !valid {
            reject(model, "Ignored that pointer event; click a cell next to the player to step there.")
        } else if x >= model.width or y >= model.height {
            reject(model, "That click is outside the warehouse. Nothing changed.")
        } else {
            target = y * model.width + x
            match List.find_first(["u", "d", "l", "r"], |dir| neighbor(model, model.player, dir) == Ok(target)) {
                Ok(dir) => apply(model, dir)
                Err(_) => reject(model, "Too far: click a cell directly next to the player (@) to step there. Nothing changed.")
            }
        }
    }
    Err(_) => reject(model, "Ignored malformed pointer input. Nothing changed.")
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
        cause = if m.lost { "giveup" } else if deadlocked(m) { "deadlock" } else { fallback_cause }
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
            next_sim = apply(acc.sim, "restart")
            {
                sim: next_sim,
                timeline: Overlay.add_attempt(acc.timeline, finished),
                attempt_num: acc.attempt_num + 1,
                tick: 0,
                frames: [frame_of(next_sim, 0, "spawn")],
            }
        } else if Str.starts_with(cmd, "episode ") or cmd == "next" {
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
                if cmd == "hint" { "hint" }
                else if cmd == "giveup" { "gave_up" }
                else if cmd == "undo" { "undo" }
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
        BoolProperty("$0", "lost", model.lost),
        IntProperty("$0", "hints", U64.to_i64_wrap(model.hints)),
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

best_text : U64 -> Str
best_text = |v| if v == 0 { "-" } else { v.to_str() }

## State-aware button row: every label works exactly as typed, and only
## buttons that can do something now are shown.
buttons : Model -> Str
buttons = |model| {
    labels =
        if model.won or model.lost {
            ["[Next]", "[Reset]"]
        } else if deadlocked(model) {
            ["[Undo]", "[Reset]", "[Give Up]"]
        } else {
            List.concat(
                List.concat(["[Up]", "[Left]", "[Down]", "[Right]"], if List.is_empty(model.undo) { [] } else { ["[Undo]"] }),
                List.concat(["[Reset]"], List.concat(if model.hints >= hint_cap { [] } else { ["[Hint]"] }, ["[Give Up]"])),
            )
        }
    "Buttons: ${Str.join_with(labels, " ")}"
}

view : Model -> Str
view = |model| {
    if model.inspect == "trace" {
        replay_trace_json(model)
    } else if model.inspect == "graph" {
        graph_records_json(model)
    } else {
        title = "SOKOBAN episode ${(model.episode + 1).to_str()}/${episode_count.to_str()} ${episode_name(model.episode)} seed=${model.seed.to_str()}"
        counts = "Moves ${model.moves.to_str()} (par ${par_moves(model).to_str()}) - pushes ${model.pushes.to_str()} (par ${par_pushes(model).to_str()}) - crates on goals ${on_goals(model).to_str()}/${List.len(model.boxes).to_str()} - hints ${model.hints.to_str()}/${hint_cap.to_str()} - undos ${model.undos.to_str()}"
        bests = "Best moves: ${Str.join_with(List.map_with_index(model.best, |v, i| "${(i + 1).to_str()}:${best_text(v)}"), " ")}"
        goal_line = "GOAL: push every crate ($) onto a goal (.) to clear episode ${(model.episode + 1).to_str()}; par is ${par_moves(model).to_str()} moves / ${par_pushes(model).to_str()} pushes, hints and undos cost grade points."
        danger_line =
            if deadlocked(model) {
                "DANGER: a crate is cornered off its goal and can never move again. Undo, Reset, or Give Up."
            } else if wall_hug(model) {
                "DANGER: a crate hugs a wall off its goal; one push into a corner makes it immovable forever."
            } else {
                "DANGER: crates can only be pushed, never pulled; a crate in a corner off its goal is stuck forever."
            }
        next_text = if model.episode + 1 < episode_count { "Next for episode ${(model.episode + 2).to_str()}" } else { "Next wraps to episode 1" }
        status =
            if model.won and cleared_all(model) {
                "ALL EPISODES CLEARED ${stars(model)} Grade ${grade(model)} in ${model.moves.to_str()} moves and ${model.pushes.to_str()} pushes (par ${par_moves(model).to_str()}/${par_pushes(model).to_str()}). Warehouse complete! ${next_text}, or Reset to beat your best."
            } else if model.won {
                "EPISODE CLEARED in ${model.moves.to_str()} moves and ${model.pushes.to_str()} pushes. Grade ${grade(model)} (par ${par_moves(model).to_str()}/${par_pushes(model).to_str()}, hints ${model.hints.to_str()}, undos ${model.undos.to_str()}). ${next_text}, or Reset to beat your best."
            } else if model.lost {
                "EPISODE LOST: gave up after ${model.moves.to_str()} moves and ${model.pushes.to_str()} pushes. ${next_text}, or Reset to retry episode ${(model.episode + 1).to_str()}."
            } else if deadlocked(model) {
                "Stuck: a crate is pressed into a corner off its goal. Undo, Reset, or Give Up."
            } else {
                "Push every crate ($) onto a goal (.)"
            }
        notice_lines = if model.notice == "" { [] } else { ["Notice: ${model.notice}"] }
        help = "Type a button label (brackets/case optional), u/d/l/r runs like uurd, WASD W/A/S (D is down here; Right or > goes right), vim H/J/K (L is left here), arrows, or click an adjacent cell; also episode <1-${episode_count.to_str()}>, new <seed>, trace, graph (~ terminal)"
        Str.join_with(List.concat(List.concat(List.concat([title], grid_rows(model)), [counts, bests, goal_line, danger_line, status]), List.concat(notice_lines, [buttons(model), help])), "\n")
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection. Sokoban has no hidden information: the whole
## warehouse is shown.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"on_goals\":", d, "")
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
id_raw_records = |model| {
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
            { key: "crates", value: RocJson.Number(List.len(model.boxes).to_str()) },
            { key: "deadlock", value: RocJson.Bool(deadlocked(model)) },
            { key: "lost", value: RocJson.Bool(model.lost) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "undos", value: RocJson.Number(model.undos.to_str()) },
            { key: "par_moves", value: RocJson.Number(par_moves(model).to_str()) },
            { key: "par_pushes", value: RocJson.Number(par_pushes(model).to_str()) },
            { key: "grade", value: RocJson.String(if model.won { grade(model) } else { "" }) },
            { key: "notice", value: RocJson.String(model.notice) },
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
                    { key: "outcome", value: RocJson.String(if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }) },
                    { key: "summary", value: RocJson.String("episode ${(model.episode + 1).to_str()} in ${model.moves.to_str()} moves, ${model.pushes.to_str()} pushes") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the start, and the history
## replays every step, undo, restart, hint, give-up, next and episode
## change. The rest is kept as a check on the replay. Pushes, hints, undos
## and lost are additive version-1 fields: a legacy snapshot without them
## still restores (hints/undos default to zero, lost to false), while a
## snapshot that carries them must agree with the replay. A refusal notice
## is not recorded, so restoring after a refused command drops the notice.
snapshot_body : Model -> Str
snapshot_body = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "episode", value: RocJson.Number((model.episode + 1).to_str()) },
        { key: "rows", value: RocJson.from_strings(grid_rows(model)) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "pushes", value: RocJson.Number(model.pushes.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "undos", value: RocJson.Number(model.undos.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
    ]),
    "{}",
)

## Replay from the seed; any command that does not apply, or a field that
## disagrees with the replay, restores a fresh seed-zero game.
restore_body : Str -> Model
restore_body = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) {
            init(0)
        } else {
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: init(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, command| {
                next = apply(acc.model, command)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and RocJson.get_number_u64_or(doc, "episode", 0) == m.episode + 1 and RocJson.get_strings_or(doc, "rows", []) == grid_rows(m) and RocJson.get_number_u64_or(doc, "moves", 0) == m.moves and RocJson.get_bool_or(doc, "won", Bool.False) == m.won and RocJson.get_bool_or(doc, "lost", Bool.False) == m.lost and RocJson.get_number_u64_or(doc, "hints", 0) == m.hints and RocJson.get_number_u64_or(doc, "undos", 0) == m.undos and (!(RocJson.has_number_u64(doc, "pushes")) or RocJson.get_number_u64_or(doc, "pushes", 0) == m.pushes)
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## The notice line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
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
id_raw_snapshot = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.keep_note(text, "notice", restore_body(text), |m| m.notice, |m, note| { ..m, notice: note }, snapshot)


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

## Illegal commands are free and noticed: board, counters and history
## are unchanged, and the notice says why.
expect {
    g = start_of(0)
    List.all(["u", "d", "rr", "lllll", "undo", "restart", "reset", "next", "episode 1", "episode 0", "episode 8", "episode x", "episode", "new", "new x", "jump", "undo now", "hint please", "", "{\"type\":\"pointer\"}"], |bad| {
        refused = update(g, 0, bad)
        refused.notice != "" and refused.moves == g.moves and refused.pushes == g.pushes and refused.history == g.history and refused.player == g.player and refused.boxes == g.boxes and refused.episode == g.episode
    })
}
expect Str.contains(update(start_of(0), 0, "u").notice, "blocked by a wall")
expect Str.contains(update(start_of(0), 0, "next").notice, "Next unlocks")
expect Str.contains(update(start_of(0), 0, "jump").notice, "Unknown command")
expect {
    g = play(start_of(0), ["ll"])
    update(g, 0, "l") == play(start_of(0), ["lll"])
}

## A crate cannot be pushed into another crate or a wall.
expect {
    g = update(start_of(0), 0, "lll")
    g.won and update(g, 0, "r").moves == g.moves and Str.contains(update(g, 0, "r").notice, "already cleared")
}
expect {
    g = start_of(1)
    pushed = update(g, 0, "l")
    pushed.pushes == 1 and update(pushed, 0, "l").moves == pushed.moves and Str.contains(update(pushed, 0, "l").notice, "wall is behind the crate")
}

## A run applies whole or not at all, and says which step failed.
expect {
    refused = update(start_of(2), 0, "lluuuuuu")
    refused.moves == 0 and refused.history == [] and Str.contains(refused.notice, "Run not applied: step")
}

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
    slow.won and slow.best == [5, 0, 0, 0, 0, 0, 0] and fast.best == [3, 0, 0, 0, 0, 0, 0] and again.best == [3, 0, 0, 0, 0, 0, 0] and away.best == again.best and !(away.won) and update(slow, 0, "undo").moves == slow.moves and Str.contains(update(slow, 0, "undo").notice, "already cleared") and update(slow, 0, "l").moves == slow.moves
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
    update(g, 0, click(x - 1, y)) == update(g, 0, "l") and Str.contains(update(g, 0, click(x - 2, y)).notice, "Too far") and update(g, 0, click(x - 2, y)).moves == 0 and update(g, 0, click(x, y)).notice != "" and Str.contains(update(g, 0, click(99, 0)).notice, "outside the warehouse")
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
expect {
    fresh = update(update(start_of(4), 0, "u"), 0, "new 6")
    fresh.episode == 6 and fresh.history == [] and fresh.best == List.repeat(0, 7) and Str.contains(fresh.notice, "New session")
}

## The view and records show the board and the scores.
expect Str.contains(view(start_of(0)), "SOKOBAN episode 1/7 Loading Dock seed=0")
expect Str.contains(view(update(start_of(0), 0, "lll")), "EPISODE CLEARED in 3 moves and 3 pushes. Grade S (par 3/3")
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


## WASD/arrows are first-class buttons, and next advances after a clear.
expect {
    g = start_of(0)
    cleared = update(g, 0, "lll")
    update(g, 0, "a") == update(g, 0, "l")
    and update(g, 0, "\u(1b)[D") == update(g, 0, "l")
    and cleared.won
    and update(cleared, 0, "next").episode == 1
    and !(update(cleared, 0, "next").won)
}

## Buttons are verbatim and state-aware, and every label works as typed,
## with or without brackets and in any case.
expect Str.contains(view(start_of(0)), "Buttons: [Up] [Left] [Down] [Right] [Reset] [Hint] [Give Up]")
expect Str.contains(view(update(start_of(0), 0, "r")), "Buttons: [Up] [Left] [Down] [Right] [Undo] [Reset] [Hint] [Give Up]")
expect Str.contains(view(update(start_of(0), 0, "lll")), "Buttons: [Next] [Reset]")
expect Str.contains(view(update(start_of(0), 0, "give up")), "Buttons: [Next] [Reset]")
expect Str.contains(view(update(start_of(2), 0, "lu")), "Buttons: [Undo] [Reset] [Give Up]")
expect {
    g = start_of(0)
    stepped = update(g, 0, "[Left]")
    update(g, 0, "LEFT") == update(g, 0, "l")
    and update(g, 0, "<") == update(g, 0, "l")
    and update(g, 0, ">") == update(g, 0, "r")
    and update(stepped, 0, "[Undo]").player == g.player
    and update(stepped, 0, "ReSeT").moves == 0
    and update(g, 0, "[Give Up]").lost
    and update(g, 0, "GiVe Up").history == ["giveup"]
    and update(update(g, 0, "lll"), 0, "[Next]").episode == 1
}

## Aliases canonicalise before the tape: WASD (w/a/s, d is down), vim
## (h/j/k, l is left), symbols, words in a row and mixed runs.
expect {
    g = start_of(1)
    update(g, 0, "w").history == ["u"]
    and update(g, 0, "s").history == ["d"]
    and update(g, 0, "d").history == ["d"]
    and update(g, 0, "h").history == ["l"]
    and update(g, 0, "j").history == ["d"]
    and update(g, 0, "k").history == ["u"]
    and update(g, 0, "l").history == ["l"]
    and update(g, 0, "^").history == ["u"]
    and update(g, 0, "v").history == ["d"]
    and play(start_of(0), ["right left left left left"]).won
    and update(start_of(0), 0, "LLL").won
}

## Win to completion with a grade, then Next escalates and wraps.
expect {
    cleared = update(start_of(0), 0, "lll")
    slow = play(start_of(0), ["r", "l", "r", "l", "lll"])
    last = update(start_of(6), 0, List.get(solutions, 6) ?? "")
    cleared.won and grade(cleared) == "S" and Str.contains(view(cleared), "Grade S")
    and Str.contains(records(cleared), "\"grade\":\"S\"")
    and grade(slow) != "S"
    and update(cleared, 0, "next").episode == 1
    and last.won and update(last, 0, "next").episode == 0
    and Str.contains(update(last, 0, "next").notice, "wraps")
}

## Lose to completion: give up ends the episode, steps and undo are
## refused with notices, and Next and Reset both work from the loss.
expect {
    lost = play(start_of(0), ["r", "give up"])
    lost.lost and !(lost.won)
    and Str.contains(view(lost), "EPISODE LOST")
    and Str.contains(records(lost), "\"outcome\":\"lost\"")
    and update(lost, 0, "l").moves == lost.moves
    and Str.contains(update(lost, 0, "l").notice, "already lost")
    and Str.contains(update(lost, 0, "undo").notice, "already lost")
    and Str.contains(update(lost, 0, "give up").notice, "already lost")
    and update(lost, 0, "next").episode == 1
    and update(lost, 0, "reset").episode == 0
    and !(update(lost, 0, "reset").lost)
    and restore(snapshot(lost)) == lost
}

## Hints are capped and costed, survive a reset, and name the next
## solution step while the board is on the solution line.
expect {
    g = start_of(0)
    one = update(g, 0, "HINT")
    three = play(g, ["hint", "hint", "hint"])
    reset = update(three, 0, "reset")
    one.hints == 1 and Str.contains(one.notice, "Hint: go Left")
    and one.history == ["hint"] and one.moves == 0
    and three.hints == 3 and !(Str.contains(view(three), "[Hint]"))
    and Str.contains(update(three, 0, "hint").notice, "Hints exhausted")
    and update(three, 0, "hint").hints == 3
    and reset.hints == 3 and reset.episode == 0
    and grade(play(three, ["lll"])) != "S"
    and restore(snapshot(three)) == three
}

## Undo costs a grade point and cannot be farmed away by resetting;
## Reset preserves the level, seed and best scores.
expect {
    g = play(start_of(4), ["hint", "u", "undo"])
    reset = update(g, 0, "reset")
    g.undos == 1 and g.moves == 0
    and reset.episode == 4 and reset.seed == g.seed and reset.best == g.best
    and reset.hints == 1 and reset.undos == 1 and reset.moves == 0
    and Str.contains(reset.notice, "level, seed and best kept")
}

## GOAL and DANGER lines are always present; a wall-hugging crate and a
## cornered crate escalate the warning.
expect Str.contains(view(start_of(0)), "GOAL: push every crate")
expect Str.contains(view(start_of(0)), "DANGER: a crate hugs a wall")
expect Str.contains(view(update(start_of(2), 0, "lu")), "DANGER: a crate is cornered")
expect {
    # Pushing the Two Bays crate flat against the left wall is worse than
    # a hug: the wall run holds no goal, so it can only slide forever.
    g = update(start_of(1), 0, "l")
    wall_hug(g) and deadlocked(g) and Str.contains(view(g), "cornered off its goal")
}

## Legacy snapshots still restore, additive fields are checked against
## the replay, and hint/giveup/next round-trip through the tape.
expect restore("{\"version\":1,\"seed\":0,\"history\":[\"l\"],\"episode\":1,\"rows\":[\"########\",\"#. $@  #\",\"########\"],\"moves\":1,\"won\":false}") == update(start_of(0), 0, "l")
expect {
    g = play(start_of(0), ["hint", "lll", "next", "give up", "next"])
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"hints\":0"), "\"hints\":2")
    g.episode == 2 and restore(snapshot(g)) == g and restore(tampered) == init(0)
}
expect restore("{\"version\":1,\"seed\":0,\"history\":[\"Up\"],\"episode\":1,\"rows\":[],\"moves\":0,\"won\":false}") == init(0)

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

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"on_goals\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"on_goals\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"on_goals\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"on_goals\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
