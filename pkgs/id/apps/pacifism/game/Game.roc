import lib.Key
import lib.RocJson
import lib.Screen
import sprites.Sprites
import studio.App
import lib.RocText
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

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
#   - A quarter is won (phase = "won") by reaching its score goal before
#     dying. Enter/next/rematch then starts the next quarter: new seed,
#     higher goal, faster and more numerous chasers. "r"/restart replays
#     the same quarter and seed; "shepard"/"m" toggles herding mode.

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
    level : U64,
    notice : Str,
    format : Str,
    aspect : Str,
    scale : Str,
    refused_caps : List(Str),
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

ArenaDims : {
    w : I64,
    h : I64,
}

arena_dims : Str, Str -> ArenaDims
arena_dims = |aspect, scale| {
    base = match valid_aspect(aspect) {
        "9:16" => { w: 1800, h: 3200 }
        "16:9" => { w: 3200, h: 1800 }
        "1:1" => { w: 2400, h: 2400 }
        _ => { w: 3000, h: 2000 }
    }
    match valid_scale(scale) {
        "compact" => { w: base.w * 4 / 5, h: base.h * 4 / 5 }
        "large" => { w: base.w * 5 / 4, h: base.h * 5 / 4 }
        _ => base
    }
}

model_dims : Model -> ArenaDims
model_dims = |model| arena_dims(model.aspect, model.scale)

spawn_pad : I64
spawn_pad = 300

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

valid_aspect : Str -> Str
valid_aspect = |a|
    if a == "16:9" or a == "9:16" or a == "1:1" { a } else { "3:2" }

valid_scale : Str -> Str
valid_scale = |s|
    if s == "compact" or s == "large" { s } else { "standard" }

valid_format : Str -> Str
valid_format = |f|
    if f == "quarter" { "quarter" } else { "endless" }

spawn_opening_outside : U64, U64, ArenaDims -> { rng : U64, chasers : List(Chaser) }
spawn_opening_outside = |start_rng, count, dims|
    List.fold(
        List.repeat(0, count),
        { rng: start_rng, chasers: [] },
        |acc, _| {
            r1 = Rng.step(acc.rng)
            { rng: r1, chasers: List.append(acc.chasers, spawn_outside(r1, dims)) }
        },
    )

legacy_quarter_chasers : ArenaDims -> List(Chaser)
legacy_quarter_chasers = |dims|
    if dims.w == 3000 and dims.h == 2000 {
        [
            { x: 1700, y: 900 },
            { x: 1700, y: 1100 },
            { x: 1850, y: 1000 },
            { x: 1650, y: 1000 },
        ]
    } else {
        cx = dims.w / 2
        cy = dims.h / 2
        [
            { x: clamp_i64(cx + 200, 0, dims.w - step_size), y: clamp_i64(cy - 100, 0, dims.h - step_size) },
            { x: clamp_i64(cx + 200, 0, dims.w - step_size), y: clamp_i64(cy + 100, 0, dims.h - step_size) },
            { x: clamp_i64(cx + 350, 0, dims.w - step_size), y: cy },
            { x: clamp_i64(cx + 150, 0, dims.w - step_size), y: cy },
        ]
    }

init : U64 -> Model
init = |seed| {
    rng0 = if seed == 0 { 2685821657736338717 } else { seed }
    dims = arena_dims("3:2", "standard")
    opening = spawn_opening_outside(rng0, 4, dims)
    {
        seed: seed,
        rng: opening.rng,
        px: dims.w / 3,
        py: dims.h / 2,
        gates: [{ p1x: dims.w / 2, p1y: dims.h / 2 - 200, p2x: dims.w / 2, p2y: dims.h / 2 + 200 }],
        chasers: opening.chasers,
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
        level: 1,
        notice: "",
        format: "endless",
        aspect: "3:2",
        scale: "standard",
        refused_caps: [],
    }
}

# Quarter goal: the opening gate alone (2250) cannot clear quarter 1,
# so a win always takes at least a second threaded beam. Each later
# quarter asks for 2000 more. Level is clamped so a crafted checkpoint
# cannot ask for an unreachable goal or a negative chaser bonus.
clamp_level : U64 -> U64
clamp_level = |level| if level < 1 { 1 } else if level > 9 { 9 } else { level }

goal_score : U64 -> U64
goal_score = |level| 3000 + (clamp_level(level) - 1) * 2000

goal_left : Model -> U64
goal_left = |model|
    if model.score >= goal_score(model.level) { 0 } else { goal_score(model.level) - model.score }

help_text : Str
help_text = "Thread |, dodge o and *"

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
    Err(_) => { ..model, notice: "Pilot art unavailable" }
    Ok(current) => {
        choice = cycle(Sprites.variants(current), current.name)
        { ..model, skin_patch: "", pilot: Ok(Sprites.skin(current, choice)), notice: "Pilot changed" }
    }
}

cycle_theme : Model -> Model
cycle_theme = |model| {
    theme = cycle(Sprites.themes, model.theme)
    { ..model, theme: theme, notice: "Palette ${theme}" }
}

toggle_mode : Model -> Model
toggle_mode = |model|
    if model.mode == "shepard" {
        { ..model, mode: "pacifism", notice: "Pacifism: chasers hunt" }
    } else {
        { ..model, mode: "shepard", notice: "Shepard: chasers flee" }
    }

toggle_pause : Model -> Model
toggle_pause = |model|
    if model.paused {
        { ..model, paused: Bool.False, notice: "Resumed" }
    } else {
        { ..model, paused: Bool.True, notice: "Paused - p resumes" }
    }

cycle : List(Str), Str -> Str
cycle = |choices, current| {
    next = List.fold_with_index(choices, 0, |n, name, i| if name == current { i + 1 } else { n })
    List.get(choices, next) ?? (List.first(choices) ?? current)
}

# One run at a given seed/level, keeping the player's settings and viewport.
# Endless runs spawn opening chasers outside view so they drift in across the
# boundary; quarter runs preserve the legacy quarter opening.
start_run_with : Model, U64, U64, Str, Str, Str -> Model
start_run_with = |model, seed, level, format, aspect, scale| {
    fresh = init(seed)
    fmt = valid_format(format)
    asp = valid_aspect(aspect)
    scl = valid_scale(scale)
    dims = arena_dims(asp, scl)
    lvl = clamp_level(level)
    rng0 = if seed == 0 { 2685821657736338717 } else { seed }
    spawned = if fmt == "endless" {
        spawn_opening_outside(rng0, 4 + (lvl - 1), dims)
    } else {
        base_q = legacy_quarter_chasers(dims)
        far_x = clamp_i64(dims.w - 400, step_size, dims.w - step_size)
        extras = List.fold_with_index(
            List.repeat(0, lvl - 1),
            base_q,
            |acc, _, i| List.append(acc, { x: far_x, y: clamp_i64(300 + i.to_i64_wrap() * 200, 0, dims.h - step_size) }),
        )
        { rng: rng0, chasers: extras }
    }
    cx = dims.w / 2
    cy = dims.h / 2
    {
        ..fresh,
        rng: spawned.rng,
        px: dims.w / 3,
        py: cy,
        gates: [{ p1x: cx, p1y: cy - 200, p2x: cx, p2y: cy + 200 }],
        chasers: spawned.chasers,
        mode: model.mode,
        walls: model.walls,
        curve: model.curve,
        skin_patch: model.skin_patch,
        pilot: model.pilot,
        theme: model.theme,
        level: lvl,
        format: fmt,
        aspect: asp,
        scale: scl,
        refused_caps: model.refused_caps,
    }
}

start_run : Model, U64, U64 -> Model
start_run = |model, seed, level|
    start_run_with(model, seed, level, model.format, model.aspect, model.scale)

next_seed : U64 -> U64
next_seed = |s| if s == 18446744073709551615 { 1 } else { s + 1 }

# Explicit reset: rotate seed, reset level/score/multiplier/kills/ticks/paused.
restart : Model -> Model
restart = |model| start_run(model, next_seed(model.seed), 1)

# Replay the exact same quarter/seed/level for reproducible practice.
replay_quarter : Model -> Model
replay_quarter = |model| start_run(model, model.seed, model.level)

# Next/rematch escalates instead of replaying: fresh seed, one quarter
# up (higher goal, extra opening chaser, faster spawns and chasers in
# tick). At the level cap the seed still rotates.
next_run : Model -> Model
next_run = |model| start_run(model, next_seed(model.seed), clamp_level(model.level) + 1)

danger : Model -> Bool
danger = |model|
    model.phase == "playing" and List.any(model.chasers, |c| {
        dx = c.x - model.px
        dy = c.y - model.py
        dx * dx + dy * dy <= 300 * 300
    })

# Lethal posts warn before they kill; safe walls need no warning.
near_post : Model -> Bool
near_post = |model|
    model.phase == "playing" and model.walls == "classic" and List.any(model.gates, |g|
        (abs_i64(model.px - g.p1x) <= 150 and abs_i64(model.py - g.p1y) <= 150)
        or (abs_i64(model.px - g.p2x) <= 150 and abs_i64(model.py - g.p2y) <= 150))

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
        cap_res = if pid == 0 {
            OptionalCap.handle_cap_event(model.refused_caps, ev)
        } else {
            { refused_caps: model.refused_caps, notice: "", handled: Bool.False }
        }
        if cap_res.handled {
            { ..model, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != model.refused_caps {
                { ..model, refused_caps: cap_res.refused_caps }
            } else {
                model
            }
            bytes = Str.to_utf8(ev)
            match RocJson.decode(Str.from_utf8_lossy(bytes)) {
                Ok(event) =>
                    if RocJson.get_string_or(event, "v", "") == "IDSP1" {
                        install_skin(m0, Str.from_utf8_lossy(bytes))
                    } else if pid == 1 and start_action(event) {
                        # A rule change always begins a run. Never change collision
                        # behaviour under a pilot with points already on the board.
                        rule = RocJson.get_string_or(event, "walls", "")
                        curve = match RocJson.get(event, "curve") {
                            Err(_) => "legacy"
                            Ok(RocJson.String(name)) => name
                            Ok(_) => ""
                        }
                        raw_format = RocJson.get_string_or(event, "format", "endless")
                        raw_aspect = RocJson.get_string_or(event, "aspect", m0.aspect)
                        raw_scale = RocJson.get_string_or(event, "scale", m0.scale)
                        keep_seed = RocJson.get_bool_or(event, "replay", Bool.False)
                        if (rule == "classic" or rule == "safe") and (curve == "legacy" or curve == "ramp-v1") {
                            seed_to_use = if keep_seed { m0.seed } else { next_seed(m0.seed) }
                            lvl_to_use = if keep_seed { m0.level } else { 1 }
                            fresh = start_run_with(m0, seed_to_use, lvl_to_use, raw_format, raw_aspect, raw_scale)
                            {
                                ..fresh,
                                walls: rule,
                                curve: curve,
                            }
                        } else { m0 }
                    } else if pid == 0 and RocJson.get_string_or(event, "cap", "") == "time.tick" {
                        tick(m0)
                    } else if pid == 1 and RocJson.get_string_or(event, "cap", "") == "steer" {
                        steer(m0, i64_field(event, "dx", steer_limit + 1), i64_field(event, "dy", steer_limit + 1))
                    } else {
                        m0
                    }
                Err(_) => m0
            }
        }
    } else { handle_input(model, ev) }
}

# Every alias canonicalises to one action, in any common casing.
# Exact words are handled here (so restart/next/pause also work while
# paused or after the run ends); anything else is a key sequence.
is_alias : Str, List(Str) -> Bool
is_alias = |word, aliases| List.any(aliases, |alias| alias == word)

handle_input : Model, Str -> Model
handle_input = |model, ev| {
    trimmed = RocText.trim(ev)
    if is_alias(trimmed, ["h", "H", "help", "Help", "HELP", "hint", "Hint", "HINT", "?"]) {
        { ..model, notice: help_text }
    } else if is_alias(trimmed, ["m", "M", "mode", "Mode", "MODE", "toggle", "Toggle"]) {
        toggle_mode(model)
    } else if is_alias(trimmed, ["shepard", "Shepard", "SHEPARD", "herd", "Herd", "HERD"]) {
        { ..model, mode: "shepard", notice: "Shepard: chasers flee" }
    } else if is_alias(trimmed, ["pacifism", "Pacifism", "PACIFISM", "pacifist", "Pacifist"]) {
        { ..model, mode: "pacifism", notice: "Pacifism: chasers hunt" }
    } else if is_alias(trimmed, ["c", "C", "pilot", "Pilot", "PILOT", "skin", "Skin"]) {
        change_pilot(model)
    } else if is_alias(trimmed, ["v", "V", "theme", "Theme", "THEME", "palette", "Palette", "PALETTE"]) {
        cycle_theme(model)
    } else if is_alias(trimmed, ["replay", "Replay", "REPLAY", "replay_quarter"]) {
        replay_quarter(model)
    } else if is_alias(trimmed, ["r", "R", "restart", "Restart", "RESTART", "reset", "Reset", "RESET"]) {
        restart(model)
    } else if is_alias(trimmed, ["n", "N", "next", "Next", "NEXT", "rematch", "Rematch", "REMATCH", "again", "Again", "AGAIN"]) {
        next_run(model)
    } else if is_alias(trimmed, ["enter", "Enter", "ENTER", "continue", "Continue", "CONTINUE"]) {
        # Enter advances a finished run; while playing, show a format-appropriate notice.
        if model.phase == "playing" {
            if model.format == "endless" {
                { ..model, notice: "Endless mode - survive! (r resets)" }
            } else {
                { ..model, notice: "Reach the goal, then Enter" }
            }
        } else { next_run(model) }
    } else if is_alias(trimmed, ["p", "P", "pause", "Pause", "PAUSE", "resume", "Resume", "RESUME"]) {
        if model.phase == "playing" { toggle_pause(model) } else { { ..model, notice: "Run over - Enter or r" } }
    } else if is_alias(trimmed, ["up", "Up", "UP", "north", "North", "NORTH"]) {
        apply_key(model, Up)
    } else if is_alias(trimmed, ["down", "Down", "DOWN", "south", "South", "SOUTH"]) {
        apply_key(model, Down)
    } else if is_alias(trimmed, ["left", "Left", "LEFT", "west", "West", "WEST"]) {
        apply_key(model, Left)
    } else if is_alias(trimmed, ["right", "Right", "RIGHT", "east", "East", "EAST"]) {
        apply_key(model, Right)
    } else {
        List.fold(Key.parse(trimmed), model, apply_key)
    }
}

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.paused and model.phase == "playing" {
        # Flight is frozen, but every button the paused footer shows
        # (and the cosmetic keys) still works; movement stays a no-op.
        match key {
            Char("p") | Char("P") => toggle_pause(model)
            Char("r") | Char("R") => restart(model)
            Char("n") | Char("N") => next_run(model)
            Char("c") | Char("C") => change_pilot(model)
            Char("v") | Char("V") => cycle_theme(model)
            Char("m") | Char("M") => toggle_mode(model)
            Char("h") | Char("H") => { ..model, notice: help_text }
            _ => model
        }
    } else if model.phase != "playing" {
        # Enter/next/rematch escalates to the next quarter; r replays.
        match key {
            Enter | Char("n") | Char("N") => next_run(model)
            Char("r") | Char("R") => restart(model)
            Char("c") | Char("C") => change_pilot(model)
            Char("v") | Char("V") => cycle_theme(model)
            Char("m") | Char("M") => toggle_mode(model)
            Char("h") | Char("H") => { ..model, notice: help_text }
            _ => { ..model, notice: "Run over - Enter or r" }
        }
    } else {
        # Keyboard flight resolves contact at once, like the stick:
        # a gate scores and a post or chaser kills on the press,
        # not up to a tick later. A plain move clears the last notice;
        # contact replaces it when something happens.
        dims = model_dims(model)
        match key {
            Up | Char("w") | Char("W") => contact({ ..model, notice: "", py: clamp_i64(model.py - step_size, 0, dims.h - step_size) })
            Down | Char("s") | Char("S") => contact({ ..model, notice: "", py: clamp_i64(model.py + step_size, 0, dims.h - step_size) })
            Left | Char("a") | Char("A") => contact({ ..model, notice: "", px: clamp_i64(model.px - step_size, 0, dims.w - step_size) })
            Right | Char("d") | Char("D") => contact({ ..model, notice: "", px: clamp_i64(model.px + step_size, 0, dims.w - step_size) })
            Char("r") | Char("R") => restart(model)
            Char("n") | Char("N") => next_run(model)
            Char("p") | Char("P") => toggle_pause(model)
            Char("c") | Char("C") => change_pilot(model)
            Char("v") | Char("V") => cycle_theme(model)
            Char("m") | Char("M") => toggle_mode(model)
            Char("h") | Char("H") => { ..model, notice: help_text }
            Enter =>
                if model.format == "endless" {
                    { ..model, notice: "Endless mode - survive! (r resets)" }
                } else {
                    { ..model, notice: "Reach the goal, then Enter" }
                }
            _ => { ..model, notice: "No such button - press h" }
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
        dims = model_dims(model)
        contact({
            ..model,
            px: clamp_i64(model.px + dx, 0, dims.w - step_size),
            py: clamp_i64(model.py + dy, 0, dims.h - step_size),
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
    if hit_chaser {
        { ..model, phase: "lost", notice: "Caught by a chaser!" }
    } else if hit_post and model.walls == "classic" {
        { ..model, phase: "lost", notice: "Hit a lethal post!" }
    } else {
        scored = resolve_gates(model)
        # Hazards above outrank the goal: dying on the winning press
        # is still a loss. In endless mode, never terminate with "won";
        # escalate level smoothly with score instead.
        if scored.format == "quarter" and scored.score >= goal_score(scored.level) {
            { ..scored, phase: "won", notice: "Quarter clear!" }
        } else if scored.format == "endless" {
            next_lvl = 1 + scored.score / 5000
            if next_lvl > scored.level {
                { ..scored, level: next_lvl, notice: "Wave ${next_lvl.to_str()}!" }
            } else {
                scored
            }
        } else {
            scored
        }
    }
}

spawn_outside : U64, ArenaDims -> Chaser
spawn_outside = |r, dims| {
    side = r % 4
    cols = (dims.w / 100 + 1).to_u64_wrap()
    rows = (dims.h / 100 + 1).to_u64_wrap()
    span_x = ((r / 4) % cols).to_i64_wrap() * 100
    span_y = ((r / 4) % rows).to_i64_wrap() * 100
    if side == 0 {
        { x: 0 - spawn_pad, y: clamp_i64(span_y, 0, dims.h) }
    } else if side == 1 {
        { x: dims.w + spawn_pad, y: clamp_i64(span_y, 0, dims.h) }
    } else if side == 2 {
        { x: clamp_i64(span_x, 0, dims.w), y: 0 - spawn_pad }
    } else {
        { x: clamp_i64(span_x, 0, dims.w), y: dims.h + spawn_pad }
    }
}

tick : Model -> Model
tick = |model|
    if model.phase != "playing" or model.paused {
        model
    } else {
        after_gates = contact(model)
        if after_gates.phase != "playing" {
            { ..after_gates, ticks: after_gates.ticks + 1 }
        } else {
            dims = model_dims(after_gates)
            next_ticks = after_gates.ticks + 1
            is_endless = after_gates.format == "endless"
            level = if is_endless { after_gates.level } else { clamp_level(after_gates.level) }
            ramp_bonus = if is_endless { (next_ticks / 240).to_i64_wrap() } else { 0 }
            raw_speed = chaser_speed(after_gates.curve, next_ticks) + (level - 1).to_i64_wrap() * 3 + ramp_bonus
            speed = if is_endless and raw_speed > 58 { 58 } else { raw_speed }
            moved_chasers = List.map(after_gates.chasers, |c| move_chaser(c, after_gates.px, after_gates.py, after_gates.mode, speed, dims))
            r1 = Rng.step(after_gates.rng)
            base_delay = spawn_delay(after_gates.curve, next_ticks)
            delay = if level >= 4 or (is_endless and next_ticks > 360) { 2 } else if level >= 2 and base_delay > 3 { base_delay - 1 } else { base_delay }
            max_chasers = if is_endless {
                cap = 15 + level + next_ticks / 120
                if cap > 48 { 48 } else { cap }
            } else {
                15 + level
            }
            spawned =
                if next_ticks % delay == 0 and List.len(moved_chasers) < max_chasers {
                    List.append(moved_chasers, spawn_outside(r1, dims))
                } else {
                    moved_chasers
                }
            notice = if List.len(spawned) > List.len(moved_chasers) { "New chaser inbound!" } else { after_gates.notice }
            { ..after_gates, rng: r1, chasers: spawned, ticks: next_ticks, notice: notice }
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
resolve_gates = |model| {
    dims = model_dims(model)
    gx_span = if dims.w > 800 { ((dims.w - 800) / 100).to_u64_wrap() } else { 1 }
    gy_span = if dims.h > 800 { ((dims.h - 800) / 100).to_u64_wrap() } else { 1 }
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
                gx = 400 + ((r1 % gx_span) * 100).to_i64_wrap()
                gy = 400 + ((r2 % gy_span) * 100).to_i64_wrap()
                next_gate = { p1x: gx, p1y: gy - 200, p2x: gx, p2y: gy + 200 }
                {
                    ..acc,
                    rng: r2,
                    gates: List.append(acc.gates, next_gate),
                    chasers: survivors,
                    kills: acc.kills + blasted,
                    multiplier: new_mult,
                    score: acc.score + points,
                    notice: if blasted == 0 {
                        "Gate +${points.to_str()}! no blast"
                    } else {
                        "Gate +${points.to_str()}! ${blasted.to_str()} blasted"
                    },
                }
            } else {
                { ..acc, gates: List.append(acc.gates, g) }
            },
    )
}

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

# Smooth fixed-point vector pursuit allowing chasers to drift in from outside
# the visible arena margin [-spawn_pad, dims.w + spawn_pad].
move_chaser : Chaser, I64, I64, Str, I64, ArenaDims -> Chaser
move_chaser = |c, px, py, mode, speed, dims| {
    dx = px - c.x
    dy = py - c.y
    dist_sq = dx * dx + dy * dy
    dir_sign =
        if mode == "shepard" and dist_sq < 400 * 400 {
            -1
        } else {
            1
        }
    len = isqrt(dist_sq)
    sx = if len > 0 { dx * speed * dir_sign / len } else { 0 }
    sy = if len > 0 { dy * speed * dir_sign / len } else { 0 }
    {
        x: clamp_i64(c.x + sx, 0 - spawn_pad, dims.w + spawn_pad),
        y: clamp_i64(c.y + sy, 0 - spawn_pad, dims.h + spawn_pad),
    }
}

# --- fixed-point helpers ---------------------------------------------------

isqrt_loop : I64, I64 -> I64
isqrt_loop = |n, g| {
    next = (g + n / g) / 2
    if next >= g { g } else { isqrt_loop(n, next) }
}

isqrt : I64 -> I64
isqrt = |n|
    if n <= 0 { 0 }
    else if n < 4 { 1 }
    else { isqrt_loop(n, n / 2) }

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
    dims = model_dims(model)
    beside = width >= 68
    below = !beside and height >= 40
    cols = if beside { 68 } else { 40 }
    rows = if below { 40 } else { 22 }
    title = if model.mode == "shepard" { "SHEPARD" } else { "PACIFISM" }
    hud = if model.format == "endless" {
        "W${model.level.to_str()} ${title} ${model.score.to_str()} x${model.multiplier.to_str()} K${model.kills.to_str()}"
    } else {
        "Q${clamp_level(model.level).to_str()} ${title} ${model.score.to_str()}/${goal_score(model.level).to_str()} x${model.multiplier.to_str()} K${model.kills.to_str()}"
    }
    to_col = |x| clamp_i64(x * 30 / dims.w, 0, 29).to_u64_wrap()
    to_row = |y| 1 + clamp_i64(y * 20 / dims.h, 0, 19).to_u64_wrap()
    s0 = Screen.put_text(Screen.new(cols, rows), 0, 0, hud, { fg: 51, bg: 0, bold: Bool.True })
    post_color = if model.walls == "safe" { 51 } else { 196 }
    s1 = List.fold(model.gates, s0, |scr, g| {
        p1x = to_col(g.p1x)
        p1y = to_row(g.p1y)
        p2x = to_col(g.p2x)
        p2y = to_row(g.p2y)
        cx = to_col((g.p1x + g.p2x) / 2)
        cy = to_row((g.p1y + g.p2y) / 2)
        with_beam = Screen.put_text(scr, cx, cy, "|", { fg: 226, bg: 0, bold: Bool.True })
        with_p1 = Screen.put_text(with_beam, p1x, p1y, "o", { fg: post_color, bg: 0, bold: Bool.True })
        Screen.put_text(with_p1, p2x, p2y, "o", { fg: post_color, bg: 0, bold: Bool.True })
    })
    s2 = List.fold(model.chasers, s1, |scr, c| {
        if c.x >= 0 and c.x < dims.w and c.y >= 0 and c.y < dims.h {
            cx = to_col(c.x)
            cy = to_row(c.y)
            Screen.put_text(scr, cx, cy, "*", { fg: 201, bg: 0, bold: Bool.False })
        } else {
            scr
        }
    })
    px_col = to_col(model.px)
    py_row = to_row(model.py)
    s3 = Screen.put_text(s2, px_col, py_row, "@", { fg: 46, bg: 0, bold: Bool.True })
    foot = if model.phase == "won" { "QUARTER CLEAR! [Enter] next [Restart r]" }
        else if model.phase == "lost" { "GAME OVER [Enter] rematch [Restart r]" }
        else if model.paused { "PAUSED [Pause p] [Next n] [Restart r]" }
        else if danger(model) { "DANGER! [^ w][< a][v s][> d] [Pause p]" }
        else if near_post(model) { "Near post! [^ w][< a][v s][> d]" }
        else if List.len(model.chasers) >= 12 { "SWARM ${List.len(model.chasers).to_str()} chasers! [Pause p] [Next n]" }
        else if model.notice != "" { "${model.notice} [p] [n] [r]" }
        else { "[^ w][< a][v s][> d] [Pause p] [Next n]" }
    board = Screen.put_text(side_strip(s3, model), 0, 21, foot, plain)
    if beside {
        Screen.render_json(crew_panel(board, model, 40, 2))
    } else if below {
        Screen.render_json(crew_panel(board, model, 6, 22))
    } else {
        Screen.render_json(board)
    }
}

# The arena is 30 columns wide on a 40-column board, so columns 31-39
# are free in every layout: live status, every button, and the hint stay
# on screen even when the footer is carrying a warning or a notice.
side_strip : Screen, Model -> Screen
side_strip = |board, model| {
    warn = if danger(model) { "DANGER!" }
        else if near_post(model) { "POST!" }
        else if List.len(model.chasers) >= 12 { "SWARM!" }
        else { "" }
    s0 = if model.format == "endless" {
        Screen.put_text(board, 31, 1, "WAVE", plain)
    } else {
        Screen.put_text(board, 31, 1, "GOAL", plain)
    }
    s1 = if model.format == "endless" {
        Screen.put_text(s0, 31, 2, model.level.to_str(), { fg: 226, bg: 0, bold: Bool.True })
    } else {
        Screen.put_text(s0, 31, 2, goal_score(model.level).to_str(), { fg: 226, bg: 0, bold: Bool.True })
    }
    s2 = if model.format == "endless" {
        Screen.put_text(s1, 31, 3, "SCORE", plain)
    } else {
        Screen.put_text(s1, 31, 3, "LEFT", plain)
    }
    s3 = if model.format == "endless" {
        Screen.put_text(s2, 31, 4, model.score.to_str(), { fg: 226, bg: 0, bold: Bool.True })
    } else {
        Screen.put_text(s2, 31, 4, goal_left(model).to_str(), { fg: 226, bg: 0, bold: Bool.True })
    }
    s4 = Screen.put_text(s3, 31, 5, "* x${List.len(model.chasers).to_str()}", plain)
    s5 = Screen.put_text(s4, 31, 6, warn, { fg: 196, bg: 0, bold: Bool.True })
    s6 = Screen.put_text(s5, 31, 7, "[wasd]", plain)
    s7 = Screen.put_text(s6, 31, 8, "[p] pause", plain)
    s8 = Screen.put_text(s7, 31, 9, "[n] next", plain)
    s9 = Screen.put_text(s8, 31, 10, "[r] reset", plain)
    s10 = Screen.put_text(s9, 31, 11, "[h] hint", plain)
    s11 = Screen.put_text(s10, 31, 12, "[m] mode", plain)
    s12 = Screen.put_text(s11, 31, 13, "[c] pilot", plain)
    s13 = Screen.put_text(s12, 31, 14, "[v] theme", plain)
    s14 = Screen.put_text(s13, 31, 15, "Controls:", plain)
    s15 = Screen.put_text(s14, 31, 16, "HINT", plain)
    s16 = Screen.put_text(s15, 31, 17, "thread |", plain)
    s17 = Screen.put_text(s16, 31, 18, "dodge o/*", plain)
    if model.format == "endless" {
        Screen.put_text(s17, 31, 19, "survive!", plain)
    } else {
        Screen.put_text(s17, 31, 19, "hit goal", plain)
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
            themed = Screen.put_text(label, x + 2, y + 15, "[V] palette / ${model.theme}", plain)
            # y + 17 is the panel's bottom border; one free row only.
            default_status = if model.format == "endless" {
                "Wave ${model.level.to_str()} score ${model.score.to_str()}"
            } else {
                "Q${clamp_level(model.level).to_str()} goal ${model.score.to_str()}/${goal_score(model.level).to_str()}"
            }
            status = if model.notice != "" { model.notice } else { default_status }
            Screen.put_text(themed, x + 2, y + 16, status, plain)
        }
    }
}

# --- records, wants, snapshot ----------------------------------------------

records : Model -> Str
records = |m| {
    diff = if m.format == "endless" { "endless" } else { "normal" }
    cohort = Cohort.make_cohort(diff, m.aspect, m.scale)
    Cohort.inject_fields_json(id_raw_records(m), cohort)
}

id_raw_records : Model -> Str
id_raw_records = |model| {
    dims = model_dims(model)
    outcome = if model.phase == "lost" { "game_over" } else if model.phase == "won" { "won" } else { "in_progress" }
    rule_label = if model.walls == "safe" { " · Safe walls" } else { "" }
    initial = [
        { key: "action", value: RocJson.String("pacifism.start") },
        { key: "walls", value: RocJson.String(model.walls) },
        { key: "aspect", value: RocJson.String(model.aspect) },
        { key: "scale", value: RocJson.String(model.scale) },
        { key: "format", value: RocJson.String(model.format) },
    ]
    run_initial = if model.curve == "ramp-v1" {
        List.append(initial, { key: "curve", value: RocJson.String(model.curve) })
    } else { initial }
    summary_text = if model.format == "endless" {
        "Pacifism(${model.mode}) W${model.level.to_str()} score ${model.score.to_str()} x${model.multiplier.to_str()} kills=${model.kills.to_str()}${rule_label}"
    } else {
        "Pacifism(${model.mode}) Q${clamp_level(model.level).to_str()} score ${model.score.to_str()}/${goal_score(model.level).to_str()} x${model.multiplier.to_str()} kills=${model.kills.to_str()}${rule_label}"
    }
    encode_or_crash(
        RocJson.Object([
            # Keep U64 seeds lossless even when a JavaScript host parses the JSON.
            { key: "seed", value: RocJson.String(model.seed.to_str()) },
            { key: "initial", value: RocJson.Object(run_initial) },
            { key: "arena_w", value: RocJson.Number(dims.w.to_str()) },
            { key: "arena_h", value: RocJson.Number(dims.h.to_str()) },
            { key: "spawn_pad", value: RocJson.Number(spawn_pad.to_str()) },
            { key: "aspect", value: RocJson.String(model.aspect) },
            { key: "scale", value: RocJson.String(model.scale) },
            { key: "format", value: RocJson.String(model.format) },
            { key: "px", value: RocJson.Number(model.px.to_str()) },
            { key: "py", value: RocJson.Number(model.py.to_str()) },
            { key: "mode", value: RocJson.String(model.mode) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "multiplier", value: RocJson.Number(model.multiplier.to_str()) },
            { key: "kills", value: RocJson.Number(model.kills.to_str()) },
            { key: "level", value: RocJson.Number((if model.format == "endless" { model.level } else { clamp_level(model.level) }).to_str()) },
            { key: "goal", value: RocJson.Number(goal_score(model.level).to_str()) },
            { key: "goal_left", value: RocJson.Number(goal_left(model).to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "paused", value: RocJson.Bool(model.paused) },
            { key: "danger", value: RocJson.Bool(danger(model)) },
            { key: "near_post", value: RocJson.Bool(near_post(model)) },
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
                    { key: "summary", value: RocJson.String(summary_text) },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |m| OptionalCap.guard_optional_wants(m.refused_caps, "time.tick", id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| if model.paused or model.phase != "playing" {
    "{}"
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
    # Quarter 1 with no notice is the legacy checkpoint, byte-identical.
    with_level = if (if model.format == "endless" { model.level } else { clamp_level(model.level) }) > 1 {
        List.append(with_pause, { key: "level", value: RocJson.Number(model.level.to_str()) })
    } else { with_pause }
    with_notice = if model.notice != "" {
        List.append(with_level, { key: "notice", value: RocJson.String(model.notice) })
    } else { with_level }
    with_format = if model.format == "endless" {
        List.append(with_notice, { key: "format", value: RocJson.String(model.format) })
    } else { with_notice }
    with_aspect = if model.aspect != "3:2" {
        List.append(with_format, { key: "aspect", value: RocJson.String(model.aspect) })
    } else { with_format }
    with_scale = if model.scale != "standard" {
        List.append(with_aspect, { key: "scale", value: RocJson.String(model.scale) })
    } else { with_aspect }
    encode_or_crash(RocJson.Object(with_scale))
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
                phase = if raw_phase == "lost" { "lost" } else if raw_phase == "won" { "won" } else { "playing" }
                raw_format = RocJson.get_string_or(doc, "format", "quarter")
                format = if raw_format == "endless" { "endless" } else { "quarter" }
                aspect = valid_aspect(RocJson.get_string_or(doc, "aspect", "3:2"))
                scale = valid_scale(RocJson.get_string_or(doc, "scale", "standard"))
                dims = arena_dims(aspect, scale)
                # Legacy checkpoints have neither field: quarter 1, no notice.
                raw_notice = RocJson.get_string_or(doc, "notice", "")
                notice = if Str.count_utf8_bytes(raw_notice) <= 96 { raw_notice } else { "" }
                gates = List.fold(RocJson.get_array_or(doc, "gates", []), [], |acc, item|
                    match parse_gate(item, dims) {
                        Ok(g) => List.append(acc, g)
                        Err(_) => acc
                    })
                chasers = List.fold(RocJson.get_array_or(doc, "chasers", []), [], |acc, item|
                    match parse_chaser(item, dims) {
                        Ok(c) => List.append(acc, c)
                        Err(_) => acc
                    })
                raw_level = u64_field(doc, "level", 1)
                restored = {
                    skin_patch: "",
                    seed: u64_field(doc, "seed", fresh.seed),
                    rng: u64_field(doc, "rng", fresh.rng),
                    px: clamp_i64(i64_field(doc, "px", dims.w / 3), 0, dims.w - step_size),
                    py: clamp_i64(i64_field(doc, "py", dims.h / 2), 0, dims.h - step_size),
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
                    level: if format == "endless" { (if raw_level < 1 { 1 } else { raw_level }) } else { clamp_level(raw_level) },
                    notice: notice,
                    format: format,
                    aspect: aspect,
                    scale: scale,
                    refused_caps: [],
                }
                install_skin(restored, RocJson.get_string_or(doc, "skin_patch", ""))
            }
    }

parse_gate : RocJson, ArenaDims -> Try(Gate, {})
parse_gate = |item, dims|
    match RocJson.as_array(item) {
        Err(_) => Err({})
        Ok(arr) =>
            if List.len(arr) < 4 {
                Err({})
            } else {
                Ok({
                    p1x: clamp_i64(parse_i64(List.get(arr, 0) ?? RocJson.Null, dims.w / 2), 0, dims.w),
                    p1y: clamp_i64(parse_i64(List.get(arr, 1) ?? RocJson.Null, dims.h / 2 - 200), 0, dims.h),
                    p2x: clamp_i64(parse_i64(List.get(arr, 2) ?? RocJson.Null, dims.w / 2), 0, dims.w),
                    p2y: clamp_i64(parse_i64(List.get(arr, 3) ?? RocJson.Null, dims.h / 2 + 200), 0, dims.h),
                })
            }
    }

parse_chaser : RocJson, ArenaDims -> Try(Chaser, {})
parse_chaser = |item, dims|
    match RocJson.as_array(item) {
        Err(_) => Err({})
        Ok(arr) =>
            if List.len(arr) < 2 {
                Err({})
            } else {
                Ok({
                    x: clamp_i64(parse_i64(List.get(arr, 0) ?? RocJson.Null, 0), 0 - spawn_pad, dims.w + spawn_pad),
                    y: clamp_i64(parse_i64(List.get(arr, 1) ?? RocJson.Null, 0), 0 - spawn_pad, dims.h + spawn_pad),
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

quarter_init = |seed| start_run_with(init(seed), seed, 1, "quarter", "3:2", "standard")

p_gate = update(
    List.fold(List.repeat("d", 5), quarter_init(888), |m, k| update(m, 1, k)),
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

# Oracle: the first gate clears four pursuers in quarter mode. The same approach aligned
# with the upper post ends the flight. Neither action spends a tick.
expect {
    start = quarter_init(888)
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
    rule = "{\"action\":\"pacifism.start\",\"walls\":\"safe\",\"format\":\"quarter\",\"replay\":true}"
    base = quarter_init(888)
    safe = update(base, 1, rule)
    at_post = { ..safe, px: 1500, py: 800 }
    at_chaser = { ..safe, px: 1700, py: 900 }
    scored = tick({ ..safe, px: 1500 })
    safe.walls == "safe" and safe.rng == base.rng
    and contact(at_post).phase == "playing" and contact(at_post).score == 0
    and contact(at_chaser).phase == "lost"
    and scored.score == p_gate.score and scored.kills == p_gate.kills
    and restore(snapshot(scored)) == scored
    and update(scored, 1, "replay") == safe
    and update(scored, 1, "restart").seed == 889
    and update(p_gate, 1, rule) == safe
    and update(base, 1, "{\"action\":null,\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == base
    and update(base, 1, "{\"action\":\"\",\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == base
    and update(base, 0, rule) == base
    and update(base, 1, "{\"cap\":\"pacifism.start\",\"walls\":\"safe\",\"format\":\"quarter\",\"replay\":true}") == safe
    and update(base, 1, "{\"action\":\"unknown\",\"cap\":\"pacifism.start\",\"walls\":\"safe\"}") == base
    and update(scored, 1, "{\"cap\":\"pacifism.start\",\"walls\":\"unknown\"}") == scored
    and update(scored, 1, "{\"cap\":\"pacifism.start\",\"walls\":\"classic\",\"format\":\"quarter\",\"replay\":true}") == base
}

# Replay profile stays with the checkpoint, not the current browser default.
expect {
    initial = quarter_init(888)
    gentle = update(initial, 1, "{\"action\":\"pacifism.start\",\"walls\":\"safe\",\"curve\":\"ramp-v1\",\"format\":\"quarter\",\"replay\":true}")
    early = tick(gentle)
    legacy_early = tick(initial)
    lead = List.first(early.chasers) ?? { x: 0, y: 0 }
    legacy_lead = List.first(legacy_early.chasers) ?? { x: 0, y: 0 }
    gentle.curve == "ramp-v1" and gentle.walls == "safe"
    and lead.x == 1687 and legacy_lead.x == 1666
    and Str.contains(records(gentle), "ramp-v1")
    and restore(snapshot(gentle)) == gentle
    and update(gentle, 1, "replay") == gentle
    and update(gentle, 1, "restart").seed == 889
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
    start = quarter_init(888)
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

# Arcade quarter (legacy format) & endless mode:
# In legacy quarter format, goal clears the quarter; replay preserves seed/level.
# In endless mode (default), clearing goal advances wave without phase="won",
# explicit restart rotates seed and resets level to 1, unpaused.
expect {
    start = init(888)
    q_start = quarter_init(888)
    dims = model_dims(q_start)
    gated = List.fold(List.repeat("d", 5), q_start, |m, k| update(m, 1, k))
    won = List.fold(List.repeat("d", 5), { ..q_start, score: 1000 }, |m, k| update(m, 1, k))
    endless_high = List.fold(List.repeat("d", 5), { ..start, chasers: legacy_quarter_chasers(dims), score: 4000 }, |m, k| update(m, 1, k))
    rematch = update(q_start, 1, "Rematch")
    quarter2 = update(won, 1, "enter")
    replay = update(won, 1, "replay")
    reset = update(rematch, 1, "restart")
    legacy = restore("{\"v\":1,\"seed\":888,\"rng\":888,\"px\":1000,\"py\":1000,\"gates\":[],\"chasers\":[],\"mode\":\"pacifism\",\"phase\":\"playing\",\"score\":5000,\"multiplier\":1,\"kills\":0,\"ticks\":0,\"pilot\":\"hero/pilot\",\"skin_patch\":\"\",\"theme\":\"grove\"}")
    fast = tick({ ..rematch, gates: [], chasers: [{ x: 1700, y: 900 }] })
    lead = List.first(fast.chasers) ?? { x: 0, y: 0 }
    spawn2 = tick({ ..rematch, gates: [], chasers: [], ticks: 2 })
    spawned_c = List.first(spawn2.chasers) ?? { x: 1500, y: 1000 }
    outside = spawned_c.x < 0 or spawned_c.x > dims.w or spawned_c.y < 0 or spawned_c.y > dims.h
    gated.phase == "playing" and goal_left(gated) == 750 and Str.contains(gated.notice, "Gate +2250")
    and won.phase == "won" and won.score == 3250 and goal_left(won) == 0
    and Str.contains(view(won), "QUARTER CLEAR") and Str.contains(view(won), "[Enter]")
    and Str.contains(records(won), "3000")
    and endless_high.phase == "playing" and endless_high.level >= 2
    and rematch.seed == 889 and rematch.level == 2 and goal_score(rematch.level) == 5000
    and List.len(rematch.chasers) == 5
    and quarter2.level == 2 and quarter2.seed == 889 and quarter2.score == 0
    and replay.level == 1 and replay.seed == 888 and replay.phase == "playing"
    and reset.level == 1 and reset.seed == 890 and !reset.paused and reset.score == 0 and reset.kills == 0
    and update(rematch, 1, "replay").level == 2
    and List.len(update(rematch, 1, "replay").chasers) == 5
    and update(rematch, 1, "next").level == 3
    and List.len(update(rematch, 1, "next").chasers) == 6
    and lead.x == 1663
    and spawn2.ticks == 3 and List.len(spawn2.chasers) == 1 and outside
    and spawn2.notice == "New chaser inbound!"
    and legacy.level == 1 and legacy.notice == "" and legacy.phase == "playing"
    and legacy.format == "quarter"
    and legacy.score == 5000 and contact(legacy).phase == "won"
    and !Str.contains(snapshot(start), "level") and !Str.contains(snapshot(start), "notice")
    and restore(snapshot(rematch)) == rematch and restore(snapshot(won)) == won
    and restore(snapshot(gated)) == gated
}

# Discrete aspect ratio & scale derive dynamic fixed-point arena_dims and persist.
expect {
    base = init(888)
    portrait_std = update(base, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"9:16\",\"scale\":\"standard\"}")
    portrait_compact = update(base, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"9:16\",\"scale\":\"compact\"}")
    portrait_large = update(base, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"9:16\",\"scale\":\"large\"}")
    wide_16_9 = update(base, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"16:9\",\"scale\":\"standard\"}")
    sq_1_1 = update(base, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"1:1\",\"scale\":\"standard\"}")
    d_base = arena_dims("3:2", "standard")
    d_p_std = model_dims(portrait_std)
    d_p_cmp = model_dims(portrait_compact)
    d_p_lrg = model_dims(portrait_large)
    d_16_9 = model_dims(wide_16_9)
    d_1_1 = model_dims(sq_1_1)
    d_base.w == 3000 and d_base.h == 2000
    and d_p_std.w == 1800 and d_p_std.h == 3200
    and d_p_cmp.w == 1440 and d_p_cmp.h == 2560
    and d_p_lrg.w == 2250 and d_p_lrg.h == 4000
    and d_16_9.w == 3200 and d_16_9.h == 1800
    and d_1_1.w == 2400 and d_1_1.h == 2400
    and portrait_large.aspect == "9:16" and portrait_large.scale == "large" and portrait_large.format == "endless"
    and portrait_large.seed == 889 and portrait_large.level == 1 and !portrait_large.paused
    and Str.contains(records(portrait_std), "\"arena_w\":1800")
    and Str.contains(records(portrait_std), "\"arena_h\":3200")
    and Str.contains(records(portrait_large), "\"arena_w\":2250")
    and Str.contains(records(portrait_large), "\"arena_h\":4000")
    and restore(snapshot(portrait_large)) == portrait_large
    and !Str.contains(snapshot(base), "aspect") and !Str.contains(snapshot(base), "scale")
}

# Oracle (R4.27): Endless opening chasers spawn strictly outside the arena boundary
# and drift inward toward the player on ticks.
expect {
    endless0 = init(888)
    dims0 = model_dims(endless0)
    is_out = |c, d| c.x < 0 or c.x > d.w or c.y < 0 or c.y > d.h
    all_out_0 = List.len(endless0.chasers) == 4 and List.all(endless0.chasers, |c| is_out(c, dims0))
    portrait = update(endless0, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"9:16\",\"scale\":\"standard\"}")
    dims_p = model_dims(portrait)
    all_out_p = List.len(portrait.chasers) == 4 and List.all(portrait.chasers, |c| is_out(c, dims_p))
    after_drift = List.fold(List.repeat(tick_ev, 12), endless0, |m, ev| update(m, 0, ev))
    any_inside_after_drift = List.any(after_drift.chasers, |c| !is_out(c, dims0))
    all_out_0 and all_out_p and any_inside_after_drift
}

# Oracle (R4.27): Endless HUD omits stale quarter goal labels (Q1, 0/3000, GOAL, LEFT,
# "Reach the goal, then Enter"), while Quarter format retains them.
expect {
    endless0 = init(888)
    ev = view(endless0)
    q0 = quarter_init(888)
    qv = view(q0)
    Str.contains(ev, "W1 PACIFISM")
    and Str.contains(ev, "WAVE")
    and Str.contains(ev, "SCORE")
    and Str.contains(ev, "survive!")
    and !Str.contains(ev, "Q1 ")
    and !Str.contains(ev, "0/3000")
    and !Str.contains(ev, "GOAL")
    and !Str.contains(ev, "LEFT")
    and !Str.contains(ev, "hit goal")
    and update(endless0, 1, "enter").notice != "Reach the goal, then Enter"
    and Str.contains(qv, "Q1 PACIFISM")
    and Str.contains(qv, "0/3000")
    and Str.contains(qv, "GOAL")
    and Str.contains(qv, "LEFT")
    and update(q0, 1, "enter").notice == "Reach the goal, then Enter"
}

# Oracle (R4.27): records() emits dynamic Cohort fields matching aspect/scale/format,
# and OptionalCap genuinely handles time.tick subscription refusal without crashing.
expect {
    base = init(888)
    portrait_large = update(base, 1, "{\"action\":\"pacifism.start\",\"walls\":\"classic\",\"aspect\":\"9:16\",\"scale\":\"large\",\"format\":\"endless\"}")
    q_std = quarter_init(888)
    rec_pl = records(portrait_large)
    rec_q = records(q_std)
    refused = update(base, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    moved_degraded = update(refused, 1, "d")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    Str.contains(rec_pl, "\"difficulty\":\"endless\"")
    and Str.contains(rec_pl, "\"aspect_ratio\":\"9:16\"")
    and Str.contains(rec_pl, "\"scale_cohort\":\"large\"")
    and Str.contains(rec_pl, "\"board_variant\":\"diff:endless:aspect:9x16:scale:large\"")
    and Str.contains(rec_q, "\"difficulty\":\"normal\"")
    and Str.contains(rec_q, "\"board_variant\":\"aspect:3x2:scale:standard\"")
    and Str.contains(wants(base), "time.tick:100")
    and wants(refused) == "{}"
    and Str.contains(refused.notice, "Step mode")
    and moved_degraded.px == base.px + step_size
    and Str.contains(wants(granted), "time.tick:100")
}

# Aliases canonicalise in any casing, paused buttons work, unknown
# buttons and hazards explain themselves, and the view always shows
# the live status, the button strip, the hint, and warnings.
expect {
    start = quarter_init(888)
    paused = update(start, 1, "PAUSE")
    resumed = update(paused, 1, "Resume")
    restarted = update(paused, 1, "r")
    near = { ..start, px: 1400, py: 800 }
    swarm = { ..start, chasers: List.repeat({ x: 2600, y: 100 }, 12) }
    update(start, 1, "Shepard").mode == "shepard"
    and update(start, 1, "HERD").mode == "shepard"
    and update(update(start, 1, "m"), 1, "M").mode == "pacifism"
    and update(start, 1, "UP").py == 900 and update(start, 1, "north").py == 900
    and update(start, 1, "East").px == 1100
    and pilot_id(update(start, 1, "Pilot")) != "hero/pilot"
    and update(start, 1, "PALETTE").theme != "grove"
    and paused.paused and !resumed.paused
    and !restarted.paused and restarted.phase == "playing"
    and update(start, 1, "help").notice == help_text
    and update(start, 1, "x").notice == "No such button - press h"
    and update(start, 1, "enter").notice == "Reach the goal, then Enter"
    and contact({ ..start, px: 1500, py: 800 }).notice == "Hit a lethal post!"
    and contact({ ..start, px: 1700, py: 900 }).notice == "Caught by a chaser!"
    and near_post(near) and Str.contains(view(near), "Near post")
    and Str.contains(view(swarm), "SWARM")
    and Str.contains(view(start), "0/3000") and Str.contains(view(start), "[h] hint")
    and Str.contains(view(start), "thread |") and Str.contains(view(start), "[r] reset")
    and Str.contains(view({ ..start, chasers: [{ x: 1100, y: 1000 }] }), "DANGER")
}

# Seed rotation wraps safely at U64.max without overflowing.
expect {
    max_seed = init(18446744073709551615)
    after_restart = restart(max_seed)
    after_next = next_run(max_seed)
    next_seed(18446744073709551615) == 1
    and next_seed(41) == 42
    and after_restart.seed == 1
    and after_restart.level == 1
    and after_next.seed == 1
    and after_next.level == 2
}

# Regression (P4-I2): endless-mode and cap-refusal notices (>32 bytes) survive snapshot/restore round-trip.
expect {
    m_ent = update(init(888), 1, "enter")
    r_ent = restore(snapshot(m_ent))
    r_ent.notice == m_ent.notice and r_ent.notice != ""
}

