import lib.RocJson
import lib.Screen
import graph.Graph
import graph.RunGraph
import live.Seed
import sim.SimSnapshot
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Cells: a cellular-automaton arcade game plus free-play lab (up to 38x16,
# 4 rules, 7 classic patterns).
#
# Challenge mode (init(0) / init(1)): six escalating levels, then endless
# cycles with tighter edit budgets. Each level has a goal (survive / reach a
# population / settle into a still-life or oscillator), a generation limit,
# and a limited number of seed edits (toggle/seed/kill). Win by meeting the
# goal before the limit; lose by extinction, deadline, or freezing with no
# edits left. Score banks on a win (plus a small survival credit on a loss);
# "next" advances keeping seed/score, "reset" retries the level, "hint"
# explains the level, "help" lists commands. Commands are case-insensitive
# and the view declares a button row: [Step] [Run] [Hint] [Next] [Reset] [Help].
#
# Level 1 starts on the canonical 5x5 dead-exterior B3/S23 glider
# [[1,0], [2,1], [0,2], [1,2], [2,2]], preserving exact Gen 0..4
# coordinates, right-edge blinker behavior, and OOB refusal.
#
# Free play ("free"/"sandbox", or any lab tool: resize/lab/wrap/rule/stamp/
# soup/clear, or init(seed >= 2)) is the original sandbox: toroidal wrap
# toggle, 4 rules (life, highlife, seeds, daynight), 7 pattern stamps
# (glider, lwss, pulsar, pentadecathlon, r-pentomino, acorn, gosper-gun),
# seeded soup, multi-step fast-forward, cursor editing, and
# periodicity/extinction detection. Lab tools abandon the current challenge
# run (announced in the view); "challenge" returns to the current level.
# Graph.plan pattern export, RunGraph, auto_saved persistence, and lossless
# v2 snapshots (additive game fields; legacy v1/v2 snapshots restore as
# free play) are preserved.

Pt : { x : U64, y : U64 }

Model : {
    cells : List(U8),
    width : U64,
    height : U64,
    generation : U64,
    seed : U64,
    toroidal : Bool,
    rule : Str,
    cursor_x : U64,
    cursor_y : U64,
    peak_population : U64,
    births : U64,
    deaths : U64,
    recent_hashes : List(Str),
    dynamics : Str,
    outcome : Str,
    mode : Str,
    level : U64,
    status : Str,
    score : U64,
    edits_left : U64,
    notice : Str,
    help : Bool,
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
}

min_grid : U64
min_grid = 5

max_width : U64
max_width = 38

max_height : U64
max_height = 16

lab_width : U64
lab_width = 24

lab_height : U64
lab_height = 16

max_hashes : U64
max_hashes = 16

empty_grid : U64, U64 -> List(U8)
empty_grid = |w, h| List.repeat(0, w * h)

glider_5x5 : List(U8)
glider_5x5 =
    List.fold(
        [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }],
        empty_grid(5, 5),
        |acc, pt| set_cell(acc, 5, 5, pt.x, pt.y, 1),
    )

initial_for : U64 -> Model
initial_for = |seed| {
    cells = glider_5x5
    h0 = grid_hash_hex(cells, 5, 5)
    {
        cells: cells,
        width: 5,
        height: 5,
        generation: 0,
        seed: seed,
        toroidal: Bool.False,
        rule: "life",
        cursor_x: 0,
        cursor_y: 0,
        peak_population: 5,
        births: 0,
        deaths: 0,
        recent_hashes: [h0],
        dynamics: "evolving",
        outcome: "",
        mode: "challenge",
        level: 1,
        status: "playing",
        score: 0,
        edits_left: 2,
        notice: "Level 1 First Flight: [Run] the glider, survive to gen 8.",
        help: Bool.False,
    }
}

initial : Model
initial = initial_for(0)

init : U64 -> Model
init = |seed|
    if seed <= 1 {
        initial_for(seed)
    } else {
        make_soup(
            {
                ..initial_for(seed),
                width: lab_width,
                height: lab_height,
                cells: empty_grid(lab_width, lab_height),
                toroidal: Bool.True,
                mode: "free",
                status: "free",
                edits_left: 0,
                notice: "Free play soup. 'challenge' starts level 1; 'help' lists commands.",
            },
            35,
            seed,
        )
    }

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(ev) {
            Ok(cmd) => apply_json(model, cmd)
            Err(_) => apply_text(model, ev)
        }
    }

apply_json : Model, RocJson -> Model
apply_json = |model, cmd| {
    kind = RocJson.get_string_or(cmd, "kind", "")
    if kind == "Step" {
        cnt = clamp(opt_u64_field(cmd, "count") ?? 1, 1, 100)
        step_command(model, cnt)
    } else if kind == "Run" {
        cnt = clamp(opt_u64_field(cmd, "count") ?? 10, 1, 100)
        step_command(model, cnt)
    } else if kind == "Clear" {
        clear_model(model)
    } else if kind == "Reset" {
        reset_model(model)
    } else if kind == "Next" {
        next_level(model)
    } else if kind == "Hint" {
        hint_model(model)
    } else if kind == "Help" {
        help_model(model)
    } else if kind == "Free" {
        to_free(model)
    } else if kind == "Challenge" {
        start_challenge(model, model.level)
    } else if kind == "SetLive" {
        match read_coords(model, cmd) {
            Ok(pt) => edit_cell(model, pt.x, pt.y, 1, "set")
            Err(_) => refused(model, "Refused: coordinates are outside the grid.")
        }
    } else if kind == "SetDead" {
        match read_coords(model, cmd) {
            Ok(pt) => edit_cell(model, pt.x, pt.y, 0, "set")
            Err(_) => refused(model, "Refused: coordinates are outside the grid.")
        }
    } else if kind == "Toggle" {
        match read_coords(model, cmd) {
            Ok(pt) => {
                cur = cell_at(model.cells, model.width, model.height, pt.x, pt.y)
                edit_cell(model, pt.x, pt.y, if cur == 1 { 0 } else { 1 }, "toggled")
            }
            Err(_) => refused(model, "Refused: coordinates are outside the grid.")
        }
    } else if kind == "Resize" {
        w = clamp(opt_u64_field(cmd, "width") ?? lab_width, min_grid, max_width)
        h = clamp(opt_u64_field(cmd, "height") ?? lab_height, min_grid, max_height)
        resize_model(model, w, h)
    } else if kind == "SetBoundary" {
        tor = match RocJson.as_bool(RocJson.get_or_null(cmd, "toroidal")) {
            Ok(b) => b
            Err(_) => !model.toroidal
        }
        {
            ..lab_tool(model),
            toroidal: tor,
            outcome: if tor { "wrap-on" } else { "wrap-off" },
        }
    } else if kind == "SetRule" {
        set_rule(model, RocJson.get_string_or(cmd, "rule", ""))
    } else if kind == "Stamp" {
        pat = RocJson.get_string_or(cmd, "pattern", "")
        ox = opt_u64_field(cmd, "x") ?? 1
        oy = opt_u64_field(cmd, "y") ?? 1
        stamp_pattern(model, pat, ox, oy)
    } else if kind == "Soup" {
        dens = clamp(opt_u64_field(cmd, "density") ?? 35, 5, 90)
        s = opt_u64_field(cmd, "seed") ?? (if model.seed >= 2 { model.seed } else { 42 })
        make_soup(model, dens, s)
    } else {
        refused(model, "Refused: unknown command kind. Try Step, Run, Next, Hint, Help.")
    }
}

# Text commands are case-insensitive (the button deck sends labels like
# "Step"), tolerate extra whitespace, and accept word/key aliases.
apply_text : Model, Str -> Model
apply_text = |model, ev| {
    cmd = normalize_cmd(ev)
    if ev == "\u(001b)[D" or cmd == "h" or cmd == "left" {
        { ..model, cursor_x: if model.cursor_x > 0 { model.cursor_x - 1 } else { 0 }, outcome: "cursor" }
    } else if ev == "\u(001b)[C" or cmd == "l" or cmd == "right" {
        { ..model, cursor_x: if model.cursor_x + 1 < model.width { model.cursor_x + 1 } else { model.width - 1 }, outcome: "cursor" }
    } else if ev == "\u(001b)[A" or cmd == "k" or cmd == "up" {
        { ..model, cursor_y: if model.cursor_y > 0 { model.cursor_y - 1 } else { 0 }, outcome: "cursor" }
    } else if ev == "\u(001b)[B" or cmd == "j" or cmd == "down" {
        { ..model, cursor_y: if model.cursor_y + 1 < model.height { model.cursor_y + 1 } else { model.height - 1 }, outcome: "cursor" }
    } else if ev == " " or cmd == "toggle" or cmd == "t" or cmd == "flip" {
        cur = cell_at(model.cells, model.width, model.height, model.cursor_x, model.cursor_y)
        edit_cell(model, model.cursor_x, model.cursor_y, if cur == 1 { 0 } else { 1 }, "toggled")
    } else if Str.starts_with(cmd, "toggle ") {
        edit_at_text(model, Str.drop_prefix(cmd, "toggle "), "toggle")
    } else if Str.starts_with(cmd, "seed ") {
        edit_at_text(model, Str.drop_prefix(cmd, "seed "), "seed")
    } else if Str.starts_with(cmd, "set ") {
        edit_at_text(model, Str.drop_prefix(cmd, "set "), "seed")
    } else if Str.starts_with(cmd, "kill ") {
        edit_at_text(model, Str.drop_prefix(cmd, "kill "), "kill")
    } else if Str.starts_with(cmd, "erase ") {
        edit_at_text(model, Str.drop_prefix(cmd, "erase "), "kill")
    } else if cmd == "step" or cmd == "s" or cmd == "tick" or cmd == "advance" or cmd == "go" {
        step_command(model, 1)
    } else if Str.starts_with(cmd, "step ") {
        step_count_text(model, Str.drop_prefix(cmd, "step "))
    } else if cmd == "run" or cmd == "ff" or cmd == "fast" {
        step_command(model, 10)
    } else if Str.starts_with(cmd, "run ") {
        step_count_text(model, Str.drop_prefix(cmd, "run "))
    } else if cmd == "next" or cmd == "n" or cmd == "skip" {
        next_level(model)
    } else if cmd == "reset" or cmd == "restart" or cmd == "retry" or cmd == "r" {
        reset_model(model)
    } else if cmd == "hint" or cmd == "tip" {
        hint_model(model)
    } else if cmd == "help" or cmd == "?" or cmd == "commands" {
        help_model(model)
    } else if cmd == "free" or cmd == "sandbox" {
        to_free(model)
    } else if cmd == "challenge" or cmd == "play" or cmd == "quest" {
        start_challenge(model, model.level)
    } else if cmd == "score" or cmd == "status" or cmd == "goal" {
        status_model(model)
    } else if cmd == "clear" or cmd == "wipe" {
        clear_model(model)
    } else if cmd == "lab" {
        resize_model(model, lab_width, lab_height)
    } else if Str.starts_with(cmd, "resize ") {
        parts = split_two_u64(Str.drop_prefix(cmd, "resize "))
        match parts {
            Ok(pair) => resize_model(model, clamp(pair.a, min_grid, max_width), clamp(pair.b, min_grid, max_height))
            Err(_) => refused(model, "Refused: use 'resize <width> <height>', e.g. resize 24 16.")
        }
    } else if cmd == "wrap on" {
        { ..lab_tool(model), toroidal: Bool.True, outcome: "wrap-on" }
    } else if cmd == "wrap off" {
        { ..lab_tool(model), toroidal: Bool.False, outcome: "wrap-off" }
    } else if cmd == "wrap" {
        tor = !model.toroidal
        { ..lab_tool(model), toroidal: tor, outcome: if tor { "wrap-on" } else { "wrap-off" } }
    } else if Str.starts_with(cmd, "rule ") {
        set_rule(model, Str.drop_prefix(cmd, "rule "))
    } else if Str.starts_with(cmd, "stamp ") {
        stamp_pattern(model, Str.drop_prefix(cmd, "stamp "), 1, 1)
    } else if cmd == "soup" {
        make_soup(model, 35, if model.seed >= 2 { model.seed } else { 42 })
    } else if Str.starts_with(cmd, "soup ") {
        d_str = Str.drop_prefix(cmd, "soup ")
        match U64.from_str(d_str) {
            Ok(d) => make_soup(model, clamp(d, 5, 90), if model.seed >= 2 { model.seed } else { 42 })
            Err(_) => refused(model, "Refused: use 'soup' or 'soup <density 5-90>'.")
        }
    } else if cmd == "" {
        refused(model, "Type step, run, hint, next, reset, or help.")
    } else {
        refused(model, "Unknown command. Try step, run, hint, next, reset, or help.")
    }
}

normalize_cmd : Str -> Str
normalize_cmd = |ev| {
    lowered = RocText.lowercase(RocText.trim(ev))
    res = List.fold(Str.to_utf8(lowered), { bytes: [], space: Bool.True }, |acc, ch|
        if ch == 32 or ch == 9 or ch == 10 or ch == 13 {
            if acc.space { acc } else { { bytes: List.append(acc.bytes, 32), space: Bool.True } }
        } else {
            { bytes: List.append(acc.bytes, ch), space: Bool.False }
        })
    match Str.from_utf8(res.bytes) {
        Ok(text) => RocText.trim(text)
        Err(_) => ""
    }
}

step_count_text : Model, Str -> Model
step_count_text = |model, text|
    match U64.from_str(text) {
        Ok(n) => step_command(model, clamp(n, 1, 100))
        Err(_) => refused(model, "Refused: use 'step' or 'step <count>', e.g. step 5.")
    }

edit_at_text : Model, Str, Str -> Model
edit_at_text = |model, text, action|
    match split_two_u64(text) {
        Err(_) => refused(model, "Refused: use '${action} <x> <y>', e.g. ${action} 3 2.")
        Ok(pair) =>
            if pair.a >= model.width or pair.b >= model.height {
                refused(model, "Refused: (${pair.a.to_str()},${pair.b.to_str()}) is outside the ${model.width.to_str()}x${model.height.to_str()} grid.")
            } else {
                cur = cell_at(model.cells, model.width, model.height, pair.a, pair.b)
                val = if action == "kill" { 0 } else if action == "seed" { 1 } else if cur == 1 { 0 } else { 1 }
                edit_cell(model, pair.a, pair.b, val, if action == "toggle" { "toggled" } else { "set" })
            }
    }

refused : Model, Str -> Model
refused = |model, notice| { ..model, outcome: "refused", notice: notice }

# --- Challenge game ---------------------------------------------------------
#
# Six hand-tuned levels (verified by simulation: idling fails levels 2-5,
# the hinted solution wins each), then endless cycles that shrink the edit
# budget toward each level's floor and raise population targets slightly.

LevelSpec : {
    name : Str,
    width : U64,
    height : U64,
    pts : List(Pt),
    kind : Str,
    target : U64,
    target_gen : U64,
    limit : U64,
    edits : U64,
    floor_edits : U64,
    hint : Str,
}

shift_pts : List(Pt), U64, U64 -> List(Pt)
shift_pts = |pts, dx, dy| List.map(pts, |pt| { x: pt.x + dx, y: pt.y + dy })

pattern_pts : Str, U64, U64 -> List(Pt)
pattern_pts = |name, dx, dy|
    match pattern_spec(name) {
        Ok(spec) => shift_pts(spec.pts, dx, dy)
        Err(_) => []
    }

base_level : U64 -> LevelSpec
base_level = |n|
    if n == 2 {
        {
            name: "Edge Rescue",
            width: 7,
            height: 7,
            pts: [{ x: 0, y: 2 }, { x: 0, y: 3 }, { x: 0, y: 4 }],
            kind: "survive",
            target: 3,
            target_gen: 10,
            limit: 14,
            edits: 3,
            floor_edits: 1,
            hint: "Hint: the edge blinker dies alone. Seed one cell beside its top cell.",
        }
    } else if n == 3 {
        {
            name: "Bloom",
            width: 12,
            height: 12,
            pts: [{ x: 5, y: 5 }, { x: 6, y: 5 }, { x: 5, y: 6 }],
            kind: "pop",
            target: 16,
            target_gen: 0,
            limit: 25,
            edits: 6,
            floor_edits: 4,
            hint: "Hint: reshape the tromino into an r-pentomino; it blooms chaotically.",
        }
    } else if n == 4 {
        {
            name: "Broken Pulsar",
            width: 17,
            height: 15,
            pts: List.keep_if(pattern_pts("pulsar", 2, 1), |pt|
                !(pt.x == 4 and pt.y == 1) and !(pt.x == 5 and pt.y == 1) and !(pt.x == 2 and pt.y == 3)),
            kind: "stable",
            target: 40,
            target_gen: 0,
            limit: 12,
            edits: 5,
            floor_edits: 3,
            hint: "Hint: one arm misses 3 seeds. Restore the pulsar's 4-way symmetry.",
        }
    } else if n == 5 {
        {
            name: "Gun Club",
            width: 38,
            height: 14,
            pts: pattern_pts("gosper-gun", 1, 1),
            kind: "pop",
            target: 68,
            target_gen: 0,
            limit: 45,
            edits: 6,
            floor_edits: 3,
            hint: "Hint: the gun peaks near 65 alone. Seed a block/blinker in a corner.",
        }
    } else if n == 6 {
        {
            name: "Acorn Long Haul",
            width: 24,
            height: 16,
            pts: pattern_pts("acorn", 8, 6),
            kind: "survive",
            target: 15,
            target_gen: 60,
            limit: 70,
            edits: 5,
            floor_edits: 0,
            hint: "Hint: the acorn erupts then thins out. Save edits for the late crash.",
        }
    } else {
        {
            name: "First Flight",
            width: 5,
            height: 5,
            pts: pattern_pts("glider", 0, 0),
            kind: "survive",
            target: 5,
            target_gen: 8,
            limit: 12,
            edits: 2,
            floor_edits: 0,
            hint: "Hint: just run it. The glider cruises intact until it nears the wall.",
        }
    }

level_spec : U64 -> LevelSpec
level_spec = |level| {
    base = base_level((level - 1) % 6 + 1)
    cycle = (level - 1) // 6
    edits = if base.edits > cycle + base.floor_edits { base.edits - cycle } else { base.floor_edits }
    target = if base.kind == "pop" { base.target + (if cycle * 2 > 4 { 4 } else { cycle * 2 }) } else { base.target }
    limit_floor = if base.kind == "survive" { base.target_gen + 2 } else { 10 }
    limit = if base.limit > cycle + limit_floor { base.limit - cycle } else { limit_floor }
    { ..base, edits: edits, target: target, limit: limit }
}

goal_text : LevelSpec -> Str
goal_text = |spec|
    if spec.kind == "survive" {
        "Goal: survive to gen ${spec.target_gen.to_str()} with pop >= ${spec.target.to_str()} by gen ${spec.limit.to_str()}."
    } else if spec.kind == "stable" {
        "Goal: settle still/oscillator with pop >= ${spec.target.to_str()} by gen ${spec.limit.to_str()}."
    } else {
        "Goal: reach pop >= ${spec.target.to_str()} by gen ${spec.limit.to_str()}."
    }

place_pts : U64, U64, List(Pt) -> List(U8)
place_pts = |w, h, pts|
    List.fold(pts, empty_grid(w, h), |acc, pt| set_cell(acc, w, h, pt.x, pt.y, 1))

start_challenge : Model, U64 -> Model
start_challenge = |model, level| {
    spec = level_spec(level)
    cells = place_pts(spec.width, spec.height, spec.pts)
    pop = count_live(cells)
    {
        ..model,
        cells: cells,
        width: spec.width,
        height: spec.height,
        generation: 0,
        toroidal: Bool.False,
        rule: "life",
        cursor_x: 0,
        cursor_y: 0,
        peak_population: pop,
        births: 0,
        deaths: 0,
        recent_hashes: [grid_hash_hex(cells, spec.width, spec.height)],
        dynamics: "evolving",
        outcome: "challenge-${level.to_str()}",
        mode: "challenge",
        level: level,
        status: "playing",
        edits_left: spec.edits,
        notice: "Level ${level.to_str()} ${spec.name}. Edits: ${spec.edits.to_str()}. [Hint] explains; [Help] commands.",
    }
}

next_level : Model -> Model
next_level = |model|
    if model.mode == "challenge" {
        started = start_challenge(model, model.level + 1)
        { ..started, outcome: "next" }
    } else {
        started = start_challenge(model, model.level)
        { ..started, outcome: "next" }
    }

reset_model : Model -> Model
reset_model = |model|
    if model.mode == "challenge" {
        started = start_challenge(model, model.level)
        { ..started, outcome: "reset" }
    } else {
        {
            ..initial_for(model.seed),
            mode: "free",
            status: "free",
            level: model.level,
            score: model.score,
            edits_left: 0,
            outcome: "reset",
            notice: "Free play glider. 'challenge' starts level ${model.level.to_str()}.",
        }
    }

to_free : Model -> Model
to_free = |model| {
    ..model,
    mode: "free",
    status: "free",
    edits_left: 0,
    outcome: "free",
    notice: "Free play sandbox: lab tools unlocked. 'challenge' for level ${model.level.to_str()}.",
}

# Lab tools end a challenge run instead of being refused, so the sandbox
# stays one command away; the notice announces the switch.
lab_tool : Model -> Model
lab_tool = |model|
    if model.mode == "challenge" {
        {
            ..model,
            mode: "free",
            status: "free",
            edits_left: 0,
            notice: "Free play: lab tool ended the run. 'challenge' retries level ${model.level.to_str()}.",
        }
    } else {
        model
    }

hint_model : Model -> Model
hint_model = |model|
    if model.mode == "challenge" {
        spec = level_spec(model.level)
        {
            ..model,
            outcome: "hint",
            notice: spec.hint,
        }
    } else {
        {
            ..model,
            outcome: "hint",
            notice: "Hint: stamp pulsar, soup, rule seeds, wrap on; 'challenge' for goals.",
        }
    }

help_model : Model -> Model
help_model = |model| {
    ..model,
    help: !model.help,
    outcome: "help",
    notice: if model.help { "" } else { "Commands below. 'help' hides them; buttons work too." },
}

status_model : Model -> Model
status_model = |model|
    if model.mode == "challenge" {
        spec = level_spec(model.level)
        {
            ..model,
            outcome: "status",
            notice: "Lv${model.level.to_str()} ${spec.name} ${model.status}, score ${live_score(model).to_str()}. [Hint] helps.",
        }
    } else {
        {
            ..model,
            outcome: "status",
            notice: "Free play, pop ${count_live(model.cells).to_str()}, score ${model.score.to_str()}. 'challenge' for goals.",
        }
    }

live_score : Model -> U64
live_score = |model|
    if model.mode == "challenge" and model.status == "playing" {
        model.score + count_live(model.cells) * 2 + model.generation
    } else {
        model.score
    }

step_command : Model, U64 -> Model
step_command = |model, count|
    if model.status == "won" {
        refused(model, "Level won. [Next] advances, [Reset] replays, 'free' for sandbox.")
    } else if model.status == "lost" {
        refused(model, "Level lost. [Reset] retries, [Next] skips, 'free' for sandbox.")
    } else {
        step_n({ ..model, notice: "" }, count)
    }

# Win/lose evaluation after each generation. A multi-step run stops the
# moment the level is decided, so overshooting cannot turn a win into a loss.
evaluate : Model -> Model
evaluate = |model|
    if model.mode != "challenge" or model.status != "playing" {
        model
    } else {
        spec = level_spec(model.level)
        pop = count_live(model.cells)
        won =
            if spec.kind == "survive" {
                model.generation >= spec.target_gen and pop >= spec.target
            } else if spec.kind == "stable" {
                model.dynamics != "evolving" and model.dynamics != "extinct" and pop >= spec.target
            } else {
                pop >= spec.target
            }
        if won {
            left = if spec.limit > model.generation { spec.limit - model.generation } else { 0 }
            points = 100 + (model.level - 1) * 50 + model.edits_left * 15 + left * 3 + pop * 2
            {
                ..model,
                status: "won",
                score: model.score + points,
                outcome: "won",
                notice: "Level ${model.level.to_str()} ${spec.name} complete! +${points.to_str()} pts. [Next] for level ${(model.level + 1).to_str()}.",
            }
        } else if pop == 0 {
            {
                ..model,
                status: "lost",
                score: model.score + model.generation,
                outcome: "lost",
                notice: "Extinct at gen ${model.generation.to_str()}. [Reset] retries level ${model.level.to_str()}, [Hint] helps.",
            }
        } else if model.generation >= spec.limit {
            {
                ..model,
                status: "lost",
                score: model.score + model.generation,
                outcome: "lost",
                notice: "Deadline: goal unmet at gen ${spec.limit.to_str()}. [Reset] retries, [Hint] helps.",
            }
        } else if model.dynamics == "still-life" and model.edits_left == 0 {
            {
                ..model,
                status: "lost",
                score: model.score + model.generation,
                outcome: "lost",
                notice: "Frozen still-life, no edits left. [Reset] retries level ${model.level.to_str()}.",
            }
        } else {
            model
        }
    }

warning_text : Model -> Str
warning_text = |model| {
    pop = count_live(model.cells)
    area = model.width * model.height
    if model.status == "won" or model.status == "lost" {
        ""
    } else if pop == 0 {
        "WARN: extinct. Seed cells, stamp/soup in free play, or reset."
    } else if pop <= 2 and model.mode == "challenge" {
        "WARN: population collapsing (pop ${pop.to_str()}). Seed a cell or reset."
    } else if pop * 100 >= area * 55 {
        "WARN: overcrowding (pop ${pop.to_str()}). Mass die-off is likely next gen."
    } else if model.mode == "challenge" and level_spec(model.level).limit <= model.generation + 3 {
        left = if level_spec(model.level).limit > model.generation { level_spec(model.level).limit - model.generation } else { 0 }
        "WARN: deadline near - ${left.to_str()} generations left."
    } else if model.mode == "challenge" and model.edits_left == 0 and model.dynamics == "still-life" {
        "WARN: frozen still-life with no edits left."
    } else {
        ""
    }
}

clear_model : Model -> Model
clear_model = |model| {
    cells = empty_grid(model.width, model.height)
    {
        ..lab_tool(model),
        cells: cells,
        generation: 0,
        peak_population: 0,
        births: 0,
        deaths: 0,
        recent_hashes: [grid_hash_hex(cells, model.width, model.height)],
        dynamics: "extinct",
        outcome: "cleared",
    }
}

edit_cell : Model, U64, U64, U8, Str -> Model
edit_cell = |model, x, y, val, out| {
    cur = cell_at(model.cells, model.width, model.height, x, y)
    if model.status == "won" or model.status == "lost" {
        refused(model, "Level decided. [Next] advances, [Reset] retries, 'free' edits freely.")
    } else if model.mode == "challenge" and cur == val {
        refused(model, "No edit spent: that cell is already ${if val == 1 { "alive" } else { "dead" }}.")
    } else if model.mode == "challenge" and model.edits_left == 0 {
        refused(model, "Refused: no seed edits left this level. [Hint] or [Reset].")
    } else {
        next_cells = set_cell(model.cells, model.width, model.height, x, y, val)
        pop = count_live(next_cells)
        {
            ..model,
            cells: next_cells,
            peak_population: if pop > model.peak_population { pop } else { model.peak_population },
            recent_hashes: [grid_hash_hex(next_cells, model.width, model.height)],
            dynamics: if pop == 0 { "extinct" } else { "evolving" },
            outcome: out,
            edits_left: if model.mode == "challenge" { model.edits_left - 1 } else { model.edits_left },
            notice: if model.mode == "challenge" {
                "Edit spent: ${(model.edits_left - 1).to_str()} left."
            } else {
                ""
            },
        }
    }
}

resize_model : Model, U64, U64 -> Model
resize_model = |model, new_w, new_h| {
    fresh = empty_grid(new_w, new_h)
    copied = List.fold(range_u64(0, if model.height < new_h { model.height } else { new_h }), fresh, |acc_y, y|
        List.fold(range_u64(0, if model.width < new_w { model.width } else { new_w }), acc_y, |acc_x, x| {
            v = cell_at(model.cells, model.width, model.height, x, y)
            if v == 1 { set_cell(acc_x, new_w, new_h, x, y, 1) } else { acc_x }
        }))
    pop = count_live(copied)
    {
        ..lab_tool(model),
        cells: copied,
        width: new_w,
        height: new_h,
        cursor_x: clamp(model.cursor_x, 0, new_w - 1),
        cursor_y: clamp(model.cursor_y, 0, new_h - 1),
        peak_population: if pop > model.peak_population { pop } else { model.peak_population },
        recent_hashes: [grid_hash_hex(copied, new_w, new_h)],
        dynamics: if pop == 0 { "extinct" } else { "evolving" },
        outcome: "resized-${new_w.to_str()}x${new_h.to_str()}",
    }
}

set_rule : Model, Str -> Model
set_rule = |model, rule|
    if rule == "life" or rule == "highlife" or rule == "seeds" or rule == "daynight" {
        { ..lab_tool(model), rule: rule, outcome: "rule-${rule}" }
    } else {
        refused(model, "Refused: rules are life, highlife, seeds, daynight.")
    }

make_soup : Model, U64, U64 -> Model
make_soup = |model, density, seed| {
    rng0 = Seed.from_u64(SimSnapshot.mix_seed(seed, model.width * 31 + model.height * 17 + density))
    res = List.fold(range_u64(0, model.width * model.height), { rng: rng0, cells: [] }, |acc, _i| {
        draw = match Seed.bounded(acc.rng, 100) {
            Ok(d) => d
            Err(_) => { seed: acc.rng, value: 99 }
        }
        bit = if draw.value < density { 1 } else { 0 }
        { rng: draw.seed, cells: List.append(acc.cells, bit) }
    })
    pop = count_live(res.cells)
    {
        ..lab_tool(model),
        cells: res.cells,
        seed: seed,
        generation: 0,
        peak_population: pop,
        births: 0,
        deaths: 0,
        recent_hashes: [grid_hash_hex(res.cells, model.width, model.height)],
        dynamics: if pop == 0 { "extinct" } else { "evolving" },
        outcome: "soup-${density.to_str()}",
    }
}

# --- 7 Classic Curated Patterns --------------------------------------------

pattern_spec : Str -> Try({ min_w : U64, min_h : U64, pts : List(Pt) }, {})
pattern_spec = |name|
    if name == "glider" {
        Ok({ min_w: 5, min_h: 5, pts: [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }] })
    } else if name == "lwss" {
        Ok({
            min_w: 10,
            min_h: 8,
            pts: [
                { x: 1, y: 0 }, { x: 4, y: 0 },
                { x: 0, y: 1 },
                { x: 0, y: 2 }, { x: 4, y: 2 },
                { x: 0, y: 3 }, { x: 1, y: 3 }, { x: 2, y: 3 }, { x: 3, y: 3 },
            ],
        })
    } else if name == "r-pentomino" {
        Ok({ min_w: 12, min_h: 12, pts: [{ x: 1, y: 0 }, { x: 2, y: 0 }, { x: 0, y: 1 }, { x: 1, y: 1 }, { x: 1, y: 2 }] })
    } else if name == "acorn" {
        Ok({
            min_w: 16,
            min_h: 12,
            pts: [{ x: 1, y: 0 }, { x: 3, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 4, y: 2 }, { x: 5, y: 2 }, { x: 6, y: 2 }],
        })
    } else if name == "pentadecathlon" {
        Ok({
            min_w: 16,
            min_h: 10,
            pts: [
                { x: 2, y: 0 }, { x: 7, y: 0 },
                { x: 0, y: 1 }, { x: 1, y: 1 }, { x: 3, y: 1 }, { x: 4, y: 1 }, { x: 5, y: 1 }, { x: 6, y: 1 }, { x: 8, y: 1 }, { x: 9, y: 1 },
                { x: 2, y: 2 }, { x: 7, y: 2 },
            ],
        })
    } else if name == "pulsar" {
        Ok({
            min_w: 17,
            min_h: 15,
            pts: pulsar_points,
        })
    } else if name == "gosper-gun" {
        Ok({
            min_w: 38,
            min_h: 14,
            pts: [
                # Left square
                { x: 0, y: 4 }, { x: 0, y: 5 }, { x: 1, y: 4 }, { x: 1, y: 5 },
                # Left emitter
                { x: 10, y: 4 }, { x: 10, y: 5 }, { x: 10, y: 6 },
                { x: 11, y: 3 }, { x: 11, y: 7 },
                { x: 12, y: 2 }, { x: 12, y: 8 },
                { x: 13, y: 2 }, { x: 13, y: 8 },
                { x: 14, y: 5 },
                { x: 15, y: 3 }, { x: 15, y: 7 },
                { x: 16, y: 4 }, { x: 16, y: 5 }, { x: 16, y: 6 },
                { x: 17, y: 5 },
                # Right emitter
                { x: 20, y: 2 }, { x: 20, y: 3 }, { x: 20, y: 4 },
                { x: 21, y: 2 }, { x: 21, y: 3 }, { x: 21, y: 4 },
                { x: 22, y: 1 }, { x: 22, y: 5 },
                { x: 24, y: 0 }, { x: 24, y: 1 }, { x: 24, y: 5 }, { x: 24, y: 6 },
                # Right square
                { x: 34, y: 2 }, { x: 34, y: 3 }, { x: 35, y: 2 }, { x: 35, y: 3 },
            ],
        })
    } else {
        Err({})
    }

pulsar_points : List(Pt)
pulsar_points = {
    q = [
        { x: 2, y: 0 }, { x: 3, y: 0 }, { x: 4, y: 0 },
        { x: 0, y: 2 }, { x: 0, y: 3 }, { x: 0, y: 4 },
        { x: 5, y: 2 }, { x: 5, y: 3 }, { x: 5, y: 4 },
        { x: 2, y: 5 }, { x: 3, y: 5 }, { x: 4, y: 5 },
    ]
    List.fold(q, [], |acc, p|
        List.concat(acc, [
            { x: p.x, y: p.y },
            { x: 12 - p.x, y: p.y },
            { x: p.x, y: 12 - p.y },
            { x: 12 - p.x, y: 12 - p.y },
        ]))
}

stamp_pattern : Model, Str, U64, U64 -> Model
stamp_pattern = |model, name, ox, oy|
    match pattern_spec(name) {
        Err(_) => refused(model, "Refused: unknown pattern. [Help] lists stamp patterns.")
        Ok(spec) => {
            w = if model.width < spec.min_w { spec.min_w } else { model.width }
            h = if model.height < spec.min_h { spec.min_h } else { model.height }
            base = empty_grid(w, h)
            placed = List.fold(spec.pts, base, |acc, pt| {
                px = ox + pt.x
                py = oy + pt.y
                if px < w and py < h { set_cell(acc, w, h, px, py, 1) } else { acc }
            })
            pop = count_live(placed)
            {
                ..lab_tool(model),
                cells: placed,
                width: w,
                height: h,
                generation: 0,
                peak_population: pop,
                births: 0,
                deaths: 0,
                recent_hashes: [grid_hash_hex(placed, w, h)],
                dynamics: "evolving",
                outcome: "stamped-${name}",
            }
        }
    }

# --- Simulation Step & Periodicity Detector --------------------------------

read_coords : Model, RocJson -> Try(Pt, {})
read_coords = |model, cmd|
    match opt_i64_field(cmd, "x") {
        Err(_) => Err({})
        Ok(xi) =>
            match opt_i64_field(cmd, "y") {
                Err(_) => Err({})
                Ok(yi) =>
                    if xi >= 0 and xi < model.width.to_i64_wrap() and yi >= 0 and yi < model.height.to_i64_wrap() {
                        Ok({ x: xi.to_u64_wrap(), y: yi.to_u64_wrap() })
                    } else {
                        Err({})
                    }
            }
    }

step_n : Model, U64 -> Model
step_n = |model, count|
    if count == 0 or model.status == "won" or model.status == "lost" {
        model
    } else {
        step_n(evaluate(step_once(model)), count - 1)
    }

step_once : Model -> Model
step_once = |model| {
    total = model.width * model.height
    res = List.fold(range_u64(0, total), { cells: [], b: 0, d: 0 }, |acc, idx| {
        x = idx % model.width
        y = idx // model.width
        alive = cell_at(model.cells, model.width, model.height, x, y) == 1
        n = count_neighbors(model, x, y)
        next_alive = rule_next(model.rule, alive, n)
        bit = if next_alive { 1 } else { 0 }
        {
            cells: List.append(acc.cells, bit),
            b: acc.b + (if !alive and next_alive { 1 } else { 0 }),
            d: acc.d + (if alive and !next_alive { 1 } else { 0 }),
        }
    })
    pop = count_live(res.cells)
    h_hex = grid_hash_hex(res.cells, model.width, model.height)
    dyn = detect_dynamics(pop, h_hex, model.recent_hashes)
    next_hashes = push_hash(model.recent_hashes, h_hex)
    {
        ..model,
        cells: res.cells,
        generation: model.generation + 1,
        peak_population: if pop > model.peak_population { pop } else { model.peak_population },
        births: model.births + res.b,
        deaths: model.deaths + res.d,
        recent_hashes: next_hashes,
        dynamics: dyn,
        outcome: "stepped",
    }
}

rule_next : Str, Bool, U64 -> Bool
rule_next = |rule, alive, n|
    if rule == "highlife" {
        if alive { n == 2 or n == 3 } else { n == 3 or n == 6 }
    } else if rule == "seeds" {
        !alive and n == 2
    } else if rule == "daynight" {
        if alive { n == 3 or n == 4 or n == 6 or n == 7 or n == 8 } else { n == 3 or n == 6 or n == 7 or n == 8 }
    } else {
        n == 3 or (n == 2 and alive)
    }

detect_dynamics : U64, Str, List(Str) -> Str
detect_dynamics = |pop, current_hash, history|
    if pop == 0 {
        "extinct"
    } else {
        len = List.len(history)
        found = find_period(history, current_hash, len, 0)
        if found == 0 {
            "evolving"
        } else if found == 1 {
            "still-life"
        } else {
            "oscillator-p${found.to_str()}"
        }
    }

find_period : List(Str), Str, U64, U64 -> U64
find_period = |history, needle, len, idx|
    if idx >= len {
        0
    } else {
        # Search backwards from end of history so we find shortest period
        pos = len - 1 - idx
        match List.get(history, pos) {
            Ok(h) => if h == needle { idx + 1 } else { find_period(history, needle, len, idx + 1) }
            Err(_) => 0
        }
    }

push_hash : List(Str), Str -> List(Str)
push_hash = |history, h| {
    appended = List.append(history, h)
    if List.len(appended) > max_hashes {
        List.drop_first(appended, List.len(appended) - max_hashes)
    } else {
        appended
    }
}

count_neighbors : Model, U64, U64 -> U64
count_neighbors = |model, x, y| {
    xi = x.to_i64_wrap()
    yi = y.to_i64_wrap()
    wi = model.width.to_i64_wrap()
    hi = model.height.to_i64_wrap()
    offsets = [
        { dx: -1, dy: -1 },
        { dx: 0, dy: -1 },
        { dx: 1, dy: -1 },
        { dx: -1, dy: 0 },
        { dx: 1, dy: 0 },
        { dx: -1, dy: 1 },
        { dx: 0, dy: 1 },
        { dx: 1, dy: 1 },
    ]
    List.fold(offsets, 0, |acc, off| {
        nx = xi + off.dx
        ny = yi + off.dy
        if model.toroidal {
            wx = ((nx + wi) % wi).to_u64_wrap()
            wy = ((ny + hi) % hi).to_u64_wrap()
            if cell_at(model.cells, model.width, model.height, wx, wy) == 1 { acc + 1 } else { acc }
        } else if nx >= 0 and nx < wi and ny >= 0 and ny < hi {
            if cell_at(model.cells, model.width, model.height, nx.to_u64_wrap(), ny.to_u64_wrap()) == 1 { acc + 1 } else { acc }
        } else {
            acc
        }
    })
}

cell_at : List(U8), U64, U64, U64, U64 -> U8
cell_at = |cells, w, h, x, y|
    if x < w and y < h {
        match List.get(cells, y * w + x) {
            Ok(v) => v
            Err(_) => 0
        }
    } else {
        0
    }

set_cell : List(U8), U64, U64, U64, U64, U8 -> List(U8)
set_cell = |cells, w, h, x, y, val|
    if x < w and y < h {
        match List.set(cells, y * w + x, val) {
            Ok(updated) => updated
            Err(_) => cells
        }
    } else {
        cells
    }

count_live : List(U8) -> U64
count_live = |cells| List.fold(cells, 0, |acc, b| if b == 1 { acc + 1 } else { acc })

live_coords : Model -> List(Pt)
live_coords = |model|
    List.fold(range_u64(0, model.width * model.height), [], |acc, idx| {
        x = idx % model.width
        y = idx // model.width
        if cell_at(model.cells, model.width, model.height, x, y) == 1 {
            List.append(acc, { x: x, y: y })
        } else {
            acc
        }
    })

cells_to_str : List(U8), U64, U64 -> Str
cells_to_str = |cells, w, h| {
    bytes = List.map(range_u64(0, w * h), |idx|
        match List.get(cells, idx) {
            Ok(v) => if v == 1 { 35 } else { 46 }
            Err(_) => 46
        })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

grid_hash_hex : List(U8), U64, U64 -> Str
grid_hash_hex = |cells, w, h| {
    h0 = SimSnapshot.fnv1a64(cells)
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s([h0, w, h]))
}

# --- View ------------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    scr_w = 76
    help_h = if model.help { 5 } else { 0 }
    scr_h = model.height + 6 + help_h
    wrap_lbl = if model.toroidal { "wrap" } else { "dead" }
    spec = level_spec(model.level)
    header =
        if model.mode == "challenge" {
            "Cells Lv${model.level.to_str()} ${spec.name} g${model.generation.to_str()}/${spec.limit.to_str()} score ${live_score(model).to_str()} ${model.status}"
        } else {
            "Cells FREE g${model.generation.to_str()} ${model.rule}/${wrap_lbl} ${model.dynamics} score ${model.score.to_str()}"
        }
    goal_line =
        if model.status == "won" {
            "WON level ${model.level.to_str()}! [Next] advances, [Reset] replays, 'free' sandbox."
        } else if model.status == "lost" {
            "LOST level ${model.level.to_str()}. [Reset] retries, [Next] skips, 'free' sandbox."
        } else if model.mode == "challenge" {
            "${goal_text(spec)} Edits left: ${model.edits_left.to_str()}."
        } else {
            "Free play sandbox: stamp/soup/rule/wrap/clear. 'challenge' for goals."
        }
    s0 = Screen.put_text(Screen.new(scr_w, scr_h), 0, 0, header, plain)
    s1 = Screen.put_text(s0, 0, 1, goal_line, plain)
    s2 = List.fold(range_u64(0, model.height), s1, |screen, y| {
        row = Str.join_with(List.map(range_u64(0, model.width), |x| {
            alive = cell_at(model.cells, model.width, model.height, x, y) == 1
            cursor = x == model.cursor_x and y == model.cursor_y
            if alive and cursor {
                "@"
            } else if cursor {
                "+"
            } else if alive {
                "#"
            } else {
                "."
            }
        }), "")
        Screen.put_text(screen, 0, y + 2, row, plain)
    })
    stats = "pop=${count_live(model.cells).to_str()} pk=${model.peak_population.to_str()} b=${model.births.to_str()} d=${model.deaths.to_str()} ${model.dynamics} cursor=${model.cursor_x.to_str()},${model.cursor_y.to_str()}"
    s3 = Screen.put_text(s2, 0, model.height + 2, stats, plain)
    s4 = Screen.put_text(s3, 0, model.height + 3, model.notice, plain)
    s5 = Screen.put_text(s4, 0, model.height + 4, warning_text(model), plain)
    s6 = Screen.put_text(s5, 0, model.height + 5, "[Step] [Run] [Hint] [Next] [Reset] [Help]", plain)
    s7 =
        if model.help {
            h1 = Screen.put_text(s6, 0, model.height + 6, "step [n] | run [n] | toggle [x y] | seed x y | kill x y | next | reset", plain)
            h2 = Screen.put_text(h1, 0, model.height + 7, "cursor h j k l / arrows, space toggles | hint | help | score | goal", plain)
            h3 = Screen.put_text(h2, 0, model.height + 8, "challenge | free (sandbox) | lab | clear | soup [density] | resize w h", plain)
            h4 = Screen.put_text(h3, 0, model.height + 9, "stamp glider|lwss|pulsar|acorn|r-pentomino|gosper-gun|pentadecathlon", plain)
            Screen.put_text(h4, 0, model.height + 10, "rule life|highlife|seeds|daynight | wrap on|off (lab tools = free play)", plain)
        } else {
            s6
        }
    Screen.render_json(s7)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, RunGraph & Pattern Graph Export ------------------------------

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    h_hex = grid_hash_hex(model.cells, model.width, model.height)
    run_id = "cells-s${model.seed.to_str()}-g${model.generation.to_str()}"
    if model.generation > 0 and model.dynamics != "evolving" {
        ops = [
            Document(
                "id.cells-pattern/v1:${h_hex}",
                "{\"schema\":\"id.cells-pattern/v1\",\"width\":${model.width.to_str()},\"height\":${model.height.to_str()},\"rule\":\"${model.rule}\",\"toroidal\":${if model.toroidal { "true" } else { "false" }},\"dynamics\":\"${model.dynamics}\",\"generation\":${model.generation.to_str()},\"cells\":\"${cells_to_str(model.cells, model.width, model.height)}\"}",
            ),
            TextProperty("$0", "schema", "id.cells-pattern/v1"),
            TextProperty("$0", "app_id", "cells"),
            TextProperty("$0", "rule", model.rule),
            TextProperty("$0", "dynamics", model.dynamics),
            IntProperty("$0", "generation", U64.to_i64_wrap(model.generation)),
        ]
        match Graph.plan(ops) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "cells",
            build_sha256: "cells-v2",
            seed: model.seed,
            cohort: model.rule,
            offline: Bool.True,
            started_at: model.generation,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.default_cohort)

id_raw_records : Model -> Str
id_raw_records = |model| {
    live = live_coords(model)
    live_json = List.map(live, |pt| RocJson.Array([RocJson.Number(pt.x.to_str()), RocJson.Number(pt.y.to_str())]))
    pop = List.len(live)
    milestone = model.dynamics != "evolving" or (model.generation > 0 and model.generation % 10 == 0)
    encode_or_crash(
        RocJson.Object([
            { key: "generation", value: RocJson.Number(model.generation.to_str()) },
            { key: "live", value: RocJson.Array(live_json) },
            { key: "width", value: RocJson.Number(model.width.to_str()) },
            { key: "height", value: RocJson.Number(model.height.to_str()) },
            { key: "outcome", value: RocJson.String(model.outcome) },
            { key: "run_schema", value: RocJson.String("id.run/v1") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "toroidal", value: RocJson.Bool(model.toroidal) },
            { key: "rule", value: RocJson.String(model.rule) },
            { key: "population", value: RocJson.Number(pop.to_str()) },
            { key: "peak_population", value: RocJson.Number(model.peak_population.to_str()) },
            { key: "births", value: RocJson.Number(model.births.to_str()) },
            { key: "deaths", value: RocJson.Number(model.deaths.to_str()) },
            { key: "dynamics", value: RocJson.String(model.dynamics) },
            { key: "mode", value: RocJson.String(model.mode) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "status", value: RocJson.String(model.status) },
            { key: "score", value: RocJson.Number(live_score(model).to_str()) },
            { key: "edits_left", value: RocJson.Number(model.edits_left.to_str()) },
            { key: "goal", value: RocJson.String(if model.mode == "challenge" { goal_text(level_spec(model.level)) } else { "free play" }) },
            { key: "persistence_hint", value: RocJson.String("auto_saved") },
            { key: "autosave_milestone", value: RocJson.Bool(milestone) },
            { key: "state_hash", value: RocJson.String(grid_hash_hex(model.cells, model.width, model.height)) },
            { key: "graph_proposal", value: RocJson.String(graph_proposal_json(model)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("cells") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("observer")]) },
                    { key: "score", value: RocJson.Number(live_score(model).to_str()) },
                    { key: "outcome", value: RocJson.String(model.status) },
                    { key: "leaderboard_eligible", value: RocJson.Bool(Bool.True) },
                    { key: "summary", value: RocJson.String("Cells Lv${model.level.to_str()} ${model.status} gen ${model.generation.to_str()} (${pop.to_str()} live, ${model.dynamics}, score ${live_score(model).to_str()})") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

# --- Snapshot / Restore (v2 lossless + legacy v1 5x5 accepted) -------------

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("2") },
        { key: "width", value: RocJson.Number(model.width.to_str()) },
        { key: "height", value: RocJson.Number(model.height.to_str()) },
        { key: "generation", value: RocJson.Number(model.generation.to_str()) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "toroidal", value: RocJson.Bool(model.toroidal) },
        { key: "rule", value: RocJson.String(model.rule) },
        { key: "cursor_x", value: RocJson.Number(model.cursor_x.to_str()) },
        { key: "cursor_y", value: RocJson.Number(model.cursor_y.to_str()) },
        { key: "peak_population", value: RocJson.Number(model.peak_population.to_str()) },
        { key: "births", value: RocJson.Number(model.births.to_str()) },
        { key: "deaths", value: RocJson.Number(model.deaths.to_str()) },
        { key: "recent_hashes", value: RocJson.from_strings(model.recent_hashes) },
        { key: "dynamics", value: RocJson.String(model.dynamics) },
        { key: "cells", value: RocJson.String(cells_to_str(model.cells, model.width, model.height)) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "mode", value: RocJson.String(model.mode) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "status", value: RocJson.String(model.status) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "edits_left", value: RocJson.Number(model.edits_left.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "help", value: RocJson.Bool(model.help) },
    ]),
)

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) =>
                match opt_u64_field(doc, "v") {
                    Err(_) => initial
                    Ok(ver) =>
                        if ver == 1 {
                            restore_v1(doc)
                        } else if ver == 2 {
                            restore_v2(doc)
                        } else {
                            initial
                        }
                }
        }
    }

restore_v1 : RocJson -> Model
restore_v1 = |doc| {
    raw = RocJson.get_string_or(doc, "cells", "")
    bytes = Str.to_utf8(raw)
    valid = List.len(bytes) == 25 and List.all(bytes, |b| b == 35 or b == 46)
    if !valid {
        initial
    } else {
        gen = opt_u64_field(doc, "generation") ?? 0
        cells = List.map(bytes, |b| if b == 35 { 1 } else { 0 })
        pop = count_live(cells)
        {
            ..initial,
            cells: cells,
            generation: gen,
            peak_population: pop,
            recent_hashes: [grid_hash_hex(cells, 5, 5)],
            dynamics: if pop == 0 { "extinct" } else { "evolving" },
            outcome: RocJson.get_string_or(doc, "outcome", ""),
            mode: "free",
            level: 1,
            status: "free",
            score: 0,
            edits_left: 0,
            notice: "Restored legacy snapshot as free play. 'challenge' for goals.",
            help: Bool.False,
        }
    }
}

restore_v2 : RocJson -> Model
restore_v2 = |doc| {
    w = clamp(opt_u64_field(doc, "width") ?? 5, min_grid, max_width)
    h = clamp(opt_u64_field(doc, "height") ?? 5, min_grid, max_height)
    raw = RocJson.get_string_or(doc, "cells", "")
    bytes = Str.to_utf8(raw)
    valid = List.len(bytes) == w * h and List.all(bytes, |b| b == 35 or b == 46)
    if !valid {
        initial
    } else {
        cells = List.map(bytes, |b| if b == 35 { 1 } else { 0 })
        raw_rule = RocJson.get_string_or(doc, "rule", "")
        rule = if raw_rule == "highlife" or raw_rule == "seeds" or raw_rule == "daynight" { raw_rule } else { "life" }
        tor = match RocJson.as_bool(RocJson.get_or_null(doc, "toroidal")) {
            Ok(b) => b
            Err(_) => Bool.False
        }
        hashes = List.take_first(
            List.keep_if(
                List.map(RocJson.get_array_or(doc, "recent_hashes", []), |item|
                    match RocJson.as_string(item) {
                        Ok(s) => s
                        Err(_) => ""
                    }),
                |s| s != "",
            ),
            max_hashes,
        )
        raw_dyn = RocJson.get_string_or(doc, "dynamics", "")
        dyn = if raw_dyn == "" { "evolving" } else { raw_dyn }
        raw_mode = RocJson.get_string_or(doc, "mode", "")
        mode = if raw_mode == "challenge" { "challenge" } else { "free" }
        raw_status = RocJson.get_string_or(doc, "status", "")
        status =
            if mode == "challenge" and (raw_status == "playing" or raw_status == "won" or raw_status == "lost") {
                raw_status
            } else if mode == "challenge" {
                "playing"
            } else {
                "free"
            }
        help_flag = match RocJson.as_bool(RocJson.get_or_null(doc, "help")) {
            Ok(b) => b
            Err(_) => Bool.False
        }
        {
            cells: cells,
            width: w,
            height: h,
            generation: opt_u64_field(doc, "generation") ?? 0,
            seed: opt_u64_field(doc, "seed") ?? 0,
            toroidal: tor,
            rule: rule,
            cursor_x: clamp(opt_u64_field(doc, "cursor_x") ?? 0, 0, w - 1),
            cursor_y: clamp(opt_u64_field(doc, "cursor_y") ?? 0, 0, h - 1),
            peak_population: opt_u64_field(doc, "peak_population") ?? count_live(cells),
            births: opt_u64_field(doc, "births") ?? 0,
            deaths: opt_u64_field(doc, "deaths") ?? 0,
            recent_hashes: if List.is_empty(hashes) { [grid_hash_hex(cells, w, h)] } else { hashes },
            dynamics: dyn,
            outcome: RocJson.get_string_or(doc, "outcome", ""),
            mode: mode,
            level: clamp(opt_u64_field(doc, "level") ?? 1, 1, 999),
            status: status,
            score: opt_u64_field(doc, "score") ?? 0,
            edits_left: opt_u64_field(doc, "edits_left") ?? 0,
            notice: RocJson.get_string_or(doc, "notice", ""),
            help: help_flag,
        }
    }
}

# --- Helpers ---------------------------------------------------------------

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

range_u64 : U64, U64 -> List(U64)
range_u64 = |start, stop| range_go(start, stop, [])

range_go : U64, U64, List(U64) -> List(U64)
range_go = |cur, stop, acc|
    if cur >= stop { acc } else { range_go(cur + 1, stop, List.append(acc, cur)) }

split_two_u64 : Str -> Try({ a : U64, b : U64 }, {})
split_two_u64 = |text| {
    bytes = Str.to_utf8(text)
    res = List.fold(bytes, { seen: Bool.False, left: [], right: [] }, |acc, ch|
        if ch == 32 and !acc.seen {
            { ..acc, seen: Bool.True }
        } else if !acc.seen {
            { ..acc, left: List.append(acc.left, ch) }
        } else {
            { ..acc, right: List.append(acc.right, ch) }
        })
    match (Str.from_utf8(res.left), Str.from_utf8(res.right)) {
        (Ok(ls), Ok(rs)) =>
            match (U64.from_str(ls), U64.from_str(rs)) {
                (Ok(a), Ok(b)) => Ok({ a: a, b: b })
                _ => Err({})
            }
        _ => Err({})
    }
}

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "cells attempted to encode an invalid JSON value"
    }

opt_u64_field : RocJson, Str -> Try(U64, {})
opt_u64_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(text) =>
                    match U64.from_str(text) {
                        Ok(n) => Ok(n)
                        Err(_) => Err({})
                    }
                Err(_) => Err({})
            }
        Err(_) => Err({})
    }

opt_i64_field : RocJson, Str -> Try(I64, {})
opt_i64_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(text) =>
                    match I64.from_str(text) {
                        Ok(n) => Ok(n)
                        Err(_) => Err({})
                    }
                Err(_) => Err({})
            }
        Err(_) => Err({})
    }

# --- tests -----------------------------------------------------------------

g0 = init(1)
g1 = update(g0, 1, "{\"kind\":\"Step\",\"event\":\"s1\"}")
g2 = update(g1, 1, "{\"kind\":\"Step\",\"event\":\"s2\"}")
g3 = update(g2, 1, "{\"kind\":\"Step\",\"event\":\"s3\"}")
g4 = update(g3, 1, "{\"kind\":\"Step\",\"event\":\"s4\"}")

expect live_coords(g0) == [{ x: 1, y: 0 }, { x: 2, y: 1 }, { x: 0, y: 2 }, { x: 1, y: 2 }, { x: 2, y: 2 }]
expect live_coords(g1) == [{ x: 0, y: 1 }, { x: 2, y: 1 }, { x: 1, y: 2 }, { x: 2, y: 2 }, { x: 1, y: 3 }]
expect live_coords(g2) == [{ x: 2, y: 1 }, { x: 0, y: 2 }, { x: 2, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }]
expect live_coords(g3) == [{ x: 1, y: 1 }, { x: 2, y: 2 }, { x: 3, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }]
expect live_coords(g4) == [{ x: 2, y: 1 }, { x: 3, y: 2 }, { x: 1, y: 3 }, { x: 2, y: 3 }, { x: 3, y: 3 }]
expect g4.generation == 4

# Dead-exterior right-edge blinker test
edge_blinker = update(
    update(
        update(
            update(
                update(init(1), 1, "{\"kind\":\"Clear\"}"),
                1,
                "{\"kind\":\"SetLive\",\"x\":4,\"y\":1}",
            ),
            1,
            "{\"kind\":\"SetLive\",\"x\":4,\"y\":2}",
        ),
        1,
        "{\"kind\":\"SetLive\",\"x\":4,\"y\":3}",
    ),
    1,
    "{\"kind\":\"Step\"}",
)

expect live_coords(edge_blinker) == [{ x: 3, y: 2 }, { x: 4, y: 2 }]
expect update(edge_blinker, 1, "{\"kind\":\"Toggle\",\"x\":5,\"y\":0}").outcome == "refused"
expect update(edge_blinker, 1, "{\"kind\":\"Toggle\",\"x\":-1,\"y\":2}").outcome == "refused"
expect restore(snapshot(g2)) == g2
expect restore("<<<bad>>>") == initial

same_checkpoint : Model, Model -> Bool
same_checkpoint = |text_state, structured_state|
    snapshot(text_state) == snapshot(structured_state) and
    records(text_state) == records(structured_state)

expect {
    start = init(1)
    text_step = update(start, 1, "\tstep\r\n")
    json_step = update(start, 1, "{\"kind\":\"Step\"}")
    text_clear = update(text_step, 1, "clear")
    json_clear = update(json_step, 1, "{\"kind\":\"Clear\"}")
    text_reset = update(text_clear, 1, "reset")
    json_reset = update(json_clear, 1, "{\"kind\":\"Reset\"}")
    text_after_reset = update(text_reset, 1, "step")
    json_after_reset = update(json_reset, 1, "{\"kind\":\"Step\"}")

    same_checkpoint(text_step, json_step) and
    text_step.generation == 1 and live_coords(text_step) == live_coords(g1) and
    same_checkpoint(text_clear, json_clear) and
    text_clear.generation == 0 and live_coords(text_clear) == [] and text_clear.outcome == "cleared" and
    same_checkpoint(text_reset, json_reset) and
    text_reset.generation == 0 and live_coords(text_reset) == live_coords(g0) and text_reset.outcome == "reset" and
    same_checkpoint(text_after_reset, json_after_reset) and
    text_after_reset.generation == 1 and live_coords(text_after_reset) == live_coords(g1)
}

# Legacy v1 snapshot compatibility
v1_cells = "{\"v\":1,\"generation\":3,\"cells\":\"......#.....##..##.......\",\"outcome\":\"stepped\"}"
expect restore(v1_cells).generation == 3 and restore(v1_cells).width == 5

# Lab features: resize 24x16, rules, toroidal wrap, stamps, periodicity detector, Graph.plan export
lab0 = init(99)
expect lab0.width == 24 and lab0.height == 16 and lab0.toroidal == Bool.True and count_live(lab0.cells) > 0
expect Str.contains(records(lab0), "\"persistence_hint\":\"auto_saved\"")
expect Str.contains(records(lab0), "\"result_kind\":\"completion\"")

# Pulsar period-3 oscillator detection & Graph.plan export
puls0 = update(init(1), 1, "stamp pulsar")
puls3 = update(puls0, 1, "step 3")
expect puls3.dynamics == "oscillator-p3"
expect Str.contains(records(puls3), "id.cells-pattern/v1")

# Gosper Glider Gun emits new cells cleanly after 30 generations
gun0 = update(init(1), 1, "stamp gosper-gun")
gun30 = update(gun0, 1, "step 30")
expect count_live(gun30.cells) > count_live(gun0.cells)
expect restore(snapshot(gun30)) == gun30

# Toroidal right-edge blinker wraps across x = 4 -> 0
toro_blinker = update(
    update(
        update(
            update(
                update(
                    update(init(1), 1, "{\"kind\":\"Clear\"}"),
                    1,
                    "{\"kind\":\"SetBoundary\",\"toroidal\":true}",
                ),
                1,
                "{\"kind\":\"SetLive\",\"x\":4,\"y\":1}",
            ),
            1,
            "{\"kind\":\"SetLive\",\"x\":4,\"y\":2}",
        ),
        1,
        "{\"kind\":\"SetLive\",\"x\":4,\"y\":3}",
    ),
    1,
    "{\"kind\":\"Step\"}",
)
expect live_coords(toro_blinker) == [{ x: 0, y: 2 }, { x: 3, y: 2 }, { x: 4, y: 2 }]

# --- Challenge game: levels, win/lose, score, buttons, aliases -------------

c0 = init(1)
expect c0.mode == "challenge" and c0.status == "playing" and c0.level == 1 and c0.edits_left == 2
expect Str.contains(view(c0), "[Step] [Run] [Hint] [Next] [Reset] [Help]")
expect Str.contains(view(c0), "Goal: survive to gen 8")

# Level 1 play-to-completion: Run stops at the win (gen 8), no overshoot,
# further steps are refused and cannot bank the win twice.
win1 = update(c0, 1, "Run")
expect win1.status == "won" and win1.generation == 8 and win1.score > 0
expect update(win1, 1, "step").outcome == "refused" and update(win1, 1, "step").score == win1.score
expect restore(snapshot(win1)) == win1
expect Str.contains(records(win1), "\"status\":\"won\"") and Str.contains(records(win1), "\"level\":1")

# Next keeps score/setup and starts level 2; idling there goes extinct (lose),
# Reset retries the same level with edits restored.
lvl2 = update(win1, 1, "Next")
expect lvl2.level == 2 and lvl2.status == "playing" and lvl2.generation == 0 and lvl2.score == win1.score
expect count_live(lvl2.cells) == 3 and lvl2.edits_left == 3
expect Str.contains(view(update(lvl2, 1, "step")), "WARN: population collapsing")
lose2 = update(update(lvl2, 1, "step"), 1, "step")
expect lose2.status == "lost" and lose2.generation == 2 and count_live(lose2.cells) == 0
retry2 = update(lose2, 1, "Reset")
expect retry2.level == 2 and retry2.status == "playing" and retry2.edits_left == 3 and count_live(retry2.cells) == 3

# Level 2 solution: one seed beside the top cell, then run to gen 10.
sol2 = update(update(retry2, 1, "toggle 1 2"), 1, "run")
expect sol2.status == "won" and sol2.generation == 10 and count_live(sol2.cells) == 4

# Case-insensitive commands, button labels, unknown-input feedback, hint/help.
expect update(c0, 1, "STEP").generation == 1 and update(c0, 1, "Step").generation == 1
expect update(c0, 1, "frobnicate").outcome == "refused" and Str.contains(update(c0, 1, "frobnicate").notice, "Unknown command")
expect Str.contains(update(c0, 1, "Hint").notice, "glider cruises")
expect update(c0, 1, "Help").help == Bool.True and Str.contains(view(update(c0, 1, "Help")), "toggle [x y]")
expect update(c0, 1, "step banana").outcome == "refused"

# Edit budget: spent per change, no charge for seeding a live cell, refused at 0.
budget2 = update(update(c0, 1, "toggle 0 0"), 1, "toggle 0 1")
expect budget2.edits_left == 0 and update(budget2, 1, "toggle 0 3").outcome == "refused"
expect update(c0, 1, "seed 1 0").outcome == "refused" and update(c0, 1, "seed 1 0").edits_left == 2
expect update(c0, 1, "toggle 9 9").outcome == "refused"

# Lab tools switch to free play (announced); challenge/free round-trip.
free_pulsar = update(c0, 1, "stamp pulsar")
expect free_pulsar.mode == "free" and free_pulsar.status == "free" and Str.contains(free_pulsar.notice, "Free play")
back1 = update(free_pulsar, 1, "challenge")
expect back1.mode == "challenge" and back1.level == 1 and count_live(back1.cells) == 5
expect update(back1, 1, "free").mode == "free" and count_live(update(back1, 1, "free").cells) == 5

# Level 3 solution: reshape the tromino into an r-pentomino (4 edits), bloom.
lvl3 = update(update(c0, 1, "next"), 1, "next")
seeded3 = update(update(update(update(lvl3, 1, "toggle 5 5"), 1, "toggle 7 5"), 1, "toggle 6 6"), 1, "toggle 6 7")
win3 = update(update(seeded3, 1, "run"), 1, "run")
expect lvl3.level == 3 and win3.status == "won" and count_live(win3.cells) >= 16

# Level 4 solution: restore the pulsar's 3 missing seeds; it settles p3.
lvl4 = update(lvl3, 1, "next")
seeded4 = update(update(update(lvl4, 1, "seed 4 1"), 1, "seed 5 1"), 1, "seed 2 3")
win4 = update(seeded4, 1, "step 3")
expect lvl4.level == 4 and win4.status == "won" and win4.dynamics == "oscillator-p3"

# Level 5 solution: seed a corner block so the gun's peak clears the target.
lvl5 = update(lvl4, 1, "next")
seeded5 = update(update(update(update(lvl5, 1, "seed 2 10"), 1, "seed 3 10"), 1, "seed 2 11"), 1, "seed 3 11")
win5 = update(seeded5, 1, "step 45")
expect lvl5.level == 5 and win5.status == "won" and win5.generation <= 45

# Level 6: ride the acorn to gen 60; next then cycles to level 7 (tighter).
lvl6 = update(lvl5, 1, "next")
win6 = update(lvl6, 1, "step 70")
expect lvl6.level == 6 and win6.status == "won" and win6.generation == 60
lvl7 = update(win6, 1, "next")
expect lvl7.level == 7 and lvl7.status == "playing" and lvl7.edits_left == 1

# Legacy snapshots (v1, and v2 without game fields) restore as free play.
expect restore(v1_cells).mode == "free" and restore(v1_cells).status == "free"
expect restore("{\"v\":2,\"width\":5,\"height\":5,\"cells\":\"......#.....##..##.......\"}").mode == "free"

# JSON parity for the new game commands.
expect update(win1, 1, "{\"kind\":\"Next\"}").level == 2
expect update(c0, 1, "{\"kind\":\"Hint\"}").outcome == "hint"
