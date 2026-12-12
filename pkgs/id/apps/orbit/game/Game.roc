import lib.RocJson
import lib.Screen

# Orbit Arcade: deterministic lockstep shooter on a 4x4 board.
#
# Controls are queued for tick + 1 via QueueControls, redelivered idempotently
# via Redeliver, rendered without mutating simulation via RenderFrames, and
# stepped monotonically via Tick.

Piece : { id : Str, x : I64, y : I64 }

Order : { id : Str, for_tick : U64, steer : I64, fire : Bool }

Model : {
    tick : U64,
    cannon : I64,
    enemies : List(Piece),
    heading : I64,
    shots : List(Piece),
    pending : List(Order),
    score : U64,
    phase : Str,
    outcome : Str,
    folded : List(Str),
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

board_w : I64
board_w = 4

board_h : I64
board_h = 4

cannon_row : I64
cannon_row = 3

formation_move_every : U64
formation_move_every = 4

score_per_hit : U64
score_per_hit = 10

folded_limit : U64
folded_limit = 32

initial : Model
initial = {
    tick: 0,
    cannon: 2,
    enemies: [{ id: "T", x: 3, y: 2 }],
    heading: 1,
    shots: [],
    pending: [],
    score: 0,
    phase: "active",
    outcome: "",
    folded: [],
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(ev) {
            Err(_) => { ..model, outcome: "refused" }
            Ok(cmd) => {
                kind = string_field(cmd, "kind")
                if kind == "QueueControls" {
                    queue_controls(model, cmd)
                } else if kind == "Redeliver" {
                    redeliver(model, cmd)
                } else if kind == "Tick" {
                    advance_tick(model, cmd)
                } else if kind == "RenderFrames" {
                    { ..model, outcome: "presentation-only" }
                } else if kind == "NewWave" {
                    new_wave(model)
                } else if kind == "Reset" {
                    initial
                } else {
                    { ..model, outcome: "refused" }
                }
            }
        }
    }

knows : Model, Str -> Bool
knows = |model, id|
    List.any(model.pending, |o| o.id == id) or List.any(model.folded, |s| s == id)

queue_controls : Model, RocJson -> Model
queue_controls = |model, cmd|
    match parse_order(cmd) {
        Err(_) => { ..model, outcome: "refused" }
        Ok(order) =>
            if knows(model, order.id) {
                { ..model, outcome: "already-folded" }
            } else if model.phase != "active" {
                { ..model, outcome: "refused-phase" }
            } else if order.for_tick != model.tick + 1 {
                { ..model, outcome: "refused-tick" }
            } else if List.any(model.pending, |q| q.for_tick == order.for_tick) {
                { ..model, outcome: "refused-occupied" }
            } else {
                { ..model, pending: List.append(model.pending, order), outcome: "queued" }
            }
    }

redeliver : Model, RocJson -> Model
redeliver = |model, cmd| {
    ref_id = string_field(cmd, "ref")
    if ref_id == "" {
        { ..model, outcome: "refused" }
    } else if knows(model, ref_id) {
        { ..model, outcome: "already-folded" }
    } else {
        { ..model, outcome: "unknown-ref" }
    }
}

new_wave : Model -> Model
new_wave = |model|
    if model.phase == "active" {
        { ..model, outcome: "refused-phase" }
    } else {
        {
            ..model,
            cannon: initial.cannon,
            enemies: initial.enemies,
            heading: initial.heading,
            shots: [],
            pending: [],
            phase: "active",
            outcome: "new-wave",
        }
    }

advance_tick : Model, RocJson -> Model
advance_tick = |model, cmd|
    match opt_u64_field(cmd, "number") {
        Err(_) => { ..model, outcome: "refused" }
        Ok(number) =>
            if number <= model.tick {
                { ..model, outcome: "already-advanced" }
            } else if model.phase != "active" {
                { ..model, outcome: "refused-phase" }
            } else if number != model.tick + 1 {
                { ..model, outcome: "refused-gap" }
            } else {
                step_simulation(model, number)
            }
    }

step_simulation : Model, U64 -> Model
step_simulation = |model, number| {
    due = List.keep_if(model.pending, |o| o.for_tick == number)
    later = List.keep_if(model.pending, |o| o.for_tick != number)

    applied = List.fold(
        due,
        { cannon: model.cannon, shots: model.shots, folded: model.folded },
        |acc, order| {
            steered = clamp_i64(acc.cannon + order.steer, 0, board_w - 1)
            next_shots =
                if order.fire {
                    List.append(acc.shots, { id: order.id, x: steered, y: cannon_row })
                } else {
                    acc.shots
                }
            next_folded = append_folded(acc.folded, order.id)
            { cannon: steered, shots: next_shots, folded: next_folded }
        },
    )

    moved_shots = List.keep_if(
        List.map(applied.shots, |s| { id: s.id, x: s.x, y: s.y - 1 }),
        |s| s.y >= 0,
    )

    moved_form =
        if number % formation_move_every == 0 and !List.is_empty(model.enemies) {
            blocked = List.any(model.enemies, |t| {
                nx = t.x + model.heading
                nx < 0 or nx >= board_w
            })
            if blocked {
                {
                    enemies: List.map(model.enemies, |t| { id: t.id, x: t.x, y: t.y + 1 }),
                    heading: 0 - model.heading,
                    moved_tag: "descend",
                }
            } else {
                {
                    enemies: List.map(model.enemies, |t| { id: t.id, x: t.x + model.heading, y: t.y }),
                    heading: model.heading,
                    moved_tag: "shift",
                }
            }
        } else {
            { enemies: model.enemies, heading: model.heading, moved_tag: "" }
        }

    collided = List.fold(
        moved_shots,
        { enemies: moved_form.enemies, remaining_shots: [], hits: [] },
        |acc, shot|
            match find_enemy(acc.enemies, shot.x, shot.y) {
                Ok(hit_enemy) => {
                    kept_enemies = remove_first_enemy(acc.enemies, hit_enemy.id)
                    { enemies: kept_enemies, remaining_shots: acc.remaining_shots, hits: List.append(acc.hits, hit_enemy.id) }
                }

                Err(_) => {
                    enemies: acc.enemies,
                    remaining_shots: List.append(acc.remaining_shots, shot),
                    hits: acc.hits,
                }
            },
    )

    next_score = model.score + List.len(collided.hits) * score_per_hit
    next_phase =
        if List.is_empty(collided.enemies) {
            "wave-clear"
        } else if List.any(collided.enemies, |t| t.y >= cannon_row) {
            "overrun"
        } else {
            "active"
        }

    hit_str = Str.join_with(collided.hits, "-")
    outcome =
        if !List.is_empty(collided.hits) and next_phase == "wave-clear" {
            "hit-${hit_str}-and-clear"
        } else if !List.is_empty(collided.hits) {
            "hit-${hit_str}"
        } else if next_phase == "wave-clear" {
            "clear"
        } else if next_phase == "overrun" {
            "overrun"
        } else if moved_form.moved_tag != "" {
            moved_form.moved_tag
        } else {
            "advanced"
        }

    {
        tick: number,
        cannon: applied.cannon,
        enemies: collided.enemies,
        heading: moved_form.heading,
        shots: collided.remaining_shots,
        pending: later,
        score: next_score,
        phase: next_phase,
        outcome: outcome,
        folded: applied.folded,
    }
}

find_enemy : List(Piece), I64, I64 -> Try(Piece, {})
find_enemy = |enemies, x, y|
    match List.first(List.keep_if(enemies, |t| t.x == x and t.y == y)) {
        Ok(p) => Ok(p)
        Err(_) => Err({})
    }

remove_first_enemy : List(Piece), Str -> List(Piece)
remove_first_enemy = |enemies, id|
    List.fold(enemies, { removed: Bool.False, out: [] }, |acc, t|
        if !acc.removed and t.id == id {
            { removed: Bool.True, out: acc.out }
        } else {
            { removed: acc.removed, out: List.append(acc.out, t) }
        }).out

append_folded : List(Str), Str -> List(Str)
append_folded = |folded, id| {
    trimmed = if List.len(folded) >= folded_limit { List.drop_first(folded, 1) } else { folded }
    List.append(trimmed, id)
}

parse_order : RocJson -> Try(Order, {})
parse_order = |cmd| {
    id = string_field(cmd, "id")
    if id == "" {
        Err({})
    } else {
        match opt_u64_field(cmd, "for_tick") {
            Err(_) => Err({})
            Ok(for_tick) =>
                match opt_i64_field(cmd, "steer") {
                    Err(_) => Err({})
                    Ok(steer) =>
                        if steer < -1 or steer > 1 {
                            Err({})
                        } else {
                            match opt_bool_field(cmd, "fire") {
                                Err(_) => Err({})
                                Ok(fire) => Ok({ id: id, for_tick: for_tick, steer: steer, fire: fire })
                            }
                        }
                }
        }
    }
}

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    s0 = Screen.put_text(Screen.new(32, 8), 0, 0, "Orbit Arcade", plain)
    s1 = List.fold([0, 1, 2, 3], s0, |screen, y|
        Screen.put_text(screen, 0, y + 1, row_text(model, y.to_i64_wrap()), plain))
    dir_str = if model.heading > 0 { "E" } else { "W" }
    s2 = Screen.put_text(s1, 0, 5, "tick=${model.tick.to_str()} score=${model.score.to_str()} dir=${dir_str}", plain)
    last = if model.outcome == "" { "-" } else { model.outcome }
    s3 = Screen.put_text(s2, 0, 6, "${model.phase} ${last}", plain)
    Screen.render_json(s3)
}

row_text : Model, I64 -> Str
row_text = |model, y| Str.join_with(List.map([0, 1, 2, 3], |x| glyph(model, x, y)), " ")

glyph : Model, I64, I64 -> Str
glyph = |model, x, y|
    if y == cannon_row and x == model.cannon {
        "A"
    } else if List.any(model.enemies, |t| t.x == x and t.y == y) {
        "T"
    } else if List.any(model.shots, |s| s.x == x and s.y == y) {
        "|"
    } else {
        "."
    }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_summary : Model -> Str
result_summary = |model|
    "Orbit Arcade tick ${model.tick.to_str()} score ${model.score.to_str()} (${model.phase})"

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "cannon", value: RocJson.Array([RocJson.Number(model.cannon.to_str()), RocJson.Number(cannon_row.to_str())]) },
        { key: "targets", value: RocJson.Array(List.map(model.enemies, piece_json)) },
        { key: "formation_direction", value: RocJson.String(if model.heading > 0 { "E" } else { "W" }) },
        { key: "shots", value: RocJson.Array(List.map(model.shots, piece_json)) },
        { key: "pending", value: RocJson.Array(List.map(model.pending, order_json)) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("orbit") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("pilot")]) },
                { key: "score", value: RocJson.Number(model.score.to_str()) },
                { key: "outcome", value: RocJson.String(model.phase) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "cannon", value: RocJson.Array([RocJson.Number(model.cannon.to_str()), RocJson.Number(cannon_row.to_str())]) },
        { key: "targets", value: RocJson.Array(List.map(model.enemies, piece_json)) },
        { key: "formation_direction", value: RocJson.String(if model.heading > 0 { "E" } else { "W" }) },
        { key: "shots", value: RocJson.Array(List.map(model.shots, piece_json)) },
        { key: "pending", value: RocJson.Array(List.map(model.pending, order_json)) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "folded", value: RocJson.Array(List.map(model.folded, |id| RocJson.String(id))) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => initial
        Ok(doc) =>
            match opt_u64_field(doc, "v") {
                Err(_) => initial
                Ok(ver) =>
                    if ver != 1 {
                        initial
                    } else {
                        tick = match opt_u64_field(doc, "tick") {
                            Ok(n) => n
                            Err(_) => 0
                        }
                        cannon = match RocJson.as_array(field(doc, "cannon")) {
                            Ok(items) =>
                                match List.get(items, 0) {
                                    Ok(c0) => clamp_i64(parse_i64(c0, 2), 0, board_w - 1)
                                    Err(_) => 2
                                }

                            Err(_) => 2
                        }
                        heading = if string_field(doc, "formation_direction") == "W" { -1 } else { 1 }
                        raw_phase = string_field(doc, "phase")
                        phase = if raw_phase == "wave-clear" or raw_phase == "overrun" { raw_phase } else { "active" }
                        score = match opt_u64_field(doc, "score") {
                            Ok(s) => s
                            Err(_) => 0
                        }
                        enemies = List.fold(array_field(doc, "targets"), [], |acc, item|
                            match parse_piece(item) {
                                Ok(p) => List.append(acc, p)
                                Err(_) => acc
                            })
                        shots = List.fold(array_field(doc, "shots"), [], |acc, item|
                            match parse_piece(item) {
                                Ok(p) => List.append(acc, p)
                                Err(_) => acc
                            })
                        pending = List.fold(array_field(doc, "pending"), [], |acc, item|
                            match parse_order(item) {
                                Ok(o) => List.append(acc, o)
                                Err(_) => acc
                            })
                        folded = List.take_first(
                            List.keep_if(
                                List.map(array_field(doc, "folded"), |item|
                                    match RocJson.as_string(item) {
                                        Ok(s) => s
                                        Err(_) => ""
                                    }),
                                |s| s != "",
                            ),
                            folded_limit,
                        )
                        {
                            tick: tick,
                            cannon: cannon,
                            enemies: enemies,
                            heading: heading,
                            shots: shots,
                            pending: pending,
                            score: score,
                            phase: phase,
                            outcome: string_field(doc, "outcome"),
                            folded: folded,
                        }
                    }
            }
    }

# --- helpers ---------------------------------------------------------------

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

piece_json : Piece -> RocJson
piece_json = |p| RocJson.Object([
    { key: "id", value: RocJson.String(p.id) },
    { key: "at", value: RocJson.Array([RocJson.Number(p.x.to_str()), RocJson.Number(p.y.to_str())]) },
])

order_json : Order -> RocJson
order_json = |o| RocJson.Object([
    { key: "id", value: RocJson.String(o.id) },
    { key: "for_tick", value: RocJson.Number(o.for_tick.to_str()) },
    { key: "steer", value: RocJson.Number(o.steer.to_str()) },
    { key: "fire", value: RocJson.Bool(o.fire) },
])

parse_piece : RocJson -> Try(Piece, {})
parse_piece = |item| {
    id = string_field(item, "id")
    if id == "" {
        Err({})
    } else {
        match RocJson.as_array(field(item, "at")) {
            Ok(at) => {
                x = match List.get(at, 0) {
                    Ok(v) => clamp_i64(parse_i64(v, 0), 0, board_w - 1)
                    Err(_) => 0
                }
                y = match List.get(at, 1) {
                    Ok(v) => clamp_i64(parse_i64(v, 0), 0, board_h - 1)
                    Err(_) => 0
                }
                Ok({ id: id, x: x, y: y })
            }

            Err(_) => Err({})
        }
    }
}

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "orbit attempted to encode an invalid JSON value"
    }

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

array_field = |value, key|
    match RocJson.as_array(field(value, key)) {
        Ok(items) => items
        Err(_) => []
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

parse_i64 : RocJson, I64 -> I64
parse_i64 = |value, fallback|
    match RocJson.as_number(value) {
        Ok(text) =>
            match I64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }

        Err(_) => fallback
    }

opt_bool_field : RocJson, Str -> Try(Bool, {})
opt_bool_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_bool(found) {
                Ok(b) => Ok(b)
                Err(_) => Err({})
            }

        Err(_) => Err({})
    }

# --- tests -----------------------------------------------------------------

o1 = update(init(1), 1, "{\"kind\":\"QueueControls\",\"id\":\"q1\",\"for_tick\":1,\"steer\":1,\"fire\":true}")
o2 = update(o1, 1, "{\"kind\":\"RenderFrames\",\"count\":120}")
o3 = update(o2, 1, "{\"kind\":\"Tick\",\"number\":1,\"event\":\"t1\"}")

expect o1.outcome == "queued"
expect o2.outcome == "presentation-only" and o2.tick == 0 and o2.score == 0
expect o3.tick == 1 and o3.score == 10 and o3.outcome == "hit-T-and-clear" and o3.phase == "wave-clear"

o_neg1 = update(init(1), 1, "{\"kind\":\"QueueControls\",\"id\":\"q1\",\"for_tick\":1,\"steer\":1,\"fire\":false}")
expect update(o_neg1, 1, "{\"kind\":\"Redeliver\",\"ref\":\"q1\"}").outcome == "already-folded"
expect update(o_neg1, 1, "{\"kind\":\"QueueControls\",\"id\":\"q1b\",\"for_tick\":1,\"steer\":-1,\"fire\":true}").outcome == "refused-occupied"
expect update(o_neg1, 1, "{\"kind\":\"Tick\",\"number\":3,\"event\":\"t3\"}").outcome == "refused-gap"
o_t1 = update(o_neg1, 1, "{\"kind\":\"Tick\",\"number\":1,\"event\":\"t1\"}")
expect update(o_t1, 1, "{\"kind\":\"Tick\",\"number\":1,\"event\":\"t1-dup\"}").outcome == "already-advanced"
expect update(o_t1, 1, "{\"kind\":\"QueueControls\",\"id\":\"q-past\",\"for_tick\":1,\"steer\":0,\"fire\":false}").outcome == "refused-tick"
expect restore(snapshot(o3)) == o3
expect restore("<<<malformed>>>") == initial
