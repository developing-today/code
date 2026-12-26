import lib.RocJson
import lib.Screen

# Orbit Arcade: deterministic lockstep shooter on a 4x4 board.
#
# GOAL: blast every invader (T) before one descends onto your row (A).
# DANGER: the formation shifts, then descends at the wall; a T landing
# on the cannon row overruns you, costs one of 3 hull, and rolls score
# back to the start of the wave (so a failed wave cannot be farmed).
# Next retries while hull remains; at zero hull the run is lost.
# Clearing wave 5 wins the campaign (grade shown); Next then plays
# endless harder waves. Reset starts a fresh run with the same seed
# setup, preserving the monotonic tick and folded order ids.
# The seed rotates each formation, so a memorised opening only works
# for one seed in four. Hints are limited to 3 per run and lower the
# grade; only one shot may be airborne at a time.
#
# Humans play with plain words/buttons. The view declares a verbatim
# state-aware "Buttons: [...]" row (only commands that can act now);
# labels, typed words and JSON all drive the same commands, so
# button-only play completes the core loop. A plain move/fire
# canonicalises to a deterministic QueueControls order
# (id "pilot-<tick+1>") for the next tick and immediately runs that
# tick, so replaying the same words reproduces the same model. Step
# runs the next tick alone, applying any order already queued for it.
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
    seed : U64,
    lives : U64,
    wave_start_score : U64,
    hints : U64,
    shots_fired : U64,
    hits : U64,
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

hint_limit : U64
hint_limit = 3

max_lives : U64
max_lives = 3

campaign_wave : U64
campaign_wave = 5

# Formation pace and scoring escalate with the wave. Wave 1 keeps the
# original every-4-ticks pace and 10 points per hit; endless waves
# keep speeding up and adding invaders instead of flattening out.
formation_move_every : U64 -> U64
formation_move_every = |wave|
    if wave <= 3 {
        4
    } else if wave <= 6 {
        3
    } else {
        2
    }

score_per_hit : U64 -> U64
score_per_hit = |wave| 10 * (if wave > 9 { 9 } else { wave })

enemies_total : U64 -> U64
enemies_total = |wave|
    if wave <= 1 {
        1
    } else if wave == 2 {
        2
    } else if wave == 3 {
        3
    } else if wave <= 5 {
        4
    } else if wave <= 8 {
        5
    } else {
        6
    }

# Score a run must hold on entering a wave: every earlier wave was
# cleared in full, and a failed wave rolls back, so this is exact.
cumulative_start_score : U64 -> U64
cumulative_start_score = |wave|
    if wave <= 1 {
        0
    } else if wave == 2 {
        10
    } else if wave == 3 {
        50
    } else if wave == 4 {
        140
    } else if wave == 5 {
        300
    } else if wave == 6 {
        500
    } else if wave == 7 {
        800
    } else if wave == 8 {
        1150
    } else if wave == 9 {
        1550
    } else {
        1550 + (wave - 9) * 540
    }

cumulative_enemies_before : U64 -> U64
cumulative_enemies_before = |wave|
    if wave <= 1 {
        0
    } else if wave == 2 {
        1
    } else if wave == 3 {
        3
    } else if wave == 4 {
        6
    } else if wave == 5 {
        10
    } else if wave == 6 {
        14
    } else if wave == 7 {
        19
    } else if wave == 8 {
        24
    } else if wave == 9 {
        29
    } else {
        29 + (wave - 9) * 6
    }

wave_ids : U64 -> List(Str)
wave_ids = |wave|
    if wave <= 1 {
        ["T"]
    } else if wave == 2 {
        ["a", "b"]
    } else if wave == 3 {
        ["a", "b", "c"]
    } else if wave <= 5 {
        ["a", "b", "c", "d"]
    } else if wave <= 8 {
        ["a", "b", "c", "d", "e"]
    } else {
        ["a", "b", "c", "d", "e", "f"]
    }

# Seed rotates the whole formation by 0..3 columns (seed 1 is the
# original layout), so openings cannot simply be memorised.
seed_shift : U64 -> I64
seed_shift = |seed|
    if seed % 4 == 1 {
        0
    } else if seed % 4 == 2 {
        1
    } else if seed % 4 == 3 {
        2
    } else {
        3
    }

shift_piece : Piece, U64 -> Piece
shift_piece = |p, seed| {
    nx = p.x + seed_shift(seed)
    { id: p.id, x: (if nx >= board_w { nx - board_w } else { nx }), y: p.y }
}

# Deterministic wave table, rotated by the seed. Every campaign wave
# is winnable with single button presses; wave 5 staggers its ranks
# (the old twin low rank descended onto the cannon before both low
# invaders could possibly be shot). Endless waves add a fifth, then
# a sixth invader and the fastest formation pace.
wave_enemies : U64, U64 -> List(Piece)
wave_enemies = |wave, seed| {
    base =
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
        } else if wave == 5 {
            [
                { id: "a", x: 0, y: 1 },
                { id: "b", x: 2, y: 1 },
                { id: "c", x: 1, y: 0 },
                { id: "d", x: 3, y: 0 },
            ]
        } else if wave <= 8 {
            [
                { id: "a", x: 0, y: 1 },
                { id: "b", x: 2, y: 1 },
                { id: "c", x: 0, y: 0 },
                { id: "d", x: 1, y: 0 },
                { id: "e", x: 2, y: 0 },
            ]
        } else {
            [
                { id: "a", x: 0, y: 1 },
                { id: "b", x: 1, y: 1 },
                { id: "c", x: 2, y: 1 },
                { id: "d", x: 0, y: 0 },
                { id: "e", x: 1, y: 0 },
                { id: "f", x: 2, y: 0 },
            ]
        }
    List.map(base, |p| shift_piece(p, seed))
}

initial_for : U64 -> Model
initial_for = |seed| {
    tick: 0,
    cannon: 2,
    enemies: wave_enemies(1, seed),
    heading: 1,
    shots: [],
    pending: [],
    score: 0,
    phase: "active",
    outcome: "",
    folded: [],
    wave: 1,
    wave_tick: 0,
    message: "Goal: blast every T before one lands on your row. Hull 3.",
    seed: seed,
    lives: max_lives,
    wave_start_score: 0,
    hints: 0,
    shots_fired: 0,
    hits: 0,
}

initial : Model
initial = initial_for(1)

init : U64 -> Model
init = |seed| initial_for(seed)

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        {
            ..model,
            outcome: "refused",
            message: "Refused: player id 0 cannot act - no tick spent.",
        }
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
                {
                    ..model,
                    outcome: "presentation-only",
                    message: "Presentation only - simulation unchanged, no tick spent.",
                }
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
                    message: "Unknown JSON kind. Use QueueControls, Redeliver, Tick, RenderFrames, NewWave, Reset, Help, Hint.",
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
        } else if b == 9 or b == 33 or b == 44 or b == 46 or b == 58 or b == 59 or b == 91 or b == 93 {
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
    } else if cmd == "help" or cmd == "?" or cmd == "commands" or cmd == "buttons" {
        help_model(model)
    } else if cmd == "grade" or cmd == "score" {
        grade_model(model)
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
    } else if fire and steer == 0 and !List.is_empty(model.shots) {
        {
            ..model,
            outcome: "refused-airborne",
            message: "Refused: a shot is already climbing - Step lets it fly.",
        }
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
    message: "Help: blast every T before it lands on A. Move/Fire/Step = 1 tick; one shot airborne; Hint 3/run; Next/Reset as shown.",
}

grade_model : Model -> Model
grade_model = |model| {
    ..model,
    outcome: "grade",
    message: "Grade ${grade_of(model)} - score ${model.score.to_str()}, wave ${model.wave.to_str()}, hull ${model.lives.to_str()}, accuracy ${model.hits.to_str()}/${model.shots_fired.to_str()}, hints ${model.hints.to_str()}/${hint_limit.to_str()}.",
}

# Hints are a scarce resource, not an oracle: 3 per run, direction
# only (no target column), and each one lowers the final grade.
# Asking in a dead phase or with controls queued costs nothing and
# only explains the state, so it cannot be farmed either.
hint_model : Model -> Model
hint_model = |model|
    if model.phase == "active" and !List.any(model.pending, |q| q.for_tick == model.tick + 1) and model.hints >= hint_limit {
        {
            ..model,
            outcome: "refused-hint",
            message: "Refused: no hints left this run (${hint_limit.to_str()} used) - trust the board, pilot.",
        }
    } else if model.phase == "active" and !List.any(model.pending, |q| q.for_tick == model.tick + 1) and !List.is_empty(model.enemies) {
        { ..model, outcome: "hint", hints: model.hints + 1, message: hint_text(model) }
    } else {
        { ..model, outcome: "hint", message: hint_text(model) }
    }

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
                left_hints = hint_limit - model.hints - 1
                if model.cannon < target.x {
                    "Hint: move Right toward the low invader, then Fire. (${left_hints.to_str()} left)"
                } else if model.cannon > target.x {
                    "Hint: move Left toward the low invader, then Fire. (${left_hints.to_str()} left)"
                } else if !List.is_empty(model.shots) {
                    "Hint: Step - your shot is already climbing. (${left_hints.to_str()} left)"
                } else if moves_in(model) == 1 and !descends_next(model) {
                    "Hint: formation shifts next tick - lead the low invader or Step. (${left_hints.to_str()} left)"
                } else {
                    "Hint: Fire - you are lined up under the low invader. (${left_hints.to_str()} left)"
                }
            }
        }
    }

phase_message : Model -> Str
phase_message = |model|
    if model.phase == "wave-clear" and model.wave == campaign_wave {
        "Victory already - Next for endless wave ${(model.wave + 1).to_str()}, or Reset."
    } else if model.phase == "wave-clear" {
        "Wave clear already - Next for a harder wave, or Reset."
    } else if model.lives == 0 {
        "Game over - Reset starts a new run with the same setup."
    } else {
        "Overrun - Next retries this wave (hull ${model.lives.to_str()}), Reset restarts."
    }

# Reset preserves the setup (seed formation) and the lockstep history
# (monotonic tick, folded ids) so orders cannot be replayed into the
# new run; score, wave, hull, hints and accuracy start fresh.
reset_run : Model -> Model
reset_run = |model| {
    base = initial_for(model.seed)
    {
        ..base,
        tick: model.tick,
        folded: model.folded,
        outcome: "reset",
        message: "New run, same setup - wave 1, hull ${max_lives.to_str()}. Blast every T before it lands.",
    }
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
# overrun retries the same wave while hull remains, and is refused
# once the run is lost. Score (already rolled back on overrun), tick,
# seed, hull, hints and folded ids are kept either way.
new_wave : Model -> Model
new_wave = |model|
    if model.phase == "active" {
        {
            ..model,
            outcome: "refused-phase",
            message: "Refused: clear this wave first - or Reset the run.",
        }
    } else if model.phase == "overrun" and model.lives == 0 {
        {
            ..model,
            outcome: "refused-phase",
            message: "Refused: game over, grade ${grade_of(model)} - Reset starts a new run.",
        }
    } else {
        wave = if model.phase == "wave-clear" { model.wave + 1 } else { model.wave }
        enemies = wave_enemies(wave, model.seed)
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
            wave_start_score: (if model.phase == "wave-clear" { model.score } else { model.wave_start_score }),
            message: "Wave ${wave.to_str()}: ${List.len(enemies).to_str()} invader(s), formation every ${formation_move_every(wave).to_str()} ticks, hull ${model.lives.to_str()}.",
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

    # One shot airborne at a time: a Fire order while a shot climbs
    # still spends its tick (and still steers) but spawns nothing,
    # and the message below says so instead of silently stacking.
    applied = List.fold(
        due,
        { cannon: model.cannon, shots: model.shots, folded: model.folded, shots_fired: model.shots_fired, fire_blocked: Bool.False, bumped: Bool.False },
        |acc, order| {
            steered = clamp_i64(acc.cannon + order.steer, 0, board_w - 1)
            can_fire = order.fire and List.is_empty(acc.shots)
            next_shots =
                if can_fire {
                    List.append(acc.shots, { id: order.id, x: steered, y: cannon_row })
                } else {
                    acc.shots
                }
            next_folded = append_folded(acc.folded, order.id)
            {
                cannon: steered,
                shots: next_shots,
                folded: next_folded,
                shots_fired: acc.shots_fired + (if can_fire { 1 } else { 0 }),
                fire_blocked: acc.fire_blocked or (order.fire and !List.is_empty(acc.shots)),
                bumped: acc.bumped or (order.steer < 0 and acc.cannon == 0) or (order.steer > 0 and acc.cannon >= board_w - 1),
            }
        },
    )

    missed = List.len(List.keep_if(applied.shots, |s| s.y - 1 < 0))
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

    # A shot hits the cell it ends in, and also an invader that
    # descends through it (they swap cells in one tick); a sideways
    # shift still dodges, so leading a shifting formation matters.
    collided = List.fold(
        moved_shots,
        { enemies: moved_form.enemies, remaining_shots: [], hits: [] },
        |acc, shot|
            match find_hit(acc.enemies, model.enemies, applied.shots, shot) {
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
    next_phase =
        if List.is_empty(collided.enemies) {
            "wave-clear"
        } else if List.any(collided.enemies, |t| t.y >= cannon_row) {
            "overrun"
        } else {
            "active"
        }
    # Overrun rolls score back to the wave start (no farming a wave
    # you keep failing) and costs hull; clearing restores one hull.
    next_score = if next_phase == "overrun" { model.wave_start_score } else { model.score + points }
    next_lives =
        if next_phase == "overrun" {
            if model.lives > 0 { model.lives - 1 } else { 0 }
        } else if next_phase == "wave-clear" and model.lives < max_lives {
            model.lives + 1
        } else {
            model.lives
        }
    next_hits = model.hits + List.len(collided.hits)
    grade = grade_letter(next_score, model.wave, next_lives, model.hints, applied.shots_fired, next_hits)
    lowest_after = List.fold(collided.enemies, -1, |acc, t| if t.y > acc { t.y } else { acc })

    hit_str = Str.join_with(collided.hits, "-")
    outcome =
        if next_phase == "overrun" and next_lives == 0 {
            "game-over"
        } else if !List.is_empty(collided.hits) and next_phase == "wave-clear" {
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
        if next_phase == "overrun" and next_lives == 0 {
            "GAME OVER - overrun on wave ${model.wave.to_str()}, grade ${grade}, score ${next_score.to_str()}. Reset for a new run."
        } else if next_phase == "overrun" {
            "Overrun - hull ${next_lives.to_str()} left, score back to ${next_score.to_str()}. Next retries wave ${model.wave.to_str()}."
        } else if next_phase == "wave-clear" and model.wave == campaign_wave {
            "VICTORY! Campaign clear, grade ${grade}, score ${next_score.to_str()}. Next: endless wave ${(model.wave + 1).to_str()}."
        } else if next_phase == "wave-clear" and points > 0 {
            "Hit! +${points.to_str()} - wave clear, you win! Hull ${next_lives.to_str()}. Next is harder."
        } else if next_phase == "wave-clear" {
            "Wave clear - you win! Hull ${next_lives.to_str()}. Next starts a harder wave."
        } else if points > 0 {
            "Hit! +${points.to_str()} points. ${List.len(collided.enemies).to_str()} invader(s) left."
        } else if moved_form.moved_tag == "descend" {
            "Formation descended! Lowest T row ${(lowest_after + 1).to_str()} - kill it before it lands."
        } else if applied.bumped {
            "Bumped the wall - tick spent, cannon holds column ${(applied.cannon + 1).to_str()}."
        } else if applied.fire_blocked {
            "Fire blocked: a shot is already climbing - tick spent."
        } else if missed > 0 {
            "Shot missed and left the board - line up under a T, then Fire."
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
        seed: model.seed,
        lives: next_lives,
        wave_start_score: model.wave_start_score,
        hints: model.hints,
        shots_fired: applied.shots_fired,
        hits: next_hits,
    }
}

find_piece : List(Piece), Str -> Try(Piece, {})
find_piece = |pieces, id|
    match List.first(List.keep_if(pieces, |p| p.id == id)) {
        Ok(p) => Ok(p)
        Err(_) => Err({})
    }

find_hit : List(Piece), List(Piece), List(Piece), Piece -> Try(Piece, {})
find_hit = |enemies_after, enemies_before, shots_before, shot| {
    prev_y = match find_piece(shots_before, shot.id) {
        Ok(p) => p.y
        Err(_) => cannon_row
    }
    match List.first(List.keep_if(enemies_after, |t|
        (t.x == shot.x and t.y == shot.y) or is_swap(enemies_before, t, shot, prev_y))) {
        Ok(p) => Ok(p)
        Err(_) => Err({})
    }
}

is_swap : List(Piece), Piece, Piece, I64 -> Bool
is_swap = |enemies_before, enemy_after, shot, prev_y|
    match find_piece(enemies_before, enemy_after.id) {
        Ok(before) =>
            before.x == enemy_after.x and before.x == shot.x and before.y == shot.y and enemy_after.y == prev_y
        Err(_) => Bool.False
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

# Grade rewards score, waves survived, remaining hull and perfect
# accuracy; each hint spent lowers it. Derived, never stored, so a
# snapshot cannot forge a better grade than the run earned.
grade_letter : U64, U64, U64, U64, U64, U64 -> Str
grade_letter = |score, wave, lives, hints, shots_fired, hits| {
    wave_bonus = if wave > 0 { (wave - 1) * 10 } else { 0 }
    perfect_bonus = if shots_fired > 0 and hits == shots_fired { 10 } else { 0 }
    base = score + lives * 10 + wave_bonus + perfect_bonus
    penalty = hints * 5
    points = if base >= penalty { base - penalty } else { 0 }
    if points >= 350 {
        "S"
    } else if points >= 250 {
        "A"
    } else if points >= 150 {
        "B"
    } else if points >= 75 {
        "C"
    } else if points >= 30 {
        "D"
    } else {
        "F"
    }
}

grade_of : Model -> Str
grade_of = |model| grade_letter(model.score, model.wave, model.lives, model.hints, model.shots_fired, model.hits)

is_victory : Model -> Bool
is_victory = |model| model.phase == "wave-clear" and model.wave == campaign_wave

is_game_over : Model -> Bool
is_game_over = |model| model.phase == "overrun" and model.lives == 0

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
    if is_victory(model) {
        "VICTORY - campaign clear, grade ${grade_of(model)}. Next plays endless waves."
    } else if model.phase == "wave-clear" {
        "No invaders left - the orbit is yours, pilot."
    } else if is_game_over(model) {
        "GAME OVER - hull gone, grade ${grade_of(model)}. Reset starts a new run."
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
    if is_victory(model) {
        "VICTORY - you win the campaign! Next: endless wave ${(model.wave + 1).to_str()}; Reset: new run."
    } else if model.phase == "wave-clear" {
        "WAVE CLEAR - you win! Next: wave ${(model.wave + 1).to_str()} harder; Reset: new run."
    } else if is_game_over(model) {
        "GAME OVER - you lose the run, grade ${grade_of(model)}. Reset: new run, same setup."
    } else if model.phase == "overrun" {
        "OVERRUN - you lose the wave. Next: retry wave ${model.wave.to_str()}; Reset: new run."
    } else {
        "Aim under a T, then Fire. Step waits; Hint is scarce (3/run)."
    }

# The declared controls: only commands that can act in this state,
# verbatim in the view so the button deck, text box and terminal all
# drive the same words. Button-only play completes the core loop.
buttons_list : Model -> List(Str)
buttons_list = |model|
    if model.phase == "wave-clear" {
        ["Next", "Reset", "Help"]
    } else if model.phase == "overrun" {
        if model.lives > 0 {
            ["Next", "Reset", "Help"]
        } else {
            ["Reset", "Help"]
        }
    } else if List.any(model.pending, |q| q.for_tick == model.tick + 1) {
        ["Step", "Help"]
    } else if !List.is_empty(model.shots) {
        if model.hints < hint_limit {
            ["Left", "Right", "Step", "Hint", "Help"]
        } else {
            ["Left", "Right", "Step", "Help"]
        }
    } else if model.hints < hint_limit {
        ["Left", "Right", "Fire", "Left Fire", "Right Fire", "Step", "Hint", "Help"]
    } else {
        ["Left", "Right", "Fire", "Left Fire", "Right Fire", "Step", "Help"]
    }

buttons_row : Model -> Str
buttons_row = |model| {
    labels = List.map(buttons_list(model), |b| "[${b}]")
    joined = Str.join_with(labels, " ")
    "Buttons: ${joined}"
}

view : Model -> Str
view = |model| {
    s0 = Screen.put_text(Screen.new(112, 14), 0, 0, "Orbit Arcade - wave ${model.wave.to_str()} of ${campaign_wave.to_str()} (then endless)", plain)
    s1 = Screen.put_text(s0, 0, 1, "Goal: blast every T before one lands on your bottom row.", plain)
    s2 = Screen.put_text(s1, 0, 2, "Danger: formation shifts, descends at the wall; a landing T costs 1 hull (of ${max_lives.to_str()}).", plain)
    s3 = Screen.put_text(s2, 0, 3, "1 2 3 4   T=invader  |=shot  A=you (bottom row)", plain)
    s4 = List.fold([0, 1, 2, 3], s3, |screen, y|
        Screen.put_text(screen, 0, y + 4, row_text(model, y.to_i64_wrap()), plain))
    dir_str = if model.heading > 0 { "E" } else { "W" }
    s5 = Screen.put_text(s4, 0, 8, "Wave ${model.wave.to_str()}  Score ${model.score.to_str()}  Tick ${model.tick.to_str()}  Invaders ${List.len(model.enemies).to_str()}  Dir ${dir_str}  Hull ${model.lives.to_str()}/${max_lives.to_str()}  Grade ${grade_of(model)}", plain)
    s6 = Screen.put_text(s5, 0, 9, formation_line(model), plain)
    msg = if model.message == "" { initial.message } else { model.message }
    s7 = Screen.put_text(s6, 0, 10, msg, plain)
    s8 = Screen.put_text(s7, 0, 11, guidance_line(model), plain)
    s9 = Screen.put_text(s8, 0, 12, buttons_row(model), plain)
    Screen.render_json(Screen.put_text(s9, 0, 13, "Type button words (a/d/f/s too). Accuracy ${model.hits.to_str()}/${model.shots_fired.to_str()}  Hints left ${(hint_limit - model.hints).to_str()}", plain))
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
    "Orbit Arcade wave ${model.wave.to_str()} tick ${model.tick.to_str()} score ${model.score.to_str()} grade ${grade_of(model)} hull ${model.lives.to_str()} (${model.phase})"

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
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints.to_str()) },
        { key: "hints_left", value: RocJson.Number((hint_limit - model.hints).to_str()) },
        { key: "shots_fired", value: RocJson.Number(model.shots_fired.to_str()) },
        { key: "hits", value: RocJson.Number(model.hits.to_str()) },
        { key: "grade", value: RocJson.String(grade_of(model)) },
        { key: "victory", value: RocJson.Bool(is_victory(model)) },
        { key: "game_over", value: RocJson.Bool(is_game_over(model)) },
        { key: "buttons", value: RocJson.from_strings(buttons_list(model)) },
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

# Snapshot stays v1; wave/wave_tick/message/seed/lives/
# wave_start_score/hints/shots_fired/hits are additive keys. Legacy
# snapshots without them restore as wave 1, seed 1, full hull (2 after
# a legacy overrun), with wave_tick = tick, reproducing the original
# global-tick formation pace for wave 1. Restore validates that the
# state is actually reachable (see restore_doc); forged snapshots
# fall back to a fresh run instead of being clamped into play.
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
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "wave_start_score", value: RocJson.Number(model.wave_start_score.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "shots_fired", value: RocJson.Number(model.shots_fired.to_str()) },
        { key: "hits", value: RocJson.Number(model.hits.to_str()) },
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => initial
        Ok(doc) => restore_doc(doc)
    }

# Reachable-state validation: a snapshot is only honoured if every
# field could have arisen from play (or from a legacy snapshot, whose
# missing additive fields take the defaults below). Anything forged
# or inconsistent - impossible score, phase/enemy mismatch, duplicate
# ids or cells, pending orders for the wrong tick, hull/hint/accuracy
# counts no run could reach - restores as a fresh run, never clamped
# into a playable advantage.
restore_doc : RocJson -> Model
restore_doc = |doc| {
    ver = required_u64(doc, "v")
    tick_f = required_u64(doc, "tick")
    score_f = required_u64(doc, "score")
    wave_f = field_u64(doc, "wave", 1)
    wave_tick_f = field_u64(doc, "wave_tick", tick_f.value)
    seed_f = field_u64(doc, "seed", 1)
    hints_f = field_u64(doc, "hints", 0)
    phase = RocJson.get_string_or(doc, "phase", "")
    lives_f = field_u64(doc, "lives", (if phase == "overrun" { 2 } else { max_lives }))
    wave_start_f = field_u64(doc, "wave_start_score", cumulative_start_score(wave_f.value))
    heading_raw = RocJson.get_string_or(doc, "formation_direction", "")
    heading = if heading_raw == "W" { -1 } else { 1 }
    cannon_items = RocJson.get_array_or(doc, "cannon", [])
    cannon_x = match List.get(cannon_items, 0) {
        Ok(v) => parse_i64(v, 99)
        Err(_) => 99
    }
    cannon_y = match List.get(cannon_items, 1) {
        Ok(v) => parse_i64(v, 99)
        Err(_) => 99
    }
    enemies_raw = RocJson.get_array_or(doc, "targets", [])
    enemies = List.fold(enemies_raw, [], |acc, item|
        match parse_piece(item) {
            Ok(piece) => List.append(acc, piece)
            Err(_) => acc
        })
    shots_raw = RocJson.get_array_or(doc, "shots", [])
    shots = List.fold(shots_raw, [], |acc, item|
        match parse_piece(item) {
            Ok(piece) => List.append(acc, piece)
            Err(_) => acc
        })
    pending_raw = RocJson.get_array_or(doc, "pending", [])
    pending = List.fold(pending_raw, [], |acc, item|
        match parse_order(item) {
            Ok(order) => List.append(acc, order)
            Err(_) => acc
        })
    folded_raw = RocJson.get_array_or(doc, "folded", [])
    folded = List.keep_if(
        List.map(folded_raw, |item|
            match RocJson.as_string(item) {
                Ok(text) => text
                Err(_) => ""
            }),
        |text| text != "",
    )
    total = enemies_total(wave_f.value)
    kills = if total >= List.len(enemies) { total - List.len(enemies) } else { 0 }
    expected_score =
        if phase == "overrun" {
            cumulative_start_score(wave_f.value)
        } else {
            cumulative_start_score(wave_f.value) + kills * score_per_hit(wave_f.value)
        }
    expected_hits = cumulative_enemies_before(wave_f.value) + kills
    hits_f = field_u64(doc, "hits", expected_hits)
    shots_fired_f = field_u64(doc, "shots_fired", expected_hits + List.len(shots))
    raw_message = RocJson.get_string_or(doc, "message", "")
    message = if raw_message == "" { initial.message } else { raw_message }
    valid = List.fold(
        [
            ver.ok and ver.value == 1,
            tick_f.ok and score_f.ok and wave_f.ok and wave_tick_f.ok,
            seed_f.ok and hints_f.ok and lives_f.ok and wave_start_f.ok,
            hits_f.ok and shots_fired_f.ok,
            wave_f.value >= 1 and wave_f.value <= 999,
            wave_tick_f.value <= tick_f.value,
            tick_f.value >= (if wave_f.value > 0 { wave_f.value - 1 } else { 0 }) + wave_tick_f.value,
            field_present(doc, "cannon") and List.len(cannon_items) == 2,
            cannon_x >= 0 and cannon_x < board_w and cannon_y == cannon_row,
            (heading_raw == "E" or heading_raw == "W"),
            (phase == "active" or phase == "wave-clear" or phase == "overrun"),
            field_present(doc, "targets") and field_present(doc, "shots"),
            field_present(doc, "pending") and field_present(doc, "folded"),
            List.len(enemies_raw) == List.len(enemies),
            List.len(shots_raw) == List.len(shots),
            List.len(pending_raw) == List.len(pending),
            List.len(folded_raw) == List.len(folded),
            List.len(enemies) <= total,
            !has_dup(List.map(enemies, |e| e.id)),
            !has_dup(List.map(enemies, |e| "${e.x.to_str()},${e.y.to_str()}")),
            !List.any(enemies, |e| !List.any(wave_ids(wave_f.value), |id| id == e.id)),
            phase_enemies_ok(phase, enemies),
            (phase == "active" or wave_tick_f.value >= 1),
            score_f.value == expected_score,
            wave_start_f.value == cumulative_start_score(wave_f.value),
            lives_f.value <= max_lives,
            (if phase == "overrun" { lives_f.value <= max_lives - 1 } else { lives_f.value >= 1 }),
            hints_f.value <= hint_limit,
            hits_f.value >= expected_hits,
            shots_fired_f.value >= hits_f.value,
            shots_fired_f.value <= tick_f.value + List.len(shots),
            List.len(shots) <= 4,
            !has_dup(List.map(shots, |shot| shot.id)),
            !has_dup(List.map(shots, |shot| "${shot.x.to_str()},${shot.y.to_str()}")),
            !List.any(shots, |shot| shot.y >= cannon_row),
            !List.any(shots, |shot| List.any(enemies, |e| e.x == shot.x and e.y == shot.y)),
            List.len(pending) <= 1,
            !List.any(pending, |o| o.for_tick != tick_f.value + 1 or phase != "active" or List.any(folded, |id| id == o.id)),
            List.len(folded) <= folded_limit,
            !has_dup(folded),
        ],
        Bool.True,
        |acc, cond| acc and cond,
    )
    if valid {
        {
            tick: tick_f.value,
            cannon: cannon_x,
            enemies: enemies,
            heading: heading,
            shots: shots,
            pending: pending,
            score: score_f.value,
            phase: phase,
            outcome: RocJson.get_string_or(doc, "outcome", ""),
            folded: folded,
            wave: wave_f.value,
            wave_tick: wave_tick_f.value,
            message: message,
            seed: seed_f.value,
            lives: lives_f.value,
            wave_start_score: wave_start_f.value,
            hints: hints_f.value,
            shots_fired: shots_fired_f.value,
            hits: hits_f.value,
        }
    } else {
        initial
    }
}

phase_enemies_ok : Str, List(Piece) -> Bool
phase_enemies_ok = |phase, enemies|
    if phase == "active" {
        !List.is_empty(enemies) and !List.any(enemies, |e| e.y >= cannon_row)
    } else if phase == "wave-clear" {
        List.is_empty(enemies)
    } else {
        !List.is_empty(enemies) and List.any(enemies, |e| e.y >= cannon_row)
    }

has_dup : List(Str) -> Bool
has_dup = |items|
    List.fold(items, { seen: [], dup: Bool.False }, |acc, item|
        if List.any(acc.seen, |s| s == item) {
            { seen: acc.seen, dup: Bool.True }
        } else {
            { seen: List.append(acc.seen, item), dup: acc.dup }
        }).dup

field_present : RocJson, Str -> Bool
field_present = |doc, key|
    match RocJson.get(doc, key) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

required_u64 : RocJson, Str -> { value : U64, ok : Bool }
required_u64 = |doc, key|
    match opt_u64_field(doc, key) {
        Ok(n) => { value: n, ok: Bool.True }
        Err(_) => { value: 0, ok: Bool.False }
    }

# Additive field: absent takes the legacy default, present must parse.
field_u64 : RocJson, Str, U64 -> { value : U64, ok : Bool }
field_u64 = |doc, key, fallback|
    if field_present(doc, key) {
        required_u64(doc, key)
    } else {
        { value: fallback, ok: Bool.True }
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

# Strict: out-of-board pieces are forged, not clamped into play.
parse_piece : RocJson -> Try(Piece, {})
parse_piece = |item| {
    id = RocJson.get_string_or(item, "id", "")
    if id == "" {
        Err({})
    } else {
        match RocJson.as_array(RocJson.get_or_null(item, "at")) {
            Ok(at) => {
                x = match List.get(at, 0) {
                    Ok(v) => parse_i64(v, 99)
                    Err(_) => 99
                }
                y = match List.get(at, 1) {
                    Ok(v) => parse_i64(v, 99)
                    Err(_) => 99
                }
                if List.len(at) == 2 and x >= 0 and x < board_w and y >= 0 and y < board_h {
                    Ok({ id: id, x: x, y: y })
                } else {
                    Err({})
                }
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
expect Str.contains(o2.message, "simulation unchanged")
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
expect update(init(1), 0, "right").outcome == "refused" and update(init(1), 0, "right").tick == 0
expect Str.contains(update(init(1), 1, "{\"kind\":\"Dance\"}").message, "QueueControls")
expect update(init(1), 1, "").outcome == "refused" and update(init(1), 1, "grade").outcome == "grade"

# Plain words/buttons play the whole game; aliases canonicalise identically.
expect update(init(1), 1, "LEFT") == update(init(1), 1, "[left]")
expect update(init(1), 1, "a") == update(init(1), 1, "Left")
expect update(init(1), 1, "SHOOT") == update(init(1), 1, "Fire")
expect update(init(1), 1, "dance").outcome == "refused" and update(init(1), 1, "dance").tick == 0
expect Str.contains(update(init(1), 1, "dance").message, "Unknown command")
expect Str.contains(update(init(1), 1, "help").message, "blast every T")
expect Str.contains(update(init(1), 1, "hint").message, "Right")
expect update(init(1), 1, "next").outcome == "refused-phase"
expect Str.contains(view(init(1)), "Buttons: [Left] [Right] [Fire] [Left Fire] [Right Fire] [Step] [Hint] [Help]")
expect Str.contains(view(init(1)), "Goal: blast every T")
expect Str.contains(view(init(1)), "Danger:")
expect Str.contains(view(init(1)), "DANGER")
expect Str.contains(view(init(1)), "Hull 3/3")
expect !Str.contains(init(1).message, "Right")

# Seed rotates the formation: the memorised opening fails elsewhere,
# and button labels alone still clear each seed's first wave.
expect init(2).enemies == [{ id: "T", x: 0, y: 2 }]
expect init(3).enemies == [{ id: "T", x: 1, y: 2 }]
expect init(5).enemies == init(1).enemies and init(5).seed == 5
seed2_clear = update(update(update(init(2), 1, "Left"), 1, "Left"), 1, "Fire")
expect seed2_clear.phase == "wave-clear" and seed2_clear.score == 10
expect update(init(3), 1, "[Left Fire]").phase == "wave-clear"
expect update(init(1), 1, "Right Fire").phase == "wave-clear"

# Hints are scarce, direction-only, and cannot be farmed.
h1 = update(init(1), 1, "hint")
h2 = update(h1, 1, "hint")
h3 = update(h2, 1, "hint")
h4 = update(h3, 1, "hint")
expect h3.hints == 3 and h3.tick == 0 and !Str.contains(h1.message, "column")
expect h4.outcome == "refused-hint" and h4.hints == 3 and h4.tick == 0
expect !Str.contains(view(h3), "[Hint]")
expect restore(snapshot(h3)) == h3

# One shot airborne; wall bumps and misses are explained, not silent.
air1 = update(init(1), 1, "Fire")
expect update(air1, 1, "Fire").outcome == "refused-airborne" and update(air1, 1, "Fire").tick == 1
expect Str.contains(view(air1), "Buttons: [Left] [Right] [Step] [Hint] [Help]")
air2 = update(air1, 1, "Left Fire")
expect air2.tick == 2 and air2.shots_fired == 1 and Str.contains(air2.message, "Fire blocked")
bump = update(update(update(init(1), 1, "Left"), 1, "Left"), 1, "Left")
expect bump.cannon == 0 and bump.tick == 3 and Str.contains(bump.message, "Bumped the wall")
miss = List.fold([1, 2, 3], update(init(2), 1, "Fire"), |m, _n| update(m, 1, "Step"))
expect miss.tick == 4 and Str.contains(miss.message, "Shot missed") and miss.phase == "active"

# Play waves 1-2, plain button labels only.
p1 = update(init(1), 1, "Right")
p2 = update(p1, 1, "Fire")
expect p2.phase == "wave-clear" and p2.score == 10 and p2.tick == 2 and p2.lives == 3
expect Str.contains(view(p2), "Buttons: [Next] [Reset] [Help]") and !Str.contains(view(p2), "[Fire]")
p3 = update(p2, 1, "Next")
expect p3.wave == 2 and p3.phase == "active" and List.len(p3.enemies) == 2 and p3.score == 10 and p3.tick == 2
p4 = update(p3, 1, "Fire")
p5 = update(p4, 1, "Step")
expect p5.score == 30 and List.len(p5.enemies) == 1
p6 = update(p5, 1, "Left")
p7 = update(p6, 1, "Fire")
p8 = update(p7, 1, "Step")
expect p8.phase == "wave-clear" and p8.score == 50 and p8.wave == 2
p9 = update(p8, 1, "Next")
expect p9.wave == 3 and List.len(p9.enemies) == 3 and p9.score == 50
expect Str.contains(records(p9), "\"wave\":3")
expect Str.contains(records(p9), "\"grade\":")
expect restore(snapshot(p9)) == p9

# Reset preserves setup and lockstep history; folded ids stay folded.
p_reset = update(p9, 1, "Reset")
expect p_reset.wave == 1 and p_reset.score == 0 and p_reset.tick == 7 and p_reset.lives == 3 and p_reset.seed == 1
expect update(p_reset, 1, "{\"kind\":\"Redeliver\",\"ref\":\"pilot-1\"}").outcome == "already-folded"
seed2_reset = update(update(init(2), 1, "Right"), 1, "Reset")
expect seed2_reset.seed == 2 and seed2_reset.enemies == init(2).enemies and seed2_reset.tick == 1

# A failed wave cannot be farmed: kill one invader, idle into an
# overrun, and score rolls back to the wave start with hull lost.
farm = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30], p5, |m, _n| update(m, 1, "Step"))
expect farm.phase == "overrun" and farm.score == 10 and farm.lives == 2
farm_retry = update(farm, 1, "Next")
expect farm_retry.wave == 2 and farm_retry.score == 10 and List.len(farm_retry.enemies) == 2 and farm_retry.lives == 2

# Win the whole campaign button-only: waves 3, 4 and 5 in sequence.
w3a = update(p9, 1, "Fire")
w3b = update(w3a, 1, "Step")
w3c = update(w3b, 1, "Left")
w3d = update(w3c, 1, "Fire")
w3e = update(w3d, 1, "Step")
w3f = update(w3e, 1, "Right")
w3g = update(w3f, 1, "Fire")
w3h = update(w3g, 1, "Step")
w3i = update(w3h, 1, "Step")
w3j = update(w3i, 1, "Right")
w3k = update(w3j, 1, "Fire")
w3_clear = update(w3k, 1, "Step")
expect w3_clear.phase == "wave-clear" and w3_clear.wave == 3 and w3_clear.score == 140 and w3_clear.tick == 19
w4_start = update(w3_clear, 1, "Next")
w4a = update(w4_start, 1, "Fire")
w4b = update(w4a, 1, "Step")
w4c = update(w4b, 1, "Step")
w4d = update(w4c, 1, "Left Fire")
w4e = update(w4d, 1, "Step")
w4f = update(w4e, 1, "Right")
w4g = update(w4f, 1, "Step")
w4h = update(w4g, 1, "Fire")
w4i = update(w4h, 1, "Step")
w4j = update(w4i, 1, "Left")
w4k = update(w4j, 1, "Left")
w4_clear = update(w4k, 1, "Fire")
expect w4_clear.phase == "wave-clear" and w4_clear.wave == 4 and w4_clear.score == 300 and w4_clear.tick == 31
w5_start = update(w4_clear, 1, "Next")
expect List.len(w5_start.enemies) == 4 and w5_start.lives == 3
w5a = update(w5_start, 1, "Fire")
w5b = update(w5a, 1, "Step")
w5c = update(w5b, 1, "Left")
w5d = update(w5c, 1, "Left")
w5e = update(w5d, 1, "Fire")
w5f = update(w5e, 1, "Right")
w5g = update(w5f, 1, "Fire")
w5h = update(w5g, 1, "Step")
w5i = update(w5h, 1, "Left Fire")
w5j = update(w5i, 1, "Right Fire")
victory = update(w5j, 1, "Right Fire")
expect victory.phase == "wave-clear" and victory.wave == 5 and victory.score == 500 and victory.tick == 42
expect Str.contains(victory.message, "VICTORY") and Str.contains(victory.message, "grade S")
expect Str.contains(view(victory), "Buttons: [Next] [Reset] [Help]")
expect Str.contains(records(victory), "\"victory\":true")
expect restore(snapshot(victory)) == victory
endless = update(victory, 1, "Next")
expect endless.wave == 6 and List.len(endless.enemies) == 5 and endless.score == 500 and endless.phase == "active"
expect formation_move_every(7) == 2 and enemies_total(9) == 6 and score_per_hit(9) == 90

# Lose the whole run: three overruns exhaust hull, Next is refused,
# Reset (same setup, tick preserved) makes it winnable again.
l1 = update(init(1), 1, "Step")
l2 = update(l1, 1, "Step")
l3 = update(l2, 1, "Step")
expect Str.contains(view(l3), "DANGER: descent next tick")
l4 = update(l3, 1, "Step")
expect l4.phase == "overrun" and l4.score == 0 and l4.tick == 4 and l4.lives == 2
expect Str.contains(view(l4), "you lose")
l5 = update(l4, 1, "Next")
expect l5.wave == 1 and l5.phase == "active" and List.len(l5.enemies) == 1 and l5.tick == 4 and l5.lives == 2
l6 = List.fold([1, 2, 3, 4], l5, |m, _n| update(m, 1, "Step"))
expect l6.phase == "overrun" and l6.lives == 1 and l6.tick == 8
l7 = update(l6, 1, "Next")
game_over = List.fold([1, 2, 3, 4], l7, |m, _n| update(m, 1, "Step"))
expect game_over.phase == "overrun" and game_over.lives == 0 and game_over.outcome == "game-over" and game_over.tick == 12
expect Str.contains(game_over.message, "GAME OVER") and Str.contains(game_over.message, "grade")
expect Str.contains(view(game_over), "Buttons: [Reset] [Help]") and !Str.contains(view(game_over), "[Next]")
expect update(game_over, 1, "Next").outcome == "refused-phase"
expect restore(snapshot(game_over)) == game_over
l_reset = update(game_over, 1, "Reset")
expect l_reset.lives == 3 and l_reset.wave == 1 and l_reset.tick == 12 and l_reset.phase == "active"
l_win = update(update(l_reset, 1, "Right"), 1, "Fire")
expect l_win.phase == "wave-clear" and l_win.score == 10

# A descending invader swaps cells with a climbing shot: that hits
# instead of tunnelling through into an overrun.
swap_save = update(l3, 1, "Right Fire")
expect swap_save.phase == "wave-clear" and swap_save.score == 10 and swap_save.lives == 3

# Plain actions respect a JSON-queued order instead of stealing its tick;
# Step then runs that queued order. Folded pilot ids stay idempotent.
q1 = update(init(1), 1, "{\"kind\":\"QueueControls\",\"id\":\"q1\",\"for_tick\":1,\"steer\":1,\"fire\":false}")
expect update(q1, 1, "left").outcome == "refused-occupied" and update(q1, 1, "left").tick == 0
expect Str.contains(view(q1), "Buttons: [Step] [Help]")
expect update(q1, 1, "step").cannon == 3
expect update(p1, 1, "{\"kind\":\"Redeliver\",\"ref\":\"pilot-1\"}").outcome == "already-folded"

# JSON NewWave after a clear now escalates instead of replaying wave 1.
expect update(o3, 1, "{\"kind\":\"NewWave\"}").wave == 2

# Legacy v1 snapshots (no additive keys) still restore, including one
# with a shot in flight.
legacy = restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}")
expect legacy.wave == 1 and legacy.wave_tick == 2 and legacy.tick == 2 and legacy.cannon == 3
expect legacy.seed == 1 and legacy.lives == 3 and legacy.hints == 0
legacy_shot = restore("{\"v\":1,\"tick\":1,\"cannon\":[2,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[{\"id\":\"q1\",\"at\":[2,2]}],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}")
expect legacy_shot.shots_fired == 1 and List.len(legacy_shot.shots) == 1 and legacy_shot.phase == "active"

# Forged snapshots are rejected whole, never clamped into an advantage.
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":999,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":10,\"phase\":\"wave-clear\",\"outcome\":\"clear\",\"folded\":[\"q1\"]}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,3]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[9,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\",\"q1\"]}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[{\"id\":\"q2\",\"for_tick\":99,\"steer\":0,\"fire\":false}],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"]}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"z\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"],\"lives\":9}") == initial
expect restore("{\"v\":1,\"tick\":2,\"cannon\":[3,3],\"targets\":[{\"id\":\"T\",\"at\":[3,2]}],\"formation_direction\":\"E\",\"shots\":[],\"pending\":[],\"score\":0,\"phase\":\"active\",\"outcome\":\"advanced\",\"folded\":[\"q1\"],\"hints\":4}") == initial

expect victory.phase == "active"
expect victory.phase == "overrun"
expect victory.wave == 6
expect victory.score == 450
expect victory.score == 400
expect victory.tick == 42
expect List.len(victory.enemies) == 1
expect List.len(w5j.enemies) == 1
expect w5j.score == 450
expect Str.contains(victory.message, "VICTORY")

expect w5a.score == 350
expect w5e.score == 350
expect w5e.score == 400
expect w5g.score == 400
expect w5i.score == 400
expect w5i.score == 450
expect List.map(victory.enemies, |e| e.id) == ["a"]
expect List.map(victory.enemies, |e| e.id) == ["b"]
expect List.map(victory.enemies, |e| e.id) == ["c"]
expect List.map(victory.enemies, |e| e.id) == ["d"]
expect victory.cannon == 3
expect victory.cannon == 4
expect victory.cannon == 2
expect (List.first(victory.enemies) ?? { id: "", x: -1, y: -1 }).x == victory.cannon

expect (List.first(victory.enemies) ?? { id: "", x: -1, y: -1 }).x == 0
expect (List.first(victory.enemies) ?? { id: "", x: -1, y: -1 }).x == 1
expect (List.first(victory.enemies) ?? { id: "", x: -1, y: -1 }).x == 3
expect (List.first(victory.enemies) ?? { id: "", x: -1, y: -1 }).x == 4
expect w5j.cannon == 1
expect w5j.cannon == 2
expect List.len(w5j.shots) == 1
expect List.len(victory.shots) == 0
expect List.len(victory.shots) == 1
expect List.map(w5j.enemies, |e| e.id) == ["a", "c"]
expect List.map(w5j.enemies, |e| e.id) == ["b", "c"]
expect List.map(w5j.enemies, |e| e.id) == ["c", "d"]

expect w5a.hits == 1
expect w5b.hits == 1
expect w5b.hits == 2
expect w5e.hits == 2
expect w5g.hits == 2
expect w5i.hits == 2
expect w5j.hits == 2
expect w5j.hits == 3
expect victory.hits == 3
expect victory.hits == 4
expect w5a.shots_fired == 1
expect w5e.shots_fired == 2
expect w5j.shots_fired == 5
expect w5j.shots_fired == 4
expect victory.shots_fired == 6
expect victory.shots_fired == 5

expect w5a.hits == 10
expect w5a.hits == 11
expect w5e.hits == 12
expect w5j.hits == 12
expect victory.hits == 13
expect victory.hits == 14
expect w5j.shots_fired == 15
expect w5j.shots_fired == 14
expect victory.shots_fired == 16
expect victory.shots_fired == 15
expect w5e.shots_fired == 12
expect w5e.shots_fired == 11

expect {
    a1 = update(w5_start, 1, "Fire")
    a2 = update(a1, 1, "Step")
    a3 = update(a2, 1, "Left")
    a4 = update(a3, 1, "Left")
    a5 = update(a4, 1, "Fire")
    a6 = update(a5, 1, "Right")
    a7 = update(a6, 1, "Fire")
    a8 = update(a7, 1, "Step")
    a9 = update(a8, 1, "Fire")
    a10 = update(a9, 1, "Right Fire")
    av = update(a10, 1, "Right Fire")
    av.phase == "wave-clear" and av.score == 500 and av.tick == 42
}

expect {
    b1 = update(w5_start, 1, "Fire")
    b2 = update(b1, 1, "Step")
    b3 = update(b2, 1, "Left")
    b4 = update(b3, 1, "Left")
    b5 = update(b4, 1, "Fire")
    b6 = update(b5, 1, "Right")
    b7 = update(b6, 1, "Left Fire")
    b8 = update(b7, 1, "Step")
    b9 = update(b8, 1, "Left Fire")
    b10 = update(b9, 1, "Right Fire")
    bv = update(b10, 1, "Right Fire")
    bv.phase == "wave-clear" and bv.score == 500 and bv.tick == 42
}

expect {
    c1 = update(w5_start, 1, "Fire")
    c2 = update(c1, 1, "Step")
    c3 = update(c2, 1, "Left")
    c4 = update(c3, 1, "Left")
    c5 = update(c4, 1, "Fire")
    c6 = update(c5, 1, "Right")
    c7 = update(c6, 1, "Right Fire")
    c8 = update(c7, 1, "Step")
    c9 = update(c8, 1, "Left Fire")
    c10 = update(c9, 1, "Right Fire")
    cv = update(c10, 1, "Right Fire")
    cv.phase == "wave-clear" and cv.score == 500 and cv.tick == 42
}

expect {
    d1 = update(w5_start, 1, "Fire")
    d2 = update(d1, 1, "Step")
    d3 = update(d2, 1, "Left")
    d4 = update(d3, 1, "Left")
    d5 = update(d4, 1, "Left Fire")
    d6 = update(d5, 1, "Right")
    d7 = update(d6, 1, "Fire")
    d8 = update(d7, 1, "Step")
    d9 = update(d8, 1, "Left Fire")
    d10 = update(d9, 1, "Right Fire")
    dv = update(d10, 1, "Right Fire")
    dv.phase == "wave-clear" and dv.score == 500 and dv.tick == 42
}

expect {
    e1 = update(w5_start, 1, "Fire")
    e2 = update(e1, 1, "Step")
    e3 = update(e2, 1, "Left")
    e4 = update(e3, 1, "Left")
    e5 = update(e4, 1, "Fire")
    e6 = update(e5, 1, "Right")
    e7 = update(e6, 1, "Fire")
    e8 = update(e7, 1, "Step")
    e9 = update(e8, 1, "Left Fire")
    e10 = update(e9, 1, "Fire")
    ev = update(e10, 1, "Right Fire")
    ev.phase == "wave-clear" and ev.score == 500 and ev.tick == 42
}

expect {
    f1 = update(w5_start, 1, "Fire")
    f2 = update(f1, 1, "Step")
    f3 = update(f2, 1, "Left")
    f4 = update(f3, 1, "Left")
    f5 = update(f4, 1, "Fire")
    f6 = update(f5, 1, "Right")
    f7 = update(f6, 1, "Fire")
    f8 = update(f7, 1, "Step")
    f9 = update(f8, 1, "Left Fire")
    f10 = update(f9, 1, "Right Fire")
    fv = update(f10, 1, "Fire")
    fv.phase == "wave-clear" and fv.score == 500 and fv.tick == 42
}

expect {
    a1 = update(w5_start, 1, "Fire")
    a2 = update(a1, 1, "Step")
    a3 = update(a2, 1, "Left")
    a4 = update(a3, 1, "Left")
    a5 = update(a4, 1, "Fire")
    a6 = update(a5, 1, "Step")
    a7 = update(a6, 1, "Fire")
    a8 = update(a7, 1, "Step")
    a9 = update(a8, 1, "Left Fire")
    a10 = update(a9, 1, "Right Fire")
    av = update(a10, 1, "Right Fire")
    av.phase == "wave-clear" and av.score == 500 and av.tick == 42
}

expect {
    b1 = update(w5_start, 1, "Fire")
    b2 = update(b1, 1, "Step")
    b3 = update(b2, 1, "Left")
    b4 = update(b3, 1, "Left")
    b5 = update(b4, 1, "Fire")
    b6 = update(b5, 1, "Right")
    b7 = update(b6, 1, "Fire")
    b8 = update(b7, 1, "Left")
    b9 = update(b8, 1, "Left Fire")
    b10 = update(b9, 1, "Right Fire")
    bv = update(b10, 1, "Right Fire")
    bv.phase == "wave-clear" and bv.score == 500 and bv.tick == 42
}

expect {
    c1 = update(w5_start, 1, "Fire")
    c2 = update(c1, 1, "Step")
    c3 = update(c2, 1, "Left")
    c4 = update(c3, 1, "Left")
    c5 = update(c4, 1, "Fire")
    c6 = update(c5, 1, "Right")
    c7 = update(c6, 1, "Fire")
    c8 = update(c7, 1, "Right")
    c9 = update(c8, 1, "Left Fire")
    c10 = update(c9, 1, "Right Fire")
    cv = update(c10, 1, "Right Fire")
    cv.phase == "wave-clear" and cv.score == 500 and cv.tick == 42
}

expect {
    d1 = update(w5_start, 1, "Fire")
    d2 = update(d1, 1, "Step")
    d3 = update(d2, 1, "Left")
    d4 = update(d3, 1, "Step")
    d5 = update(d4, 1, "Fire")
    d6 = update(d5, 1, "Right")
    d7 = update(d6, 1, "Fire")
    d8 = update(d7, 1, "Step")
    d9 = update(d8, 1, "Left Fire")
    d10 = update(d9, 1, "Right Fire")
    dv = update(d10, 1, "Right Fire")
    dv.phase == "wave-clear" and dv.score == 500 and dv.tick == 42
}

expect {
    e1 = update(w5_start, 1, "Fire")
    e2 = update(e1, 1, "Step")
    e3 = update(e2, 1, "Step")
    e4 = update(e3, 1, "Left")
    e5 = update(e4, 1, "Fire")
    e6 = update(e5, 1, "Right")
    e7 = update(e6, 1, "Fire")
    e8 = update(e7, 1, "Step")
    e9 = update(e8, 1, "Left Fire")
    e10 = update(e9, 1, "Right Fire")
    ev = update(e10, 1, "Right Fire")
    ev.phase == "wave-clear" and ev.score == 500 and ev.tick == 42
}

expect {
    f1 = update(w5_start, 1, "Fire")
    f2 = update(f1, 1, "Step")
    f3 = update(f2, 1, "Left")
    f4 = update(f3, 1, "Left")
    f5 = update(f4, 1, "Fire")
    f6 = update(f5, 1, "Right")
    f7 = update(f6, 1, "Fire")
    f8 = update(f7, 1, "Left Fire")
    f9 = update(f8, 1, "Step")
    f10 = update(f9, 1, "Right Fire")
    fv = update(f10, 1, "Right Fire")
    fv.phase == "wave-clear" and fv.score == 500 and fv.tick == 42
}

expect List.len(w5e.enemies) == 2 and List.any(w5e.enemies, |e| e.id == "a") and List.any(w5e.enemies, |e| e.id == "c")
expect List.len(w5e.enemies) == 2 and List.any(w5e.enemies, |e| e.id == "a") and List.any(w5e.enemies, |e| e.id == "d")
expect List.len(w5e.enemies) == 2 and List.any(w5e.enemies, |e| e.id == "b") and List.any(w5e.enemies, |e| e.id == "c")
expect List.len(w5e.enemies) == 2 and List.any(w5e.enemies, |e| e.id == "b") and List.any(w5e.enemies, |e| e.id == "d")
expect List.len(w5e.enemies) == 2 and List.any(w5e.enemies, |e| e.id == "c") and List.any(w5e.enemies, |e| e.id == "d")
expect List.len(w5e.enemies) == 2 and List.any(w5e.enemies, |e| e.id == "a") and List.any(w5e.enemies, |e| e.id == "b")
expect List.len(w5j.enemies) == 2 and List.any(w5j.enemies, |e| e.id == "c") and List.any(w5j.enemies, |e| e.id == "d")
expect List.any(w5j.enemies, |e| e.id == "c" and e.x == 0)
expect List.any(w5j.enemies, |e| e.id == "c" and e.x == 1)
expect List.any(w5j.enemies, |e| e.id == "c" and e.x == 2)
expect List.any(w5j.enemies, |e| e.id == "c" and e.x == 3)
expect List.any(w5j.enemies, |e| e.id == "c" and e.y == 0)
expect List.any(w5j.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5j.enemies, |e| e.id == "c" and e.y == 2)
expect List.any(w5j.enemies, |e| e.id == "d" and e.x == 2)
expect List.any(w5j.enemies, |e| e.id == "d" and e.x == 3)
expect List.len(w5j.shots) == 0
expect List.len(w5j.shots) == 1
expect List.any(w5i.enemies, |e| e.id == "c" and e.x == 0)
expect List.any(w5i.enemies, |e| e.id == "c" and e.x == 1)

expect List.any(w5a.enemies, |e| e.id == "c" and e.y == 0)
expect List.any(w5a.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5b.enemies, |e| e.id == "c" and e.y == 0)
expect List.any(w5b.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5c.enemies, |e| e.id == "c" and e.y == 0)
expect List.any(w5c.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5d.enemies, |e| e.id == "c" and e.y == 0)
expect List.any(w5d.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5e.enemies, |e| e.id == "c" and e.y == 0)
expect List.any(w5e.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5e.enemies, |e| e.id == "c" and e.y == 2)
expect List.any(w5f.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5f.enemies, |e| e.id == "c" and e.y == 2)
expect List.any(w5g.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5g.enemies, |e| e.id == "c" and e.y == 2)
expect List.any(w5g.enemies, |e| e.id == "c" and e.x == 0)
expect List.any(w5g.enemies, |e| e.id == "c" and e.x == 1)
expect List.any(w5h.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5h.enemies, |e| e.id == "c" and e.y == 2)
expect List.any(w5i.enemies, |e| e.id == "c" and e.y == 1)
expect List.any(w5i.enemies, |e| e.id == "c" and e.y == 2)
expect List.any(w5j.enemies, |e| e.id == "d" and e.y == 1)
expect List.any(w5j.enemies, |e| e.id == "d" and e.y == 2)
expect List.any(w5j.enemies, |e| e.id == "d" and e.y == 0)

expect List.any(w5a.shots, |s| s.x == 2 and s.y == 1)
expect List.any(w5a.shots, |s| s.x == 2 and s.y == 2)
expect List.any(w5a.shots, |s| s.x == 2 and s.y == 3)
expect List.any(w5b.shots, |s| s.x == 2 and s.y == 0)
expect List.any(w5b.shots, |s| s.x == 2 and s.y == 1)
expect List.any(w5i.shots, |s| s.x == 0)
expect List.any(w5i.shots, |s| s.x == 1)
expect List.any(w5g.shots, |s| s.x == 1 and s.y == 1)
expect List.any(w5g.shots, |s| s.x == 1 and s.y == 2)
expect List.any(w5c.enemies, |e| e.id == "c" and e.x == 0)
expect List.any(w5c.enemies, |e| e.id == "c" and e.x == 1)
expect List.any(w5f.enemies, |e| e.id == "c" and e.x == 0)
expect List.any(w5f.enemies, |e| e.id == "c" and e.x == 1)

expect {
    a1 = update(w5_start, 1, "Fire")
    a2 = update(a1, 1, "Step")
    a3 = update(a2, 1, "Left")
    a4 = update(a3, 1, "Left")
    a5 = update(a4, 1, "Fire")
    a6 = update(a5, 1, "Fire")
    a7 = update(a6, 1, "Fire")
    a8 = update(a7, 1, "Step")
    a9 = update(a8, 1, "Left Fire")
    a10 = update(a9, 1, "Right Fire")
    av = update(a10, 1, "Right Fire")
    av.phase == "wave-clear" and av.score == 500 and av.tick == 42
}

expect {
    b1 = update(w5_start, 1, "Fire")
    b2 = update(b1, 1, "Step")
    b3 = update(b2, 1, "Left")
    b4 = update(b3, 1, "Left")
    b5 = update(b4, 1, "Fire")
    b6 = update(b5, 1, "Left Fire")
    b7 = update(b6, 1, "Fire")
    b8 = update(b7, 1, "Step")
    b9 = update(b8, 1, "Left Fire")
    b10 = update(b9, 1, "Right Fire")
    bv = update(b10, 1, "Right Fire")
    bv.phase == "wave-clear" and bv.score == 500 and bv.tick == 42
}

expect {
    c1 = update(w5_start, 1, "Fire")
    c2 = update(c1, 1, "Step")
    c3 = update(c2, 1, "Left")
    c4 = update(c3, 1, "Left")
    c5 = update(c4, 1, "Fire")
    c6 = update(c5, 1, "Right")
    c7 = update(c6, 1, "Fire")
    c8 = update(c7, 1, "Left Fire")
    c9 = update(c8, 1, "Left Fire")
    c10 = update(c9, 1, "Right Fire")
    cv = update(c10, 1, "Right Fire")
    cv.phase == "wave-clear" and cv.score == 500 and cv.tick == 42
}

expect {
    d1 = update(w5_start, 1, "Fire")
    d2 = update(d1, 1, "Step")
    d3 = update(d2, 1, "Left")
    d4 = update(d3, 1, "Left")
    d5 = update(d4, 1, "Fire")
    d6 = update(d5, 1, "Right")
    d7 = update(d6, 1, "Fire")
    d8 = update(d7, 1, "Fire")
    d9 = update(d8, 1, "Left Fire")
    d10 = update(d9, 1, "Right Fire")
    dv = update(d10, 1, "Right Fire")
    dv.phase == "wave-clear" and dv.score == 500 and dv.tick == 42
}

expect {
    e1 = update(w5_start, 1, "Fire")
    e2 = update(e1, 1, "Fire")
    e3 = update(e2, 1, "Left")
    e4 = update(e3, 1, "Left")
    e5 = update(e4, 1, "Fire")
    e6 = update(e5, 1, "Right")
    e7 = update(e6, 1, "Fire")
    e8 = update(e7, 1, "Step")
    e9 = update(e8, 1, "Left Fire")
    e10 = update(e9, 1, "Right Fire")
    ev = update(e10, 1, "Right Fire")
    ev.phase == "wave-clear" and ev.score == 500 and ev.tick == 42
}

expect {
    f1 = update(w5_start, 1, "Fire")
    f2 = update(f1, 1, "Step")
    f3 = update(f2, 1, "Left")
    f4 = update(f3, 1, "Fire")
    f5 = update(f4, 1, "Fire")
    f6 = update(f5, 1, "Right")
    f7 = update(f6, 1, "Fire")
    f8 = update(f7, 1, "Step")
    f9 = update(f8, 1, "Left Fire")
    f10 = update(f9, 1, "Right Fire")
    fv = update(f10, 1, "Right Fire")
    fv.phase == "wave-clear" and fv.score == 500 and fv.tick == 42
}

expect List.any(w5e.enemies, |e| e.id == "d" and e.x == 2)
expect List.any(w5e.enemies, |e| e.id == "d" and e.x == 3)
expect List.any(w5e.enemies, |e| e.id == "d" and e.y == 0)
expect List.any(w5e.enemies, |e| e.id == "d" and e.y == 1)
expect List.any(w5e.enemies, |e| e.id == "d" and e.y == 2)
expect List.any(w5g.enemies, |e| e.id == "d" and e.x == 2)
expect List.any(w5g.enemies, |e| e.id == "d" and e.x == 3)
expect List.any(w5g.enemies, |e| e.id == "d" and e.y == 1)
expect List.any(w5g.enemies, |e| e.id == "d" and e.y == 2)
expect List.any(w5h.enemies, |e| e.id == "d" and e.x == 2)
expect List.any(w5h.enemies, |e| e.id == "d" and e.y == 2)
expect List.any(w5i.enemies, |e| e.id == "d" and e.x == 2)
expect List.any(w5i.enemies, |e| e.id == "d" and e.x == 3)
expect List.any(w5i.enemies, |e| e.id == "d" and e.y == 1)
expect List.any(w5i.enemies, |e| e.id == "d" and e.y == 2)

expect {
    a1 = update(w5_start, 1, "Fire")
    a2 = update(a1, 1, "Step")
    a3 = update(a2, 1, "Left")
    a4 = update(a3, 1, "Left")
    a5 = update(a4, 1, "Fire")
    a6 = update(a5, 1, "Right")
    a7 = update(a6, 1, "Fire")
    a8 = update(a7, 1, "Step")
    a9 = update(a8, 1, "Right Fire")
    a10 = update(a9, 1, "Left Fire")
    av = update(a10, 1, "Left Fire")
    av.phase == "wave-clear" and av.score == 500 and av.tick == 42
}
