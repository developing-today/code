import lib.RocJson
import lib.RocNum
import lib.RocText

## Beat Cascade — Four-lane falling-note rhythm arcade game.
## Strike lanes D, F, J, K (and two-lane chords) as notes reach the judgment
## bar (row 7) to chain combo multipliers, maintain groove, and earn an S grade.

Model : {
    seed : U64,
    base_seed : U64,
    difficulty : U64,
    beat : U64,
    highway : List(U64),
    combo : U64,
    max_combo : U64,
    groove : U64,
    perfects : U64,
    greats : U64,
    goods : U64,
    misses : U64,
    last_judge : Str,
    score : U64,
    over : Bool,
    outcome : Str,
    inspect : Str,
    notice : Str,
    command_log : List(Str),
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

cfg_rows : U64
cfg_rows = 8

cfg_song_beats : U64
cfg_song_beats = 40

cfg_max_groove : U64
cfg_max_groove = 100

cfg_max_log : U64
cfg_max_log = 2048

normalize_rhythm_seed : U64 -> U64
normalize_rhythm_seed = |raw_v| raw_v % cfg_seed_mod

lane_bit : U64 -> U64
lane_bit = |lane_i| match lane_i {
    0 => 1
    1 => 2
    2 => 4
    3 => 8
    _ => 0
}

mask_has_lane : U64, U64 -> Bool
mask_has_lane = |mask_v, lane_i| {
    bit_v = lane_bit(lane_i)
    if bit_v == 0 { Bool.False } else { ((mask_v / bit_v) % 2) == 1 }
}

mask_clear_lane : U64, U64 -> U64
mask_clear_lane = |mask_v, lane_i| {
    if mask_has_lane(mask_v, lane_i) { mask_v - lane_bit(lane_i) } else { mask_v }
}

count_mask_bits : U64 -> U64
count_mask_bits = |mask_v| {
    List.fold([0, 1, 2, 3], 0, |acc_c, l_idx| {
        if mask_has_lane(mask_v, l_idx) { acc_c + 1 } else { acc_c }
    })
}

chart_mask_at : U64, U64, U64 -> U64
chart_mask_at = |chart_seed, diff_n, beat_idx| {
    if beat_idx >= cfg_song_beats {
        0
    } else {
        hash_v = (chart_seed * 1103515245 + (beat_idx + 1) * 12345 + diff_n * 7919) % 997
        primary_lane = hash_v % 4
        alt_lane = (primary_lane + 1 + ((hash_v / 4) % 3)) % 4
        if diff_n == 0 {
            # Easy: notes mostly every 2 beats, single lane
            if beat_idx % 2 == 0 { lane_bit(primary_lane) } else { 0 }
        } else if diff_n == 1 {
            # Normal: dense singles + occasional chords every 6 beats
            if beat_idx % 6 == 5 {
                lane_bit(primary_lane) + lane_bit(alt_lane)
            } else if beat_idx % 4 == 3 {
                0
            } else {
                lane_bit(primary_lane)
            }
        } else {
            # Hard: relentless streams + frequent 2-note chords
            if beat_idx % 3 == 2 {
                lane_bit(primary_lane) + lane_bit(alt_lane)
            } else {
                lane_bit(primary_lane)
            }
        }
    }
}

difficulty_label : U64 -> Str
difficulty_label = |diff_n| match diff_n {
    0 => "easy"
    1 => "normal"
    _ => "hard"
}

combo_multiplier : U64 -> U64
combo_multiplier = |combo_n| {
    if combo_n >= 24 {
        4
    } else if combo_n >= 12 {
        3
    } else if combo_n >= 5 {
        2
    } else {
        1
    }
}

accuracy_bps_of : U64, U64, U64, U64 -> U64
accuracy_bps_of = |perf_n, grt_n, gd_n, ms_n| {
    total_judged = perf_n + grt_n + gd_n + ms_n
    if total_judged == 0 {
        10000
    } else {
        weighted = perf_n * 10000 + grt_n * 7500 + gd_n * 4000
        weighted / total_judged
    }
}

grade_for_bps : U64, Str -> Str
grade_for_bps = |bps_val, run_out| {
    if run_out == "failed" {
        "F"
    } else if bps_val >= 9500 {
        "S"
    } else if bps_val >= 8800 {
        "A"
    } else if bps_val >= 7800 {
        "B"
    } else if bps_val >= 6500 {
        "C"
    } else if bps_val >= 5000 {
        "D"
    } else {
        "F"
    }
}

build_initial_highway : U64, U64 -> List(U64)
build_initial_highway = |chart_seed, diff_n| {
    # Row 0 is top (beat 7), Row 7 is judgment bar (beat 0)
    List.map([7, 6, 5, 4, 3, 2, 1, 0], |b_idx| chart_mask_at(chart_seed, diff_n, b_idx))
}

init_with_diff : U64, U64 -> Model
init_with_diff = |raw_seed, diff_n| {
    clean_s = normalize_rhythm_seed(raw_seed)
    safe_diff = if diff_n > 2 { 2 } else { diff_n }
    {
        seed: clean_s,
        base_seed: clean_s,
        difficulty: safe_diff,
        beat: 0,
        highway: build_initial_highway(clean_s, safe_diff),
        combo: 0,
        max_combo: 0,
        groove: 60,
        perfects: 0,
        greats: 0,
        goods: 0,
        misses: 0,
        last_judge: "READY",
        score: 0,
        over: Bool.False,
        outcome: "in_progress",
        inspect: "",
        notice: "Chart ready (${difficulty_label(safe_diff)})! Strike D/F/J/K or chords as notes hit ===.",
        command_log: [],
    }
}

init : U64 -> Model
init = |raw_seed| init_with_diff(raw_seed, 1)

stdio_init : U64 -> Model
stdio_init = init

append_rhythm_log : List(Str), Str -> List(Str)
append_rhythm_log = |entries, item_s| {
    if List.len(entries) >= cfg_max_log { entries } else { List.append(entries, item_s) }
}

set_row_mask : List(U64), U64, U64 -> List(U64)
set_row_mask = |rows_in, target_row, new_val| {
    List.map([0, 1, 2, 3, 4, 5, 6, 7], |r_i| {
        if r_i == target_row { new_val } else { List.get(rows_in, r_i) ?? 0 }
    })
}

JudgeAcc : {
    hw : List(U64),
    combo : U64,
    max_combo : U64,
    groove : U64,
    perfects : U64,
    greats : U64,
    goods : U64,
    misses : U64,
    score : U64,
    tag : Str,
}

judge_single_lane : JudgeAcc, U64 -> JudgeAcc
judge_single_lane = |acc_j, lane_i| {
    r7 = List.get(acc_j.hw, 7) ?? 0
    r6 = List.get(acc_j.hw, 6) ?? 0
    r5 = List.get(acc_j.hw, 5) ?? 0
    if mask_has_lane(r7, lane_i) {
        nc = acc_j.combo + 1
        mult = combo_multiplier(nc)
        {
            ..acc_j,
            hw: set_row_mask(acc_j.hw, 7, mask_clear_lane(r7, lane_i)),
            combo: nc,
            max_combo: RocNum.max_u64(acc_j.max_combo, nc),
            groove: RocNum.min_u64(cfg_max_groove, acc_j.groove + 4),
            perfects: acc_j.perfects + 1,
            score: acc_j.score + 300 * mult,
            tag: "PERFECT!",
        }
    } else if mask_has_lane(r6, lane_i) {
        nc = acc_j.combo + 1
        mult = combo_multiplier(nc)
        {
            ..acc_j,
            hw: set_row_mask(acc_j.hw, 6, mask_clear_lane(r6, lane_i)),
            combo: nc,
            max_combo: RocNum.max_u64(acc_j.max_combo, nc),
            groove: RocNum.min_u64(cfg_max_groove, acc_j.groove + 2),
            greats: acc_j.greats + 1,
            score: acc_j.score + 200 * mult,
            tag: "GREAT",
        }
    } else if mask_has_lane(r5, lane_i) {
        nc = acc_j.combo + 1
        mult = combo_multiplier(nc)
        {
            ..acc_j,
            hw: set_row_mask(acc_j.hw, 5, mask_clear_lane(r5, lane_i)),
            combo: nc,
            max_combo: RocNum.max_u64(acc_j.max_combo, nc),
            groove: RocNum.min_u64(cfg_max_groove, acc_j.groove + 1),
            goods: acc_j.goods + 1,
            score: acc_j.score + 100 * mult,
            tag: "GOOD",
        }
    } else {
        {
            ..acc_j,
            combo: 0,
            groove: RocNum.sub_floor(acc_j.groove, 10),
            misses: acc_j.misses + 1,
            tag: "MISS (empty)",
        }
    }
}

step_beat : Model, U64, Str -> Model
step_beat = |st, strike_mask, canon_cmd| {
    if st.over {
        { ..st, notice: "Song finished (${st.outcome}). Use [reset] or [mode easy|normal|hard]." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command log full. Use [reset]." }
    } else {
        start_acc : JudgeAcc
        start_acc = {
            hw: st.highway,
            combo: st.combo,
            max_combo: st.max_combo,
            groove: st.groove,
            perfects: st.perfects,
            greats: st.greats,
            goods: st.goods,
            misses: st.misses,
            score: st.score,
            tag: if strike_mask == 0 { "STEP" } else { "READY" },
        }
        judged = List.fold([0, 1, 2, 3], start_acc, |cur_j, lane_i| {
            if mask_has_lane(strike_mask, lane_i) {
                judge_single_lane(cur_j, lane_i)
            } else {
                cur_j
            }
        })

        # Unhit notes remaining on row 7 scroll off as misses
        leftover_row7 = List.get(judged.hw, 7) ?? 0
        dropped_notes = count_mask_bits(leftover_row7)
        after_misses = judged.misses + dropped_notes
        after_combo = if dropped_notes > 0 { 0 } else { judged.combo }
        after_groove = RocNum.sub_floor(judged.groove, dropped_notes * 12)
        final_tag = if dropped_notes > 0 { "MISS x${dropped_notes.to_str()}" } else { judged.tag }

        next_beat = st.beat + 1
        spawn_beat = next_beat + cfg_rows - 1
        new_top = chart_mask_at(st.seed, st.difficulty, spawn_beat)
        next_hw = [
            new_top,
            List.get(judged.hw, 0) ?? 0,
            List.get(judged.hw, 1) ?? 0,
            List.get(judged.hw, 2) ?? 0,
            List.get(judged.hw, 3) ?? 0,
            List.get(judged.hw, 4) ?? 0,
            List.get(judged.hw, 5) ?? 0,
            List.get(judged.hw, 6) ?? 0,
        ]

        failed_now = after_groove == 0
        song_done = !failed_now and next_beat >= cfg_song_beats and List.all(next_hw, |row_m| row_m == 0)
        is_over = failed_now or song_done
        next_outcome = if failed_now {
            "failed"
        } else if song_done {
            "cleared"
        } else {
            "in_progress"
        }
        bps_now = accuracy_bps_of(judged.perfects, judged.greats, judged.goods, after_misses)
        grade_now = grade_for_bps(bps_now, next_outcome)
        clear_bonus = if song_done { 1000 + judged.max_combo * 25 } else { 0 }
        final_score = judged.score + clear_bonus

        msg_s = if song_done {
            "STAGE CLEAR! Grade ${grade_now} (${(bps_now / 100).to_str()}%) | Max Combo ${judged.max_combo.to_str()} | Score ${final_score.to_str()}!"
        } else if failed_now {
            "GROOVE DEPLETED at beat ${next_beat.to_str()}/${cfg_song_beats.to_str()}! Score ${final_score.to_str()}."
        } else {
            "${final_tag} | Combo ${after_combo.to_str()} (${combo_multiplier(after_combo).to_str()}x) | Groove ${after_groove.to_str()}%"
        }

        {
            ..st,
            beat: next_beat,
            highway: next_hw,
            combo: after_combo,
            max_combo: judged.max_combo,
            groove: after_groove,
            perfects: judged.perfects,
            greats: judged.greats,
            goods: judged.goods,
            misses: after_misses,
            last_judge: final_tag,
            score: final_score,
            over: is_over,
            outcome: next_outcome,
            inspect: "",
            notice: msg_s,
            command_log: append_rhythm_log(st.command_log, canon_cmd),
        }
    }
}

parse_rhythm_u64 : Str -> Try(U64, [BadInt])
parse_rhythm_u64 = |raw_s| {
    raw_b = Str.to_utf8(raw_s)
    if List.len(raw_b) == 0 or List.len(raw_b) > 18 or !List.all(raw_b, |bv| bv >= 48 and bv <= 57) {
        Err(BadInt)
    } else {
        match U64.from_str(raw_s) {
            Ok(nv) => if U64.to_str(nv) == raw_s { Ok(nv) } else { Err(BadInt) }
            Err(_) => Err(BadInt)
        }
    }
}

update : Model, U64, Str -> Model
update = |st, _actor_id, raw_cmd| {
    low_cmd = RocText.lowercase(RocText.trim(raw_cmd))
    toks = List.keep_if(Str.split_on(low_cmd, " "), |t_s| t_s != "")
    match toks {
        [] => { ..st, notice: "ERROR: empty command. Try d, f, j, k, df, fj, jk, step, help." }
        ["d"] | ["1"] => step_beat(st, 1, "d")
        ["f"] | ["2"] => step_beat(st, 2, "f")
        ["j"] | ["3"] => step_beat(st, 4, "j")
        ["k"] | ["4"] => step_beat(st, 8, "k")
        ["df"] | ["fd"] => step_beat(st, 3, "df")
        ["dj"] | ["jd"] => step_beat(st, 5, "dj")
        ["dk"] | ["kd"] => step_beat(st, 9, "dk")
        ["fj"] | ["jf"] => step_beat(st, 6, "fj")
        ["fk"] | ["kf"] => step_beat(st, 10, "fk")
        ["jk"] | ["kj"] => step_beat(st, 12, "jk")
        ["step"] | ["wait"] | ["."] | ["pass"] => step_beat(st, 0, "step")
        ["mode", "easy"] => init_with_diff(st.seed, 0)
        ["mode", "normal"] => init_with_diff(st.seed, 1)
        ["mode", "hard"] => init_with_diff(st.seed, 2)
        ["reset"] | ["restart"] => init_with_diff(st.seed, st.difficulty)
        ["seed", arg_s] => match parse_rhythm_u64(arg_s) {
            Ok(s_val) => init_with_diff(normalize_rhythm_seed(s_val), st.difficulty)
            Err(_) => { ..st, notice: "ERROR: seed must be a non-negative integer." }
        }
        ["records"] => { ..st, inspect: if st.inspect == "records" { "" } else { "records" }, notice: "Toggled JSON records." }
        ["help"] | ["?"] => { ..st, inspect: if st.inspect == "help" { "" } else { "help" }, notice: "Toggled rhythm help." }
        ["back"] | ["highway"] => { ..st, inspect: "", notice: "Returned to note highway." }
        _ => { ..st, notice: "ERROR: unknown command '${low_cmd}'. Try d, f, j, k, chords, step, help." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |st, raw_cmd| update(st, 1, raw_cmd)

clip_rhythm_line : Str -> Str
clip_rhythm_line = |line_s| {
    b_list = Str.to_utf8(line_s)
    if List.len(b_list) <= 78 {
        line_s
    } else {
        match Str.from_utf8(List.take_first(b_list, 78)) {
            Ok(ok_s) => ok_s
            Err(_) => ""
        }
    }
}

render_highway_row : Model, U64 -> Str
render_highway_row = |st, row_i| {
    row_mask = List.get(st.highway, row_i) ?? 0
    note_sym = if row_i == 7 { "###" } else { "===" }
    empty_sym = if row_i == 7 { "---" } else { " . " }
    cells = List.map([0, 1, 2, 3], |lane_i| {
        if mask_has_lane(row_mask, lane_i) { note_sym } else { empty_sym }
    })
    prefix = if row_i == 7 { ">" } else { " " }
    lane_str = "${prefix}| ${Str.join_with(cells, " | ")} |"
    bps_v = accuracy_bps_of(st.perfects, st.greats, st.goods, st.misses)
    grade_v = grade_for_bps(bps_v, st.outcome)
    hud_s = match row_i {
        0 => "Beat   : ${st.beat.to_str()}/${cfg_song_beats.to_str()} (${difficulty_label(st.difficulty)})"
        1 => "Score  : ${st.score.to_str()}  Mult: ${combo_multiplier(st.combo).to_str()}x"
        2 => "Combo  : ${st.combo.to_str()}  Max: ${st.max_combo.to_str()}"
        3 => "Groove : ${st.groove.to_str()}/100"
        4 => "Judge  : ${st.last_judge}"
        5 => "Acc    : ${(bps_v / 100).to_str()}.${((bps_v % 100) / 10).to_str()}%  Grade: ${grade_v}"
        6 => "P/Gr/Gd: ${st.perfects.to_str()}/${st.greats.to_str()}/${st.goods.to_str()}"
        _ => "Misses : ${st.misses.to_str()}  Status: ${st.outcome}"
    }
    "${lane_str}  ${hud_s}"
}

view_highway : Model -> Str
view_highway = |st| {
    hdr = "=== BEAT CASCADE === Seed ${st.seed.to_str()} | 4-Lane Rhythm | ${st.outcome}"
    lane_hdr = " |  D  |  F  |  J  |  K  |"
    rows = List.map([0, 1, 2, 3, 4, 5, 6, 7], |r_idx| render_highway_row(st, r_idx))
    foot = [
        " +-----+-----+-----+-----+",
        "> ${st.notice}",
        "Buttons: [d] [f] [j] [k] [df] [fj] [jk] [step] [reset] [help]",
    ]
    Str.join_with(List.map(List.concat([hdr, lane_hdr], List.concat(rows, foot)), clip_rhythm_line), "\n")
}

view_rhythm_help : Model -> Str
view_rhythm_help = |st| {
    lines = [
        "=== BEAT CASCADE: 4-LANE RHYTHM HELP ===",
        "Hit notes as they reach the bottom bar (>, row 7 = PERFECT).",
        "Single lanes: d/1, f/2, j/3, k/4 | Empty beat: step / .",
        "Two-lane chords: df, dj, dk, fj, fk, jk",
        "Scoring: PERFECT 300x | GREAT 200x | GOOD 100x | Combo mult 1x..4x",
        "Modes: mode easy | mode normal | mode hard | seed <n> | reset | records",
        "> ${st.notice}",
        "Buttons: [back] [records] [reset]",
    ]
    Str.join_with(List.map(lines, clip_rhythm_line), "\n")
}

view : Model -> Str
view = |st| {
    if st.inspect == "records" {
        records(st)
    } else if st.inspect == "help" {
        view_rhythm_help(st)
    } else {
        view_highway(st)
    }
}

stdio_view : Model -> Str
stdio_view = view

layout : Model, U64, U64 -> Str
layout = |st, _w, _h| view(st)

wants : Model -> Str
wants = |_st| "{}"

records : Model -> Str
records = |st| {
    bps_val = accuracy_bps_of(st.perfects, st.greats, st.goods, st.misses)
    grade_val = grade_for_bps(bps_val, st.outcome)
    eligible = st.outcome == "cleared"
    summary_s = "Beat Cascade (${difficulty_label(st.difficulty)}) score ${st.score.to_str()}, max combo ${st.max_combo.to_str()}, acc ${(bps_val / 100).to_str()}% grade ${grade_val} (${st.outcome})"
    app_res = RocJson.Object([
        { key: "app_id", value: RocJson.String("beat-cascade") },
        { key: "result_kind", value: RocJson.String("score") },
        { key: "players", value: RocJson.Array([RocJson.String("player")]) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
        { key: "perfects", value: RocJson.Number(st.perfects.to_str()) },
        { key: "greats", value: RocJson.Number(st.greats.to_str()) },
        { key: "goods", value: RocJson.Number(st.goods.to_str()) },
        { key: "misses", value: RocJson.Number(st.misses.to_str()) },
        { key: "max_combo", value: RocJson.Number(st.max_combo.to_str()) },
        { key: "accuracy_bps", value: RocJson.Number(bps_val.to_str()) },
        { key: "grade", value: RocJson.String(grade_val) },
        { key: "difficulty", value: RocJson.String(difficulty_label(st.difficulty)) },
        { key: "summary", value: RocJson.String(summary_s) },
    ])
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String("beat-cascade") },
        { key: "seed", value: RocJson.Number(st.seed.to_str()) },
        { key: "beat", value: RocJson.Number(st.beat.to_str()) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "max_combo", value: RocJson.Number(st.max_combo.to_str()) },
        { key: "accuracy_bps", value: RocJson.Number(bps_val.to_str()) },
        { key: "grade", value: RocJson.String(grade_val) },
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
    "BC1:${st.base_seed.to_str()}:${st.difficulty.to_str()}:${cnt.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw_snap| {
    match Str.split_on(raw_snap, ":") {
        ["BC1", s_p, d_p, c_p, tape_p] => match (parse_rhythm_u64(s_p), parse_rhythm_u64(d_p), parse_rhythm_u64(c_p)) {
            (Ok(s_v), Ok(d_v), Ok(c_v)) => {
                if s_v >= cfg_seed_mod or d_v > 2 or c_v > cfg_max_log {
                    init(0)
                } else if c_v == 0 {
                    if tape_p == "" { init_with_diff(s_v, d_v) } else { init(0) }
                } else {
                    cmd_arr = Str.split_on(tape_p, ";")
                    if List.len(cmd_arr) != c_v {
                        init(0)
                    } else {
                        List.fold(cmd_arr, init_with_diff(s_v, d_v), |acc_st, cmd_item| update(acc_st, 1, cmd_item))
                    }
                }
            }
            _ => init(0)
        }
        _ => init(0)
    }
}

mask_to_cmd : U64 -> Str
mask_to_cmd = |m_val| match m_val {
    1 => "d"
    2 => "f"
    4 => "j"
    8 => "k"
    3 => "df"
    5 => "dj"
    9 => "dk"
    6 => "fj"
    10 => "fk"
    12 => "jk"
    _ => "step"
}

auto_perfect_play : Model, U64 -> Model
auto_perfect_play = |cur_st, rem_beats| {
    if rem_beats == 0 or cur_st.over {
        cur_st
    } else {
        target_m = List.get(cur_st.highway, 7) ?? 0
        auto_perfect_play(update(cur_st, 1, mask_to_cmd(target_m)), rem_beats - 1)
    }
}

# --- Tests ---

expect {
    m0 = init(42)
    m0.seed == 42 and m0.groove == 60 and List.len(m0.highway) == 8 and !m0.over
}

expect {
    # Perfect full-combo clear achieves S grade, 10000 accuracy_bps, 0 misses, and leaderboard_eligible true
    m_fc = auto_perfect_play(init(7), 60)
    rec_s = records(m_fc)
    m_fc.over
    and m_fc.outcome == "cleared"
    and m_fc.misses == 0
    and m_fc.perfects >= 30
    and m_fc.max_combo == m_fc.perfects
    and Str.contains(rec_s, "\"grade\":\"S\"")
    and Str.contains(rec_s, "\"accuracy_bps\":10000")
    and Str.contains(rec_s, "\"leaderboard_eligible\":true")
}

expect {
    # Ignoring every note drains groove to 0 and fails the run
    m_fail = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], init(3), |acc_st, _i| update(acc_st, 1, "step"))
    m_fail.over and m_fail.outcome == "failed" and m_fail.groove == 0
}

expect {
    # Snapshot and restore round-trip deterministically
    m_mid = auto_perfect_play(init_with_diff(99, 2), 10)
    restored = restore(snapshot(m_mid))
    records(restored) == records(m_mid) and restored.score == m_mid.score
}

expect {
    # Escape-free view and <= 78 columns
    v_s = view(init(11))
    !List.any(Str.to_utf8(v_s), |ch_b| ch_b == 27)
    and List.all(Str.split_on(v_s, "\n"), |row_s| List.len(Str.to_utf8(row_s)) <= 78)
}
