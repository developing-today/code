import lib.RocJson
import lib.RocNum
import lib.RocText

## Starfall Barrage — Vertical bullet-hell danmaku shoot-'em-up.
## Toggle Focus Mode for 1-tile micro-dodging and high-DPS laser beam, skim
## adjacent to bullets to graze bonus points and charge Starbombs, clear 3
## escalating waves, and defeat the multi-pattern Dreadnought Boss.

Enemy : {
    ex : U64,
    ey : U64,
    hp : U64,
    kind : Str,
}

Bullet : {
    bx : I64,
    by : I64,
    vx : I64,
    vy : I64,
}

Model : {
    seed : U64,
    base_seed : U64,
    px : U64,
    py : U64,
    focused : Bool,
    lives : U64,
    bombs : U64,
    bombs_used : U64,
    invuln : U64,
    wave : U64,
    enemies : List(Enemy),
    bullets : List(Bullet),
    grazes : U64,
    enemies_destroyed : U64,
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

cfg_grid_w : U64
cfg_grid_w = 15

cfg_grid_h : U64
cfg_grid_h = 11

cfg_max_log : U64
cfg_max_log = 2048

normalize_shmup_seed : U64 -> U64
normalize_shmup_seed = |raw_v| raw_v % cfg_seed_mod

spawn_wave_enemies : U64, U64 -> List(Enemy)
spawn_wave_enemies = |wave_n, s_val| {
    shift = s_val % 3
    match wave_n {
        1 => [
            { ex: 3 + shift, ey: 1, hp: 18, kind: "scout" },
            { ex: 7, ey: 2, hp: 22, kind: "scout" },
            { ex: 11 - shift, ey: 1, hp: 18, kind: "scout" },
        ]
        2 => [
            { ex: 2 + shift, ey: 1, hp: 28, kind: "turret" },
            { ex: 7, ey: 1, hp: 32, kind: "turret" },
            { ex: 12 - shift, ey: 1, hp: 28, kind: "turret" },
        ]
        3 => [
            { ex: 2, ey: 1, hp: 26, kind: "wing" },
            { ex: 5 + shift, ey: 2, hp: 30, kind: "wing" },
            { ex: 9 - shift, ey: 2, hp: 30, kind: "wing" },
            { ex: 12, ey: 1, hp: 26, kind: "wing" },
        ]
        _ => [
            { ex: 7, ey: 1, hp: 140, kind: "boss" },
        ]
    }
}

init : U64 -> Model
init = |raw_seed| {
    clean_s = normalize_shmup_seed(raw_seed)
    {
        seed: clean_s,
        base_seed: clean_s,
        px: 7,
        py: 9,
        focused: Bool.False,
        lives: 3,
        bombs: 2,
        bombs_used: 0,
        invuln: 0,
        wave: 1,
        enemies: spawn_wave_enemies(1, clean_s),
        bullets: [],
        grazes: 0,
        enemies_destroyed: 0,
        ticks: 0,
        score: 0,
        over: Bool.False,
        outcome: "in_progress",
        inspect: "",
        notice: "Wave 1/4 Scouts inbound! Move+auto-fire, [focus] for laser, [bomb] to clear.",
        command_log: [],
    }
}

stdio_init : U64 -> Model
stdio_init = init

clamp_coord : I64, U64 -> U64
clamp_coord = |val_i, max_exclusive| {
    if val_i < 0 {
        0
    } else if val_i >= U64.to_i64_wrap(max_exclusive) {
        max_exclusive - 1
    } else {
        I64.to_u64_wrap(val_i)
    }
}

in_bounds_bullet : Bullet -> Bool
in_bounds_bullet = |bul| {
    bul.bx >= 0
    and bul.bx < U64.to_i64_wrap(cfg_grid_w)
    and bul.by >= 0
    and bul.by < U64.to_i64_wrap(cfg_grid_h)
}

move_enemies : List(Enemy), U64, U64 -> List(Enemy)
move_enemies = |en_list, tick_n, s_val| {
    List.map(en_list, |en| {
        if en.kind == "boss" {
            # Boss oscillates smoothly between x=3 and x=11
            cycle = (tick_n + s_val) % 16
            bx_u = if cycle <= 8 { 3 + cycle } else { 19 - cycle }
            { ..en, ex: bx_u }
        } else if tick_n % 2 == 0 {
            step_dir = if ((tick_n / 2) + s_val) % 2 == 0 { 1.I64 } else { -1.I64 }
            nx = clamp_coord(U64.to_i64_wrap(en.ex) + step_dir, cfg_grid_w)
            { ..en, ex: nx }
        } else {
            en
        }
    })
}

emit_enemy_bullets : List(Enemy), U64, U64, U64 -> List(Bullet)
emit_enemy_bullets = |en_list, tick_n, p_x, s_val| {
    List.fold(en_list, [], |acc_b, en| {
        ex_i = U64.to_i64_wrap(en.ex)
        ey_i = U64.to_i64_wrap(en.ey) + 1
        aim_vx = if p_x < en.ex { -1.I64 } else if p_x > en.ex { 1.I64 } else { 0.I64 }
        emitted = if en.kind == "boss" {
            if tick_n % 2 == 0 {
                # 5-way danmaku fan
                [
                    { bx: ex_i - 2, by: ey_i, vx: -1, vy: 1 },
                    { bx: ex_i - 1, by: ey_i, vx: 0, vy: 1 },
                    { bx: ex_i, by: ey_i, vx: aim_vx, vy: 1 },
                    { bx: ex_i + 1, by: ey_i, vx: 0, vy: 1 },
                    { bx: ex_i + 2, by: ey_i, vx: 1, vy: 1 },
                ]
            } else {
                # Alternating spiral curtain
                spin = if ((tick_n + s_val) % 4) < 2 { -1.I64 } else { 1.I64 }
                [
                    { bx: ex_i - 1, by: ey_i, vx: spin, vy: 1 },
                    { bx: ex_i + 1, by: ey_i, vx: 0 - spin, vy: 1 },
                ]
            }
        } else if en.kind == "turret" and tick_n % 2 == 0 {
            [
                { bx: ex_i, by: ey_i, vx: -1, vy: 1 },
                { bx: ex_i, by: ey_i, vx: 0, vy: 1 },
                { bx: ex_i, by: ey_i, vx: 1, vy: 1 },
            ]
        } else if en.kind == "wing" and tick_n % 2 == 1 {
            [
                { bx: ex_i, by: ey_i, vx: aim_vx, vy: 1 },
                { bx: ex_i, by: ey_i, vx: 0 - aim_vx, vy: 1 },
            ]
        } else if tick_n % 2 == 0 {
            [{ bx: ex_i, by: ey_i, vx: 0, vy: 1 }]
        } else {
            []
        }
        List.concat(acc_b, List.keep_if(emitted, in_bounds_bullet))
    })
}

apply_player_fire : List(Enemy), U64, Bool, Bool -> { alive : List(Enemy), killed : U64, dmg_pts : U64 }
apply_player_fire = |en_list, p_x, is_focus, is_bomb| {
    List.fold(en_list, { alive: [], killed: 0, dmg_pts: 0 }, |acc_e, en| {
        dx_col = RocNum.abs_diff(en.ex, p_x)
        hit_dmg = if is_bomb {
            24
        } else if is_focus {
            if dx_col == 0 { 16 } else { 0 }
        } else {
            if dx_col <= 1 { 7 } else { 0 }
        }
        rem_hp = RocNum.sub_floor(en.hp, hit_dmg)
        if rem_hp == 0 {
            kill_pts = if en.kind == "boss" { 2000 } else { 250 }
            { alive: acc_e.alive, killed: acc_e.killed + 1, dmg_pts: acc_e.dmg_pts + kill_pts }
        } else {
            { alive: List.append(acc_e.alive, { ..en, hp: rem_hp }), killed: acc_e.killed, dmg_pts: acc_e.dmg_pts + hit_dmg * 5 }
        }
    })
}

boss_hp_in : List(Enemy) -> U64
boss_hp_in = |en_list| {
    List.fold(en_list, 0, |acc_h, en| if en.kind == "boss" { en.hp } else { acc_h })
}

append_shmup_log : List(Str), Str -> List(Str)
append_shmup_log = |entries, cmd_s| {
    if List.len(entries) >= cfg_max_log { entries } else { List.append(entries, cmd_s) }
}

step_shmup : Model, I64, I64, Bool, Str -> Model
step_shmup = |st, dir_x, dir_y, use_bomb, canon_cmd| {
    if st.over {
        { ..st, notice: "Sortie ended (${st.outcome}). Use [reset] or [seed <n>]." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command log full. Use [reset]." }
    } else if use_bomb and st.bombs == 0 {
        { ..st, notice: "No Starbombs left! Graze 20 bullets to earn another bomb." }
    } else {
        step_spd = if st.focused { 1.I64 } else { 2.I64 }
        nx = clamp_coord(U64.to_i64_wrap(st.px) + dir_x * step_spd, cfg_grid_w)
        ny = clamp_coord(U64.to_i64_wrap(st.py) + dir_y * step_spd, cfg_grid_h)
        next_ticks = st.ticks + 1

        # Advance existing bullets (or clear all on bomb)
        cleared_bul_cnt = if use_bomb { List.len(st.bullets) } else { 0 }
        moved_bullets = if use_bomb {
            []
        } else {
            List.keep_if(
                List.map(st.bullets, |bul| { ..bul, bx: bul.bx + bul.vx, by: bul.by + bul.vy }),
                in_bounds_bullet,
            )
        }

        # Apply player weapons / bomb to enemies
        fire_res = apply_player_fire(st.enemies, nx, st.focused, use_bomb)
        moved_enemies = move_enemies(fire_res.alive, next_ticks, st.seed)
        new_shots = if use_bomb { [] } else { emit_enemy_bullets(moved_enemies, next_ticks, nx, st.seed) }
        all_bullets = List.concat(moved_bullets, new_shots)

        # Check direct hits & near-miss grazes
        nx_i = U64.to_i64_wrap(nx)
        ny_i = U64.to_i64_wrap(ny)
        hit_check = List.fold(all_bullets, { hit: Bool.False, graze_n: 0, kept: [] }, |acc_c, bul| {
            dist_x = if bul.bx > nx_i { bul.bx - nx_i } else { nx_i - bul.bx }
            dist_y = if bul.by > ny_i { bul.by - ny_i } else { ny_i - bul.by }
            if dist_x == 0 and dist_y == 0 {
                { ..acc_c, hit: Bool.True }
            } else {
                is_graze = (dist_x + dist_y) == 1
                {
                    hit: acc_c.hit,
                    graze_n: acc_c.graze_n + (if is_graze { 1 } else { 0 }),
                    kept: List.append(acc_c.kept, bul),
                }
            }
        })

        took_hit = hit_check.hit and !use_bomb and st.invuln == 0
        next_lives = if took_hit { RocNum.sub_floor(st.lives, 1) } else { st.lives }
        next_invuln = if use_bomb { 1 } else if took_hit { 2 } else { RocNum.sub_floor(st.invuln, 1) }
        after_bullets = if took_hit { [] } else { hit_check.kept }

        next_grazes = st.grazes + hit_check.graze_n
        bonus_bombs = (next_grazes / 20) - (st.grazes / 20)
        bombs_after_spend = if use_bomb { RocNum.sub_floor(st.bombs, 1) } else { st.bombs }
        next_bombs = bombs_after_spend + bonus_bombs
        next_bombs_used = if use_bomb { st.bombs_used + 1 } else { st.bombs_used }
        next_destroyed = st.enemies_destroyed + fire_res.killed

        wave_cleared = List.len(moved_enemies) == 0
        boss_defeated = wave_cleared and st.wave >= 4
        defeated_now = next_lives == 0

        next_wave = if wave_cleared and !boss_defeated { st.wave + 1 } else { st.wave }
        next_enemies = if wave_cleared and !boss_defeated {
            spawn_wave_enemies(next_wave, st.seed)
        } else {
            moved_enemies
        }

        clear_bonus = if boss_defeated { 1500 + next_lives * 400 + next_bombs * 150 } else { 0 }
        tick_score = st.score + fire_res.dmg_pts + hit_check.graze_n * 45 + cleared_bul_cnt * 25 + clear_bonus
        is_over = defeated_now or boss_defeated
        next_outcome = if defeated_now {
            "defeated"
        } else if boss_defeated {
            "cleared"
        } else {
            "in_progress"
        }

        msg_s = if boss_defeated {
            "ALL CLEAR! Dreadnought destroyed! Grazes ${next_grazes.to_str()} | Score ${tick_score.to_str()}!"
        } else if defeated_now {
            "SHIP LOST on Wave ${st.wave.to_str()}/4! Final score ${tick_score.to_str()}."
        } else if use_bomb {
            "STARBOMB! Vaporized ${cleared_bul_cnt.to_str()} bullets and blasted wave for 24 dmg!"
        } else if took_hit {
            "HIT! Hull breached (${next_lives.to_str()} lives left). Screen cleared + brief shield."
        } else if wave_cleared {
            "WAVE ${st.wave.to_str()} CLEARED! Wave ${next_wave.to_str()}/4 inbound!"
        } else if hit_check.graze_n > 0 {
            "GRAZE x${hit_check.graze_n.to_str()}! (+${(hit_check.graze_n * 45).to_str()} pts, total ${next_grazes.to_str()})"
        } else {
            "Wave ${next_wave.to_str()}/4 | ${if st.focused { "FOCUS LASER" } else { "SPREAD" }} | Bullets ${List.len(after_bullets).to_str()}"
        }

        {
            ..st,
            px: nx,
            py: ny,
            lives: next_lives,
            bombs: next_bombs,
            bombs_used: next_bombs_used,
            invuln: next_invuln,
            wave: next_wave,
            enemies: next_enemies,
            bullets: after_bullets,
            grazes: next_grazes,
            enemies_destroyed: next_destroyed,
            ticks: next_ticks,
            score: tick_score,
            over: is_over,
            outcome: next_outcome,
            inspect: "",
            notice: msg_s,
            command_log: append_shmup_log(st.command_log, canon_cmd),
        }
    }
}

parse_shmup_u64 : Str -> Try(U64, [BadInt])
parse_shmup_u64 = |raw_s| {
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
        [] => { ..st, notice: "ERROR: empty command. Try up, down, left, right, focus, bomb, wait." }
        ["up"] | ["w"] => step_shmup(st, 0, -1, Bool.False, "up")
        ["down"] | ["s"] => step_shmup(st, 0, 1, Bool.False, "down")
        ["left"] | ["a"] => step_shmup(st, -1, 0, Bool.False, "left")
        ["right"] | ["d"] => step_shmup(st, 1, 0, Bool.False, "right")
        ["wait"] | ["fire"] | ["."] => step_shmup(st, 0, 0, Bool.False, "wait")
        ["bomb"] | ["b"] | ["space"] => step_shmup(st, 0, 0, Bool.True, "bomb")
        ["focus"] | ["f"] => {
            if st.over {
                { ..st, notice: "Sortie ended. Use [reset]." }
            } else {
                next_f = !st.focused
                {
                    ..st,
                    focused: next_f,
                    inspect: "",
                    notice: if next_f { "FOCUS ON: 1-tile micro-dodge + 16-dmg laser beam." } else { "FOCUS OFF: 2-tile speed + 3-column spread shot." },
                    command_log: append_shmup_log(st.command_log, "focus"),
                }
            }
        }
        ["reset"] | ["restart"] => init(st.seed)
        ["seed", arg_s] => match parse_shmup_u64(arg_s) {
            Ok(s_val) => init(normalize_shmup_seed(s_val))
            Err(_) => { ..st, notice: "ERROR: seed requires a non-negative integer." }
        }
        ["records"] => { ..st, inspect: if st.inspect == "records" { "" } else { "records" }, notice: "Toggled JSON records." }
        ["help"] | ["?"] => { ..st, inspect: if st.inspect == "help" { "" } else { "help" }, notice: "Toggled shmup controls & legend." }
        ["back"] | ["radar"] => { ..st, inspect: "", notice: "Returned to starfield." }
        _ => { ..st, notice: "ERROR: unknown command '${low_c}'. Try up, down, left, right, focus, bomb." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |st, raw_cmd| update(st, 1, raw_cmd)

clip_shmup_line : Str -> Str
clip_shmup_line = |line_s| {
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

cell_symbol : Model, U64, U64 -> Str
cell_symbol = |st, cx, cy| {
    cx_i = U64.to_i64_wrap(cx)
    cy_i = U64.to_i64_wrap(cy)
    if cx == st.px and cy == st.py {
        if st.focused { "A" } else { "^" }
    } else if List.any(st.enemies, |en| en.ex == cx and en.ey == cy and en.kind == "boss") {
        "B"
    } else if List.any(st.enemies, |en| en.ex == cx and en.ey == cy) {
        "V"
    } else if List.any(st.bullets, |bul| bul.bx == cx_i and bul.by == cy_i) {
        "*"
    } else if st.focused and cx == st.px and cy < st.py {
        "|"
    } else {
        "."
    }
}

render_shmup_row : Model, U64 -> Str
render_shmup_row = |st, row_y| {
    cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    row_str = Str.join_with(List.map(cols, |cx| cell_symbol(st, cx, row_y)), "")
    hud = match row_y {
        0 => "Wave   : ${st.wave.to_str()}/4 (${st.outcome})"
        1 => "Score  : ${st.score.to_str()}"
        2 => "Lives  : ${st.lives.to_str()}  Bombs: ${st.bombs.to_str()}"
        3 => "Mode   : ${if st.focused { "FOCUS (1t laser)" } else { "NORMAL (2t spread)" }}"
        4 => "Grazes : ${st.grazes.to_str()} (20=+1 bomb)"
        5 => "Kills  : ${st.enemies_destroyed.to_str()}  Active: ${List.len(st.enemies).to_str()}"
        6 => "BossHP : ${boss_hp_in(st.enemies).to_str()}"
        7 => "Bullets: ${List.len(st.bullets).to_str()}"
        8 => "Pos    : (${st.px.to_str()},${st.py.to_str()})  Tick: ${st.ticks.to_str()}"
        9 => "Legend : ^/A=Ship V=Foe B=Boss *=Shot"
        _ => "Shield : ${st.invuln.to_str()}t"
    }
    "|${row_str}|  ${hud}"
}

view_starfield : Model -> Str
view_starfield = |st| {
    hdr = "=== STARFALL BARRAGE === Seed ${st.seed.to_str()} | Wave ${st.wave.to_str()}/4 | ${st.outcome}"
    rows = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], |ry| render_shmup_row(st, ry))
    foot = [
        "> ${st.notice}",
        "Buttons: [up] [down] [left] [right] [focus] [bomb] [wait] [reset] [help]",
    ]
    Str.join_with(List.map(List.concat([hdr], List.concat(rows, foot)), clip_shmup_line), "\n")
}

view_shmup_help : Model -> Str
view_shmup_help = |st| {
    lines = [
        "=== STARFALL BARRAGE: DANMAKU SHMUP HELP ===",
        "Survive 3 enemy waves and destroy the Wave 4 Dreadnought Boss!",
        "up/w, down/s, left/a, right/d: move + auto-fire | wait/.: hold + fire",
        "focus/f: toggle 1-tile micro-dodge & 16-dmg center laser (vs spread)",
        "bomb/b/space: clear ALL bullets (+25 each) & deal 24 dmg to all foes",
        "Graze adjacent bullets (*) for +45 pts; every 20 grazes grants +1 bomb.",
        "> ${st.notice}",
        "Buttons: [back] [records] [reset]",
    ]
    Str.join_with(List.map(lines, clip_shmup_line), "\n")
}

view : Model -> Str
view = |st| {
    if st.inspect == "records" {
        records(st)
    } else if st.inspect == "help" {
        view_shmup_help(st)
    } else {
        view_starfield(st)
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
    eligible = st.over and (st.outcome == "cleared" or st.outcome == "defeated")
    bhp = boss_hp_in(st.enemies)
    summary_s = "Starfall Barrage wave ${st.wave.to_str()}/4, score ${st.score.to_str()}, grazes ${st.grazes.to_str()}, kills ${st.enemies_destroyed.to_str()} (${st.outcome})"
    app_res = RocJson.Object([
        { key: "app_id", value: RocJson.String("starfall-barrage") },
        { key: "result_kind", value: RocJson.String("score") },
        { key: "players", value: RocJson.Array([RocJson.String("pilot")]) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
        { key: "wave", value: RocJson.Number(st.wave.to_str()) },
        { key: "boss_hp", value: RocJson.Number(bhp.to_str()) },
        { key: "grazes", value: RocJson.Number(st.grazes.to_str()) },
        { key: "enemies_destroyed", value: RocJson.Number(st.enemies_destroyed.to_str()) },
        { key: "bombs_used", value: RocJson.Number(st.bombs_used.to_str()) },
        { key: "lives_left", value: RocJson.Number(st.lives.to_str()) },
        { key: "summary", value: RocJson.String(summary_s) },
    ])
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String("starfall-barrage") },
        { key: "seed", value: RocJson.Number(st.seed.to_str()) },
        { key: "wave", value: RocJson.Number(st.wave.to_str()) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "grazes", value: RocJson.Number(st.grazes.to_str()) },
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
    "SB1:${st.base_seed.to_str()}:${cnt.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw_snap| {
    match Str.split_on(raw_snap, ":") {
        ["SB1", s_p, c_p, tape_p] => match (parse_shmup_u64(s_p), parse_shmup_u64(c_p)) {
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

# --- Tests ---

expect {
    m0 = init(12)
    m0.px == 7 and m0.py == 9 and m0.lives == 3 and m0.bombs == 2 and m0.wave == 1 and !m0.over
}

expect {
    # Focus toggle changes movement step from 2 to 1
    m_norm = update(init(0), 1, "left")
    m_foc = update(update(init(0), 1, "focus"), 1, "left")
    m_norm.px == 5 and m_foc.px == 6 and m_foc.focused
}

expect {
    # Starbomb clears enemy bullets and damages all enemies
    m1 = update(update(init(0), 1, "wait"), 1, "wait")
    m2 = update(m1, 1, "bomb")
    List.len(m1.bullets) > 0 and List.len(m2.bullets) == 0 and m2.bombs == 1 and m2.bombs_used == 1
}

expect {
    # Adjacent bullet awards graze bonus without losing a life
    m_gr = { ..init(0), px: 7, py: 9, bullets: [{ bx: 6, by: 8, vx: 0, vy: 1 }] }
    m_after = update(m_gr, 1, "wait")
    m_after.grazes >= 1 and m_after.lives == 3 and m_after.score > 0
}

expect {
    # Destroying Wave 4 boss clears the sortie and emits leaderboard_eligible true
    m_boss = { ..init(0), wave: 4, focused: Bool.True, px: 7, py: 9, enemies: [{ ex: 7, ey: 1, hp: 14, kind: "boss" }] }
    m_win = update(m_boss, 1, "wait")
    rec_s = records(m_win)
    m_win.over
    and m_win.outcome == "cleared"
    and m_win.score >= 3500
    and Str.contains(rec_s, "\"outcome\":\"cleared\"")
    and Str.contains(rec_s, "\"leaderboard_eligible\":true")
}

expect {
    # Snapshot and restore round-trip deterministically
    m_mid = List.fold(["focus", "left", "wait", "bomb", "right"], init(44), |acc_st, cmd_s| update(acc_st, 1, cmd_s))
    restored = restore(snapshot(m_mid))
    records(restored) == records(m_mid) and restored.score == m_mid.score
}

expect {
    # Escape-free view and <= 78 columns
    v_s = view(update(init(5), 1, "wait"))
    !List.any(Str.to_utf8(v_s), |ch_b| ch_b == 27)
    and List.all(Str.split_on(v_s, "\n"), |row_s| List.len(Str.to_utf8(row_s)) <= 78)
}
