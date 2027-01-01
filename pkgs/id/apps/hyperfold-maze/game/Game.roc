import lib.RocJson
import lib.RocNum
import lib.RocText

## Hyperfold Maze — 4D non-Euclidean spatial puzzle across 5 chambers.
## Shift between 4 parallel W-slices (W=0..3) to bypass phase-locked walls
## (0,1,2,3), step into Fold Portals (P) that mirror X -> 8-X and shift W+2,
## trigger harmonic switches (+) to open cross-slice gates (=), and reach
## each chamber's Exit Beacon (E) on its target W-slice under par moves.

UndoFrame : {
    px : U64,
    py : U64,
    pw : U64,
    gate_open : Bool,
}

ChamberDef : {
    title : Str,
    spawn_x : U64,
    spawn_y : U64,
    start_w : U64,
    goal_w : U64,
    par : U64,
    rows : List(Str),
}

Model : {
    seed : U64,
    base_seed : U64,
    level_idx : U64,
    levels_cleared : U64,
    px : U64,
    py : U64,
    pw : U64,
    gate_open : Bool,
    level_moves : U64,
    total_moves : U64,
    total_par : U64,
    w_flips : U64,
    portals_used : U64,
    undos_used : U64,
    undo_stack : List(UndoFrame),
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
cfg_grid_w = 9

cfg_grid_h : U64
cfg_grid_h = 5

cfg_levels_total : U64
cfg_levels_total = 5

cfg_max_log : U64
cfg_max_log = 2048

normalize_maze_seed : U64 -> U64
normalize_maze_seed = |raw_v| raw_v % cfg_seed_mod

chamber_for : U64, U64 -> ChamberDef
chamber_for = |lvl_i, maze_seed| {
    # Seed deterministically rotates W-slice phase offset (0..3) while keeping layouts identical
    w_shift = maze_seed % 4
    match lvl_i {
        0 => {
            title: "Tesseract Entry",
            spawn_x: 1,
            spawn_y: 2,
            start_w: (0 + w_shift) % 4,
            goal_w: (1 + w_shift) % 4,
            par: 8,
            rows: [
                "#########",
                "#...0...#",
                "#...0..E#",
                "#...0...#",
                "#########",
            ],
        }
        1 => {
            title: "Phase Corridor",
            spawn_x: 1,
            spawn_y: 2,
            start_w: (0 + w_shift) % 4,
            goal_w: (2 + w_shift) % 4,
            par: 9,
            rows: [
                "#########",
                "#..0.1..#",
                "#..0.1.E#",
                "#..0.1..#",
                "#########",
            ],
        }
        2 => {
            title: "Mirror Fold",
            spawn_x: 1,
            spawn_y: 2,
            start_w: (0 + w_shift) % 4,
            goal_w: (2 + w_shift) % 4,
            par: 6,
            rows: [
                "#########",
                "#...#...#",
                "#.P.#..E#",
                "#...#...#",
                "#########",
            ],
        }
        3 => {
            title: "Harmonic Lock",
            spawn_x: 1,
            spawn_y: 2,
            start_w: (0 + w_shift) % 4,
            goal_w: (3 + w_shift) % 4,
            par: 12,
            rows: [
                "#########",
                "#.+.#...#",
                "#...=..E#",
                "#...#...#",
                "#########",
            ],
        }
        _ => {
            title: "Hyperfold Nexus",
            spawn_x: 1,
            spawn_y: 2,
            start_w: (0 + w_shift) % 4,
            goal_w: (3 + w_shift) % 4,
            par: 11,
            rows: [
                "#########",
                "#.+.#...#",
                "#.P.#.=E#",
                "#...#...#",
                "#########",
            ],
        }
    }
}

tile_byte_at : ChamberDef, U64, U64 -> U8
tile_byte_at = |ch_def, cx, cy| {
    if cx >= cfg_grid_w or cy >= cfg_grid_h {
        35 # '#'
    } else {
        match List.get(ch_def.rows, cy) {
            Err(_) => 35
            Ok(row_str) => List.get(Str.to_utf8(row_str), cx) ?? 35
        }
    }
}

is_blocked_tile : U8, U64, U64, Bool -> Bool
is_blocked_tile = |tile_b, cur_w, maze_seed, is_open| {
    w_shift = maze_seed % 4
    if tile_b == 35 {
        # '#' solid hyper-wall
        Bool.True
    } else if tile_b == 61 {
        # '=' harmonic gate
        !is_open
    } else if tile_b >= 48 and tile_b <= 51 {
        # '0'..'3' phase-locked wall solid only in its shifted W-slice
        digit_w = U8.to_u64(tile_b - 48)
        solid_w = (digit_w + w_shift) % 4
        cur_w == solid_w
    } else {
        Bool.False
    }
}

total_campaign_par : U64 -> U64
total_campaign_par = |maze_seed| {
    List.fold([0, 1, 2, 3, 4], 0, |acc_p, idx_l| acc_p + chamber_for(idx_l, maze_seed).par)
}

compute_maze_score : U64, U64, U64, U64, U64, Str -> U64
compute_maze_score = |clrd, mv_cnt, par_sum, p_used, u_used, run_out| {
    base_pts = clrd * 400 + p_used * 80
    par_bonus = if run_out == "completed" {
        under_par = RocNum.sub_floor(par_sum + 20, mv_cnt)
        1000 + under_par * 40
    } else {
        0
    }
    RocNum.sub_floor(base_pts + par_bonus, u_used * 35)
}

init : U64 -> Model
init = |raw_seed| {
    clean_s = normalize_maze_seed(raw_seed)
    c0 = chamber_for(0, clean_s)
    {
        seed: clean_s,
        base_seed: clean_s,
        level_idx: 0,
        levels_cleared: 0,
        px: c0.spawn_x,
        py: c0.spawn_y,
        pw: c0.start_w,
        gate_open: Bool.False,
        level_moves: 0,
        total_moves: 0,
        total_par: total_campaign_par(clean_s),
        w_flips: 0,
        portals_used: 0,
        undos_used: 0,
        undo_stack: [],
        score: 0,
        over: Bool.False,
        outcome: "in_progress",
        inspect: "",
        notice: "Chamber 1/5 ${c0.title}: reach E on W=${c0.goal_w.to_str()}. Use fold/unfold to shift 4D slices!",
        command_log: [],
    }
}

stdio_init : U64 -> Model
stdio_init = init

append_maze_log : List(Str), Str -> List(Str)
append_maze_log = |entries, item_s| {
    if List.len(entries) >= cfg_max_log { entries } else { List.append(entries, item_s) }
}

finish_step : Model, U64, U64, U64, Bool, Bool, Bool, Str -> Model
finish_step = |st, next_x, next_y, next_w, next_gate, did_flip, did_portal, canon_cmd| {
    ch_def = chamber_for(st.level_idx, st.seed)
    step_tile = tile_byte_at(ch_def, next_x, next_y)
    next_lm = st.level_moves + 1
    next_tm = st.total_moves + 1
    next_flips = if did_flip { st.w_flips + 1 } else { st.w_flips }
    next_portals = if did_portal { st.portals_used + 1 } else { st.portals_used }
    prev_frame : UndoFrame
    prev_frame = { px: st.px, py: st.py, pw: st.pw, gate_open: st.gate_open }
    next_stack = List.append(st.undo_stack, prev_frame)

    at_exit = step_tile == 69 and next_w == ch_def.goal_w
    if at_exit {
        new_cleared = st.levels_cleared + 1
        all_done = new_cleared >= cfg_levels_total
        if all_done {
            final_score = compute_maze_score(new_cleared, next_tm, st.total_par, next_portals, st.undos_used, "completed")
            {
                ..st,
                levels_cleared: new_cleared,
                px: next_x,
                py: next_y,
                pw: next_w,
                gate_open: next_gate,
                level_moves: next_lm,
                total_moves: next_tm,
                w_flips: next_flips,
                portals_used: next_portals,
                undo_stack: [],
                score: final_score,
                over: Bool.True,
                outcome: "completed",
                inspect: "",
                notice: "HYPERCUBE SOLVED! All 5 chambers cleared in ${next_tm.to_str()} moves (par ${st.total_par.to_str()}). Score ${final_score.to_str()}!",
                command_log: append_maze_log(st.command_log, canon_cmd),
            }
        } else {
            next_lvl = st.level_idx + 1
            nxt_ch = chamber_for(next_lvl, st.seed)
            mid_score = compute_maze_score(new_cleared, next_tm, st.total_par, next_portals, st.undos_used, "in_progress")
            {
                ..st,
                level_idx: next_lvl,
                levels_cleared: new_cleared,
                px: nxt_ch.spawn_x,
                py: nxt_ch.spawn_y,
                pw: nxt_ch.start_w,
                gate_open: Bool.False,
                level_moves: 0,
                total_moves: next_tm,
                w_flips: next_flips,
                portals_used: next_portals,
                undo_stack: [],
                score: mid_score,
                inspect: "",
                notice: "Cleared ${ch_def.title} in ${next_lm.to_str()}m (par ${ch_def.par.to_str()})! Chamber ${(next_lvl + 1).to_str()}/5: ${nxt_ch.title} (goal W=${nxt_ch.goal_w.to_str()}).",
                command_log: append_maze_log(st.command_log, canon_cmd),
            }
        }
    } else {
        live_score = compute_maze_score(st.levels_cleared, next_tm, st.total_par, next_portals, st.undos_used, "in_progress")
        step_msg = if did_portal {
            "NON-EUCLIDEAN FOLD! Mirrored to (${next_x.to_str()},${next_y.to_str()}) on W=${next_w.to_str()}!"
        } else if next_gate != st.gate_open {
            "HARMONIC SWITCH! Cross-slice gates (=) are now ${if next_gate { "OPEN" } else { "CLOSED" }}."
        } else if step_tile == 69 and next_w != ch_def.goal_w {
            "At Exit Beacon (E), but need W=${ch_def.goal_w.to_str()} (currently W=${next_w.to_str()})! Fold to align."
        } else if did_flip {
            "Shifted to 4D slice W=${next_w.to_str()} (goal W=${ch_def.goal_w.to_str()})."
        } else {
            "Moved to (${next_x.to_str()},${next_y.to_str()}) on W=${next_w.to_str()} | Move ${next_lm.to_str()}/${ch_def.par.to_str()}"
        }
        {
            ..st,
            px: next_x,
            py: next_y,
            pw: next_w,
            gate_open: next_gate,
            level_moves: next_lm,
            total_moves: next_tm,
            w_flips: next_flips,
            portals_used: next_portals,
            undo_stack: next_stack,
            score: live_score,
            inspect: "",
            notice: step_msg,
            command_log: append_maze_log(st.command_log, canon_cmd),
        }
    }
}

try_move : Model, I64, I64, Str -> Model
try_move = |st, dx_i, dy_i, canon_cmd| {
    if st.over {
        { ..st, notice: "Run ended (${st.outcome}). Use [reset] or [seed <n>]." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command log full. Use [reset]." }
    } else {
        nx_i = U64.to_i64_wrap(st.px) + dx_i
        ny_i = U64.to_i64_wrap(st.py) + dy_i
        if nx_i < 0 or nx_i >= U64.to_i64_wrap(cfg_grid_w) or ny_i < 0 or ny_i >= U64.to_i64_wrap(cfg_grid_h) {
            { ..st, notice: "Blocked by chamber perimeter." }
        } else {
            nx_u = I64.to_u64_wrap(nx_i)
            ny_u = I64.to_u64_wrap(ny_i)
            ch_def = chamber_for(st.level_idx, st.seed)
            t_byte = tile_byte_at(ch_def, nx_u, ny_u)
            if is_blocked_tile(t_byte, st.pw, st.seed, st.gate_open) {
                { ..st, notice: "Blocked on W=${st.pw.to_str()}! Try [fold]/[unfold] or toggle switch (+)." }
            } else if t_byte == 80 {
                # 'P' non-Euclidean fold portal: mirror x -> 8 - x and shift W by +2
                mirror_x = (cfg_grid_w - 1) - nx_u
                mirror_w = (st.pw + 2) % 4
                dest_b = tile_byte_at(ch_def, mirror_x, ny_u)
                if is_blocked_tile(dest_b, mirror_w, st.seed, st.gate_open) {
                    { ..st, notice: "Fold portal exit (${mirror_x.to_str()},${ny_u.to_str()} W=${mirror_w.to_str()}) is blocked!" }
                } else {
                    finish_step(st, mirror_x, ny_u, mirror_w, st.gate_open, Bool.False, Bool.True, canon_cmd)
                }
            } else if t_byte == 43 {
                # '+' harmonic switch toggles gate_open
                finish_step(st, nx_u, ny_u, st.pw, !st.gate_open, Bool.False, Bool.False, canon_cmd)
            } else {
                finish_step(st, nx_u, ny_u, st.pw, st.gate_open, Bool.False, Bool.False, canon_cmd)
            }
        }
    }
}

try_fold : Model, U64, Str -> Model
try_fold = |st, delta_w, canon_cmd| {
    if st.over {
        { ..st, notice: "Run ended (${st.outcome}). Use [reset]." }
    } else if List.len(st.command_log) >= cfg_max_log {
        { ..st, notice: "ERROR: command log full. Use [reset]." }
    } else {
        target_w = (st.pw + delta_w) % 4
        ch_def = chamber_for(st.level_idx, st.seed)
        t_byte = tile_byte_at(ch_def, st.px, st.py)
        if is_blocked_tile(t_byte, target_w, st.seed, st.gate_open) {
            { ..st, notice: "Cannot shift into W=${target_w.to_str()}: solid phase wall occupies (${st.px.to_str()},${st.py.to_str()})." }
        } else {
            finish_step(st, st.px, st.py, target_w, st.gate_open, Bool.True, Bool.False, canon_cmd)
        }
    }
}

do_undo : Model -> Model
do_undo = |st| {
    if st.over {
        { ..st, notice: "Cannot undo after completion. Use [reset]." }
    } else {
        stack_len = List.len(st.undo_stack)
        if stack_len == 0 {
            { ..st, notice: "Nothing to undo in this chamber." }
        } else {
            prev_f = List.get(st.undo_stack, stack_len - 1) ?? { px: st.px, py: st.py, pw: st.pw, gate_open: st.gate_open }
            trimmed = List.take_first(st.undo_stack, stack_len - 1)
            next_undos = st.undos_used + 1
            live_score = compute_maze_score(st.levels_cleared, st.total_moves, st.total_par, st.portals_used, next_undos, "in_progress")
            {
                ..st,
                px: prev_f.px,
                py: prev_f.py,
                pw: prev_f.pw,
                gate_open: prev_f.gate_open,
                level_moves: RocNum.sub_floor(st.level_moves, 1),
                undos_used: next_undos,
                undo_stack: trimmed,
                score: live_score,
                inspect: "",
                notice: "Undid step -> (${prev_f.px.to_str()},${prev_f.py.to_str()}) W=${prev_f.pw.to_str()}.",
                command_log: append_maze_log(st.command_log, "undo"),
            }
        }
    }
}

parse_maze_u64 : Str -> Try(U64, [BadInt])
parse_maze_u64 = |raw_s| {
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
        [] => { ..st, notice: "ERROR: empty command. Try north, south, west, east, fold, unfold, undo." }
        ["north"] | ["w"] | ["up"] => try_move(st, 0, -1, "north")
        ["south"] | ["s"] | ["down"] => try_move(st, 0, 1, "south")
        ["west"] | ["a"] | ["left"] => try_move(st, -1, 0, "west")
        ["east"] | ["d"] | ["right"] => try_move(st, 1, 0, "east")
        ["fold"] | ["q"] | ["w+"] => try_fold(st, 1, "fold")
        ["unfold"] | ["e"] | ["w-"] => try_fold(st, 3, "unfold")
        ["undo"] | ["z"] => do_undo(st)
        ["retire"] | ["quit"] => {
            if st.over {
                { ..st, notice: "Run already finished." }
            } else {
                r_score = compute_maze_score(st.levels_cleared, st.total_moves, st.total_par, st.portals_used, st.undos_used, "retired")
                {
                    ..st,
                    over: Bool.True,
                    outcome: "retired",
                    score: r_score,
                    inspect: "",
                    notice: "Retired after ${st.levels_cleared.to_str()}/5 chambers (${st.total_moves.to_str()} moves).",
                    command_log: append_maze_log(st.command_log, "retire"),
                }
            }
        }
        ["reset"] | ["restart"] => init(st.seed)
        ["seed", arg_s] => match parse_maze_u64(arg_s) {
            Ok(s_val) => init(normalize_maze_seed(s_val))
            Err(_) => { ..st, notice: "ERROR: seed requires a non-negative integer." }
        }
        ["records"] => { ..st, inspect: if st.inspect == "records" { "" } else { "records" }, notice: "Toggled JSON records." }
        ["help"] | ["?"] => { ..st, inspect: if st.inspect == "help" { "" } else { "help" }, notice: "Toggled 4D maze help." }
        ["back"] | ["maze"] => { ..st, inspect: "", notice: "Returned to chamber view." }
        _ => { ..st, notice: "ERROR: unknown command '${low_c}'. Try north, south, west, east, fold, unfold, undo." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |st, raw_cmd| update(st, 1, raw_cmd)

clip_maze_line : Str -> Str
clip_maze_line = |line_s| {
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

render_maze_cell : Model, ChamberDef, U64, U64 -> Str
render_maze_cell = |st, ch_def, cx, cy| {
    if cx == st.px and cy == st.py {
        "@"
    } else {
        tb = tile_byte_at(ch_def, cx, cy)
        if tb == 35 {
            "#"
        } else if tb == 80 {
            "P"
        } else if tb == 43 {
            "+"
        } else if tb == 61 {
            if st.gate_open { ":" } else { "=" }
        } else if tb == 69 {
            if st.pw == ch_def.goal_w { "E" } else { "e" }
        } else if tb >= 48 and tb <= 51 {
            if is_blocked_tile(tb, st.pw, st.seed, st.gate_open) { "X" } else { "." }
        } else {
            "."
        }
    }
}

render_maze_row : Model, ChamberDef, U64 -> Str
render_maze_row = |st, ch_def, row_y| {
    cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |cx| render_maze_cell(st, ch_def, cx, row_y))
    grid_s = Str.join_with(cells, " ")
    hud_s = match row_y {
        0 => "Chamber: ${(st.level_idx + 1).to_str()}/5 ${ch_def.title}"
        1 => "4D W   : W=${st.pw.to_str()}  (Goal Exit W=${ch_def.goal_w.to_str()})"
        2 => "Moves  : ${st.level_moves.to_str()}/${ch_def.par.to_str()} par (Total ${st.total_moves.to_str()})"
        3 => "Gate   : ${if st.gate_open { "OPEN (:)" } else { "LOCKED (=)" }}  Flips:${st.w_flips.to_str()} Portals:${st.portals_used.to_str()}"
        _ => "Score  : ${st.score.to_str()}  Undos:${st.undos_used.to_str()}  Cleared:${st.levels_cleared.to_str()}/5"
    }
    "${grid_s}   | ${hud_s}"
}

view_chamber : Model -> Str
view_chamber = |st| {
    ch_def = chamber_for(st.level_idx, st.seed)
    hdr = "=== HYPERFOLD MAZE === Seed ${st.seed.to_str()} | W=${st.pw.to_str()} -> Goal W=${ch_def.goal_w.to_str()} | ${st.outcome}"
    rows = List.map([0, 1, 2, 3, 4], |ry| render_maze_row(st, ch_def, ry))
    foot = [
        "Legend: @=You X=PhaseWall(this W) P=FoldPortal +=Switch =/:=Gate E/e=Exit",
        "> ${st.notice}",
        "Buttons: [north] [south] [west] [east] [fold] [unfold] [undo] [reset] [help]",
    ]
    Str.join_with(List.map(List.concat([hdr], List.concat(rows, foot)), clip_maze_line), "\n")
}

view_maze_help : Model -> Str
view_maze_help = |st| {
    lines = [
        "=== HYPERFOLD MAZE: 4D NON-EUCLIDEAN HELP ===",
        "Solve 5 hypercube chambers by shifting between W-slices (0, 1, 2, 3).",
        "Move: north/w, south/s, west/a, east/d | undo/z: step back",
        "4D Shift: fold/q (W+1 mod 4) | unfold/e (W-1 mod 4)",
        "X = Phase wall solid ONLY in current W-slice; fold to phase through!",
        "P = Non-Euclidean Fold Portal (mirrors X -> 8-X and shifts W+2)!",
        "+ = Harmonic switch toggling = gates across all slices | E = Exit (at goal W)",
        "> ${st.notice}",
        "Buttons: [back] [records] [reset]",
    ]
    Str.join_with(List.map(lines, clip_maze_line), "\n")
}

view : Model -> Str
view = |st| {
    if st.inspect == "records" {
        records(st)
    } else if st.inspect == "help" {
        view_maze_help(st)
    } else {
        view_chamber(st)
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
    eligible = st.outcome == "completed"
    summary_s = "Hyperfold Maze ${st.levels_cleared.to_str()}/5 chambers in ${st.total_moves.to_str()} moves (par ${st.total_par.to_str()}), flips ${st.w_flips.to_str()}, portals ${st.portals_used.to_str()} (${st.outcome})"
    app_res = RocJson.Object([
        { key: "app_id", value: RocJson.String("hyperfold-maze") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("explorer")]) },
        { key: "outcome", value: RocJson.String(st.outcome) },
        { key: "score", value: RocJson.Number(st.score.to_str()) },
        { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
        { key: "levels_cleared", value: RocJson.Number(st.levels_cleared.to_str()) },
        { key: "levels_total", value: RocJson.Number(cfg_levels_total.to_str()) },
        { key: "moves", value: RocJson.Number(st.total_moves.to_str()) },
        { key: "par_moves", value: RocJson.Number(st.total_par.to_str()) },
        { key: "w_flips", value: RocJson.Number(st.w_flips.to_str()) },
        { key: "portals_used", value: RocJson.Number(st.portals_used.to_str()) },
        { key: "undos_used", value: RocJson.Number(st.undos_used.to_str()) },
        { key: "summary", value: RocJson.String(summary_s) },
    ])
    doc = RocJson.Object([
        { key: "app_id", value: RocJson.String("hyperfold-maze") },
        { key: "seed", value: RocJson.Number(st.seed.to_str()) },
        { key: "levels_cleared", value: RocJson.Number(st.levels_cleared.to_str()) },
        { key: "moves", value: RocJson.Number(st.total_moves.to_str()) },
        { key: "par_moves", value: RocJson.Number(st.total_par.to_str()) },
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
    "HM1:${st.base_seed.to_str()}:${cnt.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw_snap| {
    match Str.split_on(raw_snap, ":") {
        ["HM1", s_p, c_p, tape_p] => match (parse_maze_u64(s_p), parse_maze_u64(c_p)) {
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

run_maze : Model, List(Str) -> Model
run_maze = |start_st, seq_cmds| List.fold(seq_cmds, start_st, |acc_st, one_cmd| update(acc_st, 1, one_cmd))

# --- Tests ---

expect {
    m0 = init(0)
    m0.level_idx == 0 and m0.px == 1 and m0.py == 2 and m0.pw == 0 and !m0.over
}

expect {
    # Phase wall '0' blocks movement on W=0, but folding to W=1 lets player pass cleanly
    m_blk = run_maze(init(0), ["east", "east", "east"])
    m_pass = run_maze(init(0), ["fold", "east", "east", "east"])
    m_blk.px == 3 and m_pass.px == 4 and m_pass.w_flips == 1
}

expect {
    # Undo restores exact coordinates, W-slice, and increments undos_used
    m1 = run_maze(init(0), ["east", "fold", "undo"])
    m1.px == 2 and m1.pw == 0 and m1.undos_used == 1
}

expect {
    # Full 5-chamber verified walkthrough solves the entire hypercube and emits leaderboard_eligible true
    c1 = ["fold", "east", "east", "east", "east", "east", "east"]
    c2 = ["fold", "fold", "east", "east", "east", "east", "east", "east"]
    c3 = ["east", "east"] # (1,2)->east->P(2,2) mirrors to (6,2) W=2 -> east -> E(7,2) W=2!
    c4 = ["north", "east", "south", "east", "east", "east", "east", "east", "unfold"] # hits + at (2,1), opens =, moves to (7,2), unfolds to W=3!
    c5 = ["north", "east", "south", "east", "fold"] # hits + at (2,1), south to P(2,2) mirrors to (6,2) W=2 -> east to E(7,2) W=2 -> fold to W=3!
    m_all = run_maze(init(0), List.concat(c1, List.concat(c2, List.concat(c3, List.concat(c4, c5)))))
    rec_s = records(m_all)
    m_all.over
    and m_all.outcome == "completed"
    and m_all.levels_cleared == 5
    and m_all.portals_used == 2
    and m_all.score >= 2500
    and Str.contains(rec_s, "\"result_kind\":\"completion\"")
    and Str.contains(rec_s, "\"leaderboard_eligible\":true")
}

expect {
    # Snapshot and restore round-trip deterministically
    m_mid = run_maze(init(4), ["fold", "east", "east", "undo"])
    restored = restore(snapshot(m_mid))
    records(restored) == records(m_mid) and restored.pw == m_mid.pw
}

expect {
    # Escape-free view and <= 78 columns
    v_s = view(init(0))
    !List.any(Str.to_utf8(v_s), |ch_b| ch_b == 27)
    and List.all(Str.split_on(v_s, "\n"), |row_s| List.len(Str.to_utf8(row_s)) <= 78)
}
