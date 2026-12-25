import lib.Key
import lib.RocJson
import lib.Screen
import sprites.Sprites
import studio.App
import lib.RocText
import rng.Rng

# Pacifism / Shepard: deterministic fixed-point Geometry Wars Pacifism arena.
#
# All coordinates, gate posts, chaser movement, and blast radii are exact
# 64-bit integers (zero floats) for byte-identical deterministic replay.
#
# Initial geometry:
#   - Player starts at (1000, 1000). WASD taps move 100 units. A sampled
#     stick vector moves up to 36 units without advancing the enemy clock.
#   - Initial gate centered at (1500, 1000) with lethal posts at (1500, 800)
#     and (1500, 1200).
#   - Passing through the gate beam detonates nearby chasers, increments kills
#     and multiplier, and scores points; touching a gate post or chaser kills
#     the player (phase = "lost").
#   - "shepard" toggles Shepard herding mode; "r" restarts cleanly.

Gate : {
    p1x : I64,
    p1y : I64,
    p2x : I64,
    p2y : I64,
}

Chaser : {
    x : I64,
    y : I64,
}

Model : {
    seed : U64,
    rng : U64,
    px : I64,
    py : I64,
    gates : List(Gate),
    chasers : List(Chaser),
    mode : Str,
    walls : Str,
    curve : Str,
    phase : Str,
    score : U64,
    multiplier : U64,
    kills : U64,
    ticks : U64,
    skin_patch : Str,
    pilot : Try(Sprites.Asset, [Missing]),
    theme : Str,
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
}

arena_w : I64
arena_w = 3000

arena_h : I64
arena_h = 2000

step_size : I64
step_size = 100

steer_limit : I64
steer_limit = 36

post_hit_r : I64
post_hit_r = 50

chaser_hit_r : I64
chaser_hit_r = 45

blast_r_sq : I64
blast_r_sq = 650 * 650

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    {
        seed: seed,
        rng: rng,
        px: 1000,
        py: 1000,
        gates: [{ p1x: 1500, p1y: 800, p2x: 1500, p2y: 1200 }],
        chasers: [
            { x: 1700, y: 900 },
            { x: 1700, y: 1100 },
            { x: 1850, y: 1000 },
            { x: 1650, y: 1000 },
        ],
        mode: "pacifism",
        walls: "classic",
        curve: "legacy",
        phase: "playing",
        score: 0,
        multiplier: 1,
        kills: 0,
        ticks: 0,
        skin_patch: "",
        pilot: Sprites.lookup("hero/pilot"),
        theme: "grove",
        paused: Bool.False,
    }
}

# Cosmetic choices are stable names, independent of RNG and control events.
# Resolve only on load or input. Only custom pilots carry an IDSP1 diff in the checkpoint.
pilot_id : Model -> Str
pilot_id = |model| match model.pilot {
    Ok(art) => art.name
    Err(_) => ""
}

restored_pilot : Try(Sprites.Asset, [Missing]), Str -> Try(Sprites.Asset, [Missing])
restored_pilot = |fallback, name| match fallback {
    Ok(base) => Ok(Sprites.skin(base, name))
    Err(_) => fallback
}

change_pilot : Model -> Model
change_pilot = |model| match model.pilot {
    Err(_) => model
    Ok(current) => {
        choice = cycle(Sprites.variants(current), current.name)
        { ..model, skin_patch: "", pilot: Ok(Sprites.skin(current, choice)) }
    }
}

cycle : List(Str), Str -> Str
cycle = |choices, current| {
    next = List.fold_with_index(choices, 0, |n, name, i| if name == current { i + 1 } else { n })
    List.get(choices, next) ?? (List.first(choices) ?? current)
}

restart : Model -> Model
restart = |model| {
    fresh = init(model.seed)
    { ..fresh, mode: model.mode, walls: model.walls, curve: model.curve, skin_patch: model.skin_patch, pilot: model.pilot, theme: model.theme }
}

# Next cabinet, same settings: a fresh seed instead of replaying this one.
next_run : Model -> Model
next_run = |model| {
    fresh = init(model.seed + 1)
    { ..fresh, mode: model.mode, walls: model.walls, curve: model.curve, skin_patch: model.skin_patch, pilot: model.pilot, theme: model.theme }
}

danger : Model -> Bool
danger = |model|
    model.phase == "playing" and List.any(model.chasers, |c| {
        dx = c.x - model.px
        dy = c.y - model.py
        dx * dx + dy * dy <= 300 * 300
    })

# The game only permits a custom drawing in its pilot slot. Refused edits
# leave both the simulation and the previous appearance unchanged.
install_skin : Model, Str -> Model
install_skin = |model, raw|
    if raw == "" or Str.count_utf8_bytes(raw) > 24576 { model }
    else {
        # The pinned Wasm backend consumes the input's UTF-8 storage in the
        # JSON decoder. Retain the bytes for an independent checkpoint string.
        bytes = Str.to_utf8(raw)
        match model.pilot {
            Err(_) => model
            Ok(stock) => match App.import_asset(Str.from_utf8_lossy(bytes)) {
                Err(_) => model
                Ok(art) => if Sprites.compatible(stock, art) {
                    { ..model, skin_patch: Str.from_utf8_lossy(bytes), pilot: Ok(art) }
                } else { model }
            }
        }
    }

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    # A declined or truncated skin is data. Never replay its letters as keys.
    if Str.starts_with(Str.trim(ev), "{") {
        bytes = Str.to_utf8(ev)
        match RocJson.decode(Str.from_utf8_lossy(bytes)) {
            Ok(event) =>
                if RocJson.get_string_or(event, "v", "") == "IDSP1" {
                    install_skin(model, Str.from_utf8_lossy(bytes))
                } else if pid == 1 and start_action(event) {
                    # A rule change always begins a run. Never change collision
                    # behaviour under a pilot with points already on the board.
                    rule = RocJson.get_string_or(event, "walls", "")
                    curve = match RocJson.get(event, "curve") {
                        Err(_) => "legacy"
                        Ok(RocJson.String(name)) => name
                        Ok(_) => ""
                    }
                    if (rule == "classic" or rule == "safe") and (curve == "legacy" or curve == "ramp-v1") {
                        fresh = restart(model)
                        { ..fresh, walls: rule, curve: curve }
                    } else { model }
                } else if pid == 0 and RocJson.get_string_or(event, "cap", "") == "time.tick" {
                    tick(model)
                } else if pid == 1 and RocJson.get_string_or(event, "cap", "") == "steer" {
                    steer(model, i64_field(event, "dx", steer_limit + 1), i64_field(event, "dy", steer_limit + 1))
                } else {
                    model
                }
            Err(_) => model
        }
    } else { handle_input(model, ev) }
}

handle_input : Model, Str -> Model
handle_input = |model, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "shepard" or trimmed == "SHEPARD" {
        { ..model, mode: "shepard" }
    } else if trimmed == "pacifism" or trimmed == "PACIFISM" {
        { ..model, mode: "pacifism" }
    } else if trimmed == "c" or trimmed == "C" {
        change_pilot(model)
    } else if trimmed == "v" or trimmed == "V" {
        { ..model, theme: cycle(Sprites.themes, model.theme) }
    } else if trimmed == "restart" or trimmed == "reset" {
        restart(model)
    } else if trimmed == "next" or trimmed == "n" or trimmed == "N" {
        next_run(model)
    } else if trimmed == "pause" or trimmed == "p" or trimmed == "P" {
        if model.phase == "playing" { { ..model, paused: !model.paused } } else { model }
    } else if trimmed == "up" {
        apply_key(model, Up)
    } else if trimmed == "down" {
        apply_key(model, Down)
    } else if trimmed == "left" {
        apply_key(model, Left)
    } else if trimmed == "right" {
        apply_key(model, Right)
    } else {
        List.fold(Key.parse(trimmed), model, apply_key)
    }
}

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.phase != "playing" {
        match key {
            Enter | Char("r") | Char("R") => restart(model)
            Char("n") | Char("N") => next_run(model)
            _ => model
        }
    } else if model.paused {
        model
    } else {
        # Keyboard flight resolves contact at once, like the stick:
        # a gate scores and a post or chaser kills on the press,
        # not up to a tick later.
        match key {
            Up | Char("w") | Char("W") => contact({ ..model, py: clamp_i64(model.py - step_size, 0, arena_h - step_size) })
            Down | Char("s") | Char("S") => contact({ ..model, py: clamp_i64(model.py + step_size, 0, arena_h - step_size) })
            Left | Char("a") | Char("A") => contact({ ..model, px: clamp_i64(model.px - step_size, 0, arena_w - step_size) })
            Right | Char("d") | Char("D") => contact({ ..model, px: clamp_i64(model.px + step_size, 0, arena_w - step_size) })
            Char("r") | Char("R") => restart(model)
            _ => model
        }
    }

# Only the stick sends fractional-cell inputs. Reject malformed vectors
# before squaring, including the minimum signed integer. A diagonal gets
# the same distance budget as a cardinal movement.
steer : Model, I64, I64 -> Model
steer = |model, dx, dy|
    if model.phase != "playing" or model.paused or (dx == 0 and dy == 0) {
        model
    } else if dx < 0 - steer_limit or dx > steer_limit or dy < 0 - steer_limit or dy > steer_limit {
        model
    } else if dx * dx + dy * dy > steer_limit * steer_limit {
        model
    } else {
        contact({
            ..model,
            px: clamp_i64(model.px + dx, 0, arena_w - step_size),
            py: clamp_i64(model.py + dy, 0, arena_h - step_size),
        })
    }

# Resolve contact on every stick sample, even if the pilot steers away
# again before the next 100 ms enemy tick. Hazards take priority over gates.
contact : Model -> Model
contact = |model| {
    hit_post = List.any(model.gates, |g|
        (abs_i64(model.px - g.p1x) <= post_hit_r and abs_i64(model.py - g.p1y) <= post_hit_r)
        or (abs_i64(model.px - g.p2x) <= post_hit_r and abs_i64(model.py - g.p2y) <= post_hit_r))
    hit_chaser = List.any(model.chasers, |c|
        abs_i64(model.px - c.x) <= chaser_hit_r and abs_i64(model.py - c.y) <= chaser_hit_r)
    if (hit_post and model.walls == "classic") or hit_chaser { { ..model, phase: "lost" } } else { resolve_gates(model) }
}

tick : Model -> Model
tick = |model|
    if model.phase != "playing" or model.paused {
        model
    } else {
        after_gates = contact(model)
        if after_gates.phase == "lost" {
            { ..after_gates, ticks: after_gates.ticks + 1 }
        } else {
            next_ticks = after_gates.ticks + 1
            speed = chaser_speed(after_gates.curve, next_ticks)
            moved_chasers = List.map(after_gates.chasers, |c| move_chaser(c, after_gates.px, after_gates.py, after_gates.mode, speed))
            r1 = Rng.step(after_gates.rng)
            delay = spawn_delay(after_gates.curve, next_ticks)
            spawned =
                if next_ticks % delay == 0 and List.len(moved_chasers) < 16 {
                    cx = ((r1 % 28) * 100 + 100).to_i64_wrap()
                    cy = if (r1 / 28) % 2 == 0 { 100 } else { arena_h - 100 }
                    List.append(moved_chasers, { x: cx, y: cy })
                } else {
                    moved_chasers
                }
            { ..after_gates, rng: r1, chasers: spawned, ticks: next_ticks }
        }
    }

gate_center : Gate -> { x : I64, y : I64 }
gate_center = |g| { x: (g.p1x + g.p2x) / 2, y: (g.p1y + g.p2y) / 2 }

passes_gate : I64, I64, Gate -> Bool
passes_gate = |px, py, g|
    if g.p1x == g.p2x {
        lo = if g.p1y < g.p2y { g.p1y } else { g.p2y }
        hi = if g.p1y > g.p2y { g.p1y } else { g.p2y }
        abs_i64(px - g.p1x) <= 60 and py > lo + post_hit_r and py < hi - post_hit_r
    } else {
        lo = if g.p1x < g.p2x { g.p1x } else { g.p2x }
        hi = if g.p1x > g.p2x { g.p1x } else { g.p2x }
        abs_i64(py - g.p1y) <= 60 and px > lo + post_hit_r and px < hi - post_hit_r
    }

resolve_gates : Model -> Model
resolve_gates = |model|
    List.fold(
        model.gates,
        { ..model, gates: [] },
        |acc, g|
            if passes_gate(acc.px, acc.py, g) {
                center = gate_center(g)
                survivors = List.keep_if(acc.chasers, |c| {
                    dx = c.x - center.x
                    dy = c.y - center.y
                    dx * dx + dy * dy > blast_r_sq
                })
                blasted = List.len(acc.chasers) - List.len(survivors)
                mult_gain = if blasted > 0 { blasted } else { 1 }
                new_mult = acc.multiplier + mult_gain
                points = (blasted * 100 + 50) * new_mult
                r1 = Rng.step(acc.rng)
                r2 = Rng.step(r1)
                gx = 400 + ((r1 % 22) * 100).to_i64_wrap()
                gy = 400 + ((r2 % 12) * 100).to_i64_wrap()
                next_gate = { p1x: gx, p1y: gy - 200, p2x: gx, p2y: gy + 200 }
                {
                    ..acc,
                    rng: r2,
                    gates: List.append(acc.gates, next_gate),
                    chasers: survivors,
                    kills: acc.kills + blasted,
                    multiplier: new_mult,
                    score: acc.score + points,
                }
            } else {
                { ..acc, gates: List.append(acc.gates, g) }
            },
    )

# A new run begins at 40% chase speed, reaches the old cadence after
# ten seconds and the old top speed at eighteen seconds of game time.
chaser_speed : Str, U64 -> I64
chaser_speed = |curve, ticks| {
    if curve == "ramp-v1" and ticks < 180 {
        14 + ticks.to_i64_wrap() * 21 / 180
    } else { 35 }
}

spawn_delay : Str, U64 -> U64
spawn_delay = |curve, ticks| {
    if curve != "ramp-v1" or ticks > 100 { 4 }
    else if ticks <= 40 { 12 }
    else { 8 }
}

move_chaser : Chaser, I64, I64, Str, I64 -> Chaser
move_chaser = |c, px, py, mode, speed| {
    dx = px - c.x
    dy = py - c.y
    dir_sign =
        if mode == "shepard" and dx * dx + dy * dy < 400 * 400 {
            -1
        } else {
            1
        }
    sx = if dx > 0 { speed * dir_sign } else if dx < 0 { (0 - speed) * dir_sign } else { 0 }
    sy = if dy > 0 { speed * dir_sign } else if dy < 0 { (0 - speed) * dir_sign } else { 0 }
    {
        x: clamp_i64(c.x + sx, 0, arena_w - 50),
        y: clamp_i64(c.y + sy, 0, arena_h - 50),
    }
}

# --- fixed-point helpers ---------------------------------------------------

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

# --- rendering -------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| layout(model, 68, 22)

# The unused margin holds the pilot on wide displays. Tall phones get
# the same panel below the arena. Short, narrow views retain the old grid.
layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    beside = width >= 68
    below = !beside and height >= 40
    cols = if beside { 68 } else { 40 }
    rows = if below { 40 } else { 22 }
    hud = "PACIFISM [${model.mode}] SCORE ${model.score.to_str()} x${model.multiplier.to_str()} K${model.kills.to_str()}"
    s0 = Screen.put_text(Screen.new(cols, rows), 0, 0, hud, { fg: 51, bg: 0, bold: Bool.True })
    post_color = if model.walls == "safe" { 51 } else { 196 }
    s1 = List.fold(model.gates, s0, |scr, g| {
        p1x = (g.p1x / 100).to_u64_wrap()
        p1y = 1 + (g.p1y / 100).to_u64_wrap()
        p2x = (g.p2x / 100).to_u64_wrap()
        p2y = 1 + (g.p2y / 100).to_u64_wrap()
        cx = ((g.p1x + g.p2x) / 200).to_u64_wrap()
        cy = 1 + ((g.p1y + g.p2y) / 200).to_u64_wrap()
        with_beam = Screen.put_text(scr, cx, cy, "|", { fg: 226, bg: 0, bold: Bool.True })
        with_p1 = Screen.put_text(with_beam, p1x, p1y, "o", { fg: post_color, bg: 0, bold: Bool.True })
        Screen.put_text(with_p1, p2x, p2y, "o", { fg: post_color, bg: 0, bold: Bool.True })
    })
    s2 = List.fold(model.chasers, s1, |scr, c| {
        cx = (c.x / 100).to_u64_wrap()
        cy = 1 + (c.y / 100).to_u64_wrap()
        Screen.put_text(scr, cx, cy, "*", { fg: 201, bg: 0, bold: Bool.False })
    })
    px_col = (model.px / 100).to_u64_wrap()
    py_row = 1 + (model.py / 100).to_u64_wrap()
    s3 = Screen.put_text(s2, px_col, py_row, "@", { fg: 46, bg: 0, bold: Bool.True })
    foot = if model.phase == "lost" { "GAME OVER [Restart r] [Next n]" }
        else if model.paused { "PAUSED [Pause p] [Next n] [Restart r]" }
        else if danger(model) { "DANGER chaser close! [^][<][v][>]" }
        else { "[^ w][< a][v s][> d] [Pause p] [Next n]" }
    board = Screen.put_text(s3, 0, 21, foot, plain)
    if beside {
        Screen.render_json(crew_panel(board, model, 40, 2))
    } else if below {
        Screen.render_json(crew_panel(board, model, 6, 22))
    } else {
        Screen.render_json(board)
    }
}

crew_panel : Screen, Model, U64, U64 -> Screen
crew_panel = |board, model, x, y| {
    panel = Screen.boxed(board, x, y, 28, 18, " FLIGHT CREW ")
    match model.pilot {
        Err(_) => Screen.put_text(panel, x + 2, y + 2, "Pilot art unavailable", plain)
        Ok(pilot) => {
            # Reduce before multiplication so even a restored large clock fits.
            duration = Sprites.duration(pilot)
            elapsed = if duration > 0 { (model.ticks % duration) * 100 } else { 0 }
            frame = Sprites.pose(pilot, elapsed)
            rows = Sprites.icon_rows(model.theme, pilot.width, frame)
            art = List.fold_with_index(rows, panel, |scr, row, i| {
                cells = List.map(row, |piece| {
                    ch: piece.text, fg: piece.style.fg, bg: piece.style.bg, bold: piece.style.bold,
                })
                Screen.put_row(scr, y + 1 + i, x + 2, cells)
            })
            label = Screen.put_text(art, x + 2, y + 14, "[C] ${pilot.name}", { fg: 51, bg: 0, bold: Bool.True })
            Screen.put_text(label, x + 2, y + 15, "[V] palette / ${model.theme}", plain)
        }
    }
}

# --- records, wants, snapshot ----------------------------------------------

records : Model -> Str
records = |model| {
    outcome = if model.phase == "lost" { "game_over" } else { "in_progress" }
    rule_label = if model.walls == "safe" { " · Safe walls" } else { "" }
    initial = [
        { key: "action", value: RocJson.String("pacifism.start") },
        { key: "walls", value: RocJson.String(model.walls) },
    ]
    run_initial = if model.curve == "ramp-v1" {
        List.append(initial, { key: "curve", value: RocJson.String(model.curve) })
    } else { initial }
    encode_or_crash(
        RocJson.Object([
            # Keep U64 seeds lossless even when a JavaScript host parses the JSON.
            { key: "seed", value: RocJson.String(model.seed.to_str()) },
            { key: "initial", value: RocJson.Object(run_initial) },
            { key: "arena_w", value: RocJson.Number(arena_w.to_str()) },
            { key: "arena_h", value: RocJson.Number(arena_h.to_str()) },
            { key: "px", value: RocJson.Number(model.px.to_str()) },
            { key: "py", value: RocJson.Number(model.py.to_str()) },
            { key: "mode", value: RocJson.String(model.mode) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "multiplier", value: RocJson.Number(model.multiplier.to_str()) },
            { key: "kills", value: RocJson.Number(model.kills.to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "paused", value: RocJson.Bool(model.paused) },
            { key: "danger", value: RocJson.Bool(danger(model)) },
            { key: "gates_count", value: RocJson.Number(List.len(model.gates).to_str()) },
            { key: "chasers_count", value: RocJson.Number(List.len(model.chasers).to_str()) },
            { key: "gates", value: RocJson.Array(List.map(model.gates, gate_json)) },
            { key: "chasers", value: RocJson.Array(List.map(model.chasers, chaser_json)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("pacifism") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("pilot")]) },
                    { key: "score", value: RocJson.Number(model.score.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String("Pacifism(${model.mode}) score ${model.score.to_str()} x${model.multiplier.to_str()} kills=${model.kills.to_str()}${rule_label}") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |model| if model.paused or model.phase != "playing" {
    "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
} else {
    "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"
}

snapshot : Model -> Str
snapshot = |model| {
    # Classic is implicit in v1. Omitting the default keeps older checkpoints
    # byte-identical under the player's canonical round-trip check.
    fields = [
        { key: "v", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "px", value: RocJson.Number(model.px.to_str()) },
        { key: "py", value: RocJson.Number(model.py.to_str()) },
        { key: "gates", value: RocJson.Array(List.map(model.gates, gate_json)) },
        { key: "chasers", value: RocJson.Array(List.map(model.chasers, chaser_json)) },
        { key: "mode", value: RocJson.String(model.mode) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "multiplier", value: RocJson.Number(model.multiplier.to_str()) },
        { key: "kills", value: RocJson.Number(model.kills.to_str()) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "pilot", value: RocJson.String(pilot_id(model)) },
        { key: "skin_patch", value: RocJson.String(model.skin_patch) },
        { key: "theme", value: RocJson.String(model.theme) },
    ]
    saved = if model.walls == "safe" {
        List.append(fields, { key: "walls", value: RocJson.String(model.walls) })
    } else { fields }
    with_curve = if model.curve == "ramp-v1" {
        List.append(saved, { key: "curve", value: RocJson.String(model.curve) })
    } else { saved }
    with_pause = if model.paused {
        List.append(with_curve, { key: "paused", value: RocJson.Bool(Bool.True) })
    } else { with_curve }
    encode_or_crash(RocJson.Object(with_pause))
}

gate_json : Gate -> RocJson
gate_json = |g| RocJson.Array([
    RocJson.Number(g.p1x.to_str()),
    RocJson.Number(g.p1y.to_str()),
    RocJson.Number(g.p2x.to_str()),
    RocJson.Number(g.p2y.to_str()),
])

chaser_json : Chaser -> RocJson
chaser_json = |c| RocJson.Array([
    RocJson.Number(c.x.to_str()),
    RocJson.Number(c.y.to_str()),
])

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if u64_field(doc, "v", 0) != 1 {
                init(0)
            } else {
                fresh = init(0)
                pilot_name = RocJson.get_string_or(doc, "pilot", "")
                palette_name = RocJson.get_string_or(doc, "theme", "")
                raw_mode = RocJson.get_string_or(doc, "mode", "")
                mode = if raw_mode == "shepard" { "shepard" } else { "pacifism" }
                raw_phase = RocJson.get_string_or(doc, "phase", "")
                phase = if raw_phase == "lost" { "lost" } else { "playing" }
                gates = List.fold(RocJson.get_array_or(doc, "gates", []), [], |acc, item|
                    match parse_gate(item) {
                        Ok(g) => List.append(acc, g)
                        Err(_) => acc
                    })
                chasers = List.fold(RocJson.get_array_or(doc, "chasers", []), [], |acc, item|
                    match parse_chaser(item) {
                        Ok(c) => List.append(acc, c)
                        Err(_) => acc
                    })
                restored = {
                    skin_patch: "",
                    seed: u64_field(doc, "seed", fresh.seed),
                    rng: u64_field(doc, "rng", fresh.rng),
                    px: clamp_i64(i64_field(doc, "px", fresh.px), 0, arena_w - step_size),
                    py: clamp_i64(i64_field(doc, "py", fresh.py), 0, arena_h - step_size),
                    gates: gates,
                    chasers: chasers,
                    mode: mode,
                    walls: if RocJson.get_string_or(doc, "walls", "") == "safe" { "safe" } else { "classic" },
                    curve: if RocJson.get_string_or(doc, "curve", "") == "ramp-v1" { "ramp-v1" } else { "legacy" },
                    phase: phase,
                    score: u64_field(doc, "score", 0),
                    multiplier: u64_field(doc, "multiplier", 1),
                    kills: u64_field(doc, "kills", 0),
                    ticks: u64_field(doc, "ticks", 0),
                    pilot: restored_pilot(fresh.pilot, pilot_name),
                    theme: if List.any(Sprites.themes, |name| name == palette_name) { palette_name } else { fresh.theme },
                    paused: RocJson.get_bool_or(doc, "paused", Bool.False),
                }
                install_skin(restored, RocJson.get_string_or(doc, "skin_patch", ""))
            }
    }

parse_gate : RocJson -> Try(Gate, {})
parse_gate = |item|
    match RocJson.as_array(item) {
        Err(_) => Err({})
        Ok(arr) =>
            if List.len(arr) < 4 {
                Err({})
            } else {
                Ok({
                    p1x: clamp_i64(parse_i64(List.get(arr, 0) ?? RocJson.Null, 1500), 0, arena_w),
                    p1y: clamp_i64(parse_i64(List.get(arr, 1) ?? RocJson.Null, 800), 0, arena_h),
                    p2x: clamp_i64(parse_i64(List.get(arr, 2) ?? RocJson.Null, 1500), 0, arena_w),
                    p2y: clamp_i64(parse_i64(List.get(arr, 3) ?? RocJson.Null, 1200), 0, arena_h),
                })
            }
    }

parse_chaser : RocJson -> Try(Chaser, {})
parse_chaser = |item|
    match RocJson.as_array(item) {
        Err(_) => Err({})
        Ok(arr) =>
            if List.len(arr) < 2 {
                Err({})
            } else {
                Ok({
                    x: clamp_i64(parse_i64(List.get(arr, 0) ?? RocJson.Null, 0), 0, arena_w),
                    y: clamp_i64(parse_i64(List.get(arr, 1) ?? RocJson.Null, 0), 0, arena_h),
                })
            }
    }

# --- JSON & text helpers ---------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "pacifism attempted to encode an invalid JSON value"
    }

parse_u64 : RocJson, U64 -> U64
parse_u64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }

        Err(_) => fallback
    }

parse_i64 : RocJson, I64 -> I64
parse_i64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(text) =>
            match I64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }

        Err(_) => fallback
    }

u64_field : RocJson, Str, U64 -> U64
u64_field = |doc, key, fallback| parse_u64(RocJson.get_or_null(doc, key), fallback)

i64_field : RocJson, Str, I64 -> I64
i64_field = |doc, key, fallback| parse_i64(RocJson.get_or_null(doc, key), fallback)

# --- tests -----------------------------------------------------------------

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

p_gate = update(
    List.fold(List.repeat("d", 5), init(888), |m, k| update(m, 1, k)),
    0,
    tick_ev,
)

expect p_gate.kills >= 1 and p_gate.multiplier > 1 and p_gate.score > 0 and p_gate.phase == "playing"
expect update(p_gate, 1, "shepard").mode == "shepard"

p_post_dead = update(
    List.fold(["w", "w", "d", "d", "d", "d", "d"], init(2026), |m, k| update(m, 1, k)),
    0,
    tick_ev,
)

expect p_post_dead.phase == "lost"
expect update(p_post_dead, 1, "r").phase == "playing"
expect restore(snapshot(p_gate)) == p_gate
expect restore("<<<bad>>>").phase == "playing"

# Oracle: bounded vector movement changes both coordinates in one action.
# Rejected, incomplete and host-originated steering must have no effect.
expect {
    start = init(888)
    diagonal = "{\"cap\":\"steer\",\"dx\":25,\"dy\":-25}"
    moved = update(start, 1, diagonal)
    moved.px == 1025 and moved.py == 975 and moved.ticks == 0
    and moved.chasers == start.chasers and moved.rng == start.rng
    and update(start, 0, diagonal) == start
    and update(start, 1, "{\"cap\":\"steer\",\"dy\":5}") == start
    and steer(start, 26, 26) == start
    and steer(start, 0 - 37, 0) == start
    and restore(snapshot(moved)) == moved
}

# Oracle: the first gate clears four pursuers. The same approach aligned
# with the upper post ends the flight. Neither action spends a tick.
expect {
    start = init(888)
    advance = |m| List.fold(List.repeat(36, 13), m, |state, distance| steer(state, distance, 0))
    through = advance(start)
    crash_site = advance({ ..start, py: 800 })
    through.px == 1468 and through.ticks == 0 and through.kills == 4
    and through.score == 2250 and through.phase == "playing"
    and crash_site.phase == "lost" and crash_site.ticks == 0
    and steer(crash_site, 0, 36) == crash_site
}

# The real-time starter must carry its spawn schedule and random stream
# through a checkpoint: the fourth tick after a fresh start spawns once.
expect {
    initial = init(888)
    empty_arena = { ..initial, gates: [], chasers: [] }
    third = List.fold(List.repeat(tick_ev, 3), empty_arena, |m, event| update(m, 0, event))
    uninterrupted = update(third, 0, tick_ev)
    resumed = update(restore(snapshot(third)), 0, tick_ev)
    third.ticks == 3
    and List.len(third.chasers) == 0
    and uninterrupted.ticks == 4
    and List.len(uninterrupted.chasers) == 1
    and resumed == uninterrupted
    and records(resumed) == records(uninterrupted)
}


# Oracle: identical gameplay records across a recolour and a skin swap.
expect {
    styled = update(update(p_gate, 1, "c"), 1, "v")
    pilot_id(styled) != "hero/pilot" and styled.theme != "grove"
    and restore(snapshot(styled)) == styled
    and update(styled, 1, "r").pilot == styled.pilot
    and records(tick(styled)) == records(tick(p_gate))
}

# Oracle: replaying a run from its initial walls event preserves stock
# movement, gate scoring and chaser damage while softening only the posts.
## The app's replay action is not a host capability. Accept the old tag
## only when no explicit new action is present.
start_action = |event| match RocJson.get(event, "action") {
    Ok(RocJson.String(action)) => action == "pacifism.start"
    Ok(_) => Bool.False
    Err(_) => RocJson.get_string_or(event, "cap", "") == "pacifism.start"
}

expect {
    rule = "{\"action\":\"pacifism.start\",\"walls\":\"safe\"}"
    base = init(888)
    safe = update(base, 1, rule)
    at_post = { ..safe, px: 1500, py: 800 }
    at_chaser = { ..safe, px: 1700, py: 900 }
    scored = tick({ ..safe, px: 1500 })
    safe.walls == "safe" and safe.rng == base.rng
    and contact(at_post).phase == "playing" and contact(at_post).score == 0
    and contact(at_chaser).phase == "lost"
    and scored.score == p_gate.score and scored.kills == p_gate.kills
    and restore(snapshot(scored)) == scored
    and update(scored, 1, "restart") == safe
    and update(p_gate, 1, rule) == safe
    and update(base, 1, "{\"action\":null,\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == base
    and update(base, 1, "{\"action\":\"\",\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == base
    and update(base, 0, rule) == base
    and update(base, 1, "{\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == safe
    and update(base, 1, "{\"action\":\"unknown\",\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == base
    and update(scored, 1, "{\"cap\":\"pacifism.start\",\"walls\":\"unknown\"}") == scored
    and update(scored, 1, "{\"cap\":\"pacifism.start\",\"walls\":\"classic\"}") == base
}

# Replay profile stays with the checkpoint, not the current browser default.
expect {
    initial = init(888)
    gentle = update(initial, 1, "{\"action\":\"pacifism.start\",\"walls\":\"safe\",\"curve\":\"ramp-v1\"}")
    early = tick(gentle)
    legacy_early = tick(initial)
    lead = List.first(early.chasers) ?? { x: 0, y: 0 }
    legacy_lead = List.first(legacy_early.chasers) ?? { x: 0, y: 0 }
    gentle.curve == "ramp-v1" and gentle.walls == "safe"
    and lead.x == 1686 and legacy_lead.x == 1665
    and Str.contains(records(gentle), "ramp-v1")
    and restore(snapshot(gentle)) == gentle
    and update(gentle, 1, "restart") == gentle
    and !Str.contains(snapshot(initial), "curve")
}

expect {
    initial = init(888)
    empty = { ..initial, gates: [], chasers: [] }
    gentle = { ..empty, curve: "ramp-v1" }
    early = tick({ ..gentle, ticks: 3 })
    first = tick({ ..gentle, ticks: 11 })
    late = tick({ ..gentle, ticks: 183 })
    legacy_late = tick({ ..empty, ticks: 183 })
    List.is_empty(early.chasers)
    and List.len(first.chasers) == 1
    and (tick(restore(snapshot(first)))) == tick(first)
    and late.chasers == legacy_late.chasers and late.rng == legacy_late.rng
    and chaser_speed("ramp-v1", 180) == chaser_speed("legacy", 180)
}

# Arcade pass: pause freezes the clock, next rotates the seed, keyboard
# contact resolves on the press, restart keeps shepard mode.
expect {
    start = init(888)
    paused = update(start, 1, "pause")
    gated = List.fold(List.repeat("d", 5), start, |m, k| update(m, 1, k))
    shepard = update(start, 1, "shepard")
    paused.paused and tick(paused) == paused
    and update(paused, 1, "d") == paused
    and restore(snapshot(paused)) == paused
    and !Str.contains(snapshot(start), "paused")
    and gated.kills == 4 and gated.score == 2250 and gated.ticks == 0
    and update(start, 1, "next").seed == 889
    and update(shepard, 1, "restart").mode == "shepard"
    and danger({ ..start, chasers: [{ x: 1100, y: 1000 }] })
    and Str.contains(view(start), "[Pause p]")
}
