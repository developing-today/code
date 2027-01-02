import lib.RocJson
import lib.Screen
import lib.Line
import midway.HistorySave
import graph.RunGraph
import graph.Backup
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Deterministic, fixed-tick core for a fantasy-console runner.
# All state is pure integer cells with a seeded PRNG (id-rng); zero floats.
# Features: 4-color palette/HUD, speed progression, coin & boost pickups,
# low/high/double obstacles, persistent best score, replay hash verification,
# HistorySave support, and RunGraph / id.backup/v2 records.

Model : {
    seed : U64,
    rng : U64,
    ticks : U64,
    player_y : I64,
    velocity_y : I64,
    slide_ticks : U64,
    obstacle_x : I64,
    obstacle_height : U64,
    pickup_x : I64,
    pickup_y : I64,
    pickup_kind : U64,
    coins : U64,
    boost_ticks : U64,
    score : U64,
    best_score : U64,
    phase : Str,
    history : List(Str),
    paused : Bool,
    show_help : Bool,
    refused_caps : List(Str),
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

    total_score : Model -> U64
    total_score = |m| m.score + m.coins * 10

    speed_level : Model -> U64
    speed_level = |m| speed_for_ticks(m.ticks)

    replay_hash : Model -> U64
    replay_hash = |m| compute_hash(m)
}

screen_width : U64
screen_width = 20

screen_height : U64
screen_height = 20

player_x : U64
player_x = 3

max_history_len : U64
max_history_len = 256

speed_for_ticks : U64 -> U64
speed_for_ticks = |ticks| {
    level = 1 + ticks / 25
    if level > 4 { 4 } else { level }
}

## How long one step lasts. An obstacle moves one column a step and appears
## 11 to 15 columns ahead, so a runner has over a second to see it coming at
## level 1 and most of a second at level 4.
tick_ms : Model -> U64
tick_ms = |model| 135 - 15 * speed_for_ticks(model.ticks)

init : U64 -> Model
init = |seed| init_with_best(seed, 0)

init_with_best : U64, U64 -> Model
init_with_best = |seed, best_score| {
    initial_rng = Rng.step(seed)
    next_rng = Rng.step(initial_rng)
    pickup_rng = Rng.step(next_rng)
    # 0=none, 1=coin (*), 2=boost (+)
    pickup_kind = if pickup_rng % 3 == 0 { 2 } else { 1 }
    pickup_y = if pickup_rng % 2 == 0 { 0 } else { 2 }
    {
        seed,
        rng: pickup_rng,
        ticks: 0,
        player_y: 0,
        velocity_y: 0,
        slide_ticks: 0,
        obstacle_x: 14 + (initial_rng % 5).to_i64_wrap(),
        obstacle_height: 1 + (next_rng % 2),
        pickup_x: 11 + (pickup_rng % 4).to_i64_wrap(),
        pickup_y,
        pickup_kind,
        coins: 0,
        boost_ticks: 0,
        score: 0,
        best_score,
        phase: "playing",
        history: [],
        paused: Bool.False,
        show_help: Bool.False,
        refused_caps: [],
        difficulty: "normal",
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, event|
    match RocJson.decode(event) {
        Ok(decoded) =>
            if RocJson.get_string_or(decoded, "cap", "") == "time.tick" {
                tick(model)
            } else {
                input(model, event)
            }
        Err(_) => input(model, event)
    }

push_history : List(Str), Str -> List(Str)
push_history = |hist, item|
    if List.len(hist) >= max_history_len { hist } else { List.append(hist, item) }

canonical_input : Str -> Str
canonical_input = |raw|
    if raw == "W" or raw == "UP" or raw == "JUMP" or raw == "Jump" or raw == "[JUMP]" or raw == "[Jump]" { "jump" }
    else if raw == "S" or raw == "DOWN" or raw == "SLIDE" or raw == "Slide" or raw == "[SLIDE]" or raw == "[Slide]" { "slide" }
    else if raw == "R" or raw == "RESET" or raw == "Reset" or raw == "RST" or raw == "RESTART" or raw == "NEXT" or raw == "[RESET]" or raw == "[RST]" { "reset" }
    else if raw == "HELP" or raw == "Help" or raw == "[HELP]" { "help" }
    else if raw == "PAUSE" or raw == "Pause" { "pause" }
    else if raw == "RESUME" or raw == "Resume" or raw == "[RESUME]" { "resume" }
    else { raw }

input : Model, Str -> Model
input = |model, raw_event| {
    event = canonical_input(raw_event)
    if event == "reset" or event == "restart" or event == "r" or event == "next" {
        run_total = model.score + model.coins * 10
        best = if run_total > model.best_score { run_total } else { model.best_score }
        # After a crash, reset deals a fresh course instead of the same seed.
        init_with_best(if model.phase == "lost" { model.seed + 1 } else { model.seed }, best)
    } else if event == "help" or event == "?" {
        { ..model, show_help: !model.show_help }
    } else if event == "pause" and model.phase == "playing" {
        { ..model, paused: Bool.True, show_help: Bool.False }
    } else if event == "resume" and model.phase == "playing" {
        { ..model, paused: Bool.False, show_help: Bool.False }
    } else if (event == "p" or event == "P") and model.phase == "playing" {
        { ..model, paused: !model.paused, show_help: Bool.False }
    } else if model.paused {
        model
    } else if event == "tick" {
        tick(model)
    } else if (event == "jump" or event == "w" or event == "j" or event == "x" or event == "up" or event == "space") and model.phase == "playing" and model.player_y == 0 and model.slide_ticks == 0 {
        { ..model, velocity_y: 3, show_help: Bool.False, history: push_history(model.history, "jump") }
    } else if (event == "slide" or event == "s" or event == "down") and model.phase == "playing" and model.player_y > 0 {
        # Airborne slide slams back to the ground instead of doing nothing.
        { ..model, player_y: 0, velocity_y: 0, slide_ticks: 4, show_help: Bool.False, history: push_history(model.history, "slide") }
    } else if (event == "slide" or event == "s" or event == "down") and model.phase == "playing" and model.player_y == 0 {
        { ..model, slide_ticks: 4, show_help: Bool.False, history: push_history(model.history, "slide") }
    } else {
        model
    }
}

tick : Model -> Model
tick = |model|
    if model.phase != "playing" or model.paused {
        model
    } else {
        next_y = model.player_y + model.velocity_y
        next_velocity = model.velocity_y - 1
        landed = next_y <= 0
        player_y = if landed { 0 } else { next_y }
        velocity_y = if landed { 0 } else { next_velocity }
        slide_ticks = if model.slide_ticks == 0 { 0 } else { model.slide_ticks - 1 }
        boost_after_tick = if model.boost_ticks == 0 { 0 } else { model.boost_ticks - 1 }
        obstacle_x = model.obstacle_x - 1
        pickup_x = model.pickup_x - 1
        score = model.score + 1
        ticks = model.ticks + 1
        # Collect coin or boost pickup when horizontally aligned and vertically reachable.
        collected = model.pickup_kind > 0 and pickup_x == player_x.to_i64_wrap() and
            (if model.pickup_y == 0 { player_y <= 1 } else { player_y >= 1 })
        coins = if collected and model.pickup_kind == 1 { model.coins + 1 } else { model.coins }
        boost_ticks = if collected and model.pickup_kind == 2 { boost_after_tick + 8 } else { boost_after_tick }
        run_total = score + coins * 10
        best_score = if run_total > model.best_score { run_total } else { model.best_score }
        # Check obstacle collision (height 1=low/jump, 2=high/slide, 3=double/jump+high).
        raw_hit = obstacle_x == player_x.to_i64_wrap() and
            (if model.obstacle_height == 1 {
                player_y == 0
            } else if model.obstacle_height == 2 {
                model.slide_ticks == 0
            } else {
                player_y <= 1 and model.slide_ticks == 0
            })
        shielded = raw_hit and boost_ticks > 0
        final_boost = if shielded { 0 } else { boost_ticks }
        collision = raw_hit and !shielded
        next_hist = push_history(model.history, "tick")
        # Respawn pickup if collected or scrolled off-screen.
        pickup_state = if collected or pickup_x < 0 {
            pr = Rng.step(model.rng)
            pk = if pr % 3 == 0 { 2 } else { 1 }
            py = if pr % 2 == 0 { 0 } else { 2 }
            { rng: pr, x: 13 + (pr % 6).to_i64_wrap(), y: py, kind: pk }
        } else {
            { rng: model.rng, x: pickup_x, y: model.pickup_y, kind: model.pickup_kind }
        }
        if collision {
            {
                ..model,
                rng: pickup_state.rng,
                ticks,
                score,
                best_score,
                coins,
                boost_ticks: final_boost,
                player_y,
                velocity_y,
                slide_ticks,
                obstacle_x,
                pickup_x: pickup_state.x,
                pickup_y: pickup_state.y,
                pickup_kind: pickup_state.kind,
                phase: "lost",
                history: next_hist,
            }
        } else if obstacle_x < 0 {
            next_rng = Rng.step(pickup_state.rng)
            next_obstacle = 14 + (next_rng % 5).to_i64_wrap()
            # Height 1 (low), 2 (high), or 3 (double hurdle) once speed >= 2.
            h_mod = if speed_for_ticks(ticks) >= 2 { 3 } else { 2 }
            {
                ..model,
                rng: next_rng,
                ticks,
                score,
                best_score,
                coins,
                boost_ticks: final_boost,
                player_y,
                velocity_y,
                slide_ticks,
                obstacle_x: next_obstacle,
                obstacle_height: 1 + (next_rng % h_mod),
                pickup_x: pickup_state.x,
                pickup_y: pickup_state.y,
                pickup_kind: pickup_state.kind,
                history: next_hist,
            }
        } else {
            {
                ..model,
                rng: pickup_state.rng,
                ticks,
                score,
                best_score,
                coins,
                boost_ticks: final_boost,
                player_y,
                velocity_y,
                slide_ticks,
                obstacle_x,
                pickup_x: pickup_state.x,
                pickup_y: pickup_state.y,
                pickup_kind: pickup_state.kind,
                history: next_hist,
            }
        }
    }

view : Model -> Str
view = |model| {
    # Fantasy-console 4-color palette: 0=bg, 1=normal, 2=accent, 3=danger.
    normal = { fg: 1, bg: 0, bold: Bool.False }
    accent = { fg: 2, bg: 0, bold: Bool.True }
    danger = { fg: 3, bg: 0, bold: Bool.True }
    blank = Screen.new(screen_width, screen_height)
    spd = speed_for_ticks(model.ticks)
    hud = Screen.put_text(blank, 0, 0, "CART ${model.score.to_str()} C${model.coins.to_str()} S${spd.to_str()}", accent)
    hud2 = Screen.put_text(hud, 0, 1, "HI ${model.best_score.to_str()} ${if model.boost_ticks > 0 { "BST:${model.boost_ticks.to_str()}" } else { "NO BST" }}", normal)
    ground = Screen.rule(hud2, 0, 18, screen_width, "=", normal)
    avatar_y = if model.player_y < 0 { 17 } else if model.player_y > 15 { 2 } else { 17 - model.player_y.to_u64_wrap() }
    avatar_ch = if model.boost_ticks > 0 { "&" } else if model.slide_ticks > 0 { "_" } else { "@" }
    player = Screen.put_text(ground, player_x, avatar_y, avatar_ch, accent)
    with_pickup = if model.pickup_kind > 0 and model.pickup_x >= 0 and model.pickup_x < screen_width.to_i64_wrap() {
        py = if model.pickup_y < 0 { 17 } else if model.pickup_y > 15 { 2 } else { 17 - model.pickup_y.to_u64_wrap() }
        ch = if model.pickup_kind == 2 { "+" } else { "*" }
        Screen.put_text(player, model.pickup_x.to_u64_wrap(), py, ch, accent)
    } else {
        player
    }
    obstacle = if model.obstacle_x >= 0 and model.obstacle_x < screen_width.to_i64_wrap() {
        ox = model.obstacle_x.to_u64_wrap()
        if model.obstacle_height == 1 {
            Screen.put_text(with_pickup, ox, 17, "#", danger)
        } else if model.obstacle_height == 2 {
            Screen.put_text(with_pickup, ox, 16, "#", danger)
        } else {
            lower = Screen.put_text(with_pickup, ox, 17, "#", danger)
            Screen.put_text(lower, ox, 16, "#", danger)
        }
    } else {
        with_pickup
    }
    cue = if model.phase == "playing" and !model.paused and model.obstacle_x > player_x.to_i64_wrap() and model.obstacle_x <= player_x.to_i64_wrap() + 4 {
        if model.obstacle_height == 2 { "!SLIDE! " } else { "!JUMP! " }
    } else { "" }
    with_legend = Screen.put_text(obstacle, 0, 2, "Controls:W/S/P/?/R", normal)
    with_help =
        if model.show_help {
            h1 = Screen.put_text(with_legend, 1, 4, "W/UP:JUMP S:SLIDE", accent)
            h2 = Screen.put_text(h1, 1, 5, "P:PAUSE  R:RESET", normal)
            h3 = Screen.put_text(h2, 1, 6, "*:COIN   +:SHIELD", normal)
            Screen.put_text(h3, 1, 7, "?:CLOSE HELP", normal)
        } else {
            with_legend
        }
    with_overlay =
        if model.paused {
            p1 = Screen.put_text(with_help, 6, 9, "PAUSED", danger)
            Screen.put_text(p1, 2, 10, "P resume ? help", accent)
        } else {
            with_help
        }
    status =
        if model.phase == "lost" { "Over! [RESET][HELP]" }
        else if model.paused { "[RESUME][HELP][RST]" }
        else if cue != "" { "${cue}[JUMP][SLIDE]" }
        else { "[JUMP][SLIDE][RESET]" }
    Screen.render_json(Screen.put_text(with_overlay, 0, 19, status, normal))
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

compute_hash : Model -> U64
compute_hash = |m| {
    h0 = Rng.step(U64.bitwise_xor(m.seed, 11400714819323198485))
    h1 = Rng.step(U64.bitwise_xor(h0, m.rng))
    h2_mix = U64.plus_wrap(
        U64.plus_wrap(U64.times_wrap(m.ticks, 17), U64.times_wrap(m.score, 31)),
        U64.times_wrap(m.coins, 53),
    )
    h2 = Rng.step(U64.bitwise_xor(h1, h2_mix))
    h3_mix = U64.plus_wrap(
        U64.times_wrap(U64.plus_wrap(m.player_y.to_u64_wrap(), 16), 7),
        U64.times_wrap(U64.plus_wrap(m.velocity_y.to_u64_wrap(), 16), 11),
    )
    h3 = Rng.step(U64.bitwise_xor(h2, h3_mix))
    h4_mix = U64.plus_wrap(
        U64.plus_wrap(
            U64.times_wrap(U64.plus_wrap(m.obstacle_x.to_u64_wrap(), 32), 13),
            U64.times_wrap(m.obstacle_height, 19),
        ),
        U64.times_wrap(m.slide_ticks, 23),
    )
    h4 = Rng.step(U64.bitwise_xor(h3, h4_mix))
    h5_mix = U64.plus_wrap(
        U64.plus_wrap(
            U64.plus_wrap(
                U64.times_wrap(U64.plus_wrap(m.pickup_x.to_u64_wrap(), 32), 29),
                U64.times_wrap(m.pickup_kind, 37),
            ),
            U64.times_wrap(m.boost_ticks, 41),
        ),
        U64.times_wrap(m.best_score, 43),
    )
    h5 = Rng.step(U64.bitwise_xor(h4, h5_mix))
    h6 = Rng.step(U64.bitwise_xor(h5, U64.times_wrap(U64.plus_wrap(m.pickup_y.to_u64_wrap(), 16), 47)))
    h7 = List.fold(Str.to_utf8(m.phase), h6, |acc, b| Rng.step(U64.bitwise_xor(acc, b.to_u64())))
    if m.paused { Rng.step(U64.bitwise_xor(h7, 1)) } else { h7 }
}

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "cart-runner-${m.seed.to_str()}-t${m.ticks.to_str()}"
    spd = speed_for_ticks(m.ticks)
    cohort = "speed-${spd.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "cart-runner",
        build_sha256: "cart-runner-v1",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{\"operations\":[]}"
    }
    if m.phase == "lost" {
        match RunGraph.plan_leaderboard_entry({
            app_id: "cart-runner",
            run_id,
            player_id: "runner",
            cohort,
            score: m.score + m.coins * 10,
            metric: "score",
            provenance: "verified",
            next_tick_assisted: Bool.False,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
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
    tot = model.score + model.coins * 10
    spd = speed_for_ticks(model.ticks)
    hash_s = compute_hash(model).to_str()
    snap = snapshot(model)
    gp = graph_proposal(model)
    backup_json = Backup.manifest_json("cart-runner", "cart-runner-${model.seed.to_str()}-t${model.ticks.to_str()}", [
        Backup.artifact("instances/cart-runner/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/cart-runner/save.json", "application/json", snap),
    ])
    outcome = if model.phase == "lost" { "lost" } else { "in_progress" }
    paused_json = if model.paused { "true" } else { "false" }
    summary = "${model.score.to_str()} ticks survived, ${model.coins.to_str()} coins, total ${tot.to_str()}"
    Str.join_with([
        "{\"score\":${model.score.to_str()}",
        "\"total_score\":${tot.to_str()}",
        "\"best_score\":${model.best_score.to_str()}",
        "\"coins\":${model.coins.to_str()}",
        "\"boost_ticks\":${model.boost_ticks.to_str()}",
        "\"speed\":${spd.to_str()}",
        "\"ticks\":${model.ticks.to_str()}",
        "\"phase\":${Line.json_quote(model.phase)}",
        "\"paused\":${paused_json}",
        "\"replay_hash\":${Line.json_quote(hash_s)}",
        "\"history_length\":${List.len(model.history).to_str()}",
        "\"app_result\":{\"app_id\":\"cart-runner\",\"result_kind\":\"score\",\"players\":[\"runner\"],\"score\":${tot.to_str()},\"outcome\":${Line.json_quote(outcome)},\"summary\":${Line.json_quote(summary)}}",
        "\"graph_proposal\":${Line.json_quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.phase == "playing" and !model.paused { "{\"v\":1,\"subscribe\":[\"time.tick:${tick_ms(model).to_str()}\"],\"requests\":[]}" }
    else { "{}" }

# The compact journal records accepted commands. A JSON restore never
# re-executes the inputs. The v1 state hash stays unchanged for legacy saves.
history_text : List(Str) -> Str
history_text = |items|
    Str.join_with(List.map(items, |item| if item == "jump" { "j" } else if item == "slide" { "s" } else { "t" }), "")

save_hash : Model, Str -> Str
save_hash = |m, tape|
    List.fold(Str.to_utf8(tape), compute_hash(m), |acc, b| Rng.step(U64.bitwise_xor(acc, b.to_u64()))).to_str()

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
id_raw_snapshot = |model| {
    tape = history_text(model.history)
    h_s = save_hash(model, tape)
    base = [
        "{\"v\":1",
        "\"seed\":${model.seed.to_str()}",
        "\"rng\":${model.rng.to_str()}",
        "\"ticks\":${model.ticks.to_str()}",
        "\"player_y\":${model.player_y.to_str()}",
        "\"velocity_y\":${model.velocity_y.to_str()}",
        "\"slide_ticks\":${model.slide_ticks.to_str()}",
        "\"obstacle_x\":${model.obstacle_x.to_str()}",
        "\"obstacle_height\":${model.obstacle_height.to_str()}",
        "\"pickup_x\":${model.pickup_x.to_str()}",
        "\"pickup_y\":${model.pickup_y.to_str()}",
        "\"pickup_kind\":${model.pickup_kind.to_str()}",
        "\"coins\":${model.coins.to_str()}",
        "\"boost_ticks\":${model.boost_ticks.to_str()}",
        "\"score\":${model.score.to_str()}",
        "\"best_score\":${model.best_score.to_str()}",
        "\"phase\":${Line.json_quote(model.phase)}",
    ]
    with_pause = if model.paused { List.append(base, "\"paused\":true") } else { base }
    with_history = if tape == "" { with_pause } else { List.append(with_pause, Str.join_with(["\"inputs\":", Line.json_quote(tape)], "")) }
    Str.join_with(List.append(with_history, "\"h\":${Line.json_quote(h_s)}}"), ",")
}

read_i64 : RocJson, Str, I64 -> I64
read_i64 = |doc, key, fallback|
    match RocJson.get_number(doc, key) {
        Ok(value) => match I64.from_str(value) { Ok(n) => n Err(_) => fallback }
        Err(_) => fallback
    }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    match RocJson.decode(text) {
        Ok(doc) =>
            if RocJson.get_number_u64_or(doc, "version", 0) == 1 {
                HistorySave.restore(text, init, |m, line| input(m, line), |m| m.history, compute_hash)
            } else if RocJson.get_number_u64_or(doc, "v", 0) == 1 {
                paused_ok = !RocJson.has_key(doc, "paused") or match RocJson.get_bool(doc, "paused") {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
                tape = RocJson.get_string_or(doc, "inputs", "")
                tape_ok = !RocJson.has_key(doc, "inputs") or (tape != "" and Str.count_utf8_bytes(tape) <= max_history_len)
                inputs = if tape_ok {
                    List.map(Str.to_utf8(tape), |b| if b == 106 { "jump" } else if b == 115 { "slide" } else { "tick" })
                } else {
                    []
                }
                candidate = {
                    seed: RocJson.get_number_u64_or(doc, "seed", 0),
                    rng: RocJson.get_number_u64_or(doc, "rng", 1),
                    ticks: RocJson.get_number_u64_or(doc, "ticks", 0),
                    player_y: read_i64(doc, "player_y", 0),
                    velocity_y: read_i64(doc, "velocity_y", 0),
                    slide_ticks: RocJson.get_number_u64_or(doc, "slide_ticks", 0),
                    obstacle_x: read_i64(doc, "obstacle_x", 14),
                    obstacle_height: RocJson.get_number_u64_or(doc, "obstacle_height", 1),
                    pickup_x: read_i64(doc, "pickup_x", 11),
                    pickup_y: read_i64(doc, "pickup_y", 0),
                    pickup_kind: RocJson.get_number_u64_or(doc, "pickup_kind", 0),
                    coins: RocJson.get_number_u64_or(doc, "coins", 0),
                    boost_ticks: RocJson.get_number_u64_or(doc, "boost_ticks", 0),
                    score: RocJson.get_number_u64_or(doc, "score", 0),
                    best_score: RocJson.get_number_u64_or(doc, "best_score", 0),
                    phase: RocJson.get_string_or(doc, "phase", "playing"),
                    history: inputs,
                    paused: RocJson.get_bool_or(doc, "paused", Bool.False),
                    show_help: Bool.False,
                    refused_caps: [],
                    difficulty: "normal",
                }
                saved_h = RocJson.get_string_or(doc, "h", "")
                valid_bounds =
                    candidate.ticks <= 1000000000
                    and candidate.player_y >= 0
                    and candidate.player_y <= 15
                    and candidate.velocity_y >= -16
                    and candidate.velocity_y <= 16
                    and candidate.slide_ticks <= 100
                    and candidate.obstacle_x >= -32
                    and candidate.obstacle_x <= 100
                    and candidate.obstacle_height >= 1
                    and candidate.obstacle_height <= 3
                    and candidate.pickup_x >= -32
                    and candidate.pickup_x <= 100
                    and candidate.pickup_y >= 0
                    and candidate.pickup_y <= 15
                    and candidate.pickup_kind <= 2
                    and candidate.coins <= 1000000
                    and candidate.boost_ticks <= 1000
                    and candidate.score <= 1000000000
                    and candidate.best_score <= 1000000000
                    and (candidate.phase == "playing" or candidate.phase == "lost")
                    and paused_ok
                    and (!candidate.paused or candidate.phase == "playing")
                if tape_ok and history_text(inputs) == tape and saved_h != "" and valid_bounds and saved_h == save_hash(candidate, tape) {
                    candidate
                } else {
                    init(0)
                }
            } else {
                init(0)
            }
        Err(_) => init(0)
    }

# --- Oracles (all 6 existing oracles preserved + deepened coverage) ---

# Replay oracle: equal seed and input sequence produce equal versioned snapshots.
script : List(Str)
script = ["tick", "tick", "jump", "tick", "tick", "tick", "tick", "slide", "tick", "tick"]

replay : U64 -> Model
replay = |seed| List.fold(script, init(seed), |model, event| input(model, event))

expect {
    first = List.fold(script, init(42), |model, event| input(model, event))
    second = List.fold(script, init(42), |model, event| input(model, event))
    first.ticks == 8 and first.score == 8 and snapshot(first) == snapshot(second)
}

# Checkpoint oracle: continuing from a decoded tick-N snapshot yields the same state.
expect {
    first = List.take_first(script, 5)
    rest = List.drop_first(script, 5)
    at_checkpoint = List.fold(first, init(77), |model, event| input(model, event))
    direct = List.fold(rest, at_checkpoint, |model, event| input(model, event))
    resumed = List.fold(rest, restore(snapshot(at_checkpoint)), |model, event| input(model, event))
    snapshot(direct) == snapshot(resumed) and records(direct) == records(resumed)
}

# Oracle: preserve command history and reject damage. Older saves lacking
# a journal still load without inventing missing inputs.
expect {
    start = replay(42)
    saved = snapshot(start)
    loaded = restore(saved)
    legacy = { ..start, history: [] }
    full = { ..start, history: List.repeat("tick", max_history_len) }
    loaded.history == start.history and records(loaded) == records(start)
        and restore(snapshot(legacy)) == legacy
        and restore(snapshot(full)) == full
        and restore(Str.replace_first(saved, "ttj", "tts")) == init(0)
        and restore(Str.replace_first(saved, "ttj", "ttx")) == init(0)
        and restore(Str.replace_first(snapshot(full), "\"inputs\":\"", "\"inputs\":\"s")) == init(0)
}

# Collision oracle: a low obstacle is fatal on the ground and jump clears it.
expect {
    low = { ..init(5), obstacle_x: 4, obstacle_height: 1 }
    crashed = tick(low)
    jumper = tick(input(low, "jump"))
    crashed.phase == "lost" and jumper.phase == "playing" and jumper.score == 1
}

# Seed oracle: the first obstacle is derived from the seed and persisted in state.
expect {
    first = init(41)
    second = init(99)
    first.rng != second.rng or first.obstacle_x != second.obstacle_x or first.obstacle_height != second.obstacle_height
}

expect {
    result = records(replay(42))
    valid_json = match RocJson.decode(result) { Ok(_) => Bool.True Err(_) => Bool.False }
    Str.contains(result, "\"app_id\":\"cart-runner\"")
        and Str.contains(result, "\"id.backup/v2\"")
        and valid_json
}

expect restore("invalid snapshot").phase == "playing"

# The clock starts slow enough to react to and quickens with the speed level.
expect tick_ms(init(0)) == 120 and tick_ms({ ..init(0), ticks: 25 }) == 105 and tick_ms({ ..init(0), ticks: 500 }) == 75

# Pickup oracle: coin boosts coins/total_score; boost grants shield that absorbs a hit.
expect {
    with_coin = { ..init(5), pickup_x: 4, pickup_y: 0, pickup_kind: 1, obstacle_x: 15 }
    after_coin = tick(with_coin)
    with_boost = { ..init(5), pickup_x: 4, pickup_y: 0, pickup_kind: 2, obstacle_x: 15 }
    after_boost = tick(with_boost)
    shield_hit = tick({ ..after_boost, obstacle_x: 4, obstacle_height: 1 })
    after_coin.coins == 1 and after_coin.best_score == 11 and after_boost.boost_ticks == 8 and shield_hit.phase == "playing" and shield_hit.boost_ticks == 0
}

# Speed progression & best-score persistence across reset.
expect {
    spd1 = speed_for_ticks(0)
    spd2 = speed_for_ticks(25)
    spd4 = speed_for_ticks(120)
    after_run = { ..init(7), score: 22, coins: 1 }
    reset_m = input(after_run, "reset")
    spd1 == 1 and spd2 == 2 and spd4 == 4 and reset_m.score == 0 and reset_m.best_score == 32
}

# Replay hash tamper detection + HistorySave roundtrip.
expect {
    m = replay(42)
    h_save = HistorySave.write(m.seed, m.history, compute_hash(m))
    h_restored = restore(h_save)
    tampered_v1 = restore("{\"v\":1,\"seed\":42,\"rng\":1,\"ticks\":10,\"score\":99,\"h\":\"0\",\"phase\":\"playing\"}")
    h_restored.ticks == m.ticks and h_restored.score == m.score and tampered_v1.ticks == 0
}

# Zero ANSI ESC bytes in view output.
expect !List.any(Str.to_utf8(view(init(42))), |b| b == 27)

# Reject missing/empty hash and out-of-bounds forged v:1 snapshots without trapping.
expect {
    no_h = restore("{\"v\":1,\"seed\":42,\"rng\":1,\"ticks\":99,\"score\":99,\"phase\":\"playing\"}")
    empty_h = restore("{\"v\":1,\"seed\":42,\"rng\":1,\"ticks\":99,\"score\":99,\"phase\":\"playing\",\"h\":\"\"}")
    oob_y = restore("{\"v\":1,\"player_y\":100}")
    huge_coins = restore("{\"v\":1,\"coins\":18446744073709551615}")
    oob_view_ok = Str.contains(view({ ..init(0), player_y: 100, pickup_y: 100 }), "CART")
    no_h == init(0)
        and empty_h == init(0)
        and oob_y == init(0)
        and huge_coins == init(0)
        and Str.contains(view(oob_y), "CART")
        and Str.contains(records(tick(huge_coins)), "\"app_id\":\"cart-runner\"")
        and oob_view_ok
}

# Reject extreme wrong-hash values across all 8 formerly unbounded v:1 fields,
# reject valid-hash out-of-bounds snapshots, and reject mutated pickup_y.
expect {
    base = init(0)
    bad_payloads = [
        "{\"v\":1,\"ticks\":18446744073709551615,\"h\":\"0\"}",
        "{\"v\":1,\"obstacle_x\":-33,\"h\":\"0\"}",
        "{\"v\":1,\"obstacle_x\":9223372036854775807,\"h\":\"0\"}",
        "{\"v\":1,\"obstacle_x\":-9223372036854775808,\"h\":\"0\"}",
        "{\"v\":1,\"pickup_x\":-33,\"h\":\"0\"}",
        "{\"v\":1,\"pickup_x\":9223372036854775807,\"h\":\"0\"}",
        "{\"v\":1,\"pickup_x\":-9223372036854775808,\"h\":\"0\"}",
        "{\"v\":1,\"velocity_y\":-17,\"h\":\"0\"}",
        "{\"v\":1,\"velocity_y\":9223372036854775807,\"h\":\"0\"}",
        "{\"v\":1,\"slide_ticks\":18446744073709551615,\"h\":\"0\"}",
        "{\"v\":1,\"boost_ticks\":18446744073709551615,\"h\":\"0\"}",
        "{\"v\":1,\"obstacle_height\":18446744073709551615,\"h\":\"0\"}",
        "{\"v\":1,\"pickup_kind\":18446744073709551615,\"h\":\"0\"}",
        "{\"v\":1,\"player_y\":16,\"h\":\"0\"}",
        "{\"v\":1,\"pickup_y\":16,\"h\":\"0\"}",
    ]
    all_bad_reset = List.all(bad_payloads, |p| restore(p) == base)
    valid_huge_ticks = snapshot({ ..init(42), ticks: 1000000000000 })
    valid_huge_ox = snapshot({ ..init(42), obstacle_x: 1000000000000 })
    valid_huge_px = snapshot({ ..init(42), pickup_x: 1000000000000 })
    snap42 = snapshot({ ..init(42), pickup_y: 0 })
    mutated_py = Str.replace_first(snap42, "\"pickup_y\":0", "\"pickup_y\":2")
    all_bad_reset
        and restore(valid_huge_ticks) == base
        and restore(valid_huge_ox) == base
        and restore(valid_huge_px) == base
        and mutated_py != snap42
        and restore(mutated_py) == base
        and compute_hash({ ..init(0), ticks: 18446744073709551615, obstacle_x: -9223372036854775808, pickup_x: 9223372036854775807, velocity_y: -17 }) != 0
}

# Lane RL: up/space jump, airborne slide slams down, cue + buttons shown,
# reset after a crash deals the next seed keeping the best score.
expect {
    air = input({ ..init(0), player_y: 3, velocity_y: 1 }, "down")
    lost = { ..init(0), phase: "lost", score: 50 }
    again = input(lost, "reset")
    input(init(0), "up").velocity_y == 3 and input(init(0), "space").velocity_y == 3 and
        air.player_y == 0 and air.slide_ticks == 4 and
        Str.contains(view({ ..init(0), obstacle_x: 6, obstacle_height: 1 }), "!JUMP!") and
        Str.contains(view(init(0)), "[JUMP][SLIDE][RESET]") and
        again.seed == 1 and again.best_score == 50 and again.phase == "playing"
}

# Oracle: pause freezes ticks and jump/slide, drops time.tick subscription,
# resumes cleanly, persists across snapshot/restore, and rejects paused-after-lost.
expect {
    running = input(init(42), "tick")
    paused = input(running, "pause")
    resumed = input(paused, "resume")
    toggled = input(resumed, "P")
    untoggled = input(toggled, "p")
    lost = { ..init(42), phase: "lost" }
    paused_snap = snapshot(paused)
    restored = restore(paused_snap)
    forged_lost = snapshot({ ..lost, paused: Bool.True })
    absent_snap = snapshot(running)
    unpaused_snap = Str.replace_first(absent_snap, "\"phase\":\"playing\"", "\"phase\":\"playing\",\"paused\":false")
    bad_num_snap = Str.replace_first(absent_snap, "\"phase\":\"playing\"", "\"phase\":\"playing\",\"paused\":123")
    bad_str_snap = Str.replace_first(absent_snap, "\"phase\":\"playing\"", "\"phase\":\"playing\",\"paused\":\"true\"")
    bad_null_snap = Str.replace_first(absent_snap, "\"phase\":\"playing\"", "\"phase\":\"playing\",\"paused\":null")
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and input(paused, "tick") == paused
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and input(paused, "jump") == paused
        and wants(paused) == "{}"
        and Str.contains(wants(running), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[RESUME][HELP][RST]")
        and Str.contains(records(paused), "\"paused\":true")
        and restored.paused
        and restored.ticks == paused.ticks
        and !restore(unpaused_snap).paused
        and restore(unpaused_snap).ticks == running.ticks
        and !restore(absent_snap).paused
        and restore(absent_snap).ticks == running.ticks
        and restore(bad_num_snap) == init(0)
        and restore(bad_str_snap) == init(0)
        and restore(bad_null_snap) == init(0)
        and restore(forged_lost) == init(0)
        and input(paused, "reset") == init_with_best(42, 1)
        and input(lost, "pause") == lost
}

# Oracle: help toggles without mutating run state, shows while paused, and clears on next action.
expect {
    running = input(init(42), "tick")
    helped = input(running, "help")
    closed = input(helped, "?")
    acted = input(helped, "jump")
    p0 = input(running, "pause")
    ph = input(p0, "help")
    helped.show_help
        and helped.ticks == running.ticks
        and closed == running
        and !acted.show_help
        and acted.velocity_y == 3
        and Str.contains(view(helped), "W/UP:JUMP S:SLIDE")
        and ph.paused
        and ph.show_help
        and Str.contains(view(ph), "W/UP:JUMP S:SLIDE")
        and Str.contains(view(ph), "PAUSED")
        and view(ph) != view(p0)
        and Str.contains(view(init(42)), "Controls:W/S/P/?/R")
}

# Oracle: advertised uppercase keys and button labels canonicalise.
expect {
    m0 = init(42)
    input(m0, "W") == input(m0, "jump") and
        input(m0, "[JUMP]") == input(m0, "jump") and
        input(m0, "S") == input(m0, "slide") and
        input(m0, "[SLIDE]") == input(m0, "slide") and
        input(m0, "R") == input(m0, "reset") and
        input(m0, "[RESET]") == input(m0, "reset") and
        input(m0, "UP") == input(m0, "jump")
}

# Endless escalation: surviving ticks increases speed level, shrinks tick_ms, preserves score, and round-trips via snapshot/restore.
expect {
    m0 = init(42)
    m_hi = { ..m0, ticks: 240, score: 500 }
    restored = restore(snapshot(m_hi))
    speed_for_ticks(m_hi.ticks) > speed_for_ticks(m0.ticks)
        and tick_ms(m_hi) < tick_ms(m0)
        and m_hi.phase == "playing"
        and restored.ticks == 240
        and restored.score == 500
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
