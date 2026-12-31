import lib.RocJson
import lib.RocNum
import lib.RocText

## Citadel Duel — Competitive best-of-5 tactical melee arena duel.
## Battle scaled AI champions across a 9x5 courtyard with twin stone pillars.
## Read opponent intents, manage stamina for strikes/lunges/dashes, time guard
## parries for riposte stuns, and earn Elo/KDA telemetry on match completion.

Model : {
    seed : U64,
    base_seed : U64,
    tier : U64,
    opponent_name : Str,
    opponent_elo : U64,
    round_num : U64,
    rounds_won : U64,
    rounds_lost : U64,
    rounds_drawn : U64,
    px : U64,
    py : U64,
    php : U64,
    p_stam : U64,
    p_stun : U64,
    fx : U64,
    fy : U64,
    fhp : U64,
    f_stam : U64,
    f_stun : U64,
    foe_intent : Str,
    kills : U64,
    deaths : U64,
    assists : U64,
    parries : U64,
    ticks : U64,
    score : U64,
    over : Bool,
    outcome : Str,
    inspect : Str,
    notice : Str,
    command_log : List(Str),
}

ChampionDef : {
    tier_id : U64,
    title : Str,
    elo : U64,
    atk_bonus : U64,
    aggro_pct : U64,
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

cfg_arena_w : U64
cfg_arena_w = 9

cfg_arena_h : U64
cfg_arena_h = 5

cfg_max_hp : U64
cfg_max_hp = 100

cfg_max_stam : U64
cfg_max_stam = 6

cfg_max_rounds : U64
cfg_max_rounds = 5

cfg_wins_needed : U64
cfg_wins_needed = 3

cfg_max_log : U64
cfg_max_log = 2048

normalize_duel_seed : U64 -> U64
normalize_duel_seed = |raw_v| raw_v % cfg_seed_mod

champion_for_tier : U64 -> ChampionDef
champion_for_tier = |tier_n| match tier_n {
    1 => { tier_id: 1, title: "Vanguard", elo: 1150, atk_bonus: 0, aggro_pct: 45 }
    2 => { tier_id: 2, title: "Blade-Dancer", elo: 1300, atk_bonus: 3, aggro_pct: 55 }
    3 => { tier_id: 3, title: "Iron Warden", elo: 1480, atk_bonus: 5, aggro_pct: 60 }
    4 => { tier_id: 4, title: "Shadow Duelist", elo: 1650, atk_bonus: 8, aggro_pct: 70 }
    _ => { tier_id: 5, title: "Grandmaster", elo: 1820, atk_bonus: 11, aggro_pct: 80 }
}

is_pillar : U64, U64 -> Bool
is_pillar = |cx, cy| (cx == 3 and cy == 2) or (cx == 5 and cy == 2)

near_pillar : U64, U64 -> Bool
near_pillar = |cx, cy| {
    d1 = RocNum.abs_diff(cx, 3) + RocNum.abs_diff(cy, 2)
    d2 = RocNum.abs_diff(cx, 5) + RocNum.abs_diff(cy, 2)
    d1 == 1 or d2 == 1
}

manhattan_dist : U64, U64, U64, U64 -> U64
manhattan_dist = |ax, ay, bx, by| RocNum.abs_diff(ax, bx) + RocNum.abs_diff(ay, by)

plan_foe_intent : U64, U64, U64, U64, U64, U64, U64, U64 -> Str
plan_foe_intent = |duel_seed, tick_n, tier_n, p_x, p_y, f_x, f_y, f_stamina| {
    dist_val = manhattan_dist(p_x, p_y, f_x, f_y)
    champ = champion_for_tier(tier_n)
    roll = ((duel_seed * 31 + tick_n * 17 + tier_n * 13 + dist_val * 7) % 100)
    if dist_val <= 1 and f_stamina >= 1 {
        if roll < champ.aggro_pct { "STRIKE!" } else { "GUARD" }
    } else if dist_val == 2 and f_stamina >= 2 {
        if roll < champ.aggro_pct { "LUNGE!" } else { "APPROACH" }
    } else if f_stamina == 0 {
        "RECOVER"
    } else {
        "APPROACH"
    }
}

init_with_tier : U64, U64 -> Model
init_with_tier = |raw_seed, chosen_tier| {
    clean_s = normalize_duel_seed(raw_seed)
    safe_tier = if chosen_tier < 1 { 1 } else if chosen_tier > 5 { 5 } else { chosen_tier }
    champ = champion_for_tier(safe_tier)
    first_intent = plan_foe_intent(clean_s, 0, safe_tier, 1, 2, 7, 2, cfg_max_stam)
    {
        seed: clean_s,
        base_seed: clean_s,
        tier: safe_tier,
        opponent_name: champ.title,
        opponent_elo: champ.elo,
        round_num: 1,
        rounds_won: 0,
        rounds_lost: 0,
        rounds_drawn: 0,
        px: 1,
        py: 2,
        php: cfg_max_hp,
        p_stam: cfg_max_stam,
        p_stun: 0,
        fx: 7,
        fy: 2,
        fhp: cfg_max_hp,
        f_stam: cfg_max_stam,
        f_stun: 0,
        foe_intent: first_intent,
        kills: 0,
        deaths: 0,
        assists: 0,
        parries: 0,
        ticks: 0,
        score: 0,
        over: Bool.False,
        outcome: "in_progress",
        inspect: "",
        notice: "Round 1/5 vs ${champ.title} (${champ.elo.to_str()} Elo). Read intent & duel!",
        command_log: [],
    }
}

init : U64 -> Model
init = |raw_seed| {
    clean_s = normalize_duel_seed(raw_seed)
    default_tier = (clean_s % 5) + 1
    init_with_tier(clean_s, default_tier)
}

stdio_init : U64 -> Model
stdio_init = init

move_one_tile : U64, U64, I64, I64, U64, U64 -> { x : U64, y : U64 }
move_one_tile = |ox, oy, dx_i, dy_i, blk_x, blk_y| {
    nx_i = U64.to_i64_wrap(ox) + dx_i
    ny_i = U64.to_i64_wrap(oy) + dy_i
    if nx_i < 0 or nx_i >= U64.to_i64_wrap(cfg_arena_w) or ny_i < 0 or ny_i >= U64.to_i64_wrap(cfg_arena_h) {
        { x: ox, y: oy }
    } else {
        nx_u = I64.to_u64_wrap(nx_i)
        ny_u = I64.to_u64_wrap(ny_i)
        if is_pillar(nx_u, ny_u) or (nx_u == blk_x and ny_u == blk_y) {
            { x: ox, y: oy }
        } else {
            { x: nx_u, y: ny_u }
        }
    }
}

step_toward : U64, U64, U64, U64 -> { x : U64, y : U64 }
step_toward = |sx, sy, tx, ty| {
    dx_v = if sx < tx { 1.I64 } else if sx > tx { -1.I64 } else { 0.I64 }
    dy_v = if sy < ty { 1.I64 } else if sy > ty { -1.I64 } else { 0.I64 }
    try_x = if dx_v != 0 { move_one_tile(sx, sy, dx_v, 0, tx, ty) } else { { x: sx, y: sy } }
    if try_x.x != sx or try_x.y != sy {
        try_x
    } else if dy_v != 0 {
        move_one_tile(sx, sy, 0, dy_v, tx, ty)
    } else if dx_v != 0 {
        # Blocked horizontally by a pillar on the same row: sidestep north/south
        try_n = move_one_tile(sx, sy, 0, -1, tx, ty)
        if try_n.y != sy { try_n } else { move_one_tile(sx, sy, 0, 1, tx, ty) }
    } else {
        { x: sx, y: sy }
    }
}

step_away : U64, U64, U64, U64 -> { x : U64, y : U64 }
step_away = |sx, sy, tx, ty| {
    dx_v = if sx < tx { -1.I64 } else if sx > tx { 1.I64 } else { -1.I64 }
    dy_v = if sy < ty { -1.I64 } else if sy > ty { 1.I64 } else { 1.I64 }
    p1 = move_one_tile(sx, sy, dx_v, 0, tx, ty)
    p2 = move_one_tile(p1.x, p1.y, dx_v, 0, tx, ty)
    if p2.x != sx or p2.y != sy {
        p2
    } else {
        move_one_tile(sx, sy, 0, dy_v, tx, ty)
    }
}

compute_duel_score : U64, U64, U64, U64, U64, Str -> U64
compute_duel_score = |k_cnt, d_cnt, a_cnt, parry_cnt, opp_elo, match_out| {
    base_pts = k_cnt * 450 + a_cnt * 120 + parry_cnt * 90 + (if match_out == "won" { opp_elo } else if match_out == "draw" { opp_elo / 2 } else { 0 })
    RocNum.sub_floor(base_pts, d_cnt * 180)
}

compute_elo_delta : U64, Str -> I64
compute_elo_delta = |opp_elo, match_out| {
    # K=32 approximation against 1200 baseline player rating
    expected_pct = if opp_elo <= 1150 {
        57
    } else if opp_elo <= 1300 {
        36
    } else if opp_elo <= 1480 {
        17
    } else if opp_elo <= 1650 {
        7
    } else {
        3
    }
    actual_pct = if match_out == "won" { 100 } else if match_out == "draw" { 50 } else { 0 }
    ((actual_pct - expected_pct) * 32) / 100
}

append_duel_log : List(Str), Str -> List(Str)
append_duel_log = |entries, item_s| {
    if List.len(entries) >= cfg_max_log { entries } else { List.append(entries, item_s) }
}

resolve_turn : Model, Str, I64, I64, Str -> Model
resolve_turn = |st, action_kind, mv_dx, mv_dy, canon_cmd| {
    if st.over {
        { ..st, notice: "Match ended (${st.outcome}). Use [reset] or [tier 1..5]." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command log full. Use [reset]." }
    } else if action_kind == "strike" and st.p_stam < 1 {
        { ..st, notice: "Low stamina for strike (need 1). Move or [wait] to recover!" }
    } else if action_kind == "lunge" and st.p_stam < 2 {
        { ..st, notice: "Low stamina for lunge (need 2). Move or [wait] to recover!" }
    } else if action_kind == "dash" and st.p_stam < 1 {
        { ..st, notice: "Low stamina for dash (need 1)." }
    } else {
        champ = champion_for_tier(st.tier)
        p_can_act = st.p_stun == 0
        f_can_act = st.f_stun == 0
        eff_action = if p_can_act { action_kind } else { "stunned" }
        eff_foe = if f_can_act { st.foe_intent } else { "STUNNED" }

        # Player movement & stamina update
        p_pos = if eff_action == "move" {
            move_one_tile(st.px, st.py, mv_dx, mv_dy, st.fx, st.fy)
        } else if eff_action == "lunge" {
            step_toward(st.px, st.py, st.fx, st.fy)
        } else if eff_action == "dash" {
            step_away(st.px, st.py, st.fx, st.fy)
        } else {
            { x: st.px, y: st.py }
        }

        p_stam_after = if eff_action == "strike" or eff_action == "dash" {
            RocNum.sub_floor(st.p_stam, 1)
        } else if eff_action == "lunge" {
            RocNum.sub_floor(st.p_stam, 2)
        } else if eff_action == "wait" {
            RocNum.min_u64(cfg_max_stam, st.p_stam + 2)
        } else {
            RocNum.min_u64(cfg_max_stam, st.p_stam + 1)
        }

        # Foe movement & stamina update
        f_pos = if eff_foe == "APPROACH" or eff_foe == "LUNGE!" {
            step_toward(st.fx, st.fy, p_pos.x, p_pos.y)
        } else {
            { x: st.fx, y: st.fy }
        }

        f_stam_after = if eff_foe == "STRIKE!" {
            RocNum.sub_floor(st.f_stam, 1)
        } else if eff_foe == "LUNGE!" {
            RocNum.sub_floor(st.f_stam, 2)
        } else if eff_foe == "RECOVER" {
            RocNum.min_u64(cfg_max_stam, st.f_stam + 2)
        } else {
            RocNum.min_u64(cfg_max_stam, st.f_stam + 1)
        }

        dist_now = manhattan_dist(p_pos.x, p_pos.y, f_pos.x, f_pos.y)
        p_guarding = eff_action == "guard"
        f_guarding = eff_foe == "GUARD"

        # Player attack resolution
        p_hits_strike = eff_action == "strike" and dist_now <= 1
        p_hits_lunge = eff_action == "lunge" and dist_now <= 1
        pillar_slam = p_hits_lunge and near_pillar(f_pos.x, f_pos.y)
        p_raw_dmg = if p_hits_strike {
            24
        } else if p_hits_lunge {
            22 + (if pillar_slam { 10 } else { 0 })
        } else {
            0
        }
        dmg_to_foe_atk = if p_raw_dmg > 0 and f_guarding { p_raw_dmg / 4 } else { p_raw_dmg }

        # Foe attack & player parry resolution
        f_attacks = (eff_foe == "STRIKE!" or eff_foe == "LUNGE!") and dist_now <= 1
        did_parry = f_attacks and p_guarding
        f_raw_dmg = if f_attacks and !did_parry {
            (if eff_foe == "STRIKE!" { 18 } else { 20 }) + champ.atk_bonus
        } else {
            0
        }
        riposte_dmg = if did_parry { 16 } else { 0 }

        next_fhp = RocNum.sub_floor(st.fhp, dmg_to_foe_atk + riposte_dmg)
        next_php = RocNum.sub_floor(st.php, f_raw_dmg)
        next_f_stun = if did_parry { 1 } else { 0 }
        next_p_stun = if p_raw_dmg > 0 and f_guarding { 1 } else { 0 }

        next_parries = if did_parry { st.parries + 1 } else { st.parries }
        assist_gain = (if did_parry { 1 } else { 0 }) + (if pillar_slam { 1 } else { 0 })
        next_assists = st.assists + assist_gain
        next_ticks = st.ticks + 1

        foe_ko = next_fhp == 0
        player_ko = next_php == 0
        round_over = foe_ko or player_ko

        if round_over {
            add_win = if foe_ko and !player_ko { 1 } else { 0 }
            add_loss = if player_ko and !foe_ko { 1 } else { 0 }
            add_draw = if foe_ko and player_ko { 1 } else { 0 }
            new_rw = st.rounds_won + add_win
            new_rl = st.rounds_lost + add_loss
            new_rd = st.rounds_drawn + add_draw
            new_kills = st.kills + (if foe_ko { 1 } else { 0 })
            new_deaths = st.deaths + (if player_ko { 1 } else { 0 })

            match_finished = new_rw >= cfg_wins_needed or new_rl >= cfg_wins_needed or st.round_num >= cfg_max_rounds
            final_out = if !match_finished {
                "in_progress"
            } else if new_rw > new_rl {
                "won"
            } else if new_rl > new_rw {
                "lost"
            } else {
                "draw"
            }
            new_score = compute_duel_score(new_kills, new_deaths, next_assists, next_parries, st.opponent_elo, final_out)
            next_rnd = if match_finished { st.round_num } else { st.round_num + 1 }
            next_intent = plan_foe_intent(st.seed, next_ticks, st.tier, 1, 2, 7, 2, cfg_max_stam)
            round_msg = if match_finished {
                "MATCH ${RocText.uppercase(final_out)}! ${new_rw.to_str()}-${new_rl.to_str()} vs ${st.opponent_name} (${st.opponent_elo.to_str()} Elo). Score ${new_score.to_str()}!"
            } else if foe_ko and !player_ko {
                "KO! Won Round ${st.round_num.to_str()} (${new_rw.to_str()}-${new_rl.to_str()}). Round ${next_rnd.to_str()}/5 begins!"
            } else if player_ko and !foe_ko {
                "DEFEATED in Round ${st.round_num.to_str()} (${new_rw.to_str()}-${new_rl.to_str()}). Round ${next_rnd.to_str()}/5 begins!"
            } else {
                "DOUBLE KO in Round ${st.round_num.to_str()}! Round ${next_rnd.to_str()}/5 begins!"
            }

            {
                ..st,
                round_num: next_rnd,
                rounds_won: new_rw,
                rounds_lost: new_rl,
                rounds_drawn: new_rd,
                px: if match_finished { p_pos.x } else { 1 },
                py: if match_finished { p_pos.y } else { 2 },
                php: if match_finished { next_php } else { cfg_max_hp },
                p_stam: cfg_max_stam,
                p_stun: 0,
                fx: if match_finished { f_pos.x } else { 7 },
                fy: if match_finished { f_pos.y } else { 2 },
                fhp: if match_finished { next_fhp } else { cfg_max_hp },
                f_stam: cfg_max_stam,
                f_stun: 0,
                foe_intent: next_intent,
                kills: new_kills,
                deaths: new_deaths,
                assists: next_assists,
                parries: next_parries,
                ticks: next_ticks,
                score: new_score,
                over: match_finished,
                outcome: final_out,
                inspect: "",
                notice: round_msg,
                command_log: append_duel_log(st.command_log, canon_cmd),
            }
        } else {
            next_intent = plan_foe_intent(st.seed, next_ticks, st.tier, p_pos.x, p_pos.y, f_pos.x, f_pos.y, f_stam_after)
            live_score = compute_duel_score(st.kills, st.deaths, next_assists, next_parries, st.opponent_elo, "in_progress")
            turn_msg = if did_parry {
                "PARRY! Riposte dealt 16 dmg & stunned ${st.opponent_name} (+1 assist)!"
            } else if pillar_slam {
                "PILLAR SLAM! Lunge dealt ${dmg_to_foe_atk.to_str()} dmg (+1 assist)!"
            } else if dmg_to_foe_atk > 0 and f_raw_dmg > 0 {
                "TRADE! You dealt ${dmg_to_foe_atk.to_str()} dmg, took ${f_raw_dmg.to_str()} dmg."
            } else if dmg_to_foe_atk > 0 {
                "HIT! Dealt ${dmg_to_foe_atk.to_str()} dmg to ${st.opponent_name}."
            } else if f_raw_dmg > 0 {
                "STRUCK! ${st.opponent_name} hit you for ${f_raw_dmg.to_str()} dmg."
            } else {
                "Repositioned (dist ${dist_now.to_str()}). ${st.opponent_name} signals: ${next_intent}"
            }
            {
                ..st,
                px: p_pos.x,
                py: p_pos.y,
                php: next_php,
                p_stam: p_stam_after,
                p_stun: next_p_stun,
                fx: f_pos.x,
                fy: f_pos.y,
                fhp: next_fhp,
                f_stam: f_stam_after,
                f_stun: next_f_stun,
                foe_intent: next_intent,
                assists: next_assists,
                parries: next_parries,
                ticks: next_ticks,
                score: live_score,
                inspect: "",
                notice: turn_msg,
                command_log: append_duel_log(st.command_log, canon_cmd),
            }
        }
    }
}

parse_duel_u64 : Str -> Try(U64, [BadInt])
parse_duel_u64 = |raw_str| {
    b_list = Str.to_utf8(raw_str)
    if List.len(b_list) == 0 or List.len(b_list) > 18 or !List.all(b_list, |b_val| b_val >= 48 and b_val <= 57) {
        Err(BadInt)
    } else {
        match U64.from_str(raw_str) {
            Ok(num_v) => if U64.to_str(num_v) == raw_str { Ok(num_v) } else { Err(BadInt) }
            Err(_) => Err(BadInt)
        }
    }
}

update : Model, U64, Str -> Model
update = |st, _actor_id, raw_cmd| {
    low_cmd = RocText.lowercase(RocText.trim(raw_cmd))
    toks = List.keep_if(Str.split_on(low_cmd, " "), |t_s| t_s != "")
    match toks {
        [] => { ..st, notice: "ERROR: empty command. Try east, strike, lunge, guard, dash, help." }
        ["north"] | ["w"] | ["up"] => resolve_turn(st, "move", 0, -1, "north")
        ["south"] | ["s"] | ["down"] => resolve_turn(st, "move", 0, 1, "south")
        ["west"] | ["a"] | ["left"] => resolve_turn(st, "move", -1, 0, "west")
        ["east"] | ["d"] | ["right"] => resolve_turn(st, "move", 1, 0, "east")
        ["strike"] | ["j"] | ["attack"] => resolve_turn(st, "strike", 0, 0, "strike")
        ["lunge"] | ["k"] => resolve_turn(st, "lunge", 0, 0, "lunge")
        ["guard"] | ["l"] | ["parry"] => resolve_turn(st, "guard", 0, 0, "guard")
        ["dash"] | ["e"] => resolve_turn(st, "dash", 0, 0, "dash")
        ["wait"] | ["."] => resolve_turn(st, "wait", 0, 0, "wait")
        ["tier", t_arg] => match parse_duel_u64(t_arg) {
            Ok(t_val) => if t_val >= 1 and t_val <= 5 {
                init_with_tier(st.seed, t_val)
            } else {
                { ..st, notice: "ERROR: tier must be 1..5." }
            }
            Err(_) => { ..st, notice: "ERROR: invalid tier '${t_arg}'." }
        }
        ["forfeit"] | ["concede"] => {
            if st.over {
                { ..st, notice: "Match already concluded." }
            } else {
                f_score = compute_duel_score(st.kills, st.deaths + 1, st.assists, st.parries, st.opponent_elo, "lost")
                {
                    ..st,
                    deaths: st.deaths + 1,
                    over: Bool.True,
                    outcome: "lost",
                    score: f_score,
                    inspect: "",
                    notice: "Match forfeited against ${st.opponent_name} (${st.opponent_elo.to_str()} Elo).",
                    command_log: append_duel_log(st.command_log, "forfeit"),
                }
            }
        }
        ["reset"] | ["restart"] => init_with_tier(st.seed, st.tier)
        ["seed", s_arg] => match parse_duel_u64(s_arg) {
            Ok(s_val) => init(normalize_duel_seed(s_val))
            Err(_) => { ..st, notice: "ERROR: seed must be a non-negative integer." }
        }
        ["records"] => { ..st, inspect: if st.inspect == "records" { "" } else { "records" }, notice: "Toggled JSON records." }
        ["help"] | ["?"] => { ..st, inspect: if st.inspect == "help" { "" } else { "help" }, notice: "Toggled combat help." }
        ["back"] | ["arena"] => { ..st, inspect: "", notice: "Returned to citadel arena." }
        _ => { ..st, notice: "ERROR: unknown command '${low_cmd}'. Try east, strike, lunge, guard, help." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |st, raw_cmd| update(st, 1, raw_cmd)

clip_duel_line : Str -> Str
clip_duel_line = |line_s| {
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

render_arena_row : Model, U64 -> Str
render_arena_row = |st, row_y| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |col_x| {
        if col_x == st.px and row_y == st.py {
            "@"
        } else if col_x == st.fx and row_y == st.fy {
            "X"
        } else if is_pillar(col_x, row_y) {
            "#"
        } else {
            "."
        }
    })
    grid_s = "| ${Str.join_with(cells, " ")} |"
    hud_s = match row_y {
        0 => "You (@): HP ${st.php.to_str()}/100  Stam ${st.p_stam.to_str()}/6"
        1 => "Foe (X): HP ${st.fhp.to_str()}/100  Stam ${st.f_stam.to_str()}/6"
        2 => "Intent : ${st.foe_intent}${if st.f_stun > 0 { " [STUNNED]" } else { "" }}"
        3 => "Rounds : ${st.rounds_won.to_str()}W-${st.rounds_lost.to_str()}L-${st.rounds_drawn.to_str()}D  K/D/A ${st.kills.to_str()}/${st.deaths.to_str()}/${st.assists.to_str()}"
        _ => "Rival  : ${st.opponent_name} (${st.opponent_elo.to_str()} Elo) Parries ${st.parries.to_str()}"
    }
    "${grid_s}  ${hud_s}"
}

view_arena : Model -> Str
view_arena = |st| {
    hdr = "=== CITADEL DUEL === Rnd ${st.round_num.to_str()}/5 | T${st.tier.to_str()} ${st.opponent_name} | ${st.outcome}"
    top_border = "+-------------------+"
    rows = List.map([0, 1, 2, 3, 4], |ry| render_arena_row(st, ry))
    foot = [
        top_border,
        "> ${st.notice}",
        "Buttons: [west] [east] [north] [south] [strike] [lunge] [guard] [dash] [help]",
    ]
    Str.join_with(List.map(List.concat([hdr, top_border], List.concat(rows, foot)), clip_duel_line), "\n")
}

view_duel_help : Model -> Str
view_duel_help = |st| {
    lines = [
        "=== CITADEL DUEL: TACTICAL ARENA HELP ===",
        "Best-of-5 rounds vs AI champions (tier 1..5 = 1150..1820 Elo).",
        "Move: north/w, south/s, west/a, east/d | wait/. (+2 stam)",
        "strike/j (rng 1, 24 dmg, 1 stam) | lunge/k (close 2, 22 dmg, 2 stam)",
        "guard/l: PARRY incoming STRIKE!/LUNGE! for 16 riposte + stun + assist",
        "dash/e: evade 2 tiles (1 stam) | tier <1..5> | forfeit | reset | records",
        "> ${st.notice}",
        "Buttons: [back] [records] [reset]",
    ]
    Str.join_with(List.map(lines, clip_duel_line), "\n")
}

view : Model -> Str
view = |st| {
    if st.inspect == "records" {
        records(st)
    } else if st.inspect == "help" {
        view_duel_help(st)
    } else {
        view_arena(st)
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
    delta_elo = if st.over { compute_elo_delta(st.opponent_elo, st.outcome) } else { 0 }
    summary_s = "Citadel Duel vs ${st.opponent_name} (${st.opponent_elo.to_str()} Elo): ${st.rounds_won.to_str()}-${st.rounds_lost.to_str()}, KDA ${st.kills.to_str()}/${st.deaths.to_str()}/${st.assists.to_str()} (${st.outcome})"
    app_res = RocJson.Object([
        { key: "app_id", value: RocJson.String("citadel-duel") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("duelist"), RocJson.String(st.opponent_name)]) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
        { key: "kills", value: RocJson.Number(st.kills.to_str()) },
        { key: "deaths", value: RocJson.Number(st.deaths.to_str()) },
        { key: "assists", value: RocJson.Number(st.assists.to_str()) },
        { key: "opponent_elo", value: RocJson.Number(st.opponent_elo.to_str()) },
        { key: "elo_delta", value: RocJson.Number(I64.to_str(delta_elo)) },
        { key: "rounds_won", value: RocJson.Number(st.rounds_won.to_str()) },
        { key: "rounds_lost", value: RocJson.Number(st.rounds_lost.to_str()) },
        { key: "parries", value: RocJson.Number(st.parries.to_str()) },
        { key: "summary", value: RocJson.String(summary_s) },
    ])
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String("citadel-duel") },
        { key: "seed", value: RocJson.Number(st.seed.to_str()) },
        { key: "tier", value: RocJson.Number(st.tier.to_str()) },
        { key: "opponent_elo", value: RocJson.Number(st.opponent_elo.to_str()) },
        { key: "kills", value: RocJson.Number(st.kills.to_str()) },
        { key: "deaths", value: RocJson.Number(st.deaths.to_str()) },
        { key: "assists", value: RocJson.Number(st.assists.to_str()) },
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
    "CD1:${st.base_seed.to_str()}:${st.tier.to_str()}:${cnt.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw_snap| {
    match Str.split_on(raw_snap, ":") {
        ["CD1", s_p, t_p, c_p, tape_p] => match (parse_duel_u64(s_p), parse_duel_u64(t_p), parse_duel_u64(c_p)) {
            (Ok(s_v), Ok(t_v), Ok(c_v)) => {
                if s_v >= cfg_seed_mod or t_v < 1 or t_v > 5 or c_v > cfg_max_log {
                    init(0)
                } else if c_v == 0 {
                    if tape_p == "" { init_with_tier(s_v, t_v) } else { init(0) }
                } else {
                    cmd_arr = Str.split_on(tape_p, ";")
                    if List.len(cmd_arr) != c_v {
                        init(0)
                    } else {
                        List.fold(cmd_arr, init_with_tier(s_v, t_v), |acc_st, cmd_item| update(acc_st, 1, cmd_item))
                    }
                }
            }
            _ => init(0)
        }
        _ => init(0)
    }
}

play_duel : Model, List(Str) -> Model
play_duel = |start_st, seq_cmds| List.fold(seq_cmds, start_st, |acc_st, one_cmd| update(acc_st, 1, one_cmd))

auto_duel_loop : Model, U64 -> Model
auto_duel_loop = |cur_st, rem_steps| {
    if rem_steps == 0 or cur_st.over {
        cur_st
    } else {
        d_now = manhattan_dist(cur_st.px, cur_st.py, cur_st.fx, cur_st.fy)
        next_cmd = if (cur_st.foe_intent == "STRIKE!" or cur_st.foe_intent == "LUNGE!") and d_now <= 2 {
            "guard"
        } else if d_now <= 1 and cur_st.p_stam >= 1 {
            "strike"
        } else if d_now == 2 and cur_st.p_stam >= 2 {
            "lunge"
        } else if cur_st.p_stam == 0 {
            "wait"
        } else if cur_st.py == 2 and (cur_st.px == 2 or cur_st.px == 4 or cur_st.px == 6) {
            "north"
        } else if cur_st.px < cur_st.fx {
            "east"
        } else if cur_st.px > cur_st.fx {
            "west"
        } else if cur_st.py < cur_st.fy {
            "south"
        } else {
            "north"
        }
        auto_duel_loop(update(cur_st, 1, next_cmd), rem_steps - 1)
    }
}

# --- Tests ---

expect {
    m0 = init_with_tier(10, 3)
    m0.tier == 3 and m0.opponent_elo == 1480 and m0.php == 100 and m0.fhp == 100 and !m0.over
}

expect {
    # Parry riposte works when guarding against incoming STRIKE!
    m_setup = { ..init_with_tier(0, 1), px: 3, py: 1, fx: 4, fy: 1, foe_intent: "STRIKE!" }
    m_parry = update(m_setup, 1, "guard")
    m_parry.parries == 1 and m_parry.assists == 1 and m_parry.fhp == 84 and m_parry.php == 100 and m_parry.f_stun == 1
}

expect {
    # Tactical player wins full best-of-5 match and emits canonical Elo/KDA app_result
    m_end = auto_duel_loop(init_with_tier(7, 2), 180)
    rec_s = records(m_end)
    m_end.over
    and m_end.outcome == "won"
    and m_end.kills >= 3
    and m_end.opponent_elo == 1300
    and Str.contains(rec_s, "\"opponent_elo\":1300")
    and Str.contains(rec_s, "\"kills\":")
    and Str.contains(rec_s, "\"deaths\":")
    and Str.contains(rec_s, "\"assists\":")
    and Str.contains(rec_s, "\"leaderboard_eligible\":true")
}

expect {
    # Forfeit cleanly sets lost outcome and deaths++
    m_loss = update(init_with_tier(4, 4), 1, "forfeit")
    m_loss.over and m_loss.outcome == "lost" and m_loss.deaths == 1
}

expect {
    # Snapshot/restore preserves exact state
    m_mid = play_duel(init_with_tier(55, 4), ["north", "east", "east", "lunge", "guard"])
    restored = restore(snapshot(m_mid))
    records(restored) == records(m_mid) and restored.tier == 4
}

expect {
    # Escape-free view and <= 78 columns
    v_s = view(init_with_tier(9, 5))
    !List.any(Str.to_utf8(v_s), |ch_b| ch_b == 27)
    and List.all(Str.split_on(v_s, "\n"), |row_s| List.len(Str.to_utf8(row_s)) <= 78)
}
