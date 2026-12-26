import lib.RocNum
import lib.RocText
import replay.Overlay
import roguelike.RunHistory

## Core Arena — Programmable Bot-Wars & Network Intrusion Arena.
##
## Features a compact deterministic tick VM (`MOVE`, `SCAN`, `FIRE`, `SHIELD`,
## `HACK`, `NOP`, `IF_SEEN <op>`), custom script editor with shareable text and
## ID-graph export, 5 progressive AI rival tiers (1–3 bots each), simultaneous
## multi-bot battle replay via `id-replay-overlay`, persistent match history
## via `id-roguelike`, and lossless `snapshot`/`restore` round-tripping.

Dir : [N, E, S, W]

BaseOp : [
    Move(Dir),
    Scan,
    Fire(Dir),
    Shield,
    Hack,
    Nop,
]

Op : [
    Base(BaseOp),
    IfSeen(BaseOp),
]

Relay : {
    id : Str,
    x : U64,
    y : U64,
    owner : Str,
}

Bot : {
    id : Str,
    name : Str,
    team : Str,
    glyph : Str,
    x : U64,
    y : U64,
    hp : U64,
    max_hp : U64,
    shield : U64,
    pc : U64,
    seen : Bool,
    seen_dir : Dir,
    script : List(Op),
    last_action : Str,
    last_hit_by : Str,
    death_tick : U64,
    frames : List(Overlay.Frame),
}

Projectile : {
    x : U64,
    y : U64,
    dir : Dir,
    owner_id : Str,
    team : Str,
}

ViewMode : [Arena, Replay, History]

Model : {
    seed : U64,
    rival_tier : U64,
    unlocked_tier : U64,
    endless_level : U64,
    forfeits : U64,
    hints_used : U64,
    ticks : U64,
    match_num : U64,
    phase : Str,
    player_script : List(Op),
    bots : List(Bot),
    relays : List(Relay),
    projectiles : List(Projectile),
    p1_control : U64,
    rival_control : U64,
    committed : Bool,
    overlay : Overlay.Timeline,
    playhead_tick : U64,
    history : RunHistory.Ledger,
    best_clear_ticks : U64,
    view_mode : ViewMode,
    notice : Str,
    log : List(Str),
    show_records : Bool,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    line = trim_ascii(raw)
    if to_lower_ascii(line) == "tick" {
        m
    } else if Str.is_empty(line) or has_pipe(line) {
        apply_command(m, line)
    } else if to_lower_ascii(line) == "wipe" {
        init(m.seed)
    } else {
        next = apply_command(m, line)
        if next == m {
            m
        } else {
            { ..next, log: List.append(m.log, line), show_records: Bool.False }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, raw| {
    line = trim_ascii(raw)
    if to_lower_ascii(line) == "records" {
        { ..m, show_records: Bool.True }
    } else {
        update(m, 1, raw)
    }
}

stdio_view : Model -> Str
stdio_view = |m|
    if m.show_records {
        records(m)
    } else {
        view(m)
    }

# ---------------------------------------------------------------------------
# Overlay & JSON / graph record serialization
# ---------------------------------------------------------------------------

active_overlay : Model -> Overlay.Timeline
active_overlay = |m| {
    if m.committed or m.ticks == 0 {
        m.overlay
    } else {
        live_attempts = bots_to_overlay_attempts(m, m.match_num, m.phase)
        List.fold(live_attempts, m.overlay, |ovl, att| Overlay.add_attempt(ovl, att))
    }
}

program_graph_line : Model -> Str
program_graph_line = |m| {
    label = "core-arena.script/v1:p1:t${U64.to_str(m.rival_tier)}"
    body = script_to_str(m.player_script)
    "{\"op\":\"document\",\"format\":\"text\",\"label\":${quote_json(label)},\"text\":${quote_json(body)}}"
}

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    RocText.text_of(List.append(escaped, 34))
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

records : Model -> Str
records = |m| {
    pts = score(m)
    pts_s = U64.to_str(pts)
    ovl = active_overlay(m)
    stats = RunHistory.compute_stats(m.history)
    summary = "Core Arena ${m.phase}, tier ${U64.to_str(m.rival_tier)} (${rival_tier_name(m.rival_tier)}), ${pts_s} pts, ${U64.to_str(m.ticks)} ticks"
    app_result = Str.join_with([
        "{\"app_id\":\"core-arena\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts_s}",
        "\"outcome\":${quote_json(m.phase)}",
        "\"summary\":${quote_json(summary)}}",
    ], ",")
    history_json = Str.join_with([
        "{\"best_clear_ticks\":${U64.to_str(m.best_clear_ticks)}",
        "\"stats\":${RunHistory.encode_stats_json(stats)}",
        "\"ledger\":${RunHistory.encode_ledger_json(m.history)}}",
    ], ",")
    Str.join_with([
        "{\"humans\":1",
        "\"seat\":1",
        "\"cpu\":false",
        "\"seed\":${U64.to_str(m.seed)}",
        "\"rival_tier\":${U64.to_str(m.rival_tier)}",
        "\"endless_level\":${U64.to_str(m.endless_level)}",
        "\"grade\":${quote_json(grade(m))}",
        "\"hints_used\":${U64.to_str(m.hints_used)}",
        "\"forfeits\":${U64.to_str(m.forfeits)}",
        "\"phase\":${quote_json(m.phase)}",
        "\"ticks\":${U64.to_str(m.ticks)}",
        "\"score\":${pts_s}",
        "\"p1_control\":${U64.to_str(m.p1_control)}",
        "\"rival_control\":${U64.to_str(m.rival_control)}",
        "\"best_clear_ticks\":${U64.to_str(m.best_clear_ticks)}",
        "\"program\":${quote_json(script_to_str(m.player_script))}",
        "\"program_graph_line\":${program_graph_line(m)}",
        "\"app_result\":${app_result}",
        "\"overlay\":${Overlay.encode_json(ovl)}",
        "\"history\":${history_json}}",
    ], ",")
}

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# ASCII Arena, Replay & History Views
# ---------------------------------------------------------------------------

relay_at : List(Relay), U64, U64 -> Try(Relay, [None])
relay_at = |relays, x, y| {
    found = List.keep_if(relays, |r| r.x == x and r.y == y)
    match List.get(found, 0) {
        Ok(r) => Ok(r)
        Err(_) => Err(None)
    }
}

proj_at : List(Projectile), U64, U64 -> Try(Projectile, [None])
proj_at = |projs, x, y| {
    found = List.keep_if(projs, |p| p.x == x and p.y == y)
    match List.get(found, 0) {
        Ok(p) => Ok(p)
        Err(_) => Err(None)
    }
}

bot_at : List(Bot), U64, U64 -> Try(Bot, [None])
bot_at = |bots, x, y| {
    found = List.keep_if(bots, |b| b.hp > 0 and b.x == x and b.y == y)
    match List.get(found, 0) {
        Ok(b) => Ok(b)
        Err(_) => Err(None)
    }
}

cell_glyph : Model, U64, U64 -> Str
cell_glyph = |m, x, y| {
    if is_wall(x, y) {
        "#"
    } else {
        match bot_at(m.bots, x, y) {
            Ok(b) =>
                if b.team == "p1" {
                    if b.shield > 0 { "O" } else { "@" }
                } else {
                    if b.shield > 0 { "s" } else { b.glyph }
                }
            Err(_) => match proj_at(m.projectiles, x, y) {
                Ok(p) => dir_glyph(p.dir)
                Err(_) => match relay_at(m.relays, x, y) {
                    Ok(r) =>
                        if r.owner == "p1" { "+" }
                        else if r.owner == "rival" { "x" }
                        else { "*" }
                    Err(_) => "."
                }
            }
        }
    }
}

render_row : Model, U64 -> Str
render_row = |m, y| {
    xs = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    Str.join_with(List.map(xs, |x| cell_glyph(m, x, y)), "")
}

render_board : Model -> Str
render_board = |m| {
    ys = [0, 1, 2, 3, 4, 5, 6, 7, 8]
    Str.join_with(List.map(ys, |y| render_row(m, y)), "\n")
}

render_bot_line : Bot -> Str
render_bot_line = |b| {
    sh = if b.shield > 0 { " SH:${U64.to_str(b.shield)}" } else { "" }
    seen_s = if b.seen { " seen:${dir_to_str(b.seen_dir)}" } else { "" }
    "${b.name}(${b.glyph}) hp:${U64.to_str(b.hp)}/${U64.to_str(b.max_hp)} @(${U64.to_str(b.x)},${U64.to_str(b.y)}) pc:${U64.to_str(b.pc)} [${b.last_action}]${sh}${seen_s}"
}

render_replay_panel : Model -> Str
render_replay_panel = |m| {
    ovl = active_overlay(m)
    dur = Overlay.duration_ticks(ovl)
    playhead = if m.playhead_tick > dur { dur } else { m.playhead_tick }
    samples = Overlay.sample_at(ovl, playhead)
    markers = Overlay.failure_markers(ovl, playhead)
    header = "REPLAY OVERLAY  tracks:${U64.to_str(List.len(ovl.attempts))}  playhead:${U64.to_str(playhead)}/${U64.to_str(dur)}"
    sample_lines = List.map(samples, |s|
        "  ${s.label}: (${I64.to_str(s.x)},${I64.to_str(s.y)}) ${s.state} [${Overlay.status_label(s.status)}]"
    )
    marker_lines = if List.is_empty(markers) {
        ["  markers: none"]
    } else {
        List.map(markers, |mk|
            "  X t${U64.to_str(mk.tick)} ${mk.label} (${I64.to_str(mk.x)},${I64.to_str(mk.y)}) cause:${mk.cause}"
        )
    }
    Str.join_with(List.concat([header], List.concat(sample_lines, marker_lines)), "\n")
}

render_history_panel : Model -> Str
render_history_panel = |m| {
    st = RunHistory.compute_stats(m.history)
    win_pct = st.win_rate_bps / 100
    nem = if Str.is_empty(st.top_nemesis) { "none" } else { "${st.top_nemesis} (${U64.to_str(st.top_nemesis_count)})" }
    best_t = if m.best_clear_ticks == 0 { "-" } else { "${U64.to_str(m.best_clear_ticks)}t" }
    "LEDGER  runs:${U64.to_str(st.total_runs)}  W:${U64.to_str(st.wins)}  L:${U64.to_str(st.losses)}  D:${U64.to_str(st.abandoned)}  win:${U64.to_str(win_pct)}%  best:${best_t}  score:${U64.to_str(st.best_score)}  nemesis:${nem}"
}

# Feedback line: low player HP, rival nearing the control target, or the
# player nearing a control win. Empty (and omitted from view) otherwise,
# and once the match is over - then [Next] is the prompt that matters.
feedback_line : Model -> Str
feedback_line = |m| {
    if m.phase == "won" or m.phase == "lost" or m.phase == "draw" {
        ""
    } else {
        hp = player_hp(m.bots)
        near_goal = control_goal - 5
        parts0 = if List.is_empty(m.player_script) {
            ["DANGER: empty script - your bot will NOP every tick. prog add <op> or [Preset] first"]
        } else {
            []
        }
        parts1 = if hp > 0 and hp <= 3 {
            List.append(parts0, "DANGER: player bot HP ${U64.to_str(hp)}/${U64.to_str(player_max_hp)} - SHIELD or reprogram before it drops")
        } else {
            parts0
        }
        parts2 = if m.rival_control >= near_goal {
            List.append(parts1, "DANGER: rival control ${U64.to_str(m.rival_control)}/${U64.to_str(control_goal)} - capture relays (HACK) to deny the win")
        } else {
            parts1
        }
        parts3 = if m.p1_control >= near_goal and m.p1_control > m.rival_control {
            List.append(parts2, "CLOSE: your control ${U64.to_str(m.p1_control)}/${U64.to_str(control_goal)} - hold relays to win")
        } else {
            parts2
        }
        parts4 = if m.ticks >= max_ticks - 5 and m.p1_control < m.rival_control {
            List.append(parts3, "DANGER: tick ${U64.to_str(m.ticks)}/${U64.to_str(max_ticks)} and behind on control ${U64.to_str(m.p1_control)}-${U64.to_str(m.rival_control)}")
        } else {
            parts3
        }
        Str.join_with(parts4, " | ")
    }
}

view : Model -> Str
view = |m| {
    ovl = active_overlay(m)
    endless_s = if m.endless_level > 0 { "  Endless Lv${U64.to_str(m.endless_level)}" } else { "" }
    title = "CORE ARENA  T${U64.to_str(m.rival_tier)}/5 ${rival_tier_name(m.rival_tier)} (unlocked ${U64.to_str(m.unlocked_tier)}/5)${endless_s}  Tick ${U64.to_str(m.ticks)}/${U64.to_str(max_ticks)}  [${m.phase}]"
    goal_line = "GOAL: destroy the rival bot(s) or reach ${U64.to_str(control_goal)} control with a lead by tick ${U64.to_str(max_ticks)} (HACK relays). Win to unlock the next tier; beat Tier 5 for escalating endless rematches."
    stats_line = "P1 HP ${U64.to_str(player_hp(m.bots))}/${U64.to_str(player_max_hp)}  Ctrl ${U64.to_str(m.p1_control)}/${U64.to_str(control_goal)}  |  Rival HP ${U64.to_str(rival_total_hp(m.bots))}  Ctrl ${U64.to_str(m.rival_control)}/${U64.to_str(control_goal)}  |  Score ${U64.to_str(score(m))}  Hints ${U64.to_str(m.hints_used)}/3  Forfeits ${U64.to_str(m.forfeits)}"
    grade_part = if match_over(m) { "GRADE: ${grade(m)} (${m.phase} at tick ${U64.to_str(m.ticks)}, score ${U64.to_str(score(m))})\n" } else { "" }
    prog_line = "PROG (${U64.to_str(List.len(m.player_script))}/${U64.to_str(max_script_len)}): ${script_to_str(m.player_script)}"
    body = match m.view_mode {
        Arena => render_board(m)
        Replay => "${render_board(m)}\n${render_replay_panel(m)}"
        History => render_history_panel(m)
    }
    bots_block = Str.join_with(List.map(m.bots, render_bot_line), "\n")
    footer = "${render_history_panel(m)}  |  OVL:${U64.to_str(List.len(ovl.attempts))}"
    hint = "prog clear|add <op>|preset [name]|load <s1;s2>|export   rival [1-5]   step [1-50]   run   reset   next   hint   replay [tick n]   history   arena   help"
    # State-aware declared row: only buttons that do something now.
    # Match over: no dead [Step]/[Run]. Replay/History: [Arena] returns.
    # [Rival] only once a second tier is unlocked (bare rival cycles them).
    hint_btn = if m.hints_used < 3 { " [Hint]" } else { "" }
    buttons = if m.view_mode != Arena and match_over(m) {
        "[Arena] [Next] [Reset] [Help]"
    } else if m.view_mode != Arena {
        "[Arena] [Step] [Run] [Reset]${hint_btn} [Help]"
    } else if match_over(m) {
        "[Next] [Reset] [Preset] [Replay] [History] [Help]"
    } else if m.unlocked_tier > 1 {
        "[Step] [Run] [Preset] [Rival] [Reset]${hint_btn} [Help]"
    } else {
        "[Step] [Run] [Preset] [Reset]${hint_btn} [Help]"
    }
    feedback = feedback_line(m)
    feedback_part = if Str.is_empty(feedback) { "" } else { "${feedback}\n" }
    "${title}\n${goal_line}\n${stats_line}\n${grade_part}${feedback_part}${prog_line}\n${body}\n${bots_block}\n${footer}\n${m.notice}\n${hint}\nButtons: ${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

# ---------------------------------------------------------------------------
# Snapshot / Restore (lossless canonical replay log)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    header = "CA1|${U64.to_str(m.seed)}"
    if List.is_empty(m.log) {
        header
    } else {
        "${header}|${Str.join_with(m.log, "|")}"
    }
}

# Replay one logged command verbatim (legacy tapes may hold bracketed /
# aliased / notice-only lines; new tapes hold canonical lines). A command
# update() could never have logged - wipe, tick, empty, pipe, or a pure
# no-op - marks the snapshot forged.
replay_step : { m : Model, ok : Bool }, Str -> { m : Model, ok : Bool }
replay_step = |acc, cmd| {
    lowered = to_lower_ascii(trim_ascii(cmd))
    if !acc.ok or Str.is_empty(trim_ascii(cmd)) or has_pipe(cmd) or lowered == "tick" or lowered == "wipe" {
        { ..acc, ok: Bool.False }
    } else {
        next = apply_command(acc.m, cmd)
        if next == acc.m {
            { ..acc, ok: Bool.False }
        } else {
            { m: { ..next, log: List.append(acc.m.log, cmd), show_records: Bool.False }, ok: Bool.True }
        }
    }
}

restore : Str -> Model
restore = |raw| {
    parts = split_byte(raw, 124)
    match parts {
        [tag, seed_str, .. as cmds] =>
            if tag != "CA1" {
                init(0)
            } else {
                match U64.from_str(seed_str) {
                    Err(_) => init(0)
                    Ok(seed) => {
                        replayed = List.fold(cmds, { m: init(seed), ok: Bool.True }, replay_step)
                        if replayed.ok and snapshot(replayed.m) == raw { replayed.m } else { init(0) }
                    }
                }
            }
        _ => init(0)
    }
}

# ---------------------------------------------------------------------------
# Expect tests (oracles: determinism, VM semantics, replay, history, snapshot)
# ---------------------------------------------------------------------------

# Arena geometry: walls enclose border, relays and spawns are open.
expect is_wall(0, 0) and is_wall(12, 8) and is_wall(4, 3) and is_wall(8, 5)
expect !is_wall(2, 4) and !is_wall(10, 4) and !is_wall(6, 2) and !is_wall(6, 4) and !is_wall(6, 6)
expect render_row(init(0), 0) == "#############"
expect render_row(init(0), 4) == "#.@...*...R.#"

# Instruction parser & serializer round-trip.
expect op_to_str(Base(Move(E))) == "MOVE E"
expect op_to_str(IfSeen(Fire(W))) == "IF_SEEN FIRE W"
expect parse_op("move e") == Ok(Base(Move(E)))
expect parse_op("if_seen fire n") == Ok(IfSeen(Fire(N)))
expect parse_op("hack") == Ok(Base(Hack))
expect parse_op("shield") == Ok(Base(Shield))
expect parse_op("scan") == Ok(Base(Scan))
expect parse_op("nop") == Ok(Base(Nop))
expect parse_op("bogus") == Err(BadOp)
expect parse_script("SCAN;IF_SEEN FIRE E;MOVE E;HACK") == Ok([Base(Scan), IfSeen(Fire(E)), Base(Move(E)), Base(Hack)])
expect parse_script("") == Err(BadScript)

# Custom script editing, presets, and shareable load/export.
expect {
    m0 = init(42)
    m1 = update(m0, 1, "prog clear")
    m2 = update(m1, 1, "prog add MOVE E")
    m3 = update(m2, 1, "prog add HACK")
    m4 = update(m3, 1, "prog export")
    List.is_empty(m1.player_script) and
        m3.player_script == [Base(Move(E)), Base(Hack)] and
        Str.contains(m4.notice, "MOVE E;HACK")
}
expect {
    m = update(init(7), 1, "prog load MOVE E;SHIELD;HACK;FIRE E")
    List.len(m.player_script) == 4 and
        Str.contains(records(m), "\"program\":\"MOVE E;SHIELD;HACK;FIRE E\"") and
        Str.contains(records(m), "core-arena.script/v1")
}
expect List.all(["hunter", "fortress", "hacker", "swarmer"], |name| {
    m = update(init(1), 1, "prog preset ${name}")
    !List.is_empty(m.player_script)
})

# VM semantics: SCAN sets seen, IF_SEEN executes when seen, SHIELD halves dmg, HACK captures relay.
expect {
    m0 = update(init(1), 1, "prog load SCAN;IF_SEEN FIRE E")
    m1 = step_once(m0)
    m2 = step_once(m1)
    p1_1 = player_bot(m1.bots)
    p1_2 = player_bot(m2.bots)
    match (p1_1, p1_2) {
        (Ok(b1), Ok(b2)) => b1.seen and b1.seen_dir == E and b2.last_action == "fire" and !List.is_empty(m2.projectiles)
        _ => Bool.False
    }
}
expect {
    m0 = update(init(1), 1, "prog load MOVE E;MOVE E;MOVE E;HACK")
    m1 = step_n(m0, 4)
    c_relay = relay_at(m1.relays, 6, 4)
    match c_relay {
        Ok(r) => r.owner == "p1" and m1.p1_control >= 2
        Err(_) => Bool.False
    }
}
expect {
    # Shield reduces projectile hit damage from 2 to 1.
    p1 = make_bot("p1", "Player", "p1", "@", 5, 4, 10, [Base(Shield)])
    r1 = make_bot("r1", "Rival", "rival", "R", 6, 4, 6, [Base(Fire(W))])
    m0 = { ..init(1), bots: [p1, r1], phase: "ready" }
    m1 = step_once(m0)
    player_hp(m1.bots) == 9
}

# Full battle simulation against Tier 1 and Tier 5, overlay & history verification.
expect {
    m0 = update(init(100), 1, "prog preset hunter")
    m1 = update(m0, 1, "run")
    st = RunHistory.compute_stats(m1.history)
    (m1.phase == "won" or m1.phase == "lost" or m1.phase == "draw") and
        m1.committed and
        st.total_runs == 1 and
        List.len(m1.overlay.attempts) == 2 and
        Overlay.duration_ticks(m1.overlay) == m1.ticks
}
expect {
    m0 = update({ ..init(9), unlocked_tier: 5 }, 1, "rival 5")
    m1 = update(m0, 1, "run")
    List.len(m0.bots) == 4 and
        List.len(m1.overlay.attempts) == 4 and
        Str.contains(records(m1), "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(records(m1), "\"app_result\":") and
        Str.contains(records(m1), "\"history\":") and
        Str.contains(records(m1), "\"score\":")
}

# Replay overlay view and history view work cleanly; live replay tracks mid-battle.
expect {
    m0 = update(init(5), 1, "step 3")
    m1 = update(m0, 1, "replay tick 2")
    m2 = update(m1, 1, "history")
    m1.view_mode == Replay and
        m1.playhead_tick == 2 and
        Str.contains(view(m1), "REPLAY OVERLAY") and
        Str.contains(records(m0), "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(view(m2), "LEDGER")
}

# Multiple matches accumulate RunHistory stats (win rate, best clear ticks, nemesis).
expect {
    m0 = init(12)
    m1 = update(m0, 1, "run")
    m2 = update(m1, 1, "rival 2")
    m3 = update(m2, 1, "run")
    st = RunHistory.compute_stats(m3.history)
    m1.phase == "won" and m1.unlocked_tier == 2 and st.total_runs == 2 and List.len(m3.overlay.attempts) == 4
}

# Stdio program handles records command cleanly.
expect {
    m0 = init(3)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "step")
    m1.show_records and
        Str.contains(stdio_view(m1), "\"app_id\":\"core-arena\"") and
        !m2.show_records and
        Str.contains(stdio_view(m2), "CORE ARENA")
}

# Lossless snapshot / restore round-trip and corrupt snapshot fallback.
expect {
    m0 = init(777)
    m1 = update(m0, 1, "prog preset hacker")
    m1w = update(m1, 1, "run")
    m2 = update(m1w, 1, "rival 2")
    m3 = update(m2, 1, "step 5")
    m4 = update(m3, 1, "replay tick 3")
    m5 = update(m4, 1, "run")
    snap = snapshot(m5)
    restore(snap) == m5 and
        restore("garbage") == init(0) and
        restore("CA1|notanumber") == init(0) and
        restore("${snap}|") == init(0)
}

# Determinism: same seed + same commands yield identical state and view.
expect {
    a = update(update({ ..init(55), unlocked_tier: 4 }, 1, "rival 4"), 1, "run")
    b = update(update({ ..init(55), unlocked_tier: 4 }, 1, "rival 4"), 1, "run")
    a == b and view(a) == view(b) and records(a) == records(b)
}
expect layout(init(1), 80, 24) == view(init(1)) and Str.starts_with(wants(init(1)), "{")
expect update(init(1), 1, "tick") == init(1)

# Quarter fixes: campaign ladder gates tiers; IF_SEEN aims at the seen
# direction and consumes the sighting.
expect {
    update(init(0), 1, "rival 5").rival_tier == 1 and
        Str.contains(update(init(0), 1, "rival 5").notice, "locked") and
        { m = update(init(0), 1, "run")
          m.phase == "won" and m.unlocked_tier == 2 and update(m, 1, "rival 2").rival_tier == 2 }
}
expect {
    p1 = make_bot("p1", "Player", "p1", "@", 2, 4, 10, [Base(Scan), IfSeen(Fire(E)), IfSeen(Fire(E))])
    north = make_bot("r1", "North", "rival", "R", 2, 2, 6, [Base(Nop)])
    m0 = { ..init(0), bots: [p1, north], player_script: p1.script }
    m1 = step_n(m0, 2)
    # Tick 1 SCAN sees north; tick 2 IF_SEEN FIRE E must fire north (dir N).
    List.any(m1.projectiles, |pr| pr.dir == N) and !List.any(m1.projectiles, |pr| pr.dir == E)
}

# Arcade buttons: the declared row is in view, and bracketed/bare button
# words parse exactly as their text commands.
expect Str.contains(view(init(1)), "Buttons: [Step] [Run] [Preset] [Reset] [Hint] [Help]") and Str.contains(view(init(1)), "GOAL:")
expect {
    m0 = init(4)
    apply_command(m0, "[Step]") == apply_command(m0, "step") and
        apply_command(m0, "Step") == apply_command(m0, "step") and
        apply_command(m0, "[Run]") == apply_command(m0, "run") and
        { m1 = update(m0, 1, "step 2")
          apply_command(m1, "[Reset]") == apply_command(m1, "reset") }
}
expect {
    m0 = init(4)
    cycled = apply_command(m0, "[Preset]")
    apply_command(m0, "[Preset]") == apply_command(m0, "preset") and
        script_is_preset(cycled, "fortress") and
        cycled.rival_tier == 1 and
        script_is_preset(apply_command(cycled, "preset"), "hacker") and
        apply_command(m0, "preset hacker") == apply_command(m0, "prog preset hacker") and
        script_is_preset(apply_command({ ..m0, player_script: [Base(Nop)] }, "preset"), "hunter")
}

# `next` after match end (states constructed directly): win advances the
# tier and unlocks it, loss/draw retry the same tier, a Tier 5 win is an
# endless rematch - the script is kept throughout. Mid-match it is a no-op
# besides the explanatory notice.
expect {
    custom = [Base(Move(E)), Base(Hack)]
    won = { ..init(2), phase: "won", rival_tier: 2, unlocked_tier: 2, ticks: 12, committed: Bool.True, player_script: custom }
    nxt = update(won, 1, "next")
    kept = match player_bot(nxt.bots) {
        Ok(b) => b.script == custom
        Err(_) => Bool.False
    }
    nxt.rival_tier == 3 and nxt.unlocked_tier == 3 and
        nxt.player_script == custom and kept and
        nxt.phase == "ready" and nxt.ticks == 0 and List.len(nxt.bots) == 3 and
        apply_command(won, "[Next]") == apply_command(won, "next")
}
expect {
    custom = [Base(Move(E)), Base(Hack)]
    lost = { ..init(2), phase: "lost", rival_tier: 3, unlocked_tier: 3, ticks: 9, committed: Bool.True, player_script: custom }
    drawn = { ..lost, phase: "draw" }
    retry = update(lost, 1, "next")
    retry.rival_tier == 3 and retry.player_script == custom and
        retry.phase == "ready" and retry.ticks == 0 and
        Str.contains(retry.notice, "Retry Tier 3") and
        update(drawn, 1, "next").rival_tier == 3
}
expect {
    custom = [Base(Shield), Base(Hack)]
    champion = { ..init(2), phase: "won", rival_tier: 5, unlocked_tier: 5, ticks: 20, committed: Bool.True, player_script: custom }
    rematch = update(champion, 1, "next")
    rematch.rival_tier == 5 and rematch.unlocked_tier == 5 and
        rematch.player_script == custom and rematch.phase == "ready" and
        Str.contains(rematch.notice, "Endless rematch")
}
expect {
    m1 = update(init(2), 1, "step")
    early = update(m1, 1, "next")
    early.rival_tier == 1 and early.ticks == 1 and
        early.player_script == m1.player_script and
        Str.contains(early.notice, "after the match ends")
}
# Reachable button/next flow still snapshot/restores losslessly.
expect {
    m1 = update(init(12), 1, "[Run]")
    m2 = update(m1, 1, "[Next]")
    m3 = update(m2, 1, "[Step]")
    m1.phase == "won" and m2.rival_tier == 2 and restore(snapshot(m3)) == m3
}

# DANGER/CLOSE feedback line: low HP, rival near target, player near win;
# absent at spawn and once the match is over.
expect {
    full_bot = make_bot("p1", "Player", "p1", "@", 2, 4, 10, [Base(Nop)])
    low_bot = { ..full_bot, hp: 2 }
    low = { ..init(1), bots: [low_bot], phase: "in_progress" }
    rival_near = { ..init(1), phase: "in_progress", p1_control: 10, rival_control: 22 }
    player_near = { ..init(1), phase: "in_progress", p1_control: 23, rival_control: 10 }
    over = { ..low, phase: "won", rival_control: 24 }
    Str.contains(view(low), "DANGER: player bot HP 2/10") and
        Str.contains(view(rival_near), "DANGER: rival control 22/25") and
        Str.contains(view(player_near), "CLOSE: your control 23/25") and
        !Str.contains(view(init(1)), "DANGER") and
        !Str.contains(view(init(1)), "CLOSE:") and
        !Str.contains(view(over), "DANGER")
}

# Reset keeps the script and the rival tier (and unlocks), respawning the
# player bot with that same script.
expect {
    custom = [Base(Move(E)), Base(Hack), Base(Shield)]
    m0 = { ..init(6), rival_tier: 3, unlocked_tier: 5, player_script: custom, bots: spawn_bots(3, custom) }
    m1 = update(m0, 1, "step 3")
    m2 = update(m1, 1, "reset")
    kept = match player_bot(m2.bots) {
        Ok(b) => b.script == custom
        Err(_) => Bool.False
    }
    m2.rival_tier == 3 and m2.unlocked_tier == 5 and
        m2.player_script == custom and kept and
        m2.ticks == 0 and m2.phase == "ready" and List.len(m2.bots) == 3
}

# WIN and LOSE played to completion through commands only.
expect {
    won = update(init(12), 1, "run")
    won.phase == "won" and won.unlocked_tier == 2 and score(won) > 0 and
        Str.contains(view(won), "[Next] [Reset]") and
        !Str.contains(view(won), "[Step]") and !Str.contains(view(won), "[Run]")
}
expect {
    m0 = update(init(12), 1, "prog load NOP")
    lost = update(m0, 1, "run")
    lost.phase == "lost" and lost.committed and lost.ticks <= max_ticks and
        update(lost, 1, "next").rival_tier == 1 and
        Str.contains(update(lost, 1, "step").notice, "Match over") and
        Str.contains(update(lost, 1, "run").notice, "Match over")
}
# State-aware buttons + word aliases equal their canonical commands.
expect {
    m0 = { ..init(4), unlocked_tier: 3 }
    Str.contains(view(m0), "[Rival]") and
        apply_command(m0, "[Rival]") == apply_command(m0, "rival") and
        apply_command(m0, "rival").rival_tier == 2 and
        apply_command(m0, "tier").rival_tier == 2 and
        Str.contains(apply_command(init(4), "rival").notice, "locked") and
        apply_command(init(4), "rival").ticks == 0
}
expect {
    m0 = init(4)
    apply_command(m0, "play") == apply_command(m0, "run") and
        apply_command(m0, "fight") == apply_command(m0, "run") and
        apply_command(m0, "turn") == apply_command(m0, "step") and
        apply_command(m0, "restart") == apply_command(m0, "reset") and
        apply_command(m0, "script export") == apply_command(m0, "prog export") and
        apply_command(m0, "loadout") == apply_command(m0, "preset") and
        apply_command(m0, "ledger").view_mode == History and
        apply_command(m0, "[History]").view_mode == History and
        apply_command(apply_command(m0, "history"), "[Arena]").view_mode == Arena and
        Str.contains(view(apply_command(m0, "history")), "[Arena]") and
        parse_op("MOVE east") == Ok(Base(Move(E))) and
        parse_op("IF_SEEN FIRE north") == Ok(IfSeen(Fire(N)))
}
expect {
    won = update(init(12), 1, "run")
    apply_command(won, "continue") == apply_command(won, "next") and
        apply_command(won, "rematch") == apply_command(won, "next")
}
# No silent invalid input: extra words, bad step counts, pipe, records,
# bare prog preset cycles instead of erroring on an empty name.
expect {
    m0 = update(init(4), 1, "step 2")
    Str.contains(update(m0, 1, "wipe foo").notice, "Too many words") and
        update(m0, 1, "wipe foo").ticks == 2 and
        Str.contains(update(m0, 1, "run now please").notice, "Too many words") and
        Str.contains(update(m0, 1, "step 0").notice, "Usage: step") and
        Str.contains(update(m0, 1, "step 51").notice, "Usage: step") and
        update(m0, 1, "step 0").ticks == 2 and
        Str.contains(update(m0, 1, "a|b").notice, "cannot contain") and
        List.len(update(m0, 1, "a|b").log) == List.len(m0.log) and
        Str.contains(update(m0, 1, "").notice, "[Help]") and
        Str.contains(update(m0, 1, "records").notice, "stdio-only") and
        script_is_preset(update(init(4), 1, "prog preset"), "fortress") and
        Str.contains(update(m0, 1, "prog clear now").notice, "Usage: prog clear")
}
# Empty-script and late-behind DANGER feedback.
expect {
    empty = update(init(4), 1, "prog clear")
    late = { ..init(4), phase: "in_progress", ticks: 37, p1_control: 3, rival_control: 9 }
    Str.contains(view(empty), "DANGER: empty script") and
        Str.contains(view(late), "DANGER: tick 37/40")
}
# Endless rematch escalates rival HP and survives reset; snapshot replays it.
expect {
    champion = { ..init(2), phase: "won", rival_tier: 5, unlocked_tier: 5, ticks: 20, committed: Bool.True }
    r1 = update(champion, 1, "next")
    r2 = update({ ..r1, phase: "won", ticks: 15, committed: Bool.True }, 1, "next")
    r1.endless_level == 1 and rival_total_hp(r1.bots) == 27 and
        r2.endless_level == 2 and rival_total_hp(r2.bots) == 30 and
        rival_total_hp(update(r2, 1, "reset").bots) == 30 and
        Str.contains(view(r2), "Endless Lv2")
}

# Second pass: grade at match end, win and lose.
expect {
    won = update(init(0), 1, "run")
    m0 = update(init(0), 1, "prog load NOP")
    lost = update(m0, 1, "run")
    won.phase == "won" and Str.contains(view(won), "GRADE: ") and
        (grade(won) == "S" or grade(won) == "A" or grade(won) == "B") and
        lost.phase == "lost" and (grade(lost) == "D" or grade(lost) == "F") and
        Str.contains(records(won), "\"grade\":")
}
# Hint is capped at 3, costed as score debt, survives reset, free when over/exhausted.
expect {
    m0 = init(0)
    h1 = update(m0, 1, "[Hint]")
    h3 = update(update(h1, 1, "hint"), 1, "tip")
    h4 = update(h3, 1, "hint")
    won = update(h3, 1, "run")
    h1.hints_used == 1 and Str.contains(h1.notice, "HINT 1/3") and
        h3.hints_used == 3 and h4.hints_used == 3 and
        Str.contains(h4.notice, "exhausted") and
        update(h3, 1, "reset").hints_used == 3 and
        !Str.contains(view(h3), "[Hint]") and
        score(won) + 75 >= score(update(init(0), 1, "run")) and
        update(won, 1, "hint").hints_used == 3
}
# Abandoning a live match (reset/preset/rival/script edit) is a recorded
# forfeit with debt; abandoning an unstarted or finished arena is free.
expect {
    live = update(init(0), 1, "step 3")
    quit = update(live, 1, "reset")
    st = RunHistory.compute_stats(quit.history)
    quit.forfeits == 1 and st.total_runs == 1 and st.abandoned == 1 and
        Str.contains(quit.notice, "forfeited") and
        update(live, 1, "preset").forfeits == 1 and
        update(init(0), 1, "reset").forfeits == 0 and
        update(update(init(0), 1, "run"), 1, "reset").forfeits == 0 and
        restore(snapshot(quit)) == quit
}
# Seed rotates rival pc; seed 0 is the legacy spawn.
expect {
    rival_pc = |m| match List.get(m.bots, 1) {
        Ok(b) => b.pc
        Err(_) => 99
    }
    rival_pc(init(0)) == 0 and rival_pc(init(1)) == 1 and rival_pc(init(2)) == 2 and
        init(1).bots != init(2).bots and
        restore(snapshot(update(init(7), 1, "step 2"))) == update(init(7), 1, "step 2")
}
# Input canonicalises onto the tape; invalid/notice-only input is unlogged
# and costs no tick; tabs split; bare prog/replay explain usage.
expect {
    a = update(update(init(0), 1, "  PLAY "), 1, "[Next]")
    b = update(update(init(0), 1, "run"), 1, "next")
    c = update(init(0), 1, "prog add move east")
    d = update(init(0), 1, "step\t02")
    e = update(d, 1, "bogus words here")
    a.log == ["run", "next"] and a == b and
        c.log == ["prog add MOVE E"] and
        d.log == ["step 2"] and d.ticks == 2 and
        e.ticks == 2 and e.log == d.log and
        Str.contains(update(init(0), 1, "prog").notice, "Usage: prog") and
        Str.contains(update(init(0), 1, "replay tick").notice, "Usage: replay")
}
# Legacy tapes restore byte-identically; forged wipe/no-op tapes reject.
expect {
    legacy = restore("CA1|0|[Run]|[Next]|[Step]")
    legacy.rival_tier == 2 and snapshot(legacy) == "CA1|0|[Run]|[Next]|[Step]" and
        restore("CA1|0|wipe") == init(0) and
        restore("CA1|0|tick") == init(0) and
        restore("CA1|1000000|run") == init(0)
}
# Replay/history views never offer dead buttons for the current view.
expect {
    hist = update(update(init(0), 1, "run"), 1, "history")
    rep = update(update(init(0), 1, "run"), 1, "replay")
    Str.contains(view(hist), "Buttons: [Arena] [Next]") and
        !Str.contains(view(hist), "[History]") and
        Str.contains(view(rep), "Buttons: [Arena] [Next]") and
        !Str.contains(view(rep), "[Replay]")
}
