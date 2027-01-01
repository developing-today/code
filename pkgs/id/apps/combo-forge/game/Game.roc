import lib.RocJson
import lib.RocNum
import lib.RocText

## Combo Forge — Best-of-3 2D footsies & frame-advantage dueler.
## Manage spacing on a 12-tile stage, read rival telegraphs, chain plus-frame
## hit confirms into scaled combos, break guards with throws, and unleash EX
## Specials at 50 meter.

Model : {
    seed : U64,
    base_seed : U64,
    round_num : U64,
    rounds_won : U64,
    rounds_lost : U64,
    p_pos : U64,
    f_pos : U64,
    p_hp : U64,
    f_hp : U64,
    p_meter : U64,
    f_meter : U64,
    frame_adv : I64,
    combo_count : U64,
    max_combo : U64,
    counter_hits : U64,
    throws_landed : U64,
    specials_landed : U64,
    foe_read : Str,
    opponent_elo : U64,
    ticks : U64,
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

cfg_stage_max : U64
cfg_stage_max = 11

cfg_max_hp : U64
cfg_max_hp = 100

cfg_max_meter : U64
cfg_max_meter = 100

cfg_special_cost : U64
cfg_special_cost = 50

cfg_max_log : U64
cfg_max_log = 2048

normalize_fight_seed : U64 -> U64
normalize_fight_seed = |raw_v| raw_v % cfg_seed_mod

choose_foe_move : U64, U64, U64, U64, U64, I64 -> Str
choose_foe_move = |fight_seed, tick_n, p_x, f_x, f_met, f_adv| {
    gap = RocNum.abs_diff(p_x, f_x)
    roll = (fight_seed * 29 + tick_n * 19 + gap * 11) % 100
    if f_adv >= 2 {
        "STAGGER"
    } else if gap > 3 {
        "FORWARD"
    } else if gap == 3 {
        if f_met >= cfg_special_cost and roll < 35 { "SPECIAL" } else { "FORWARD" }
    } else if gap == 2 {
        if roll < 35 {
            "LIGHT"
        } else if roll < 60 {
            "HEAVY"
        } else if roll < 80 {
            "BLOCK"
        } else {
            "FORWARD"
        }
    } else {
        if f_met >= cfg_special_cost and roll < 25 {
            "SPECIAL"
        } else if roll < 35 {
            "THROW"
        } else if roll < 65 {
            "BLOCK"
        } else if roll < 85 {
            "LIGHT"
        } else {
            "HEAVY"
        }
    }
}

init : U64 -> Model
init = |raw_seed| {
    clean_s = normalize_fight_seed(raw_seed)
    opp_elo = 1250 + (clean_s % 5) * 120
    first_read = choose_foe_move(clean_s, 0, 3, 8, 20, 0)
    {
        seed: clean_s,
        base_seed: clean_s,
        round_num: 1,
        rounds_won: 0,
        rounds_lost: 0,
        p_pos: 3,
        f_pos: 8,
        p_hp: cfg_max_hp,
        f_hp: cfg_max_hp,
        p_meter: 20,
        f_meter: 20,
        frame_adv: 0,
        combo_count: 0,
        max_combo: 0,
        counter_hits: 0,
        throws_landed: 0,
        specials_landed: 0,
        foe_read: first_read,
        opponent_elo: opp_elo,
        ticks: 0,
        score: 0,
        over: Bool.False,
        outcome: "in_progress",
        inspect: "",
        notice: "ROUND 1 FIGHT! Close distance and exploit +frame advantage for combos.",
        command_log: [],
    }
}

stdio_init : U64 -> Model
stdio_init = init

compute_fight_score : U64, U64, U64, U64, U64, U64, Str -> U64
compute_fight_score = |rw, rl, max_c, ch_cnt, th_cnt, sp_cnt, res_out| {
    base_pts = rw * 700 + max_c * 140 + ch_cnt * 110 + th_cnt * 90 + sp_cnt * 130 + (if res_out == "won" { 900 } else { 0 })
    RocNum.sub_floor(base_pts, rl * 200)
}

append_fight_log : List(Str), Str -> List(Str)
append_fight_log = |entries, cmd_s| {
    if List.len(entries) >= cfg_max_log { entries } else { List.append(entries, cmd_s) }
}

move_fighter : U64, I64, U64 -> U64
move_fighter = |cur_x, delta_x, other_x| {
    cand_i = U64.to_i64_wrap(cur_x) + delta_x
    if cand_i < 0 or cand_i > U64.to_i64_wrap(cfg_stage_max) {
        cur_x
    } else {
        cand_u = I64.to_u64_wrap(cand_i)
        if cand_u == other_x { cur_x } else { cand_u }
    }
}

resolve_exchange : Model, Str -> Model
resolve_exchange = |st, p_move| {
    if st.over {
        { ..st, notice: "Match over (${st.outcome}). Use [reset] or [seed <n>]." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command log full. Use [reset]." }
    } else if p_move == "special" and st.p_meter < cfg_special_cost {
        { ..st, notice: "Need 50 meter for EX Special (have ${st.p_meter.to_str()})." }
    } else {
        f_move = st.foe_read
        # Step 1: spacing movement
        p_after_mv = if p_move == "forward" {
            dir_p = if st.p_pos < st.f_pos { 1.I64 } else { -1.I64 }
            move_fighter(st.p_pos, dir_p, st.f_pos)
        } else if p_move == "back" {
            dir_b = if st.p_pos < st.f_pos { -1.I64 } else { 1.I64 }
            move_fighter(st.p_pos, dir_b, st.f_pos)
        } else {
            st.p_pos
        }

        f_after_mv = if f_move == "FORWARD" {
            dir_f = if st.f_pos > p_after_mv { -1.I64 } else { 1.I64 }
            move_fighter(st.f_pos, dir_f, p_after_mv)
        } else {
            st.f_pos
        }

        gap_now = RocNum.abs_diff(p_after_mv, f_after_mv)
        p_has_plus = st.frame_adv > 0
        f_has_plus = st.frame_adv < 0

        p_blocking = p_move == "block" or p_move == "back"
        f_blocking = f_move == "BLOCK"
        f_staggered = f_move == "STAGGER"

        # Determine attack hits & priorities
        p_in_range = (p_move == "light" and gap_now <= 2)
            or (p_move == "heavy" and gap_now <= 2)
            or (p_move == "throw" and gap_now <= 1)
            or (p_move == "special" and gap_now <= 3)

        f_in_range = !f_staggered and (
            (f_move == "LIGHT" and gap_now <= 2)
            or (f_move == "HEAVY" and gap_now <= 2)
            or (f_move == "THROW" and gap_now <= 1)
            or (f_move == "SPECIAL" and gap_now <= 3)
        )

        # Priority score: special=4, light=3, heavy=2, throw=1; +2 if frame advantage
        p_prio = (if p_move == "special" { 4.I64 } else if p_move == "light" { 3.I64 } else if p_move == "heavy" { 2.I64 } else if p_move == "throw" { 1.I64 } else { 0.I64 }) + (if p_has_plus { 2 } else { 0 })
        f_prio = (if f_move == "SPECIAL" { 4.I64 } else if f_move == "LIGHT" { 3.I64 } else if f_move == "HEAVY" { 2.I64 } else if f_move == "THROW" { 1.I64 } else { 0.I64 }) + (if f_has_plus { 2 } else { 0 })

        p_wins_clash = p_in_range and (!f_in_range or p_prio >= f_prio)
        f_wins_clash = f_in_range and (!p_in_range or f_prio > p_prio)

        p_counter = p_wins_clash and f_in_range and p_prio > f_prio
        p_base_dmg = if p_move == "special" {
            32
        } else if p_move == "heavy" {
            22 + (if p_counter { 6 } else { 0 })
        } else if p_move == "throw" {
            18
        } else if p_move == "light" {
            10 + (if p_counter { 4 } else { 0 })
        } else {
            0
        }

        # Throws ignore block; strikes blocked deal 2 chip damage
        p_blocked = p_wins_clash and f_blocking and p_move != "throw"
        p_landed_clean = p_wins_clash and !p_blocked
        combo_bonus = if p_landed_clean and p_has_plus { 4 } else { 0 }
        dmg_to_foe = if !p_wins_clash {
            0
        } else if p_blocked {
            2
        } else {
            p_base_dmg + combo_bonus
        }

        f_base_dmg = if f_move == "SPECIAL" {
            28
        } else if f_move == "HEAVY" {
            20
        } else if f_move == "THROW" {
            16
        } else if f_move == "LIGHT" {
            9
        } else {
            0
        }
        f_blocked = f_wins_clash and p_blocking and f_move != "THROW"
        dmg_to_player = if !f_wins_clash {
            0
        } else if f_blocked {
            2
        } else {
            f_base_dmg
        }

        # Frame advantage transition
        next_adv = if p_landed_clean {
            if p_move == "light" { 2.I64 } else if p_move == "heavy" and p_counter { 3.I64 } else if p_move == "heavy" { 1.I64 } else { 0.I64 }
        } else if p_blocked {
            if p_move == "heavy" { -2.I64 } else { 0.I64 }
        } else if f_blocked {
            if f_move == "HEAVY" { 2.I64 } else { 1.I64 }
        } else if dmg_to_player > 0 {
            -2.I64
        } else {
            0.I64
        }

        next_combo = if p_landed_clean { st.combo_count + 1 } else { 0 }
        next_max_combo = RocNum.max_u64(st.max_combo, next_combo)
        next_counters = if p_counter and p_landed_clean { st.counter_hits + 1 } else { st.counter_hits }
        next_throws = if p_move == "throw" and p_landed_clean { st.throws_landed + 1 } else { st.throws_landed }
        next_specials = if p_move == "special" and p_landed_clean { st.specials_landed + 1 } else { st.specials_landed }

        p_meter_after = if p_move == "special" {
            RocNum.sub_floor(st.p_meter, cfg_special_cost)
        } else {
            gain_p = (if p_landed_clean { 14 } else if p_blocked { 6 } else if p_move == "wait" { 8 } else { 4 })
            RocNum.min_u64(cfg_max_meter, st.p_meter + gain_p)
        }
        f_meter_after = if f_move == "SPECIAL" {
            RocNum.sub_floor(st.f_meter, cfg_special_cost)
        } else {
            RocNum.min_u64(cfg_max_meter, st.f_meter + 8)
        }

        next_fhp = RocNum.sub_floor(st.f_hp, dmg_to_foe)
        next_php = RocNum.sub_floor(st.p_hp, dmg_to_player)
        next_ticks = st.ticks + 1

        # Knockback on clean hit
        f_pos_end = if p_landed_clean and p_after_mv < f_after_mv {
            move_fighter(f_after_mv, 1, p_after_mv)
        } else if p_landed_clean and p_after_mv > f_after_mv {
            move_fighter(f_after_mv, -1, p_after_mv)
        } else {
            f_after_mv
        }

        round_ko = next_fhp == 0 or next_php == 0
        if round_ko {
            won_rnd = next_fhp == 0 and next_php > 0
            lost_rnd = next_php == 0 and next_fhp > 0
            new_rw = st.rounds_won + (if won_rnd { 1 } else { 0 })
            new_rl = st.rounds_lost + (if lost_rnd { 1 } else { 0 })
            match_done = new_rw >= 2 or new_rl >= 2 or st.round_num >= 3
            final_out = if !match_done {
                "in_progress"
            } else if new_rw > new_rl {
                "won"
            } else if new_rl > new_rw {
                "lost"
            } else {
                "draw"
            }
            new_score = compute_fight_score(new_rw, new_rl, next_max_combo, next_counters, next_throws, next_specials, final_out)
            next_rnd = if match_done { st.round_num } else { st.round_num + 1 }
            next_read = choose_foe_move(st.seed, next_ticks, 3, 8, f_meter_after, 0)
            ko_msg = if match_done {
                "KO! Match ${RocText.uppercase(final_out)} ${new_rw.to_str()}-${new_rl.to_str()} | Max Combo ${next_max_combo.to_str()} | Score ${new_score.to_str()}!"
            } else {
                "KO! Round ${st.round_num.to_str()} complete (${new_rw.to_str()}-${new_rl.to_str()}). ROUND ${next_rnd.to_str()} FIGHT!"
            }
            {
                ..st,
                round_num: next_rnd,
                rounds_won: new_rw,
                rounds_lost: new_rl,
                p_pos: if match_done { p_after_mv } else { 3 },
                f_pos: if match_done { f_pos_end } else { 8 },
                p_hp: if match_done { next_php } else { cfg_max_hp },
                f_hp: if match_done { next_fhp } else { cfg_max_hp },
                p_meter: p_meter_after,
                f_meter: f_meter_after,
                frame_adv: 0,
                combo_count: 0,
                max_combo: next_max_combo,
                counter_hits: next_counters,
                throws_landed: next_throws,
                specials_landed: next_specials,
                foe_read: next_read,
                ticks: next_ticks,
                score: new_score,
                over: match_done,
                outcome: final_out,
                inspect: "",
                notice: ko_msg,
                command_log: append_fight_log(st.command_log, p_move),
            }
        } else {
            next_read = choose_foe_move(st.seed, next_ticks, p_after_mv, f_pos_end, f_meter_after, next_adv)
            live_score = compute_fight_score(st.rounds_won, st.rounds_lost, next_max_combo, next_counters, next_throws, next_specials, "in_progress")
            ex_msg = if p_counter and p_landed_clean {
                "COUNTER HIT! ${p_move} dealt ${dmg_to_foe.to_str()} dmg (Combo ${next_combo.to_str()}, adv ${I64.to_str(next_adv)})."
            } else if p_move == "throw" and p_landed_clean {
                "GUARD BREAK THROW! Dealt ${dmg_to_foe.to_str()} dmg!"
            } else if p_landed_clean {
                "HIT! ${p_move} dealt ${dmg_to_foe.to_str()} dmg (Combo ${next_combo.to_str()}, adv ${I64.to_str(next_adv)})."
            } else if p_blocked {
                "BLOCKED (${dmg_to_foe.to_str()} chip). Frame adv: ${I64.to_str(next_adv)}."
            } else if f_blocked {
                "GUARDED rival ${f_move}! Frame adv: +${I64.to_str(next_adv)}."
            } else if dmg_to_player > 0 {
                "STRUCK by rival ${f_move} for ${dmg_to_player.to_str()} dmg (adv ${I64.to_str(next_adv)})."
            } else {
                "Footsies gap ${RocNum.abs_diff(p_after_mv, f_pos_end).to_str()} | Rival read: ${next_read}"
            }
            {
                ..st,
                p_pos: p_after_mv,
                f_pos: f_pos_end,
                p_hp: next_php,
                f_hp: next_fhp,
                p_meter: p_meter_after,
                f_meter: f_meter_after,
                frame_adv: next_adv,
                combo_count: next_combo,
                max_combo: next_max_combo,
                counter_hits: next_counters,
                throws_landed: next_throws,
                specials_landed: next_specials,
                foe_read: next_read,
                ticks: next_ticks,
                score: live_score,
                inspect: "",
                notice: ex_msg,
                command_log: append_fight_log(st.command_log, p_move),
            }
        }
    }
}

parse_fight_u64 : Str -> Try(U64, [BadInt])
parse_fight_u64 = |raw_s| {
    b_arr = Str.to_utf8(raw_s)
    if List.len(b_arr) == 0 or List.len(b_arr) > 18 or !List.all(b_arr, |bv| bv >= 48 and bv <= 57) {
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
    low_c = RocText.lowercase(RocText.trim(raw_cmd))
    toks = List.keep_if(Str.split_on(low_c, " "), |t_s| t_s != "")
    match toks {
        [] => { ..st, notice: "ERROR: empty command. Try forward, back, light, heavy, throw, block, special." }
        ["forward"] | ["f"] | ["d"] | ["right"] => resolve_exchange(st, "forward")
        ["back"] | ["b"] | ["a"] | ["left"] => resolve_exchange(st, "back")
        ["light"] | ["j"] | ["jab"] => resolve_exchange(st, "light")
        ["heavy"] | ["k"] => resolve_exchange(st, "heavy")
        ["throw"] | ["t"] | ["grab"] => resolve_exchange(st, "throw")
        ["block"] | ["g"] | ["guard"] => resolve_exchange(st, "block")
        ["special"] | ["u"] | ["ex"] => resolve_exchange(st, "special")
        ["wait"] | ["."] => resolve_exchange(st, "wait")
        ["reset"] | ["restart"] => init(st.seed)
        ["seed", arg_s] => match parse_fight_u64(arg_s) {
            Ok(s_val) => init(normalize_fight_seed(s_val))
            Err(_) => { ..st, notice: "ERROR: seed requires a non-negative integer." }
        }
        ["records"] => { ..st, inspect: if st.inspect == "records" { "" } else { "records" }, notice: "Toggled JSON records." }
        ["help"] | ["?"] => { ..st, inspect: if st.inspect == "help" { "" } else { "help" }, notice: "Toggled fighting frame-data help." }
        ["stage"] | ["close"] => { ..st, inspect: "", notice: "Returned to fighting stage." }
        _ => { ..st, notice: "ERROR: unknown command '${low_c}'. Try forward, back, light, heavy, throw, block, special." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |st, raw_cmd| update(st, 1, raw_cmd)

clip_fight_line : Str -> Str
clip_fight_line = |line_s| {
    b_arr = Str.to_utf8(line_s)
    if List.len(b_arr) <= 78 {
        line_s
    } else {
        match Str.from_utf8(List.take_first(b_arr, 78)) {
            Ok(ok_s) => ok_s
            Err(_) => ""
        }
    }
}

view_stage : Model -> Str
view_stage = |st| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], |pos_i| {
        if pos_i == st.p_pos {
            "[P1]"
        } else if pos_i == st.f_pos {
            "[R2]"
        } else {
            " __ "
        }
    })
    stage_str = Str.join_with(cells, "")
    adv_label = if st.frame_adv > 0 { "+${I64.to_str(st.frame_adv)} (PLUS!)" } else if st.frame_adv < 0 { "${I64.to_str(st.frame_adv)} (MINUS)" } else { "0 (NEUTRAL)" }
    lines = [
        "=== COMBO FORGE === Rnd ${st.round_num.to_str()}/3 (${st.rounds_won.to_str()}W-${st.rounds_lost.to_str()}L) | ${st.outcome}",
        "P1 HP: ${st.p_hp.to_str()}/100  Meter: ${st.p_meter.to_str()}/100   |   R2 HP: ${st.f_hp.to_str()}/100  Elo: ${st.opponent_elo.to_str()}",
        "Frame Adv: ${adv_label}  Combo: ${st.combo_count.to_str()} (Max ${st.max_combo.to_str()})  Read: ${st.foe_read}",
        "------------------------------------------------",
        stage_str,
        "------------------------------------------------",
        "Gap: ${RocNum.abs_diff(st.p_pos, st.f_pos).to_str()} | CH:${st.counter_hits.to_str()} Throws:${st.throws_landed.to_str()} EX:${st.specials_landed.to_str()} | Score:${st.score.to_str()}",
        "> ${st.notice}",
        "Buttons: [forward] [back] [light] [heavy] [throw] [block] [special] [help]",
    ]
    Str.join_with(List.map(lines, clip_fight_line), "\n")
}

view_fight_help : Model -> Str
view_fight_help = |st| {
    lines = [
        "=== COMBO FORGE: FRAME-ADVANTAGE HELP ===",
        "Best-of-3 footsies dueler. Exploit +frame advantage to chain combos!",
        "forward/f: advance | back/b: retreat+guard | wait/.: +8 meter",
        "light/j: rng 2, 10 dmg, +2 on hit, beats throw & neutral heavy",
        "heavy/k: rng 2, 22 dmg, +3 counter-hit, -2 on block",
        "throw/t: rng 1, 18 dmg, breaks block! | block/g: +2 punish vs heavy",
        "special/u: 50 meter, rng 3, 32 dmg, beats light & throw",
        "> ${st.notice}",
        "Buttons: [stage] [records] [reset]",
    ]
    Str.join_with(List.map(lines, clip_fight_line), "\n")
}

view : Model -> Str
view = |st| {
    if st.inspect == "records" {
        records(st)
    } else if st.inspect == "help" {
        view_fight_help(st)
    } else {
        view_stage(st)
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
    eligible = st.over and (st.outcome == "won" or st.outcome == "lost" or st.outcome == "draw")
    summary_s = "Combo Forge ${st.rounds_won.to_str()}-${st.rounds_lost.to_str()}, max combo ${st.max_combo.to_str()}, CH ${st.counter_hits.to_str()}, score ${st.score.to_str()} (${st.outcome})"
    app_res = RocJson.Object([
        { key: "app_id", value: RocJson.String("combo-forge") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("fighter"), RocJson.String("rival")]) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
        { key: "rounds_won", value: RocJson.Number(st.rounds_won.to_str()) },
        { key: "rounds_lost", value: RocJson.Number(st.rounds_lost.to_str()) },
        { key: "kills", value: RocJson.Number(st.rounds_won.to_str()) },
        { key: "deaths", value: RocJson.Number(st.rounds_lost.to_str()) },
        { key: "assists", value: RocJson.Number(st.counter_hits.to_str()) },
        { key: "opponent_elo", value: RocJson.Number(st.opponent_elo.to_str()) },
        { key: "max_combo", value: RocJson.Number(st.max_combo.to_str()) },
        { key: "counter_hits", value: RocJson.Number(st.counter_hits.to_str()) },
        { key: "throws_landed", value: RocJson.Number(st.throws_landed.to_str()) },
        { key: "specials_landed", value: RocJson.Number(st.specials_landed.to_str()) },
        { key: "summary", value: RocJson.String(summary_s) },
    ])
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String("combo-forge") },
        { key: "seed", value: RocJson.Number(st.seed.to_str()) },
        { key: "rounds_won", value: RocJson.Number(st.rounds_won.to_str()) },
        { key: "rounds_lost", value: RocJson.Number(st.rounds_lost.to_str()) },
        { key: "max_combo", value: RocJson.Number(st.max_combo.to_str()) },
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
    "CF1:${st.base_seed.to_str()}:${cnt.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw_snap| {
    match Str.split_on(raw_snap, ":") {
        ["CF1", s_p, c_p, tape_p] => match (parse_fight_u64(s_p), parse_fight_u64(c_p)) {
            (Ok(s_v), Ok(c_v)) => {
                if s_v >= cfg_seed_mod or c_v > cfg_max_log {
                    init(0)
                } else if c_v == 0 {
                    if tape_p == "" { init(s_v) } else { init(0) }
                } else {
                    cmd_arr = Str.split_on(tape_p, ";")
                    if List.len(cmd_arr) != c_v {
                        init(0)
                    } else {
                        List.fold(cmd_arr, init(s_v), |acc_st, cmd_item| update(acc_st, 1, cmd_item))
                    }
                }
            }
            _ => init(0)
        }
        _ => init(0)
    }
}

auto_fighter : Model, U64 -> Model
auto_fighter = |cur_st, rem_n| {
    if rem_n == 0 or cur_st.over {
        cur_st
    } else {
        gap_d = RocNum.abs_diff(cur_st.p_pos, cur_st.f_pos)
        next_act = if gap_d > 3 {
            "forward"
        } else if cur_st.p_meter >= cfg_special_cost and gap_d <= 3 and cur_st.foe_read != "BLOCK" {
            "special"
        } else if cur_st.foe_read == "BLOCK" and gap_d == 1 {
            "throw"
        } else if cur_st.foe_read == "BLOCK" and gap_d > 1 {
            "forward"
        } else if cur_st.frame_adv > 0 and gap_d <= 2 {
            "heavy"
        } else if gap_d <= 2 {
            "light"
        } else {
            "forward"
        }
        auto_fighter(update(cur_st, 1, next_act), rem_n - 1)
    }
}

# --- Tests ---

expect {
    m0 = init(15)
    m0.p_pos == 3 and m0.f_pos == 8 and m0.p_hp == 100 and m0.f_hp == 100 and !m0.over
}

expect {
    # Throw breaks rival block at range 1
    m_close = { ..init(0), p_pos: 5, f_pos: 6, foe_read: "BLOCK" }
    m_th = update(m_close, 1, "throw")
    m_th.throws_landed == 1 and m_th.f_hp == 82
}

expect {
    # Plus-frame light hit links into heavy combo
    m_hit = { ..init(0), p_pos: 5, f_pos: 6, foe_read: "THROW" }
    m1 = update(m_hit, 1, "light")
    m2 = update(m1, 1, "heavy")
    m1.frame_adv == 2 and m1.counter_hits == 1 and m2.combo_count == 2 and m2.max_combo == 2
}

expect {
    # Smart fighter wins best-of-3 match and produces canonical match app_result
    m_end = auto_fighter(init(3), 120)
    rec_s = records(m_end)
    m_end.over
    and m_end.outcome == "won"
    and m_end.rounds_won == 2
    and m_end.max_combo >= 2
    and Str.contains(rec_s, "\"result_kind\":\"match\"")
    and Str.contains(rec_s, "\"leaderboard_eligible\":true")
}

expect {
    # Snapshot and restore round-trip deterministically
    m_mid = auto_fighter(init(21), 8)
    restored = restore(snapshot(m_mid))
    records(restored) == records(m_mid)
}

expect {
    # Escape-free view and <= 78 columns
    v_s = view(init(8))
    !List.any(Str.to_utf8(v_s), |ch_b| ch_b == 27)
    and List.all(Str.split_on(v_s, "\n"), |row_s| List.len(Str.to_utf8(row_s)) <= 78)
}
