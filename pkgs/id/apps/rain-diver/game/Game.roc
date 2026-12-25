import lib.RocJson
import lib.RocText

# Rain Diver — 3-stage storm clock-tower arcade dive.
#
# Stage 1: Bell Shaft     (depth 30, flood beat 24, updrafts, grates, bonus bells)
# Stage 2: Squall Spire   (depth 36, flood beat 28, crosswind waves, pendulum & wisp AI)
# Stage 3: Maelstrom Core (depth 42, flood beat 32, surge waves, dual pendulums, lightning)
#
# Controls: A/D steer, W drift, S dive (2 rows), X gust blast (3 rows through #),
# P/Esc pause, H/?/Esc help, V skill before dive, 2/3 stage jump, N next stage on clear.
Model : {
    shift : U64,
    difficulty : U64,
    stage : U64,
    x : U64,
    depth : U64,
    gusts : U64,
    caught : U64,
    ticks : U64,
    combo : U64,
    wave : U64,
    wisp_x : U64,
    wisp_y : U64,
    bells : List(U64),
    bonus_pts : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    paused : Bool,
    show_help : Bool,
    boosted : Bool,
    cues : List(Str),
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

max_stage : U64
max_stage = 3

max_cues_cap : U64
max_cues_cap = 8

max_bells_cap : U64
max_bells_cap = 8

max_tape_bytes : U64
max_tape_bytes = 64

max_pending_bytes : U64
max_pending_bytes = 3

stage_depth : U64 -> U64
stage_depth = |stage|
    if stage == 1 { 30 } else if stage == 2 { 36 } else { 42 }

stage_flood : U64 -> U64
stage_flood = |stage|
    if stage == 1 { 24 } else if stage == 2 { 28 } else { 32 }

stage_name : U64 -> Str
stage_name = |stage|
    if stage == 1 { "Bell Shaft" }
    else if stage == 2 { "Squall Spire" }
    else { "Maelstrom Core" }

level_name : U64 -> Str
level_name = |diff|
    if diff == 1 { "Easy" } else if diff == 2 { "Normal" } else { "Hard" }

tick_ms : Model -> U64
tick_ms = |m|
    if m.difficulty == 1 { 650 } else if m.difficulty == 3 { 380 } else { 510 }

init_stage : U64, U64, U64, U64 -> Model
init_stage = |seed, difficulty, stage, carry_bonus| {
    sh = seed % 2
    d = clamp(difficulty, 1, 3)
    st = clamp(stage, 1, max_stage)
    {
        shift: sh,
        difficulty: d,
        stage: st,
        x: 4,
        depth: 0,
        gusts: 0,
        caught: 0,
        ticks: 0,
        combo: 0,
        wave: st,
        wisp_x: if st >= 2 { 1 } else { 9 },
        wisp_y: if st >= 2 { 12 } else { 99 },
        bells: [],
        bonus_pts: carry_bonus,
        pending: "",
        tape: "",
        phase: "in_progress",
        paused: Bool.False,
        show_help: Bool.False,
        boosted: Bool.False,
        cues: [],
    }
}

init : U64 -> Model
init = |seed| init_stage(seed, 2, 1, 0)

# --- Stage geometry, waves & AI hazards --------------------------------------
shaft : U64, U64, U64 -> Str
shaft = |shift, lane, depth|
    shaft_stage(1, shift, lane, depth)

shaft_stage : U64, U64, U64, U64 -> Str
shaft_stage = |stage, shift, lane, depth| {
    target = stage_depth(stage)
    x = if shift == 1 { 8 - lane } else { lane }
    if depth >= target {
        "="
    } else if depth == 8 or depth == 24 {
        if x == 2 or x == 3 { "." } else { "#" }
    } else if depth == 16 {
        if x == 5 or x == 6 { "." } else { "#" }
    } else if stage >= 2 and depth == 30 {
        if x == 1 or x == 2 { "." } else { "#" }
    } else if stage >= 3 and depth == 36 {
        if x == 6 or x == 7 { "." } else { "#" }
    } else if x == 4 and depth % 8 == 2 {
        "^"
    } else if x == 2 and (depth == 5 or depth == 21 or (stage >= 2 and depth == 33)) {
        "^"
    } else if x == 6 and (depth == 13 or depth == 27 or (stage >= 3 and depth == 39)) {
        "^"
    } else if depth % 8 == 4 and (x == 0 or x == 1 or x == 7 or x == 8) {
        "#"
    } else if depth % 8 == 7 and depth != 23 and (x == 3 or x == 5) {
        "#"
    } else {
        "."
    }
}

# Bonus Brass Bell / Relic pickup locations (strictly off the classic center route).
is_bell_at : U64, U64, U64, U64 -> Bool
is_bell_at = |stage, shift, lane, depth| {
    x = if shift == 1 { 8 - lane } else { lane }
    (x == 1 and depth == 6)
    or (x == 7 and depth == 18)
    or (stage >= 2 and x == 1 and depth == 28)
    or (stage >= 3 and x == 7 and depth == 34)
}

bell_id : U64, U64 -> U64
bell_id = |lane, depth| depth * 10 + lane

# Swinging Pendulum AI (Stages 2–3): sweeps horizontally along hazard rows.
pendulum_pos : Model, U64, U64 -> { x : U64, y : U64 }
pendulum_pos = |m, idx, tick_num| {
    y = if idx == 0 { 12 } else { 28 }
    span = 14
    t = (tick_num + idx * 5 + m.shift * 3) % span
    raw = if t <= 7 { t } else { span - t }
    { x: clamp(raw + 1, 0, 8), y: y }
}

is_pendulum : Model, U64, U64, U64 -> Bool
is_pendulum = |m, lane, depth, tick_num|
    if m.stage < 2 {
        Bool.False
    } else {
        p0 = pendulum_pos(m, 0, tick_num)
        p1 = pendulum_pos(m, 1, tick_num)
        (lane == p0.x and depth == p0.y) or (m.stage >= 3 and lane == p1.x and depth == p1.y)
    }

# Lightning telegraph column on Stage 3 (alternates every 4 beats).
lightning_lane : Model, U64 -> U64
lightning_lane = |m, tick_num|
    if m.stage < 3 {
        9
    } else {
        ((tick_num / 4) * 3 + 1 + m.shift) % 9
    }

lightning_active : Model, U64, U64 -> Bool
lightning_active = |m, lane, tick_num|
    m.stage >= 3 and tick_num % 4 == 3 and lane == lightning_lane(m, tick_num)

lightning_telegraph : Model, U64, U64 -> Bool
lightning_telegraph = |m, lane, tick_num|
    m.stage >= 3 and tick_num % 4 == 2 and lane == lightning_lane(m, tick_num)

# Crosswind wave drift on Stages 2–3 when hovering / idle (counter by steering A/D).
wind_wave_shift : Model, U64 -> U64
wind_wave_shift = |m, tick_num|
    if m.stage < 2 {
        0
    } else if m.stage == 2 {
        if tick_num % 5 == 0 { 1 } else { 0 }
    } else {
        if tick_num % 4 == 0 { 2 } else if tick_num % 4 == 2 { 1 } else { 0 }
    }

# Homing Rain Wisp AI (Stages 2–3): drifts toward diver's lane and depth.
step_wisp : Model, U64 -> { x : U64, y : U64 }
step_wisp = |m, tick_num|
    if m.stage < 2 or m.wisp_y >= stage_depth(m.stage) {
        { x: m.wisp_x, y: m.wisp_y }
    } else if tick_num % 2 != 0 {
        { x: m.wisp_x, y: m.wisp_y }
    } else {
        nx =
            if m.wisp_x < m.x and m.wisp_x < 8 { m.wisp_x + 1 }
            else if m.wisp_x > m.x and m.wisp_x > 0 { m.wisp_x - 1 }
            else { m.wisp_x }
        ny =
            if m.wisp_y < m.depth { m.wisp_y + 1 }
            else if m.wisp_y > m.depth + 2 { m.wisp_y - 1 }
            else { m.wisp_y }
        { x: nx, y: ny }
    }

# --- Simulation step ---------------------------------------------------------
push_cue : List(Str), Str -> List(Str)
push_cue = |cues, name|
    if List.contains(cues, name) or List.len(cues) >= max_cues_cap {
        cues
    } else {
        List.append(cues, name)
    }

step : Model -> Model
step = |m| {
    target = stage_depth(m.stage)
    if m.phase != "in_progress" or m.depth >= target {
        m
    } else {
        depth = m.depth + 1
        cell = shaft_stage(m.stage, m.shift, m.x, depth)
        collected = cell == "^" and m.gusts < 3
        bid = bell_id(m.x, depth)
        got_bell = is_bell_at(m.stage, m.shift, m.x, depth) and !List.contains(m.bells, bid)
        hit_pend = is_pendulum(m, m.x, depth, m.ticks)
        hit_wisp = m.stage >= 2 and m.x == m.wisp_x and depth == m.wisp_y
        hit_bolt = lightning_active(m, m.x, m.ticks) and depth > 4
        danger = cell == "#" or hit_pend or hit_wisp or hit_bolt
        # A held gust cushions a grate or hazard hit instead of ending the dive.
        cushioned = danger and !m.boosted and m.gusts > 0
        gusts = if collected { m.gusts + 1 } else if cushioned { m.gusts - 1 } else { m.gusts }
        phase = if danger and !m.boosted and !cushioned { "crashed" } else { "in_progress" }
        bell_add = if got_bell { if m.stage >= 3 and depth >= 34 { 150 } else { 60 } } else { 0 }
        bells = if got_bell and List.len(m.bells) < max_bells_cap { List.append(m.bells, bid) } else { m.bells }
        c1 = if collected { push_cue(m.cues, "collect") } else { m.cues }
        c2 = if got_bell { push_cue(c1, "bell") } else { c1 }
        c3 = if cushioned { push_cue(c2, "cushion") } else { c2 }
        {
            ..m,
            depth: depth,
            gusts: gusts,
            caught: if collected { m.caught + 1 } else { m.caught },
            bells: bells,
            bonus_pts: m.bonus_pts + bell_add,
            phase: phase,
            boosted: m.boosted or cushioned,
            cues: c3,
        }
    }
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or m.paused or m.show_help or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        target = stage_depth(m.stage)
        flood_at = stage_flood(m.stage)
        key = if m.pending == "" { "." } else { RocText.text_of(List.take_first(Str.to_utf8(m.pending), 1)) }
        rest = if m.pending == "" { "" } else { RocText.text_of(List.drop_first(Str.to_utf8(m.pending), 1)) }
        ticks = m.ticks + 1
        wind = wind_wave_shift(m, ticks)
        base_x =
            if key == "a" and m.x > 0 { m.x - 1 }
            else if key == "d" and m.x < 8 { m.x + 1 }
            else if (key == "." or key == "w") and wind == 1 and m.x < 8 { m.x + 1 }
            else if (key == "." or key == "w") and wind == 2 and m.x > 0 { m.x - 1 }
            else { m.x }
        boost = key == "x" and m.gusts > 0
        gusts = if boost { m.gusts - 1 } else { m.gusts }
        combo =
            if key == "s" or boost { clamp(m.combo + 1, 1, 6) }
            else { 0 }
        combo_add = if m.stage >= 2 and combo >= 2 { 15 * (combo - 1) } else { 0 }
        c_init =
            if boost { ["gust"] }
            else if key == "s" { ["dive"] }
            else if wind > 0 { ["wave"] }
            else if m.ticks == 0 { ["start"] }
            else { [] }
        c_combo = if combo >= 2 and m.stage >= 2 { push_cue(c_init, "combo") } else { c_init }
        first = step({ ..m, x: base_x, gusts: gusts, boosted: boost, cues: c_combo })
        end_pos = if boost { step(step(first)) } else if key == "s" { step(first) } else { first }
        next_wisp = step_wisp(end_pos, ticks)
        next_wave = clamp(m.stage + (if end_pos.depth >= target / 2 { 1 } else { 0 }), 1, 4)
        phase =
            if end_pos.phase == "crashed" { "crashed" }
            else if ticks >= flood_at { "flooded" }
            else if end_pos.depth >= target { if end_pos.gusts > 0 { "landed" } else { "grounded" } }
            else { "in_progress" }
        c_final =
            if phase == "landed" or phase == "grounded" { push_cue(end_pos.cues, "win") }
            else if phase == "crashed" or phase == "flooded" { push_cue(end_pos.cues, "loss") }
            else { end_pos.cues }
        next_tape = append_tape(m.tape, key)
        {
            ..end_pos,
            ticks: ticks,
            combo: combo,
            wave: next_wave,
            wisp_x: next_wisp.x,
            wisp_y: next_wisp.y,
            bonus_pts: end_pos.bonus_pts + combo_add,
            phase: phase,
            pending: rest,
            tape: next_tape,
            cues: c_final,
        }
    }
}

append_tape : Str, Str -> Str
append_tape = |tape, key| {
    cand = "${tape}${key}"
    if List.len(Str.to_utf8(cand)) <= max_tape_bytes { cand } else { tape }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "w" or key == "s" or key == "x"

score : Model -> U64
score = |m| {
    flood_at = stage_flood(m.stage)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    bonus = if m.phase == "landed" { 5 * left } else { 0 }
    10 * m.depth + 25 * m.gusts + 10 * m.caught + m.bonus_pts + bonus
}

# --- Input handling (Pause/Help/Esc safe) ------------------------------------
is_escape : Str -> Bool
is_escape = |key|
    key == "Escape" or key == "esc" or key == "ESC" or Str.to_utf8(key) == [27]

normalize_key : Str -> Str
normalize_key = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) > 512 {
        ""
    } else if is_escape(raw) {
        "escape"
    } else if raw == "ArrowLeft" or bytes == [27, 91, 68] {
        "a"
    } else if raw == "ArrowRight" or bytes == [27, 91, 67] {
        "d"
    } else if raw == "ArrowUp" or bytes == [27, 91, 65] {
        "w"
    } else if raw == "ArrowDown" or bytes == [27, 91, 66] {
        "s"
    } else if raw == "Enter" or raw == "enter" or raw == "\n" or raw == "\r" {
        "enter"
    } else if raw == " " or raw == "Space" or raw == "space" {
        "space"
    } else if List.len(bytes) == 1 {
        b = List.first(bytes) ?? 0
        if b >= 65 and b <= 90 { RocText.text_of([b + 32]) } else { raw }
    } else {
        raw
    }
}

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and !m.paused and !m.show_help and command(key) and List.len(Str.to_utf8(m.pending)) < max_pending_bytes {
        { ..m, pending: "${m.pending}${key}" }
    } else {
        m
    }

clock : Str -> Bool
clock = |key|
    if !Str.starts_with(key, "{") or List.len(Str.to_utf8(key)) > 512 {
        Bool.False
    } else {
        match RocJson.decode(key) {
            Ok(doc) => match RocJson.get(doc, "cap") {
                Ok(cap) => match RocJson.as_string(cap) {
                    Ok(name) => name == "time.tick"
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    if key == "reset" or (key == "r" and (m.phase != "in_progress" or m.paused)) {
        init(m.shift)
    } else if m.show_help {
        if key == "h" or key == "?" or key == "help" or key == "escape" or key == "enter" or key == "space" {
            close_cues = if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") { [] } else { ["resume"] }
            { ..m, show_help: Bool.False, cues: close_cues }
        } else {
            m
        }
    } else if key == "h" or key == "?" or key == "help" {
        { ..m, show_help: Bool.True, cues: ["help"] }
    } else if key == "p" or key == "pause" or (key == "escape" and (m.phase == "in_progress" or m.paused)) {
        if m.paused {
            { ..m, paused: Bool.False, phase: "in_progress", cues: ["resume"] }
        } else if m.phase == "in_progress" {
            { ..m, paused: Bool.True, phase: "paused", cues: ["pause"] }
        } else {
            m
        }
    } else if key == "resume" and m.paused {
        { ..m, paused: Bool.False, phase: "in_progress", cues: ["resume"] }
    } else if m.paused {
        m
    } else if m.phase == "landed" or m.phase == "grounded" {
        if (key == "n" or key == "next" or key == "enter" or key == "space") and m.stage < max_stage {
            { ..init_stage(m.shift, m.difficulty, m.stage + 1, score(m)), cues: ["start"] }
        } else {
            m
        }
    } else if m.phase != "in_progress" or List.len(Str.to_utf8(raw_key)) > 512 {
        m
    } else if key == "v" and m.ticks == 0 and m.pending == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    } else if m.ticks == 0 and m.pending == "" and (key == "2" or key == "3") {
        target = if key == "2" { 2 } else { 3 }
        { ..init_stage(m.shift, m.difficulty, target, 0), cues: ["start"] }
    } else if command(key) {
        queue(m, key)
    } else if key == "tick" or key == "time.tick" or clock(raw_key) {
        tick(m)
    } else {
        m
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase != "in_progress" or m.paused or m.show_help or (m.ticks == 0 and m.pending == "") {
        "{}"
    } else {
        "{\"v\":1,\"subscribe\":[\"time.tick:${tick_ms(m).to_str()}\"],\"requests\":[]}"
    }

# --- Multi-track chiptune MML (verified against audio-bridge.mjs parseMml) ---
music_mml : Model -> Str
music_mml = |m| {
    flood_at = stage_flood(m.stage)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    if m.stage == 1 {
        if left <= 6 and m.ticks > 0 {
            "T158O4L8V12[D F A >C< B A G F]2[E G B >D< C B A G]2"
        } else {
            "T132O4L8V11[C E G >C< A G E D]2[D F A >D< B G E R]2"
        }
    } else if m.stage == 2 {
        "T148O3L8V12[E B >E G< F# >C# F# A<]2[D A >D F#< G >D< B G]2"
    } else {
        if left <= 7 {
            "T172O4L16V13[A >C E G< F# A >D F#< G B >E G< E4 R4]2"
        } else {
            "T160O4L16V12[A >C E A< G B >D G< F A >C F< E G# B >E<]2"
        }
    }
}

intensity_lexeme : Model -> Str
intensity_lexeme = |m| {
    flood_at = stage_flood(m.stage)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    if m.stage >= 3 or (left <= 5 and m.ticks > 0) { "0.92" }
    else if m.stage == 2 or m.depth >= 20 { "0.68" }
    else if m.combo >= 2 { "0.50" }
    else { "0.32" }
}

# --- Declarative scene payload (scene-canvas.mjs compatible) -----------------
scene_json : Model -> RocJson
scene_json = |m| {
    target = stage_depth(m.stage)
    top = if m.depth + 8 < target { m.depth } else if target >= 8 { target - 8 } else { 0 }
    rows = List.map_with_index(List.repeat("", 9), |_z, i| {
        d = top + i
        cells = List.map_with_index(List.repeat("", 9), |_v, x| {
            ch = shaft_stage(m.stage, m.shift, x, d)
            if ch == "#" { "#" } else if ch == "=" { "=" } else { "." }
        })
        RocJson.String(Str.join_with(cells, ""))
    })
    tile_layer = RocJson.Object([
        { key: "name", value: RocJson.String("shaft") },
        { key: "w", value: RocJson.Number("9") },
        { key: "h", value: RocJson.Number("9") },
        { key: "rows", value: RocJson.Array(rows) },
        {
            key: "tileColors",
            value: RocJson.Object([
                { key: "#", value: RocJson.String(if m.stage == 3 { "#516f91" } else { "#456776" }) },
                { key: "=", value: RocJson.String("#ffc854") },
                { key: ".", value: RocJson.String(if m.stage == 3 { "#081932" } else { "#0c2542" }) },
            ]),
        },
    ])
    pickup_ents = List.fold(List.map_with_index(List.repeat(0, 9), |_z, i| top + i), [], |acc, d|
        List.fold(List.map_with_index(List.repeat(0, 9), |_v, x| x), acc, |inner, x| {
            ch = shaft_stage(m.stage, m.shift, x, d)
            if is_pendulum(m, x, d, m.ticks) {
                List.append(
                    inner,
                    RocJson.Object([
                        { key: "kind", value: RocJson.String("hazard") },
                        { key: "role", value: RocJson.String("hazard") },
                        { key: "x", value: RocJson.Number(x.to_str()) },
                        { key: "y", value: RocJson.Number((d - top).to_str()) },
                        { key: "tint", value: RocJson.String("#ff8f62") },
                        { key: "telegraph", value: RocJson.Number("1") },
                    ]),
                )
            } else if ch == "^" {
                List.append(
                    inner,
                    RocJson.Object([
                        { key: "kind", value: RocJson.String("pickup") },
                        { key: "role", value: RocJson.String("pickup") },
                        { key: "x", value: RocJson.Number(x.to_str()) },
                        { key: "y", value: RocJson.Number((d - top).to_str()) },
                        { key: "tint", value: RocJson.String("#97ffef") },
                    ]),
                )
            } else if is_bell_at(m.stage, m.shift, x, d) and !List.contains(m.bells, bell_id(x, d)) {
                List.append(
                    inner,
                    RocJson.Object([
                        { key: "kind", value: RocJson.String("bell") },
                        { key: "role", value: RocJson.String("pickup") },
                        { key: "x", value: RocJson.Number(x.to_str()) },
                        { key: "y", value: RocJson.Number((d - top).to_str()) },
                        { key: "tint", value: RocJson.String("#ffc854") },
                    ]),
                )
            } else {
                inner
            }
        }))
    wisp_ents =
        if m.stage >= 2 and m.wisp_y >= top and m.wisp_y <= top + 8 {
            [
                RocJson.Object([
                    { key: "kind", value: RocJson.String("ghost") },
                    { key: "role", value: RocJson.String("enemy") },
                    { key: "x", value: RocJson.Number(m.wisp_x.to_str()) },
                    { key: "y", value: RocJson.Number((m.wisp_y - top).to_str()) },
                    { key: "tint", value: RocJson.String("#ff7ca6") },
                    { key: "angry", value: RocJson.Bool(Bool.True) },
                ]),
            ]
        } else {
            []
        }
    entities = List.concat(pickup_ents, wisp_ents)
    flood_beams =
        if m.ticks > 0 {
            flood_at = stage_flood(m.stage)
            ratio = if m.ticks >= flood_at { 3 } else if m.ticks * 2 >= flood_at { 2 } else { 1 }
            [
                RocJson.Object([
                    { key: "kind", value: RocJson.String("glow") },
                    { key: "x", value: RocJson.Number("0") },
                    { key: "y", value: RocJson.Number((9 - ratio).to_str()) },
                    { key: "w", value: RocJson.Number("9") },
                    { key: "h", value: RocJson.Number(ratio.to_str()) },
                    { key: "color", value: RocJson.String("#00bbdd") },
                    { key: "alpha", value: RocJson.Number("0.32") },
                ]),
            ]
        } else {
            []
        }
    bolt_beams =
        if m.stage >= 3 and (lightning_telegraph(m, lightning_lane(m, m.ticks), m.ticks) or lightning_active(m, lightning_lane(m, m.ticks), m.ticks)) {
            [
                RocJson.Object([
                    { key: "kind", value: RocJson.String("beam") },
                    { key: "x", value: RocJson.Number(lightning_lane(m, m.ticks).to_str()) },
                    { key: "y", value: RocJson.Number("0") },
                    { key: "w", value: RocJson.Number("1") },
                    { key: "h", value: RocJson.Number("9") },
                    { key: "color", value: RocJson.String(if m.ticks % 4 == 3 { "#fff6a0" } else { "#ff8f62" }) },
                    { key: "alpha", value: RocJson.Number(if m.ticks % 4 == 3 { "0.65" } else { "0.28" }) },
                ]),
            ]
        } else {
            []
        }
    py = if m.depth >= top { m.depth - top } else { 0 }
    particles = if m.boosted or List.contains(m.cues, "bell") {
        [
            RocJson.Object([
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "y", value: RocJson.Number(py.to_str()) },
                { key: "size", value: RocJson.Number("0.9") },
                { key: "color", value: RocJson.String(if List.contains(m.cues, "bell") { "#ffc854" } else { "#97ffef" }) },
                { key: "shape", value: RocJson.String("ring") },
            ]),
        ]
    } else {
        []
    }
    RocJson.Object([
        { key: "w", value: RocJson.Number("9") },
        { key: "h", value: RocJson.Number("9") },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "zone", value: RocJson.String("arcade") },
        { key: "theme", value: RocJson.String("tide") },
        { key: "bg", value: RocJson.String(if m.stage == 3 { "#061026" } else { "#061730" }) },
        { key: "starfield", value: RocJson.Bool(Bool.False) },
        { key: "layers", value: RocJson.Array([tile_layer]) },
        {
            key: "player",
            value: RocJson.Object([
                { key: "kind", value: RocJson.String("player") },
                { key: "role", value: RocJson.String("player") },
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "y", value: RocJson.Number(py.to_str()) },
                { key: "shield", value: RocJson.Bool(m.gusts > 0) },
                { key: "tint", value: RocJson.String(if m.boosted { "#fff6a0" } else { "#25b991" }) },
            ]),
        },
        { key: "entities", value: RocJson.Array(entities) },
        { key: "beams", value: RocJson.Array(List.concat(flood_beams, bolt_beams)) },
        { key: "particles", value: RocJson.Array(particles) },
    ])
}

records : Model -> Str
records = |m| {
    pts = score(m).to_str()
    d = m.depth.to_str()
    mml = music_mml(m)
    is_boss = m.stage >= 3
    cue_vals = List.map(m.cues, |c| RocJson.String(c))
    encode_or_fallback(
        RocJson.Object([
            { key: "depth", value: RocJson.Number(d) },
            { key: "gusts", value: RocJson.Number(m.gusts.to_str()) },
            { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
            { key: "score", value: RocJson.Number(pts) },
            { key: "stage", value: RocJson.Number(m.stage.to_str()) },
            { key: "wave", value: RocJson.Number(m.wave.to_str()) },
            { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
            { key: "combo", value: RocJson.Number(m.combo.to_str()) },
            { key: "paused", value: RocJson.Bool(m.paused) },
            { key: "cues", value: RocJson.Array(cue_vals) },
            { key: "audio_cues", value: RocJson.Array(cue_vals) },
            { key: "mml", value: RocJson.String(mml) },
            {
                key: "music",
                value: RocJson.Object([
                    { key: "theme", value: RocJson.String("arcade") },
                    { key: "boss", value: RocJson.Bool(is_boss) },
                    { key: "intensity", value: RocJson.Number(intensity_lexeme(m)) },
                    { key: "mml", value: RocJson.String(mml) },
                ]),
            },
            { key: "scene", value: scene_json(m) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("rain-diver") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("diver")]) },
                    { key: "outcome", value: RocJson.String(m.phase) },
                    { key: "score", value: RocJson.Number(pts) },
                    { key: "summary", value: RocJson.String("Depth ${d} S${m.stage.to_str()}, ${m.phase}") },
                ]),
            },
        ]),
    )
}

# --- View & Help Overlay -----------------------------------------------------
hint : Model -> Str
hint = |m|
    if m.paused { "PAUSED — P/Esc to resume, H/? for help, R to reset" }
    else if m.phase == "landed" and m.stage < max_stage { "Soft landing! Press N for Stage ${(m.stage + 1).to_str()} (${stage_name(m.stage + 1)})" }
    else if m.phase == "landed" { "GRAND DIVE CLEAR! All 3 storm shafts conquered!" }
    else if m.phase == "flooded" { "Exit flooded. Reset to retry" }
    else if m.phase == "crashed" { "Hit a hazard! Reset to retry" }
    else if m.phase == "grounded" and m.stage < max_stage { "Rough landing! N for next stage or R to retry" }
    else if m.phase == "grounded" { "Rough landing! A gust would soften it. R to retry" }
    else if m.ticks == 0 { "Gather ^ and land with one gust" }
    else if m.stage >= 3 and lightning_telegraph(m, m.x, m.ticks) { "WARNING: Lightning in your lane next beat!" }
    else if m.gusts == 0 { "Find ^ before the exit!" }
    else if m.depth + 5 >= stage_depth(m.stage) { "Save a gust for landing at =" }
    else if m.stage >= 3 and m.depth >= 32 and m.depth < 36 { "Final grate at 36: opening far right, gust cushions #" }
    else if m.stage >= 2 and m.depth >= 26 and m.depth < 30 {
        if m.stage == 2 { "Final grate at 30: opening far left, gust cushions #" }
        else { "Grate at 30: opening far left" }
    }
    else if m.depth >= 20 and m.depth < 24 {
        if m.stage == 1 { "Final grate at 24: opening left of centre, gust cushions #" }
        else { "Grate at 24: opening left of centre" }
    }
    else if m.depth >= 12 and m.depth < 16 { "Grate at 16: opening right of centre" }
    else if m.depth >= 4 and m.depth < 8 { "Grate at 8: opening left of centre" }
    else { "X blasts through # for 3 rows" }

row : Model, U64 -> Str
row = |m, depth| {
    cells = List.map_with_index(List.repeat("", 9), |_z, x|
        if m.x == x and m.depth == depth {
            if m.phase == "crashed" { "!" } else if m.boosted { "V" } else { "v" }
        } else if is_pendulum(m, x, depth, m.ticks) {
            "P"
        } else if m.stage >= 2 and m.wisp_x == x and m.wisp_y == depth {
            "W"
        } else if lightning_active(m, x, m.ticks) and depth > 4 {
            "!"
        } else if lightning_telegraph(m, x, m.ticks) and depth > 4 {
            "+"
        } else if is_bell_at(m.stage, m.shift, x, depth) and !List.contains(m.bells, bell_id(x, depth)) {
            if m.stage >= 3 and depth >= 34 { "$" } else { "B" }
        } else {
            shaft_stage(m.stage, m.shift, x, depth)
        })
    line = Str.join_with(cells, " ")
    pad = if depth < 10 { "0" } else { "" }
    "${pad}${depth.to_str()} | ${line} |"
}

view_help : Model -> Str
view_help = |m|
    Str.join_with(
        [
            "RAIN DIVER — HELP & LEGEND (S${m.stage.to_str()}: ${stage_name(m.stage)})",
            "+------------------------------------------------+",
            "| Goal: Reach the drain (=) before rising water  |",
            "| seals the exit! Land with >=1 gust (^) for a   |",
            "| soft landing bonus. 3 Storm Stages:            |",
            "|   1. Bell Shaft     (Updrafts, Grates, Bells)  |",
            "|   2. Squall Spire   (+ Crosswinds, P, Wisp AI) |",
            "|   3. Maelstrom Core (+ Dual P & Lightning !)   |",
            "|                                                |",
            "| Symbols: v/V Diver  # Grate  ^ Gust  B/$ Bell  |",
            "|   P Pendulum  W Wisp AI  ! Bolt  + Telegraph   |",
            "|                                                |",
            "| Tactics: Held gusts cushion hits. Chain S/X    |",
            "|   for Combo bonuses on Stages 2-3.             |",
            "|                                                |",
            "| Controls: AD/Arrows Steer  W Drift  S Dive     |",
            "|   X Gust Blast  P/Esc Pause  H/? Help          |",
            "|   V Skill  2/3 Stage  N Next  R Reset          |",
            "+------------------------------------------------+",
            "Press H, ?, Enter, Space or Esc to close help.",
        ],
        "\n",
    )

view : Model -> Str
view = |m|
    if m.show_help {
        view_help(m)
    } else {
        target = stage_depth(m.stage)
        flood_at = stage_flood(m.stage)
        top = if m.depth + 8 < target { m.depth } else if target >= 8 { target - 8 } else { 0 }
        rows = List.map_with_index(List.repeat("", 9), |_z, i| row(m, top + i))
        grid = Str.join_with(rows, "\n")
        left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
        queued = if m.pending == "" { "-" } else { m.pending }
        combo_txt = if m.combo >= 2 { "  Combo x${m.combo.to_str()}" } else { "" }
        "RAIN DIVER  S${m.stage.to_str()}: ${stage_name(m.stage)}  ${m.depth.to_str()}/${target.to_str()}  ${score(m).to_str()} pts  W${m.wave.to_str()}${combo_txt}\n${grid}\nGusts ${m.gusts.to_str()}/3  Flood in ${left.to_str()}  Queued ${queued}  ${level_name(m.difficulty)}\n${hint(m)}\nControls: AD/Arrows Steer  W Drift  S Dive  X Gust  P/Esc Pause  H/? Help  V Skill  R Reset"
    }

# --- Snapshot & hardened overflow-safe Restore (R1/R2 legacy + R3 JSON) ------
snapshot : Model -> Str
snapshot = |m|
    if m.stage == 1 and m.difficulty == 2 and !m.paused and !m.show_help and m.bonus_pts == 0 and List.is_empty(m.bells) and List.len(Str.to_utf8(m.tape)) <= 24 {
        "R2${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"
    } else {
        bell_json = List.map(List.take_first(m.bells, max_bells_cap), |b| RocJson.Number(b.to_str()))
        cue_json = List.map(List.take_first(m.cues, max_cues_cap), |c| RocJson.String(c))
        payload = encode_or_fallback(
            RocJson.Object([
                { key: "v", value: RocJson.Number("3") },
                { key: "shift", value: RocJson.Number(m.shift.to_str()) },
                { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
                { key: "stage", value: RocJson.Number(m.stage.to_str()) },
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "depth", value: RocJson.Number(m.depth.to_str()) },
                { key: "gusts", value: RocJson.Number(m.gusts.to_str()) },
                { key: "caught", value: RocJson.Number(m.caught.to_str()) },
                { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
                { key: "combo", value: RocJson.Number(m.combo.to_str()) },
                { key: "wave", value: RocJson.Number(m.wave.to_str()) },
                { key: "wisp_x", value: RocJson.Number(m.wisp_x.to_str()) },
                { key: "wisp_y", value: RocJson.Number(m.wisp_y.to_str()) },
                { key: "bells", value: RocJson.Array(bell_json) },
                { key: "bonus_pts", value: RocJson.Number(m.bonus_pts.to_str()) },
                { key: "pending", value: RocJson.String(sanitize_cmds(m.pending, max_pending_bytes)) },
                { key: "tape", value: RocJson.String(sanitize_tape(m.tape)) },
                { key: "phase", value: RocJson.String(m.phase) },
                { key: "paused", value: RocJson.Bool(m.paused) },
                { key: "help", value: RocJson.Bool(m.show_help) },
                { key: "boosted", value: RocJson.Bool(m.boosted) },
                { key: "cues", value: RocJson.Array(cue_json) },
            ]),
        )
        "R3${payload}"
    }

play : Model, Str -> Model
play = |start, tape|
    List.fold(Str.to_utf8(tape), start, |m, b| tick(queue(m, RocText.text_of([b]))))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    version = RocText.text_of(List.take_first(bytes, 2))
    if version == "R3" {
        if List.len(bytes) > 4096 {
            init(0)
        } else {
            restore_json(RocText.text_of(List.drop_first(bytes, 2)))
        }
    } else if List.len(bytes) < 4 or List.len(bytes) > 31 or (version != "R1" and version != "R2") {
        init(0)
    } else {
        b2 = List.get(bytes, 2) ?? 0
        if b2 < 48 or b2 > 49 {
            init(0)
        } else {
            shift = byte_digit(b2)
            if version == "R1" {
                played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4)))
                key = RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))
                m = queue(played, key)
                legacy = "R1${m.shift.to_str()}${key}${m.tape}"
                if legacy == text and (key == "." or command(key)) { m } else { init(0) }
            } else {
                b3 = List.get(bytes, 3) ?? 0
                count = if b3 >= 48 and b3 <= 51 { byte_digit(b3) } else { 9 }
                if count > 3 or List.len(bytes) < 4 + count {
                    init(0)
                } else {
                    queued = RocText.text_of(List.sublist(bytes, { start: 4, len: count }))
                    played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4 + count)))
                    # The last tick can end a run with commands still buffered.
                    # Restoring those bytes is not a new input to a finished run.
                    m = { ..played, pending: sanitize_cmds(queued, max_pending_bytes) }
                    if snapshot(m) == text { m } else { init(0) }
                }
            }
        }
    }
}

expect snapshot(restore("R211wsxws")) == "R211wsxws"

restore_json : Str -> Model
restore_json = |text| {
    match RocJson.decode_bounded(text, 4096) {
        Err(_) => init(0)
        Ok(doc) =>
            if json_u64(doc, "v", 0) != 3 {
                init(0)
            } else {
                stage = clamp(json_u64(doc, "stage", 1), 1, max_stage)
                target = stage_depth(stage)
                flood_at = stage_flood(stage)
                ticks = clamp(json_u64(doc, "ticks", 0), 0, flood_at)
                depth = clamp(json_u64(doc, "depth", 0), 0, target)
                raw_phase = json_str(doc, "phase", "in_progress")
                phase_ok =
                    if raw_phase == "landed" or raw_phase == "grounded" or raw_phase == "crashed" or raw_phase == "flooded" or raw_phase == "paused" {
                        raw_phase
                    } else {
                        "in_progress"
                    }
                gusts = clamp(json_u64(doc, "gusts", 0), 0, 3)
                paused_flag = json_bool(doc, "paused", Bool.False) or phase_ok == "paused"
                active = phase_ok == "in_progress" or phase_ok == "paused"
                phase =
                    if active and ticks >= flood_at { "flooded" }
                    else if active and depth >= target { if gusts > 0 { "landed" } else { "grounded" } }
                    else if paused_flag and phase_ok == "in_progress" { "paused" }
                    else { phase_ok }
                paused = phase == "paused"
                {
                    shift: clamp(json_u64(doc, "shift", 0), 0, 1),
                    difficulty: clamp(json_u64(doc, "difficulty", 2), 1, 3),
                    stage: stage,
                    x: clamp(json_u64(doc, "x", 4), 0, 8),
                    depth: depth,
                    gusts: gusts,
                    caught: clamp(json_u64(doc, "caught", 0), 0, 32),
                    ticks: ticks,
                    combo: clamp(json_u64(doc, "combo", 0), 0, 6),
                    wave: clamp(json_u64(doc, "wave", stage), 1, 4),
                    wisp_x: clamp(json_u64(doc, "wisp_x", if stage >= 2 { 1 } else { 9 }), 0, 9),
                    wisp_y: clamp(json_u64(doc, "wisp_y", if stage >= 2 { 12 } else { 99 }), 0, 99),
                    bells: decode_bells(doc),
                    bonus_pts: clamp(json_u64(doc, "bonus_pts", 0), 0, 50000),
                    pending: sanitize_cmds(json_str(doc, "pending", ""), max_pending_bytes),
                    tape: sanitize_tape(json_str(doc, "tape", "")),
                    phase: phase,
                    paused: paused,
                    show_help: json_bool(doc, "help", Bool.False),
                    boosted: json_bool(doc, "boosted", Bool.False),
                    cues: decode_cues(doc),
                }
            }
    }
}

decode_bells : RocJson -> List(U64)
decode_bells = |doc|
    match RocJson.get(doc, "bells") {
        Err(_) => []
        Ok(val) => match RocJson.as_array(val) {
            Err(_) => []
            Ok(items) => List.fold(items, [], |acc, item|
                if List.len(acc) >= max_bells_cap { acc } else { List.append(acc, clamp(parse_json_u64(item, 0), 0, 999)) })
        }
    }

decode_cues : RocJson -> List(Str)
decode_cues = |doc|
    match RocJson.get(doc, "cues") {
        Err(_) => []
        Ok(val) => match RocJson.as_array(val) {
            Err(_) => []
            Ok(items) => List.fold(items, [], |acc, item|
                if List.len(acc) >= max_cues_cap {
                    acc
                } else {
                    match RocJson.as_string(item) {
                        Ok(s) => {
                            clean = sanitize_cue(s)
                            if clean == "" { acc } else { List.append(acc, clean) }
                        }
                        Err(_) => acc
                    }
                })
        }
    }

# --- Pure helpers (overflow-safe U64 parsing & sanitization) -----------------
clamp : U64, U64, U64 -> U64
clamp = |val, lo, hi| if val < lo { lo } else if val > hi { hi } else { val }

byte_digit : U8 -> U64
byte_digit = |b|
    match b {
        48 => 0
        49 => 1
        50 => 2
        51 => 3
        52 => 4
        53 => 5
        54 => 6
        55 => 7
        56 => 8
        57 => 9
        _ => 0
    }

parse_u64_safe : Str, U64 -> U64
parse_u64_safe = |text, fallback| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n == 0 or n > 18 {
        fallback
    } else if List.all(bytes, |b| b >= 48 and b <= 57) {
        List.fold(bytes, 0, |acc, b| acc * 10 + byte_digit(b))
    } else {
        fallback
    }
}

parse_json_u64 : RocJson, U64 -> U64
parse_json_u64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(s) => parse_u64_safe(s, fallback)
        Err(_) => fallback
    }

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => parse_json_u64(val, fallback)
        Err(_) => fallback
    }

json_str : RocJson, Str, Str -> Str
json_str = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => match RocJson.as_string(val) {
            Ok(s) => s
            Err(_) => fallback
        }
        Err(_) => fallback
    }

json_bool : RocJson, Str, Bool -> Bool
json_bool = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => match RocJson.as_bool(val) {
            Ok(b) => b
            Err(_) => fallback
        }
        Err(_) => fallback
    }

sanitize_cmds : Str, U64 -> Str
sanitize_cmds = |raw, max_len| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), max_len), [], |acc, b|
        if b == 97 or b == 100 or b == 119 or b == 115 or b == 120 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

sanitize_tape : Str -> Str
sanitize_tape = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), max_tape_bytes), [], |acc, b|
        if b == 97 or b == 100 or b == 119 or b == 115 or b == 120 or b == 46 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

sanitize_cue : Str -> Str
sanitize_cue = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), 20), [], |acc, b|
        if (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 95 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

encode_or_fallback : RocJson -> Str
encode_or_fallback = |val|
    match RocJson.encode(val) {
        Ok(text) => text
        Err(_) => "{}"
    }

# --- Named-Oracle Expect Tests -----------------------------------------------

# Oracle 1: Legacy contracts & seed-zero winning route (exact 415 score).
expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect update(init(1), 1, "z") == init(1)
expect update(init(1), 1, "?").show_help
expect update(queue(init(0), "s"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "s")
expect update(play(init(1), "s."), 1, "reset") == init(1)
expect {
    pending = queue(play(init(1), "s."), "a")
    restore(snapshot(pending)) == pending
}
expect update(finish, 1, "a") == finish and tick(finish) == finish and wants(finish) == "{}"
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}.") == init(0)
expect restore("R10.s?") == init(0) and restore("R12.s") == init(0) and restore("R20.s") == init(0)
expect restore("R200${finish.tape}") == finish
expect {
    buffered = queue(queue(queue(init(0), "a"), "a"), "s")
    buffered.pending == "aas" and tick(buffered).pending == "as" and restore(snapshot(buffered)) == buffered
}
expect queue(queue(queue(queue(init(0), "a"), "a"), "a"), "a").pending == "aaa"
expect play(init(0), "ssss").depth == 8 and play(init(0), "ssss").gusts == 0 and play(init(0), "ssss").phase == "in_progress"
expect Str.contains(view(play(init(0), "ssssssssss")), "Final grate") or play(init(0), "ssssssssss").depth < 20

finish : Model
finish = play(init(0), "sssxsssxssxsss")

expect finish.phase == "landed" and finish.depth == 30 and finish.gusts == 1 and finish.ticks == 14
expect finish.caught == 4 and score(finish) == 415
expect play(init(0), "sssws").depth == 9
expect play(init(0), "sssx").depth == 9
expect play(init(0), "sssxsssx").gusts == 1
expect play(init(0), "sssxsssxssxsss").phase == play(init(1), "sssxsssxssxsss").phase
expect play(init(0), "sssxsssxssxsx").phase == "grounded"
expect play(init(0), "w......x.....x.....x....").phase == "flooded"

# Oracle 2: Pause & Help overlays freeze wants() and ticks, Escape closes Help first.
expect {
    started = play(init(0), "s")
    paused = update(started, 1, "p")
    after_tick = update(paused, 1, "tick")
    resumed = update(paused, 1, "Escape")
    paused.paused
    and paused.phase == "paused"
    and after_tick.ticks == started.ticks
    and wants(paused) == "{}"
    and !resumed.paused
    and resumed.phase == "in_progress"
    and Str.contains(wants(resumed), "time.tick:510")
}
expect {
    started = play(init(0), "s")
    helped = update(started, 1, "?")
    ticked = update(helped, 1, "tick")
    closed = update(helped, 1, "Escape")
    helped.show_help
    and ticked.ticks == started.ticks
    and wants(helped) == "{}"
    and Str.contains(view(helped), "HELP & LEGEND")
    and !closed.show_help
    and !closed.paused
}

# Oracle 3: Multi-stage progression unlocks waves, pendulum, wisp AI, and lightning.
expect {
    s2 = update(finish, 1, "n")
    s3 = update(init(0), 1, "3")
    s2.stage == 2 and s2.wave == 2 and s2.bonus_pts == 415 and is_pendulum(s2, pendulum_pos(s2, 0, 0).x, 12, 0)
    and s3.stage == 3 and s3.wave == 3 and lightning_active(s3, lightning_lane(s3, 3), 3)
}

# Oracle 4: Hardened R3 JSON restore clamps overflow/negative/malformed fields and enforces flood limit.
expect {
    bad_huge = restore("R3{\"v\":3,\"stage\":99,\"depth\":999,\"ticks\":99999999999999999999,\"gusts\":99,\"phase\":\"in_progress\",\"tape\":\"sa<script>\"}")
    bad_neg = restore("R3{\"v\":3,\"stage\":-1,\"difficulty\":-3,\"x\":-5,\"gusts\":-2,\"phase\":\"paused\"}")
    bad_flood = restore("R3{\"v\":3,\"stage\":1,\"ticks\":24,\"phase\":\"in_progress\"}")
    bad_flood_paused = restore("R3{\"v\":3,\"stage\":1,\"ticks\":24,\"paused\":true,\"phase\":\"in_progress\"}")
    bad_landed = restore("R3{\"v\":3,\"stage\":1,\"depth\":30,\"gusts\":1,\"ticks\":14,\"paused\":true,\"phase\":\"in_progress\"}")
    bad_grounded = restore("R3{\"v\":3,\"stage\":1,\"depth\":30,\"gusts\":0,\"ticks\":14,\"phase\":\"in_progress\"}")
    bad_huge.stage == 3 and bad_huge.depth == 42 and bad_huge.ticks == 0 and bad_huge.gusts == 3 and bad_huge.tape == "sas" and bad_huge.phase == "landed"
    and bad_neg.stage == 1 and bad_neg.difficulty == 2 and bad_neg.phase == "paused"
    and bad_flood.phase == "flooded"
    and bad_flood_paused.phase == "flooded" and !bad_flood_paused.paused and wants(bad_flood_paused) == "{}"
    and bad_landed.phase == "landed" and !bad_landed.paused and wants(bad_landed) == "{}"
    and bad_grounded.phase == "grounded" and wants(bad_grounded) == "{}"
}

# Oracle 5: Records emit valid arcade MML, JSON-escaped cues, waves, and declarative scene.
expect {
    rec = records(play(init(0), "s"))
    Str.contains(rec, "\"theme\":\"arcade\"")
    and Str.contains(rec, "\"mml\":\"T132")
    and Str.contains(rec, "\"wave\":1")
    and Str.contains(rec, "\"scene\":{")
    and Str.contains(rec, "\"audio_cues\":[")
}

# Oracle 6: Stage 2/3 snapshots roundtrip identically via R3 JSON format.
expect {
    s2 = play(update(finish, 1, "n"), "ss")
    Str.starts_with(snapshot(s2), "R3") and restore(snapshot(s2)) == s2
}

# Oracle 7: Wisp AI moves toward the diver on even ticks in Stage 2+.
expect {
    s2 = { ..init_stage(0, 2, 2, 0), x: 6, depth: 15, wisp_x: 1, wisp_y: 12 }
    next_w = step_wisp(s2, 2)
    next_w.x == 2 and next_w.y == 13
}

# Oracle 8: R resets cleanly while paused, and closing Help when not resuming gameplay omits "resume" cue.
expect {
    paused = update(play(init(0), "s"), 1, "p")
    reset_m = update(paused, 1, "r")
    help_paused = update(paused, 1, "?")
    closed_paused = update(help_paused, 1, "Escape")
    closed_title = update(update(init(0), 1, "?"), 1, "Escape")
    closed_won = update(update(finish, 1, "?"), 1, "Escape")
    reset_m == init(0)
    and !reset_m.paused
    and reset_m.phase == "in_progress"
    and closed_paused.paused
    and !List.contains(closed_paused.cues, "resume")
    and !List.contains(closed_title.cues, "resume")
    and !List.contains(closed_won.cues, "resume")
}

# Oracle 9: Stage 3 pendulum at (1, 28) on tick 9 takes precedence over Bell in scene_json (matching row()).
expect {
    s3 = { ..init_stage(0, 2, 3, 0), ticks: 9, depth: 24, x: 4 }
    rec = records(s3)
    Str.contains(row(s3, 28), "P")
    and Str.contains(rec, "\"kind\":\"hazard\",\"role\":\"hazard\",\"x\":1,\"y\":4")
    and !Str.contains(rec, "\"kind\":\"bell\",\"role\":\"pickup\",\"x\":1,\"y\":4")
}

# Oracle 10: Stage 3 lightning warning is not shadowed by gusts == 0, and grate hints match S2/S3 depths.
expect {
    bolt_warn = { ..init_stage(0, 2, 3, 0), ticks: 2, x: 1, depth: 6, gusts: 0 }
    s2_22 = { ..init_stage(0, 2, 2, 0), ticks: 8, x: 4, depth: 22, gusts: 1 }
    s2_28 = { ..init_stage(0, 2, 2, 0), ticks: 10, x: 4, depth: 28, gusts: 1 }
    s3_34 = { ..init_stage(0, 2, 3, 0), ticks: 12, x: 4, depth: 34, gusts: 1 }
    Str.contains(hint(bolt_warn), "Lightning")
    and !Str.contains(hint(s2_22), "Final grate")
    and Str.contains(hint(s2_22), "Grate at 24")
    and Str.contains(hint(s2_28), "Final grate at 30")
    and Str.contains(hint(s3_34), "Final grate at 36")
}
