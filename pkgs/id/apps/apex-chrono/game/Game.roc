import lib.RocJson
import lib.RocNum
import lib.RocText

## Apex Chrono — Multi-lap technical racing time-trial.
## Navigate a 12-sector circuit across 3 laps using steering, throttle,
## braking, controlled corner drifting, and boost bursts. Hit corner apexes
## to shave milliseconds and charge boost while avoiding gravel scrub.

Model : {
    seed : U64,
    base_seed : U64,
    lap_dist : U64,
    laps_done : U64,
    lane : U64,
    speed : U64,
    boost_charge : U64,
    boost_ticks : U64,
    lap_ms : U64,
    total_ms : U64,
    best_lap_ms : U64,
    splits_ms : List(U64),
    checkpoints : U64,
    apex_hits : U64,
    drifts : U64,
    boosts_used : U64,
    off_track_hits : U64,
    ticks : U64,
    score : U64,
    over : Bool,
    outcome : Str,
    inspect : Str,
    notice : Str,
    command_log : List(Str),
}

SectorDef : {
    name : Str,
    curve : I64,
    apex_lane : U64,
    safe_speed : U64,
    is_checkpoint : Bool,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

cfg_seed_mod : U64
cfg_seed_mod = 1000000

cfg_sectors_per_lap : U64
cfg_sectors_per_lap = 12

cfg_units_per_sector : U64
cfg_units_per_sector = 10

cfg_lap_len : U64
cfg_lap_len = 120

cfg_total_laps : U64
cfg_total_laps = 3

cfg_max_speed : U64
cfg_max_speed = 6

cfg_boost_cost : U64
cfg_boost_cost = 40

cfg_max_boost : U64
cfg_max_boost = 100

cfg_max_log : U64
cfg_max_log = 2048

normalize_race_seed : U64 -> U64
normalize_race_seed = |raw_val| raw_val % cfg_seed_mod

sector_for : U64, U64 -> SectorDef
sector_for = |race_seed, sec_idx| {
    shifted = (sec_idx + (race_seed % 3)) % cfg_sectors_per_lap
    is_cp = sec_idx == 3 or sec_idx == 7 or sec_idx == 11
    match shifted {
        0 => { name: "Main Straight", curve: 0, apex_lane: 2, safe_speed: 6, is_checkpoint: is_cp }
        1 => { name: "Turn 1 Sweeper", curve: 1, apex_lane: 3, safe_speed: 5, is_checkpoint: is_cp }
        2 => { name: "North Esses", curve: -1, apex_lane: 1, safe_speed: 4, is_checkpoint: is_cp }
        3 => { name: "West Hairpin", curve: -2, apex_lane: 1, safe_speed: 3, is_checkpoint: is_cp }
        4 => { name: "Back Straight", curve: 0, apex_lane: 2, safe_speed: 6, is_checkpoint: is_cp }
        5 => { name: "Bridge Bend", curve: 1, apex_lane: 3, safe_speed: 4, is_checkpoint: is_cp }
        6 => { name: "Chicane Entry", curve: -2, apex_lane: 1, safe_speed: 3, is_checkpoint: is_cp }
        7 => { name: "Chicane Exit", curve: 2, apex_lane: 3, safe_speed: 3, is_checkpoint: is_cp }
        8 => { name: "Ridge Crest", curve: 0, apex_lane: 2, safe_speed: 6, is_checkpoint: is_cp }
        9 => { name: "South Switch", curve: -1, apex_lane: 1, safe_speed: 4, is_checkpoint: is_cp }
        10 => { name: "Final Hairpin", curve: 2, apex_lane: 3, safe_speed: 3, is_checkpoint: is_cp }
        _ => { name: "Finish Sprint", curve: 0, apex_lane: 2, safe_speed: 6, is_checkpoint: is_cp }
    }
}

sector_index_at : U64 -> U64
sector_index_at = |dist_val| (dist_val / cfg_units_per_sector) % cfg_sectors_per_lap

compute_race_score : U64, U64, U64, U64, U64, Str -> U64
compute_race_score = |done_laps, tot_ms, apex_cnt, off_cnt, cp_cnt, run_outcome| {
    if run_outcome == "completed" {
        time_base = RocNum.sub_floor(15000, tot_ms / 5)
        bonus = apex_cnt * 75 + cp_cnt * 40
        penalty = off_cnt * 140
        RocNum.max_u64(250, RocNum.sub_floor(time_base + bonus, penalty))
    } else {
        progress_pts = done_laps * 500 + cp_cnt * 80 + apex_cnt * 50
        RocNum.sub_floor(progress_pts, off_cnt * 60)
    }
}

init : U64 -> Model
init = |raw_seed| {
    clean_seed = normalize_race_seed(raw_seed)
    {
        seed: clean_seed,
        base_seed: clean_seed,
        lap_dist: 0,
        laps_done: 0,
        lane: 2,
        speed: 2,
        boost_charge: 40,
        boost_ticks: 0,
        lap_ms: 0,
        total_ms: 0,
        best_lap_ms: 0,
        splits_ms: [],
        checkpoints: 0,
        apex_hits: 0,
        drifts: 0,
        boosts_used: 0,
        off_track_hits: 0,
        ticks: 0,
        score: 0,
        over: Bool.False,
        outcome: "in_progress",
        inspect: "",
        notice: "Lights out! Complete 3 laps. Commands: gas, brake, left, right, drift, boost.",
        command_log: [],
    }
}

stdio_init : U64 -> Model
stdio_init = init

clamp_lane : I64 -> U64
clamp_lane = |raw_lane| {
    if raw_lane < 0 {
        0
    } else if raw_lane > 4 {
        4
    } else {
        I64.to_u64_wrap(raw_lane)
    }
}

append_log_entry : List(Str), Str -> List(Str)
append_log_entry = |log_items, entry| {
    if List.len(log_items) >= cfg_max_log {
        log_items
    } else {
        List.append(log_items, entry)
    }
}

step_car : Model, I64, I64, Bool, Bool, Str -> Model
step_car = |st, steer_delta, speed_delta, do_drift, do_boost, canon_cmd| {
    if st.over {
        { ..st, notice: "Run finished (${st.outcome}). Use [reset] or [seed <n>] to race again." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command tape full. Use [reset]." }
    } else if do_boost and st.boost_charge < cfg_boost_cost {
        { ..st, notice: "Not enough boost (${st.boost_charge.to_str()}/${cfg_boost_cost.to_str()}). Drift or hit apexes!" }
    } else {
        sec_idx = sector_index_at(st.lap_dist)
        sec_info = sector_for(st.seed, sec_idx)

        next_charge_0 = if do_boost { st.boost_charge - cfg_boost_cost } else { st.boost_charge }
        next_boost_ticks = if do_boost { 2 } else { RocNum.sub_floor(st.boost_ticks, 1) }
        next_boosts_used = if do_boost { st.boosts_used + 1 } else { st.boosts_used }

        raw_speed_i = U64.to_i64_wrap(st.speed) + speed_delta + (if do_boost { 3 } else { 0 })
        clamped_speed = if raw_speed_i < 1 {
            1
        } else if raw_speed_i > U64.to_i64_wrap(cfg_max_speed + 2) {
            cfg_max_speed + 2
        } else if next_boost_ticks == 0 and raw_speed_i > U64.to_i64_wrap(cfg_max_speed) {
            cfg_max_speed
        } else {
            I64.to_u64_wrap(raw_speed_i)
        }

        # Centrifugal push when exceeding safe corner speed without drifting
        over_safe = clamped_speed > sec_info.safe_speed
        push_i = if over_safe and !do_drift and sec_info.curve != 0 {
            if sec_info.curve > 0 { -1 } else { 1 }
        } else {
            0
        }
        desired_lane_i = U64.to_i64_wrap(st.lane) + steer_delta + push_i
        went_off = desired_lane_i < 0 or desired_lane_i > 4 or (over_safe and !do_drift and (desired_lane_i == 0 or desired_lane_i == 4) and sec_info.curve != 0)
        final_lane = clamp_lane(desired_lane_i)
        final_speed = if went_off { 1 } else { clamped_speed }

        hit_apex = !went_off and final_lane == sec_info.apex_lane and sec_info.curve != 0
        drift_gain = if do_drift and !went_off { 24 } else { 0 }
        apex_gain = if hit_apex { 18 } else { 0 }
        final_charge = RocNum.min_u64(cfg_max_boost, next_charge_0 + drift_gain + apex_gain)

        # Lap time increment: base 180ms per tick, -40ms apex bonus, +260ms gravel penalty
        base_dt = if next_boost_ticks > 0 { 130 } else { 180 }
        dt_ms = RocNum.sub_floor(base_dt + (if went_off { 260 } else { 0 }), if hit_apex { 40 } else { 0 })
        cand_lap_ms = st.lap_ms + dt_ms
        cand_total_ms = st.total_ms + dt_ms
        next_ticks = st.ticks + 1

        next_dist_raw = st.lap_dist + final_speed
        crossed_lap = next_dist_raw >= cfg_lap_len
        next_dist = if crossed_lap { next_dist_raw - cfg_lap_len } else { next_dist_raw }

        prev_sec = sec_idx
        new_sec = sector_index_at(next_dist)
        cp_crossed = crossed_lap or (prev_sec < 4 and new_sec >= 4) or (prev_sec < 8 and new_sec >= 8)
        next_cps = if cp_crossed { st.checkpoints + 1 } else { st.checkpoints }
        next_apex = if hit_apex { st.apex_hits + 1 } else { st.apex_hits }
        next_drifts = if do_drift { st.drifts + 1 } else { st.drifts }
        next_off = if went_off { st.off_track_hits + 1 } else { st.off_track_hits }

        next_laps = if crossed_lap { st.laps_done + 1 } else { st.laps_done }
        next_splits = if crossed_lap { List.append(st.splits_ms, cand_lap_ms) } else { st.splits_ms }
        next_best_lap = if crossed_lap {
            if st.best_lap_ms == 0 { cand_lap_ms } else { RocNum.min_u64(st.best_lap_ms, cand_lap_ms) }
        } else {
            st.best_lap_ms
        }
        next_lap_ms = if crossed_lap { 0 } else { cand_lap_ms }

        finished = next_laps >= cfg_total_laps
        next_outcome = if finished { "completed" } else { "in_progress" }
        next_score = compute_race_score(next_laps, cand_total_ms, next_apex, next_off, next_cps, next_outcome)

        note_str = if finished {
            "CHECKERED FLAG! 3 laps in ${cand_total_ms.to_str()}ms (best ${next_best_lap.to_str()}ms). Score ${next_score.to_str()}!"
        } else if crossed_lap {
            "LAP ${next_laps.to_str()}/${cfg_total_laps.to_str()} complete! Split ${cand_lap_ms.to_str()}ms (best ${next_best_lap.to_str()}ms)."
        } else if went_off {
            "GRAVEL SCRUB in ${sec_info.name}! Speed dropped to 1 (+260ms)."
        } else if do_boost {
            "BOOST ENGAGED! Speed ${final_speed.to_str()} through ${sec_info.name}."
        } else if hit_apex {
            "APEX HIT in ${sec_info.name}! -40ms & +18 boost."
        } else if do_drift {
            "DRIFT held through ${sec_info.name}! +24 boost (${final_charge.to_str()}%)."
        } else {
            "${sec_info.name} | Spd ${final_speed.to_str()} | Lane ${(final_lane + 1).to_str()}/5 | +${dt_ms.to_str()}ms"
        }

        {
            ..st,
            lap_dist: next_dist,
            laps_done: next_laps,
            lane: final_lane,
            speed: final_speed,
            boost_charge: final_charge,
            boost_ticks: next_boost_ticks,
            lap_ms: next_lap_ms,
            total_ms: cand_total_ms,
            best_lap_ms: next_best_lap,
            splits_ms: next_splits,
            checkpoints: next_cps,
            apex_hits: next_apex,
            drifts: next_drifts,
            boosts_used: next_boosts_used,
            off_track_hits: next_off,
            ticks: next_ticks,
            score: next_score,
            over: finished,
            outcome: next_outcome,
            inspect: "",
            notice: note_str,
            command_log: append_log_entry(st.command_log, canon_cmd),
        }
    }
}

parse_strict_u64 : Str -> Try(U64, [BadNum])
parse_strict_u64 = |raw_str| {
    raw_bytes = Str.to_utf8(raw_str)
    if List.len(raw_bytes) == 0 or List.len(raw_bytes) > 18 or !List.all(raw_bytes, |byte_v| byte_v >= 48 and byte_v <= 57) {
        Err(BadNum)
    } else {
        match U64.from_str(raw_str) {
            Ok(parsed_n) => if U64.to_str(parsed_n) == raw_str { Ok(parsed_n) } else { Err(BadNum) }
            Err(_) => Err(BadNum)
        }
    }
}

update : Model, U64, Str -> Model
update = |st, _actor_id, raw_cmd| {
    clean_cmd = RocText.lowercase(RocText.trim(raw_cmd))
    tokens = List.keep_if(Str.split_on(clean_cmd, " "), |tok| tok != "")
    match tokens {
        [] => { ..st, notice: "ERROR: empty command. Try gas, brake, left, right, drift, boost, help." }
        ["gas"] | ["w"] | ["up"] | ["throttle"] => step_car(st, 0, 1, Bool.False, Bool.False, "gas")
        ["brake"] | ["s"] | ["down"] => step_car(st, 0, -2, Bool.False, Bool.False, "brake")
        ["left"] | ["a"] | ["l"] => step_car(st, -1, 0, Bool.False, Bool.False, "left")
        ["right"] | ["d"] | ["r"] => step_car(st, 1, 0, Bool.False, Bool.False, "right")
        ["drift"] | ["e"] => step_car(st, 0, 0, Bool.True, Bool.False, "drift")
        ["boost"] | ["b"] | ["space"] => step_car(st, 0, 0, Bool.False, Bool.True, "boost")
        ["wait"] | ["coast"] | ["."] => step_car(st, 0, 0, Bool.False, Bool.False, "wait")
        ["retire"] | ["quit"] => {
            if st.over {
                { ..st, notice: "Run already finished." }
            } else {
                retired_score = compute_race_score(st.laps_done, st.total_ms, st.apex_hits, st.off_track_hits, st.checkpoints, "retired")
                {
                    ..st,
                    over: Bool.True,
                    outcome: "retired",
                    score: retired_score,
                    inspect: "",
                    notice: "Retired after ${st.laps_done.to_str()} laps (${st.total_ms.to_str()}ms). Score ${retired_score.to_str()}.",
                    command_log: append_log_entry(st.command_log, "retire"),
                }
            }
        }
        ["reset"] | ["restart"] => init(st.seed)
        ["seed", arg_str] => match parse_strict_u64(arg_str) {
            Ok(parsed_s) => init(normalize_race_seed(parsed_s))
            Err(_) => { ..st, notice: "ERROR: seed requires a non-negative integer." }
        }
        ["records"] => { ..st, inspect: if st.inspect == "records" { "" } else { "records" }, notice: "Toggled JSON records." }
        ["help"] | ["?"] => { ..st, inspect: if st.inspect == "help" { "" } else { "help" }, notice: "Toggled controls & legend." }
        ["back"] | ["track"] => { ..st, inspect: "", notice: "Returned to circuit view." }
        _ => { ..st, notice: "ERROR: unknown command '${clean_cmd}'. Try gas, brake, left, right, drift, boost, help." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |st, raw_cmd| update(st, 1, raw_cmd)

clip_line : Str -> Str
clip_line = |line_str| {
    line_bytes = Str.to_utf8(line_str)
    if List.len(line_bytes) <= 78 {
        line_str
    } else {
        match Str.from_utf8(List.take_first(line_bytes, 78)) {
            Ok(clipped) => clipped
            Err(_) => ""
        }
    }
}

format_splits_short : List(U64) -> Str
format_splits_short = |split_list| {
    if List.len(split_list) == 0 {
        "none"
    } else {
        Str.join_with(List.map(split_list, |ms_val| "${ms_val.to_str()}ms"), " / ")
    }
}

render_road_row : Model, U64 -> Str
render_road_row = |st, lookahead| {
    cur_sec = sector_index_at(st.lap_dist)
    row_sec = (cur_sec + lookahead) % cfg_sectors_per_lap
    sec_info = sector_for(st.seed, row_sec)
    is_car_row = lookahead == 0
    edge_l = if sec_info.curve < 0 { "/" } else if sec_info.curve > 0 { "\\" } else { "|" }
    edge_r = edge_l
    cells = List.map([0, 1, 2, 3, 4], |col_i| {
        if is_car_row and col_i == st.lane {
            "^"
        } else if col_i == sec_info.apex_lane and sec_info.curve != 0 {
            "*"
        } else if sec_info.is_checkpoint {
            if row_sec == 11 { "F" } else { "=" }
        } else {
            "."
        }
    })
    road = "${edge_l} ${Str.join_with(cells, " ")} ${edge_r}"
    hud = match lookahead {
        7 => "Lap: ${RocNum.min_u64(st.laps_done + 1, cfg_total_laps).to_str()}/${cfg_total_laps.to_str()}  Dist: ${st.lap_dist.to_str()}/${cfg_lap_len.to_str()}"
        6 => "Sector: ${sec_info.name}"
        5 => "Speed: ${st.speed.to_str()}/${cfg_max_speed.to_str()}  Lane: ${(st.lane + 1).to_str()}/5"
        4 => "Boost: ${st.boost_charge.to_str()}%  Active: ${st.boost_ticks.to_str()}t"
        3 => "Lap ms: ${st.lap_ms.to_str()}  Total: ${st.total_ms.to_str()}ms"
        2 => "Best Lap: ${if st.best_lap_ms == 0 { "--" } else { "${st.best_lap_ms.to_str()}ms" }}"
        1 => "Splits: ${format_splits_short(st.splits_ms)}"
        _ => "Apex: ${st.apex_hits.to_str()}  Off: ${st.off_track_hits.to_str()}  Score: ${st.score.to_str()}"
    }
    "${road}   | ${hud}"
}

view_track : Model -> Str
view_track = |st| {
    hdr = "=== APEX CHRONO === Seed ${st.seed.to_str()} | ${st.outcome} | Ticks ${st.ticks.to_str()}"
    rows = List.map([7, 6, 5, 4, 3, 2, 1, 0], |look_i| render_road_row(st, look_i))
    footer = [
        "> ${st.notice}",
        "Buttons: [gas] [brake] [left] [right] [drift] [boost] [wait] [reset] [help]",
    ]
    Str.join_with(List.map(List.concat([hdr], List.concat(rows, footer)), clip_line), "\n")
}

view_help_screen : Model -> Str
view_help_screen = |st| {
    lines = [
        "=== APEX CHRONO: RACING TIME-TRIAL HELP ===",
        "Complete 3 laps (12 sectors x 10 units). Stay on apex (*) in curves!",
        "gas/w: +1 spd | brake/s: -2 spd | left/a & right/d: steer lane",
        "drift/e: hold corner +24 boost | boost/b: spend 40 boost for +3 spd",
        "wait/.: coast | retire: finish early | reset | seed <n> | records",
        "Legend: ^ = Car  * = Corner Apex (-40ms)  = = Checkpoint  F = Finish",
        "> ${st.notice}",
        "Buttons: [back] [records] [reset]",
    ]
    Str.join_with(List.map(lines, clip_line), "\n")
}

view : Model -> Str
view = |st| {
    if st.inspect == "records" {
        records(st)
    } else if st.inspect == "help" {
        view_help_screen(st)
    } else {
        view_track(st)
    }
}

stdio_view : Model -> Str
stdio_view = view

layout : Model, U64, U64 -> Str
layout = |st, _width, _height| view(st)

wants : Model -> Str
wants = |_st| "{}"

records : Model -> Str
records = |st| {
    splits_json = RocJson.Array(List.map(st.splits_ms, |ms_item| RocJson.Number(ms_item.to_str())))
    eligible = st.outcome == "completed"
    summary_str = "Apex Chrono seed ${st.seed.to_str()}: ${st.laps_done.to_str()}/${cfg_total_laps.to_str()} laps, total ${st.total_ms.to_str()}ms, best ${st.best_lap_ms.to_str()}ms (${st.outcome})"
    app_res = RocJson.Object([
        { key: "app_id", value: RocJson.String("apex-chrono") },
        { key: "result_kind", value: RocJson.String("time_trial") },
        { key: "players", value: RocJson.Array([RocJson.String("driver")]) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
        { key: "laps", value: RocJson.Number(st.laps_done.to_str()) },
        { key: "laps_total", value: RocJson.Number(cfg_total_laps.to_str()) },
        { key: "best_lap_ms", value: RocJson.Number(st.best_lap_ms.to_str()) },
        { key: "total_time_ms", value: RocJson.Number(st.total_ms.to_str()) },
        { key: "splits_ms", value: splits_json },
        { key: "checkpoints", value: RocJson.Number(st.checkpoints.to_str()) },
        { key: "apex_hits", value: RocJson.Number(st.apex_hits.to_str()) },
        { key: "off_track_hits", value: RocJson.Number(st.off_track_hits.to_str()) },
        { key: "boosts_used", value: RocJson.Number(st.boosts_used.to_str()) },
        { key: "summary", value: RocJson.String(summary_str) },
    ])
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String("apex-chrono") },
        { key: "seed", value: RocJson.Number(st.seed.to_str()) },
        { key: "laps", value: RocJson.Number(st.laps_done.to_str()) },
        { key: "best_lap_ms", value: RocJson.Number(st.best_lap_ms.to_str()) },
        { key: "total_time_ms", value: RocJson.Number(st.total_ms.to_str()) },
        { key: "splits_ms", value: splits_json },
        { key: "ticks", value: RocJson.Number(st.ticks.to_str()) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "over", value: RocJson.Bool(st.over) },
        { key: "app_result", value: app_res },
    ])
    RocJson.encode(doc).value_or("{}")
}

snapshot : Model -> Str
snapshot = |st| {
    cnt = List.len(st.command_log)
    tape = Str.join_with(st.command_log, ";")
    "AC1:${st.base_seed.to_str()}:${cnt.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw_snap| {
    match Str.split_on(raw_snap, ":") {
        ["AC1", s_part, c_part, tape_part] => match (parse_strict_u64(s_part), parse_strict_u64(c_part)) {
            (Ok(s_val), Ok(c_val)) => {
                if s_val >= cfg_seed_mod or c_val > cfg_max_log {
                    init(0)
                } else if c_val == 0 {
                    if tape_part == "" { init(s_val) } else { init(0) }
                } else {
                    cmd_list = Str.split_on(tape_part, ";")
                    if List.len(cmd_list) != c_val {
                        init(0)
                    } else {
                        List.fold(cmd_list, init(s_val), |acc_m, item_cmd| update(acc_m, 1, item_cmd))
                    }
                }
            }
            _ => init(0)
        }
        _ => init(0)
    }
}

run_seq : Model, List(Str) -> Model
run_seq = |start_m, seq_cmds| List.fold(seq_cmds, start_m, |cur_m, one_cmd| update(cur_m, 1, one_cmd))

repeat_cmd : Model, Str, U64 -> Model
repeat_cmd = |cur_m, one_cmd, rem_n| {
    if rem_n == 0 or cur_m.over {
        cur_m
    } else {
        repeat_cmd(update(cur_m, 1, one_cmd), one_cmd, rem_n - 1)
    }
}

# --- Tests ---

expect {
    m0 = init(12)
    m0.seed == 12 and m0.laps_done == 0 and m0.speed == 2 and m0.lane == 2 and !m0.over
}

expect {
    m1 = run_seq(init(0), ["gas", "right", "drift"])
    m1.ticks == 3 and m1.drifts == 1 and m1.boost_charge > 40 and m1.total_ms > 0
}

expect {
    m_b = run_seq(init(0), ["boost"])
    m_b.boosts_used == 1 and m_b.speed == 5 and m_b.boost_charge == 0
}

expect {
    # Completing all 3 laps produces 3 splits, non-zero best_lap_ms, and leaderboard_eligible true
    m_done = repeat_cmd(init(0), "drift", 240)
    rec_json = records(m_done)
    m_done.over
    and m_done.outcome == "completed"
    and m_done.laps_done == 3
    and List.len(m_done.splits_ms) == 3
    and m_done.best_lap_ms > 0
    and Str.contains(rec_json, "\"splits_ms\":[")
    and Str.contains(rec_json, "\"best_lap_ms\":")
    and Str.contains(rec_json, "\"leaderboard_eligible\":true")
}

expect {
    # Snapshot and restore round-trip deterministically
    m_mid = run_seq(init(77), ["gas", "drift", "right", "boost", "wait"])
    restored = restore(snapshot(m_mid))
    records(restored) == records(m_mid) and restored.total_ms == m_mid.total_ms
}

expect {
    # Tampered snapshot falls back safely to init(0)
    bad_m = restore("BAD:99:1:gas")
    bad_m.seed == 0 and bad_m.ticks == 0
}

expect {
    # Escape-free view and <= 78 columns
    v_str = view(run_seq(init(5), ["gas", "drift"]))
    !List.any(Str.to_utf8(v_str), |ch_b| ch_b == 27)
    and List.all(Str.split_on(v_str, "\n"), |row_s| List.len(Str.to_utf8(row_s)) <= 78)
}
