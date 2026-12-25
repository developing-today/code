import lib.RocJson
import lib.Screen

# Orbit Arcade: deterministic lockstep shooter on a 4x4 board.
#
# Goal: blast every invader (T) before one descends onto your row (A).
# Clearing a wave wins it; Next starts a harder wave (more invaders,
# lower starts, faster formation, richer hits) keeping score and tick.
# An invader landing on the cannon row is an overrun: you lose the wave,
# Next retries it, Reset starts a fresh run at wave 1.
#
# Humans play with plain words/buttons (left/right/fire/step/hint/next/
# reset/help, case-insensitive, a/d/f/s aliases, "left fire" combos).
# A plain move/fire canonicalises to a deterministic QueueControls order
# (id "pilot-<tick+1>") for the next tick and immediately runs that tick,
# so replaying the same words reproduces the same model. Step runs the
# next tick alone, applying any order already queued for it.
#
# The JSON lockstep protocol is unchanged: controls are queued for
# tick + 1 via QueueControls, redelivered idempotently via Redeliver,
# rendered without mutating simulation via RenderFrames, and stepped
# monotonically via Tick. Formation movement is paced by a wave-local
# clock (wave_tick) so every wave plays identically whenever it starts.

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
    wave : U64,
    wave_tick : U64,
    message : Str,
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

folded_limit : U64
folded_limit = 32

# Formation pace and scoring escalate with the wave. Wave 1 keeps the
# original every-4-ticks pace and 10 points per hit.
formation_move_every : U64 -> U64
formation_move_every = |wave|
    if wave <= 3 {
        4
    } else if wave <= 5 {
        3
    } else {
        2
    }

score_per_hit : U64 -> U64
score_per_hit = |wave| 10 * (if wave > 9 { 9 } else { wave })

# Deterministic wave table. Wave 1 is the original single low invader;
# later waves add invaders, a second rank, then a low front rank.
# Waves past 5 repeat the wave-5 formation at the fastest pace.
wave_enemies : U64 -> List(Piece)
wave_enemies = |wave|
    if wave <= 1 {
        [{ id: "T", x: 3, y: 2 }]
    } else if wave == 2 {
        [{ id: "a", x: 0, y: 1 }, { id: "b", x: 2, y: 1 }]
    } else if wave == 3 {
        [{ id: "a", x: 0, y: 1 }, { id: "b", x: 2, y: 1 }, { id: "c", x: 1, y: 0 }]
    } else if wave == 4 {
        [
            { id: "a", x: 0, y: 1 },
            { id: "b", x: 2, y: 1 },
            { id: "c", x: 0, y: 0 },
            { id: "d", x: 2, y: 0 },
        ]
    } else {
        [
            { id: "a", x: 1, y: 2 },
            { id: "b", x: 3, y: 2 },
            { id: "c", x: 0, y: 1 },
            { id: "d", x: 2, y: 1 },
        ]
    }

initial : Model
initial = {
    tick: 0,
    cannon: 2,
    enemies: wave_enemies(1),
    heading: 1,
    shots: [],
    pending: [],
    score: 0,
    phase: "active",
    outcome: "",
    folded: [],
    wave: 1,
    wave_tick: 0,
    message: "Your move: Right, then Fire - or type hint for a nudge.",
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else if Str.starts_with(Str.trim(ev), "{") {
        update_json(model, ev)
    } else {
        plain_command(model, canonical(ev))
    }

update_json : Model, Str -> Model
update_json = |model, ev|
    match RocJson.decode(ev) {
        Err(_) => {
            ..model,
            outcome: "refused",
            message: "Malformed JSON. Send a command like left, or valid JSON.",
        }

        Ok(cmd) => {
            kind = RocJson.get_string_or(cmd, "kind", "")
            if kind == "QueueControls" {
                queue_controls(model, cmd)
            } else if kind == "Redeliver" {
                redeliver(model, cmd)
            } else if kind == "Tick" {
                advance_tick(model, cmd)
            } else if kind == "RenderFrames" {
                { ..model, outcome: "presentation-only" }
            } else if kind == "NewWave" or kind == "Next" {
                new_wave(model)
            } else if kind == "Reset" {
                reset_run(model)
            } else if kind == "Help" {
                help_model(model)
            } else if kind == "Hint" {
                hint_model(model)
            } else {
                {
                    ..model,
                    outcome: "refused",
                    message: "Unknown JSON kind. Use QueueControls, Tick, NewWave, Reset.",
                }
            }
        }
    }

# Canonical plain-text form: trimmed, lowercased, brackets/commas treated
# as spaces, runs of spaces collapsed. "LEFT", "[Left]" and "a" therefore
# fold to the same order and the same replay/snapshot state.
canonical : Str -> Str
canonical = |raw| {
    bytes = List.map(Str.to_utf8(Str.trim(raw)), |b|
        if b >= 65 and b <= 90 {
            b + 32
        } else if b == 9 or b == 33 or b == 44 or b == 46 or b == 59 or b == 91 or b == 93 {
            32
        } else {
            b
        })
    text = match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
    Str.join_with(List.keep_if(Str.split_on(text, " "), |p| p != ""), " ")
}

plain_command : Model, Str -> Model
plain_command = |model, cmd|
    if cmd == "" {
        {
            ..model,
            outcome: "refused",
            message: "No command given. Try left, right, fire, step or help.",
        }
    } else if cmd == "help" or cmd == "?" or cmd == "commands" {
        help_model(model)
    } else if cmd == "hint" or cmd == "clue" {
        hint_model(model)
    } else if cmd == "reset" or cmd == "restart" or cmd == "new" {
        reset_run(model)
    } else if cmd == "next" or cmd == "wave" or cmd == "continue" {
        new_wave(model)
    } else if cmd == "left" or cmd == "a" or cmd == "h" or cmd == "west" {
        plain_action(model, -1, Bool.False)
    } else if cmd == "right" or cmd == "d" or cmd == "l" or cmd == "east" {
        plain_action(model, 1, Bool.False)
    } else if cmd == "fire" or cmd == "shoot" or cmd == "f" {
        plain_action(model, 0, Bool.True)
    } else if cmd == "left fire" or cmd == "fire left" or cmd == "a fire" {
        plain_action(model, -1, Bool.True)
    } else if cmd == "right fire" or cmd == "fire right" or cmd == "d fire" {
        plain_action(model, 1, Bool.True)
    } else if cmd == "step" or cmd == "wait" or cmd == "tick" or cmd == "advance" or cmd == "pass" or cmd == "s" {
        if model.phase != "active" {
            { ..model, outcome: "refused-phase", message: phase_message(model) }
        } else {
            advance_tick_number(model, model.tick + 1)
        }
    } else {
        {
            ..model,
            outcome: "refused",
            message: "Unknown command. Try left, right, fire, step or help.",
        }
    }

# One human action = one lockstep tick: queue the canonical order for
# tick + 1, then run that tick. If an order already occupies tick + 1
# (queued over JSON), refuse and point at Step instead of stealing it.
plain_action : Model, I64, Bool -> Model
plain_action = |model, steer, fire|
    if model.phase != "active" {
        { ..model, outcome: "refused-phase", message: phase_message(model) }
    } else if List.any(model.pending, |q| q.for_tick == model.tick + 1) {
        {
            ..model,
            outcome: "refused-occupied",
            message: "Refused: tick ${(model.tick + 1).to_str()} is queued already - Step runs it.",
        }
    } else {
        order = {
            id: "pilot-${(model.tick + 1).to_str()}",
            for_tick: model.tick + 1,
            steer: steer,
            fire: fire,
        }
        queued = queue_order(model, order)
        if queued.outcome == "queued" {
            advance_tick_number(queued, model.tick + 1)
        } else {
            queued
        }
    }

help_model : Model -> Model
help_model = |model| {
    ..model,
    outcome: "help",
    message: "Help: Left/Right move, Fire shoots, Step waits one tick.",
}

hint_model : Model -> Model
hint_model = |model| { ..model, outcome: "hint", message: hint_text(model) }

hint_text : Model -> Str
hint_text = |model|
    if model.phase != "active" {
        phase_message(model)
    } else if List.any(model.pending, |q| q.for_tick == model.tick + 1) {
        "Hint: Step runs the controls already queued for this tick."
    } else {
        match List.first(model.enemies) {
            Err(_) => "Hint: no invaders left - Next starts a harder wave."
            Ok(first) => {
                target = List.fold(model.enemies, first, |best, e|
                    if e.y > best.y or (e.y == best.y and abs_i64(e.x - model.cannon) < abs_i64(best.x - model.cannon)) {
                        e
                    } else {
                        best
                    })
                if model.cannon < target.x {
                    "Hint: move Right toward column ${(target.x + 1).to_str()}, then Fire."
                } else if model.cannon > target.x {
                    "Hint: move Left toward column ${(target.x + 1).to_str()}, then Fire."
                } else if target.y >= 2 {
                    "Hint: Fire now - a direct hit on the low invader!"
                } else {
                    "Hint: Fire - the shot climbs one row each tick."
                }
            }
        }
    }

phase_message : Model -> Str
phase_message = |model|
    if model.phase == "wave-clear" {
        "Wave clear already - Next for a harder wave, or Reset."
    } else {
        "Overrun - Next retries this wave, Reset restarts."
    }

reset_run : Model -> Model
reset_run = |_model| {
    ..initial,
    outcome: "reset",
    message: "New run - wave 1. Move Right, then Fire.",
}

knows : Model, Str -> Bool
knows = |model, id|
    List.any(model.pending, |o| o.id == id) or List.any(model.folded, |s| s == id)

queue_controls : Model, RocJson -> Model
queue_controls = |model, cmd|
    match parse_order(cmd) {
        Err(_) => {
            ..model,
            outcome: "refused",
            message: "Refused: order needs id, for_tick, steer -1..1, fire.",
        }

        Ok(order) => queue_order(model, order)
    }

queue_order : Model, Order -> Model
queue_order = |model, order|
    if knows(model, order.id) {
        {
            ..model,
            outcome: "already-folded",
            message: "Already folded - that order will not run twice.",
        }
    } else if model.phase != "active" {
        { ..model, outcome: "refused-phase", message: phase_message(model) }
    } else if order.for_tick != model.tick + 1 {
        {
            ..model,
            outcome: "refused-tick",
            message: "Refused: queue controls for tick ${(model.tick + 1).to_str()} exactly.",
        }
    } else if List.any(model.pending, |q| q.for_tick == order.for_tick) {
        {
            ..model,
            outcome: "refused-occupied",
            message: "Refused: tick ${order.for_tick.to_str()} is queued already - Step runs it.",
        }
    } else {
        {
            ..model,
            pending: List.append(model.pending, order),
            outcome: "queued",
            message: "Queued for tick ${order.for_tick.to_str()} - Step runs it.",
        }
    }

redeliver : Model, RocJson -> Model
redeliver = |model, cmd| {
    ref_id = RocJson.get_string_or(cmd, "ref", "")
    if ref_id == "" {
        {
            ..model,
            outcome: "refused",
            message: "Refused: Redeliver needs a ref id.",
        }
    } else if knows(model, ref_id) {
        {
            ..model,
            outcome: "already-folded",
            message: "Already folded - that order will not run twice.",
        }
    } else {
        {
            ..model,
            outcome: "unknown-ref",
            message: "Unknown ref - nothing was folded under that id.",
        }
    }
}

# Next after a clear escalates to the following wave; Next after an
# overrun retries the same wave. Score, tick and folded ids are kept,
# so the run (and its lockstep history) continues either way.
new_wave : Model -> Model
new_wave = |model|
    if model.phase == "active" {
        {
            ..model,
            outcome: "refused-phase",
            message: "Refused: clear this wave first - or Reset the run.",
        }
    } else {
        wave = if model.phase == "wave-clear" { model.wave + 1 } else { model.wave }
        enemies = wave_enemies(wave)
        {
            ..model,
            cannon: initial.cannon,
            enemies: enemies,
            heading: initial.heading,
            shots: [],
            pending: [],
            phase: "active",
            outcome: "new-wave",
            wave: wave,
            wave_tick: 0,
            message: "Wave ${wave.to_str()}: ${List.len(enemies).to_str()} invader(s), formation every ${formation_move_every(wave).to_str()} ticks.",
        }
    }

advance_tick : Model, RocJson -> Model
advance_tick = |model, cmd|
    match opt_u64_field(cmd, "number") {
        Err(_) => {
            ..model,
            outcome: "refused",
            message: "Refused: Tick needs a number.",
        }

        Ok(number) => advance_tick_number(model, number)
    }

advance_tick_number : Model, U64 -> Model
advance_tick_number = |model, number|
    if number <= model.tick {
        {
            ..model,
            outcome: "already-advanced",
            message: "Already advanced past tick ${number.to_str()}; nothing replayed.",
        }
    } else if model.phase != "active" {
        { ..model, outcome: "refused-phase", message: phase_message(model) }
    } else if number != model.tick + 1 {
        {
            ..model,
            outcome: "refused-gap",
            message: "Refused: ticks run in order - next tick is ${(model.tick + 1).to_str()}.",
        }
    } else {
        step_simulation(model, number)
    }

step_simulation : Model, U64 -> Model
step_simulation = |model, number| {
    due = List.keep_if(model.pending, |o| o.for_tick == number)
    later = List.keep_if(model.pending, |o| o.for_tick != number)
    wave_tick = model.wave_tick + 1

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
        if wave_tick % formation_move_every(model.wave) == 0 and !List.is_empty(model.enemies) {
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

    points = List.len(collided.hits) * score_per_hit(model.wave)
    next_score = model.score + points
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

    message =
        if next_phase == "overrun" {
            "Overrun - you lose. Next retries wave ${model.wave.to_str()}; Reset restarts."
        } else if next_phase == "wave-clear" and points > 0 {
            "Hit! +${points.to_str()} - wave clear, you win! Next is harder."
        } else if next_phase == "wave-clear" {
            "Wave clear - you win! Next starts a harder wave."
        } else if points > 0 {
            "Hit! +${points.to_str()} points. ${List.len(collided.enemies).to_str()} invader(s) left."
        } else if moved_form.moved_tag == "descend" {
            "Formation descended! Kill the low invader soon."
        } else if moved_form.moved_tag == "shift" {
            if moved_form.heading > 0 {
                "Formation shifted east. Lead your shots."
            } else {
                "Formation shifted west. Lead your shots."
            }
        } else if !List.is_empty(collided.remaining_shots) {
            "Shot climbing - formation holds its row this tick."
        } else {
            "Tick ${number.to_str()} - formation holds. Aim, then Fire."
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
        wave: model.wave,
        wave_tick: wave_tick,
        message: message,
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
    id = RocJson.get_string_or(cmd, "id", "")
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

moves_in : Model -> U64
moves_in = |model| formation_move_every(model.wave) - (model.wave_tick % formation_move_every(model.wave))

lowest_row : Model -> I64
lowest_row = |model| List.fold(model.enemies, -1, |acc, t| if t.y > acc { t.y } else { acc })

in_danger : Model -> Bool
in_danger = |model| model.phase == "active" and lowest_row(model) >= 2

descends_next : Model -> Bool
descends_next = |model|
    moves_in(model) == 1 and List.any(model.enemies, |t| t.x + model.heading < 0 or t.x + model.heading >= board_w)

formation_line : Model -> Str
formation_line = |model|
    if model.phase == "wave-clear" {
        "No invaders left - the orbit is yours, pilot."
    } else if model.phase == "overrun" {
        "An invader landed on your row and overran the cannon."
    } else if in_danger(model) and descends_next(model) {
        "!! DANGER: descent next tick overruns you - kill low T now !!"
    } else if in_danger(model) {
        "!! DANGER: a T is low - kill it before it descends !!"
    } else {
        "Formation moves in ${moves_in(model).to_str()} tick(s); lowest T row ${(lowest_row(model) + 1).to_str()}."
    }

guidance_line : Model -> Str
guidance_line = |model|
    if model.phase == "wave-clear" {
        "WAVE CLEAR - you win! [Next] wave ${(model.wave + 1).to_str()} harder, [Reset] new run."
    } else if model.phase == "overrun" {
        "OVERRUN - you lose. [Next] retry wave ${model.wave.to_str()}, [Reset] new run."
    } else {
        "Aim under a T, then Fire. Step waits; Hint suggests a move."
    }

view : Model -> Str
view = |model| {
    s0 = Screen.put_text(Screen.new(64, 13), 0, 0, "Orbit Arcade - wave ${model.wave.to_str()}", plain)
    s1 = Screen.put_text(s0, 0, 1, "Goal: blast every T before one lands on your bottom row.", plain)
    s2 = Screen.put_text(s1, 0, 2, "1 2 3 4   T=invader  |=shot  A=you (bottom row)", plain)
    s3 = List.fold([0, 1, 2, 3], s2, |screen, y|
        Screen.put_text(screen, 0, y + 3, row_text(model, y.to_i64_wrap()), plain))
    dir_str = if model.heading > 0 { "E" } else { "W" }
    s4 = Screen.put_text(s3, 0, 7, "Wave ${model.wave.to_str()}  Score ${model.score.to_str()}  Tick ${model.tick.to_str()}  Invaders ${List.len(model.enemies).to_str()}  Dir ${dir_str}", plain)
    s5 = Screen.put_text(s4, 0, 8, formation_line(model), plain)
    msg = if model.message == "" { initial.message } else { model.message }
    s6 = Screen.put_text(s5, 0, 9, msg, plain)
    s7 = Screen.put_text(s6, 0, 10, guidance_line(model), plain)
    s8 = Screen.put_text(s7, 0, 11, "[Left] [Right] [Fire] [Step] [Hint] [Next] [Reset] [Help]", plain)
    Screen.render_json(Screen.put_text(s8, 0, 12, "Type: left right fire step hint next reset help (a/d/f/s too)", plain))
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
    "Orbit Arcade wave ${model.wave.to_str()} tick ${model.tick.to_str()} score ${model.score.to_str()} (${model.phase})"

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
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "wave_tick", value: RocJson.Number(model.wave_tick.to_str()) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "formation_moves_in", value: RocJson.Number(moves_in(model).to_str()) },
        { key: "danger", value: RocJson.Bool(in_danger(model)) },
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

# Snapshot stays v1; wave/wave_tick/message are additive keys. Legacy
# snapshots without them restore as wave 1 with wave_tick = tick (which
# reproduces the original global-tick formation pace for wave 1).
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
        { key: "folded", value: RocJson.from_strings(model.folded) },
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "wave_tick", value: RocJson.Number(model.wave_tick.to_str()) },
        { key: "message", value: RocJson.String(model.message) },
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
                        cannon = match RocJson.as_array(RocJson.get_or_null(doc, "cannon")) {
                            Ok(items) =>
                                match List.get(items, 0) {
                                    Ok(c0) => clamp_i64(parse_i64(c0, 2), 0, board_w - 1)
                                    Err(_) => 2
                                }

                            Err(_) => 2
                        }
                        heading = if RocJson.get_string_or(doc, "formation_direction", "") == "W" { -1 } else { 1 }
                        raw_phase = RocJson.get_string_or(doc, "phase", "")
                        phase = if raw_phase == "wave-clear" or raw_phase == "overrun" { raw_phase } else { "active" }
                        score = match opt_u64_field(doc, "score") {
                            Ok(s) => s
                            Err(_) => 0
                        }
                        wave = match opt_u64_field(doc, "wave") {
                            Ok(w) => if w == 0 { 1 } else if w > 999 { 999 } else { w }
                            Err(_) => 1
                        }
                        wave_tick = match opt_u64_field(doc, "wave_tick") {
                            Ok(n) => n
                            Err(_) => tick
                        }
                        raw_message = RocJson.get_string_or(doc, "message", "")
                        message = if raw_message == "" { initial.message } else { raw_message }
                        enemies = List.fold(RocJson.get_array_or(doc, "targets", []), [], |acc, item|
                            match parse_piece(item) {
                                Ok(p) => List.append(acc, p)
                                Err(_) => acc
                            })
                        shots = List.fold(RocJson.get_array_or(doc, "shots", []), [], |acc, item|
                            match parse_piece(item) {
                                Ok(p) => List.append(acc, p)
                                Err(_) => acc
                            })
                        pending = List.fold(RocJson.get_array_or(doc, "pending", []), [], |acc, item|
                            match parse_order(item) {
                                Ok(o) => List.append(acc, o)
                                Err(_) => acc
                            })
                        folded = List.take_first(
                            List.keep_if(
                                List.map(RocJson.get_array_or(doc, "folded", []), |item|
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
                            outcome: RocJson.get_string_or(doc, "outcome", ""),
                            folded: folded,
                            wave: wave,
                            wave_tick: wave_tick,
                            message: message,
                        }
                    }
            }
    }

# --- helpers ---------------------------------------------------------------

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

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
    id = RocJson.get_string_or(item, "id", "")
    if id == "" {
        Err({})
    } else {
        match RocJson.as_array(RocJson.get_or_null(item, "at")) {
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

# Plain words/buttons play the whole game; aliases canonicalise identically.
expect update(init(1), 1, "LEFT") == update(init(1), 1, "[left]")
expect update(init(1), 1, "a") == update(init(1), 1, "Left")
expect update(init(1), 1, "SHOOT") == update(init(1), 1, "Fire")
expect update(init(1), 1, "dance").outcome == "refused" and update(init(1), 1, "dance").tick == 0
expect Str.contains(update(init(1), 1, "dance").message, "Unknown command")
expect Str.contains(update(init(1), 1, "help").message, "Left/Right move")
expect Str.contains(update(init(1), 1, "hint").message, "Right")
expect update(init(1), 1, "next").outcome == "refused-phase"
expect Str.contains(view(init(1)), "[Left] [Right] [Fire] [Step] [Hint] [Next] [Reset] [Help]")
expect Str.contains(view(init(1)), "Goal: blast every T")
expect Str.contains(view(init(1)), "DANGER")

# Play to completion, plain words only: clear wave 1, Next into the
# escalated wave 2 (2 invaders, 20 points a hit), clear it too.
p1 = update(init(1), 1, "right")
p2 = update(p1, 1, "fire")
expect p2.phase == "wave-clear" and p2.score == 10 and p2.tick == 2
p3 = update(p2, 1, "next")
expect p3.wave == 2 and p3.phase == "active" and List.len(p3.enemies) == 2 and p3.score == 10 and p3.tick == 2
p4 = update(p3, 1, "fire")
p5 = update(p4, 1, "step")
expect p5.score == 30 and List.len(p5.enemies) == 1
p6 = update(p5, 1, "left")
p7 = update(p6, 1, "fire")
p8 = update(p7, 1, "step")
expect p8.phase == "wave-clear" and p8.score == 50 and p8.wave == 2
p9 = update(p8, 1, "Next")
expect p9.wave == 3 and List.len(p9.enemies) == 3 and p9.score == 50
expect Str.contains(records(p9), "\"wave\":3")
expect restore(snapshot(p9)) == p9
expect update(p9, 1, "reset").wave == 1 and update(p9, 1, "reset").score == 0 and update(p9, 1, "reset").tick == 0

# Combo move+fire clears wave 1 in one tick, like the JSON order did.
c1 = update(init(1), 1, "right fire")
expect c1.phase == "wave-clear" and c1.score == 10 and c1.tick == 1

# Lose path: idling lets the formation descend onto the cannon row;
# Next retries the same wave and it can still be won.
l1 = update(init(1), 1, "step")
l2 = update(l1, 1, "step")
l3 = update(l2, 1, "step")
expect Str.contains(view(l3), "DANGER: descent next tick")
l4 = update(l3, 1, "step")
expect l4.phase == "overrun" and l4.score == 0 and l4.tick == 4
expect Str.contains(view(l4), "you lose")
l5 = update(l4, 1, "next")
expect l5.wave == 1 and l5.phase == "active" and List.len(l5.enemies) == 1 and l5.tick == 4
l6 = update(update(l5, 1, "right"), 1, "fire")
expect l6.phase == "wave-clear" and l6.score == 10

# Plain actions respect a JSON-queued order instead of stealing its tick;
# Step then runs that queued order. Folded pilot ids stay idempotent.
q1 = update(init(1), 1, "{\"kind\":\"QueueControls\",\"id\":\"q1\",\"for_tick\":1,\"steer\":1,\"fire\":false}")
expect update(q1, 1, "left").outcome == "refused-occupied" and update(q1, 1, "left").tick == 0
expect update(q1, 1, "step").cannon == 3
expect update(p1, 1, "{\"kind\":\"Redeliver\",\"ref\":\"pilot-1\"}").outcome == "already-folded"

# JSON NewWave after a clear now escalates instead of replaying wave 1.
expect update(o3, 1, "{\"kind\":\"NewWave\"}").wave == 2

# Legacy v1 snapshot (no wave/wave_tick/message keys) still restores.
legacy = restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}")
expect legacy.wave == 1 and legacy.wave_tick == 2 and legacy.tick == 2 and legacy.cannon == 3
