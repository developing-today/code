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
    stdio_program = {
        init,
        update: stdio_update,
        view: stdio_view,
    }
}

grid_w : U64
grid_w = 13

grid_h : U64
grid_h = 9

max_ticks : U64
max_ticks = 40

control_goal : U64
control_goal = 25

max_script_len : U64
max_script_len = 16

player_max_hp : U64
player_max_hp = 10

default_overlay_cap : U64
default_overlay_cap = 64

# ---------------------------------------------------------------------------
# Arena geometry & presets
# ---------------------------------------------------------------------------

is_wall : U64, U64 -> Bool
is_wall = |x, y| {
    if x == 0 or y == 0 or x >= grid_w - 1 or y >= grid_h - 1 {
        Bool.True
    } else if (x == 4 or x == 8) and (y == 3 or y == 5) {
        Bool.True
    } else {
        Bool.False
    }
}

initial_relays : List(Relay)
initial_relays = [
    { id: "relay-n", x: 6, y: 2, owner: "" },
    { id: "relay-c", x: 6, y: 4, owner: "" },
    { id: "relay-s", x: 6, y: 6, owner: "" },
]

hunter_script : List(Op)
hunter_script = [
    Base(Scan),
    IfSeen(Fire(E)),
    Base(Move(E)),
    Base(Scan),
    IfSeen(Fire(E)),
    Base(Shield),
    Base(Hack),
    Base(Fire(E)),
]

preset_script : Str -> Try(List(Op), [UnknownPreset])
preset_script = |name| match name {
    "hunter" => Ok(hunter_script)
    "fortress" => Ok([
        Base(Shield),
        Base(Scan),
        IfSeen(Fire(E)),
        Base(Hack),
        Base(Shield),
        Base(Fire(E)),
        Base(Scan),
        IfSeen(Fire(S)),
    ])
    "hacker" => Ok([
        Base(Move(E)),
        Base(Move(E)),
        Base(Move(E)),
        Base(Hack),
        Base(Shield),
        Base(Scan),
        IfSeen(Fire(E)),
        Base(Move(N)),
        Base(Hack),
        Base(Move(S)),
        Base(Move(S)),
        Base(Hack),
    ])
    "swarmer" => Ok([
        Base(Move(E)),
        Base(Fire(E)),
        Base(Move(E)),
        Base(Fire(E)),
        Base(Hack),
        Base(Move(N)),
        Base(Fire(E)),
        Base(Move(S)),
        Base(Fire(E)),
    ])
    _ => Err(UnknownPreset)
}

default_script : List(Op)
default_script = hunter_script

rival_tier_name : U64 -> Str
rival_tier_name = |tier| {
    if tier == 1 { "RelayScout" }
    else if tier == 2 { "Gatekeeper" }
    else if tier == 3 { "CipherNode" }
    else if tier == 4 { "SentinelPair" }
    else { "ApexCluster" }
}

make_bot : Str, Str, Str, Str, U64, U64, U64, List(Op) -> Bot
make_bot = |id, name, team, glyph, x, y, hp, script| {
    id,
    name,
    team,
    glyph,
    x,
    y,
    hp,
    max_hp: hp,
    shield: 0,
    pc: 0,
    seen: Bool.False,
    seen_dir: if team == "p1" { E } else { W },
    script,
    last_action: "spawn",
    last_hit_by: "",
    death_tick: 0,
    frames: [{ tick: 0, x: U64.to_i64_wrap(x), y: U64.to_i64_wrap(y), state: "spawn" }],
}

rival_bots_for_tier : U64 -> List(Bot)
rival_bots_for_tier = |tier| {
    if tier == 1 {
        [
            make_bot("r1", "RelayScout", "rival", "R", 10, 4, 6, [
                Base(Move(W)),
                Base(Nop),
                Base(Scan),
                Base(Fire(W)),
                Base(Nop),
                Base(Move(W)),
                Base(Hack),
                Base(Nop),
            ]),
        ]
    } else if tier == 2 {
        [
            make_bot("r1", "Gatekeeper", "rival", "R", 10, 4, 8, [
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Fire(W)),
                Base(Shield),
                Base(Move(W)),
            ]),
        ]
    } else if tier == 3 {
        [
            make_bot("r1", "Cipher-A", "rival", "1", 10, 4, 7, [
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
                Base(Fire(W)),
            ]),
            make_bot("r2", "Cipher-B", "rival", "2", 10, 2, 7, [
                Base(Move(W)),
                Base(Move(W)),
                Base(Fire(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Scan),
                IfSeen(Fire(W)),
                Base(Shield),
            ]),
        ]
    } else if tier == 4 {
        [
            make_bot("r1", "Sentinel-A", "rival", "1", 10, 2, 9, [
                Base(Shield),
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Fire(W)),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
            make_bot("r2", "Sentinel-B", "rival", "2", 10, 6, 9, [
                Base(Shield),
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Fire(W)),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
        ]
    } else {
        [
            make_bot("r1", "Apex-Core", "rival", "1", 10, 4, 8, [
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Fire(W)),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
            make_bot("r2", "Apex-North", "rival", "2", 10, 2, 8, [
                Base(Move(W)),
                Base(Fire(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
            make_bot("r3", "Apex-South", "rival", "3", 10, 6, 8, [
                Base(Move(W)),
                Base(Fire(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
        ]
    }
}

spawn_bots : U64, List(Op) -> List(Bot)
spawn_bots = |tier, script| spawn_bots_seeded(tier, script, 0)

# The seed rotates each rival's starting program counter, so rival timing
# (when it moves, scans, fires, hacks) varies by seed. Seed 0 is the legacy
# spawn (pc 0 for everyone), preserving old seed-0 snapshots exactly.
spawn_bots_seeded : U64, List(Op), U64 -> List(Bot)
spawn_bots_seeded = |tier, script, seed| {
    p1 = make_bot("p1", "Player", "p1", "@", 2, 4, player_max_hp, script)
    rivals = List.map_with_index(rival_bots_for_tier(tier), |b, i| {
        n = List.len(b.script)
        if seed == 0 or n == 0 { b } else { { ..b, pc: (seed + i) % n } }
    })
    List.concat([p1], rivals)
}

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    {
        seed: clean_seed,
        rival_tier: 1,
        unlocked_tier: 1,
        endless_level: 0,
        forfeits: 0,
        hints_used: 0,
        ticks: 0,
        match_num: 1,
        phase: "ready",
        player_script: default_script,
        bots: spawn_bots_seeded(1, default_script, clean_seed),
        relays: initial_relays,
        projectiles: [],
        p1_control: 0,
        rival_control: 0,
        committed: Bool.False,
        overlay: Overlay.empty_with_cap(default_overlay_cap),
        playhead_tick: 0,
        history: RunHistory.empty,
        best_clear_ticks: 0,
        view_mode: Arena,
        notice: "Edit script with prog commands, then step or run.",
        log: [],
        show_records: Bool.False,
    }
}

reset_arena : Model, U64, Str -> Model
reset_arena = |m, tier, notice| {
    next_match = if m.committed or m.ticks > 0 { m.match_num + 1 } else { m.match_num }
    # Endless rematches escalate: each Tier 5 win adds +1 HP to every rival
    # bot in later Tier 5 arenas (capped at +10). reset/rival keep the level
    # via `..m`; only wipe clears it.
    buff = if tier >= 5 { if m.endless_level > 10 { 10 } else { m.endless_level } } else { 0 }
    buffed = List.map(spawn_bots_seeded(tier, m.player_script, m.seed), |b|
        if b.team != "p1" and buff > 0 { { ..b, hp: b.hp + buff, max_hp: b.max_hp + buff } } else { b }
    )
    # Abandoning a live (started, unfinished) match via reset / preset /
    # rival / script edit is a recorded forfeit with score debt, so a loss
    # cannot be dodged for free. Finished or unstarted arenas are free.
    live = m.ticks > 0 and !m.committed and m.phase == "in_progress"
    next_forfeits = if live { m.forfeits + 1 } else { m.forfeits }
    next_history = if live {
        p_pos = match player_bot(m.bots) {
            Ok(pb) => { floor: m.rival_tier, x: U64.to_i64_wrap(pb.x), y: U64.to_i64_wrap(pb.y) }
            Err(_) => { floor: m.rival_tier, x: 0, y: 0 }
        }
        hist_outcome : RunHistory.Outcome
        hist_outcome = Abandoned
        recorded = RunHistory.record(m.history, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.rival_tier,
            score: score({ ..m, forfeits: next_forfeits }),
            duration_ticks: m.ticks,
            death_cause: "forfeit",
            death_position: p_pos,
            loadout: List.map(m.player_script, op_to_str),
            outcome: hist_outcome,
        })
        recorded.ledger
    } else {
        m.history
    }
    next_notice = if live {
        "${notice} Live match forfeited: recorded in history, -25 score debt (forfeits ${U64.to_str(next_forfeits)})."
    } else {
        notice
    }
    {
        ..m,
        forfeits: next_forfeits,
        history: next_history,
        rival_tier: tier,
        ticks: 0,
        match_num: next_match,
        phase: "ready",
        bots: buffed,
        relays: initial_relays,
        projectiles: [],
        p1_control: 0,
        rival_control: 0,
        committed: Bool.False,
        playhead_tick: 0,
        view_mode: Arena,
        notice: next_notice,
        show_records: Bool.False,
    }
}

# ---------------------------------------------------------------------------
# Instruction encoding & parsing
# ---------------------------------------------------------------------------

dir_to_str : Dir -> Str
dir_to_str = |d| match d {
    N => "N"
    E => "E"
    S => "S"
    W => "W"
}

dir_glyph : Dir -> Str
dir_glyph = |d| match d {
    N => "^"
    E => ">"
    S => "v"
    W => "<"
}

parse_dir : Str -> Try(Dir, [BadDir])
parse_dir = |s| {
    u = to_upper_ascii(s)
    if u == "N" or u == "NORTH" or u == "UP" { Ok(N) }
    else if u == "E" or u == "EAST" or u == "RIGHT" { Ok(E) }
    else if u == "S" or u == "SOUTH" or u == "DOWN" { Ok(S) }
    else if u == "W" or u == "WEST" or u == "LEFT" { Ok(W) }
    else { Err(BadDir) }
}

base_op_to_str : BaseOp -> Str
base_op_to_str = |op| match op {
    Move(d) => "MOVE ${dir_to_str(d)}"
    Scan => "SCAN"
    Fire(d) => "FIRE ${dir_to_str(d)}"
    Shield => "SHIELD"
    Hack => "HACK"
    Nop => "NOP"
}

op_to_str : Op -> Str
op_to_str = |op| match op {
    Base(b) => base_op_to_str(b)
    IfSeen(b) => "IF_SEEN ${base_op_to_str(b)}"
}

script_to_str : List(Op) -> Str
script_to_str = |ops|
    if List.is_empty(ops) {
        "(empty)"
    } else {
        Str.join_with(List.map(ops, op_to_str), ";")
    }

parse_base_tokens : List(Str) -> Try(BaseOp, [BadOp])
parse_base_tokens = |tokens| match tokens {
    [head] => {
        u = to_upper_ascii(head)
        if u == "SCAN" { Ok(Scan) }
        else if u == "SHIELD" { Ok(Shield) }
        else if u == "HACK" { Ok(Hack) }
        else if u == "NOP" { Ok(Nop) }
        else { Err(BadOp) }
    }
    [head, arg] => {
        u = to_upper_ascii(head)
        if u == "MOVE" {
            match parse_dir(arg) {
                Ok(d) => Ok(Move(d))
                Err(_) => Err(BadOp)
            }
        } else if u == "FIRE" {
            match parse_dir(arg) {
                Ok(d) => Ok(Fire(d))
                Err(_) => Err(BadOp)
            }
        } else {
            Err(BadOp)
        }
    }
    _ => Err(BadOp)
}

parse_op : Str -> Try(Op, [BadOp])
parse_op = |raw| {
    tokens = split_spaces(raw)
    match tokens {
        [first, .. as rest] =>
            if to_upper_ascii(first) == "IF_SEEN" {
                match parse_base_tokens(rest) {
                    Ok(b) => Ok(IfSeen(b))
                    Err(_) => Err(BadOp)
                }
            } else {
                match parse_base_tokens(tokens) {
                    Ok(b) => Ok(Base(b))
                    Err(_) => Err(BadOp)
                }
            }
        [] => Err(BadOp)
    }
}

parse_script : Str -> Try(List(Op), [BadScript])
parse_script = |raw| {
    parts = List.keep_if(List.map(split_byte(raw, 59), trim_ascii), |p| !Str.is_empty(p))
    if List.is_empty(parts) or List.len(parts) > max_script_len {
        Err(BadScript)
    } else {
        result = List.fold(parts, Ok([]), |acc, part| match acc {
            Err(_) => Err(BadScript)
            Ok(ops) => match parse_op(part) {
                Ok(op) => Ok(List.append(ops, op))
                Err(_) => Err(BadScript)
            }
        })
        result
    }
}

# ---------------------------------------------------------------------------
# Pure UTF-8 ASCII helpers
# ---------------------------------------------------------------------------

is_space_byte : U8 -> Bool
is_space_byte = |b| b == 32 or b == 9 or b == 13 or b == 10

trim_bytes_start : List(U8), U64 -> U64
trim_bytes_start = |bytes, idx| {
    if idx >= List.len(bytes) {
        idx
    } else {
        b = List.get(bytes, idx) ?? 32
        if is_space_byte(b) { trim_bytes_start(bytes, idx + 1) } else { idx }
    }
}

trim_bytes_end : List(U8), U64 -> U64
trim_bytes_end = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = List.get(bytes, end - 1) ?? 32
        if is_space_byte(b) { trim_bytes_end(bytes, end - 1) } else { end }
    }
}

trim_ascii : Str -> Str
trim_ascii = |s| {
    bytes = Str.to_utf8(s)
    start = trim_bytes_start(bytes, 0)
    end = trim_bytes_end(bytes, List.len(bytes))
    if end <= start { "" } else { RocText.text_of(List.sublist(bytes, { start, len: end - start })) }
}

to_lower_ascii : Str -> Str
to_lower_ascii = |s|
    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

to_upper_ascii : Str -> Str
to_upper_ascii = |s|
    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

split_byte : Str, U8 -> List(Str)
split_byte = |s, sep| split_byte_loop(Str.to_utf8(s), sep, 0, [], [])

split_byte_loop : List(U8), U8, U64, List(U8), List(Str) -> List(Str)
split_byte_loop = |bytes, sep, idx, cur, out| {
    if idx >= List.len(bytes) {
        List.append(out, RocText.text_of(cur))
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == sep {
            split_byte_loop(bytes, sep, idx + 1, [], List.append(out, RocText.text_of(cur)))
        } else {
            split_byte_loop(bytes, sep, idx + 1, List.append(cur, b), out)
        }
    }
}

split_spaces : Str -> List(Str)
split_spaces = |s| {
    spaced = RocText.text_of(List.map(Str.to_utf8(trim_ascii(s)), |b| if b == 9 or b == 13 { 32 } else { b }))
    List.keep_if(List.map(split_byte(spaced, 32), trim_ascii), |tok| !Str.is_empty(tok))
}

has_pipe : Str -> Bool
has_pipe = |s| List.any(Str.to_utf8(s), |b| b == 124)

# ---------------------------------------------------------------------------
# Deterministic Tick VM
# ---------------------------------------------------------------------------

step_coord : U64, U64, Dir -> Try({ x : U64, y : U64 }, [OutOfBounds])
step_coord = |x, y, dir| match dir {
    N => if y == 0 { Err(OutOfBounds) } else { Ok({ x, y: y - 1 }) }
    S => if y + 1 >= grid_h { Err(OutOfBounds) } else { Ok({ x, y: y + 1 }) }
    W => if x == 0 { Err(OutOfBounds) } else { Ok({ x: x - 1, y }) }
    E => if x + 1 >= grid_w { Err(OutOfBounds) } else { Ok({ x: x + 1, y }) }
}

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2| RocNum.abs_diff(x1, x2) + RocNum.abs_diff(y1, y2)

living_bot_at : List(Bot), U64, U64 -> Bool
living_bot_at = |bots, x, y| List.any(bots, |b| b.hp > 0 and b.x == x and b.y == y)

los_enemy_in_dir : List(Bot), Str, U64, U64, Dir -> Bool
los_enemy_in_dir = |bots, my_team, x, y, dir| {
    match step_coord(x, y, dir) {
        Err(_) => Bool.False
        Ok(next) =>
            if is_wall(next.x, next.y) {
                Bool.False
            } else if List.any(bots, |b| b.hp > 0 and b.team != my_team and b.x == next.x and b.y == next.y) {
                Bool.True
            } else {
                los_enemy_in_dir(bots, my_team, next.x, next.y, dir)
            }
    }
}

scan_for_enemy : List(Bot), Bot -> { seen : Bool, dir : Dir }
scan_for_enemy = |bots, bot| {
    if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, N) { { seen: Bool.True, dir: N } }
    else if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, E) { { seen: Bool.True, dir: E } }
    else if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, S) { { seen: Bool.True, dir: S } }
    else if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, W) { { seen: Bool.True, dir: W } }
    else { { seen: Bool.False, dir: bot.seen_dir } }
}

hack_nearby_relay : List(Relay), Bot -> { relays : List(Relay), captured : Bool }
hack_nearby_relay = |relays, bot|
    hack_loop(relays, bot, 0, [])

hack_loop : List(Relay), Bot, U64, List(Relay) -> { relays : List(Relay), captured : Bool }
hack_loop = |relays, bot, idx, acc| {
    match List.get(relays, idx) {
        Err(_) => { relays: acc, captured: Bool.False }
        Ok(r) =>
            if r.owner != bot.team and manhattan(bot.x, bot.y, r.x, r.y) <= 1 {
                updated = { ..r, owner: bot.team }
                rest = List.sublist(relays, { start: idx + 1, len: List.len(relays) - (idx + 1) })
                { relays: List.concat(List.append(acc, updated), rest), captured: Bool.True }
            } else {
                hack_loop(relays, bot, idx + 1, List.append(acc, r))
            }
    }
}

replace_bot : List(Bot), U64, Bot -> List(Bot)
replace_bot = |bots, target_idx, updated|
    List.map_with_index(bots, |b, i| if i == target_idx { updated } else { b })

fetch_op : Bot -> Op
fetch_op = |bot| {
    n = List.len(bot.script)
    if n == 0 {
        Base(Nop)
    } else {
        match List.get(bot.script, bot.pc % n) {
            Ok(op) => op
            Err(_) => Base(Nop)
        }
    }
}

execute_base_op :
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 },
    U64,
    Bot,
    BaseOp ->
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 }
execute_base_op = |st, idx, bot, base| match base {
    Nop => {
        next_bot = { ..bot, last_action: "nop" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Shield => {
        next_shield = if bot.shield < 2 { 2 } else { bot.shield }
        next_bot = { ..bot, shield: next_shield, last_action: "shield" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Scan => {
        res = scan_for_enemy(st.bots, bot)
        next_bot = { ..bot, seen: res.seen, seen_dir: res.dir, last_action: "scan" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Move(dir) => {
        next_bot = match step_coord(bot.x, bot.y, dir) {
            Ok(pos) =>
                if !is_wall(pos.x, pos.y) and !living_bot_at(st.bots, pos.x, pos.y) {
                    { ..bot, x: pos.x, y: pos.y, last_action: "move" }
                } else {
                    { ..bot, last_action: "blocked" }
                }
            Err(_) => { ..bot, last_action: "blocked" }
        }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Fire(dir) => {
        next_projs = match step_coord(bot.x, bot.y, dir) {
            Ok(pos) =>
                if !is_wall(pos.x, pos.y) {
                    List.append(st.projectiles, { x: pos.x, y: pos.y, dir, owner_id: bot.id, team: bot.team })
                } else {
                    st.projectiles
                }
            Err(_) => st.projectiles
        }
        next_bot = { ..bot, last_action: "fire" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot), projectiles: next_projs }
    }
    Hack => {
        res = hack_nearby_relay(st.relays, bot)
        next_p1 = if res.captured and bot.team == "p1" { st.p1_control + 2 } else { st.p1_control }
        next_rv = if res.captured and bot.team != "p1" { st.rival_control + 2 } else { st.rival_control }
        next_bot = { ..bot, last_action: if res.captured { "hack" } else { "hack-miss" } }
        {
            ..st,
            bots: replace_bot(st.bots, idx, next_bot),
            relays: res.relays,
            p1_control: next_p1,
            rival_control: next_rv,
        }
    }
}

run_bot_actions :
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 },
    U64 ->
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 }
run_bot_actions = |st, idx| {
    match List.get(st.bots, idx) {
        Err(_) => st
        Ok(bot) =>
            if bot.hp == 0 {
                run_bot_actions(st, idx + 1)
            } else {
                op = fetch_op(bot)
                advanced = { ..bot, pc: bot.pc + 1 }
                st1 = { ..st, bots: replace_bot(st.bots, idx, advanced) }
                st2 = match op {
                    Base(b) => execute_base_op(st1, idx, advanced, b)
                    IfSeen(b) =>
                        if advanced.seen {
                            # Fire/Move aim where the enemy was actually seen,
                            # and the sighting is consumed (no stale firing).
                            aimed = match b {
                                Fire(_) => Fire(advanced.seen_dir)
                                Move(_) => Move(advanced.seen_dir)
                                other => other
                            }
                            st_exec = execute_base_op(st1, idx, advanced, aimed)
                            match List.get(st_exec.bots, idx) {
                                Ok(nb) => { ..st_exec, bots: replace_bot(st_exec.bots, idx, { ..nb, seen: Bool.False }) }
                                Err(_) => st_exec
                            }
                        } else {
                            { ..st1, bots: replace_bot(st1.bots, idx, { ..advanced, last_action: "skip" }) }
                        }
                }
                run_bot_actions(st2, idx + 1)
            }
    }
}

hit_enemy_at : List(Bot), Projectile, U64 -> { bots : List(Bot), hit : Bool }
hit_enemy_at = |bots, proj, tick| hit_enemy_loop(bots, proj, tick, 0, [])

hit_enemy_loop : List(Bot), Projectile, U64, U64, List(Bot) -> { bots : List(Bot), hit : Bool }
hit_enemy_loop = |bots, proj, tick, idx, acc| {
    match List.get(bots, idx) {
        Err(_) => { bots: acc, hit: Bool.False }
        Ok(b) =>
            if b.hp > 0 and b.team != proj.team and b.x == proj.x and b.y == proj.y {
                dmg = if b.shield > 0 { 1 } else { 2 }
                next_hp = if dmg >= b.hp { 0 } else { b.hp - dmg }
                next_death = if next_hp == 0 { tick } else { b.death_tick }
                updated = {
                    ..b,
                    hp: next_hp,
                    last_action: if next_hp == 0 { "dead" } else { "hit" },
                    last_hit_by: proj.owner_id,
                    death_tick: next_death,
                }
                rest = List.sublist(bots, { start: idx + 1, len: List.len(bots) - (idx + 1) })
                { bots: List.concat(List.append(acc, updated), rest), hit: Bool.True }
            } else {
                hit_enemy_loop(bots, proj, tick, idx + 1, List.append(acc, b))
            }
    }
}

resolve_projectiles : List(Bot), List(Projectile), U64, U64 -> { bots : List(Bot), projectiles : List(Projectile) }
resolve_projectiles = |bots, projs, existing_count, tick| {
    resolve_proj_loop(bots, projs, existing_count, tick, 0, [])
}

resolve_proj_loop : List(Bot), List(Projectile), U64, U64, U64, List(Projectile) -> { bots : List(Bot), projectiles : List(Projectile) }
resolve_proj_loop = |bots, projs, existing_count, tick, idx, kept| {
    match List.get(projs, idx) {
        Err(_) => { bots, projectiles: kept }
        Ok(p) => {
            moved_res = if idx < existing_count {
                step_coord(p.x, p.y, p.dir)
            } else {
                Ok({ x: p.x, y: p.y })
            }
            match moved_res {
                Err(_) => resolve_proj_loop(bots, projs, existing_count, tick, idx + 1, kept)
                Ok(pos) =>
                    if is_wall(pos.x, pos.y) {
                        resolve_proj_loop(bots, projs, existing_count, tick, idx + 1, kept)
                    } else {
                        mp = { ..p, x: pos.x, y: pos.y }
                        hit = hit_enemy_at(bots, mp, tick)
                        if hit.hit {
                            resolve_proj_loop(hit.bots, projs, existing_count, tick, idx + 1, kept)
                        } else {
                            resolve_proj_loop(bots, projs, existing_count, tick, idx + 1, List.append(kept, mp))
                        }
                    }
            }
        }
    }
}

decay_shields : List(Bot) -> List(Bot)
decay_shields = |bots|
    List.map(bots, |b| if b.shield > 0 { { ..b, shield: b.shield - 1 } } else { b })

record_frames : List(Bot), U64 -> List(Bot)
record_frames = |bots, tick|
    List.map(bots, |b| {
        if b.hp == 0 and b.death_tick < tick {
            b
        } else {
            frame = {
                tick,
                x: U64.to_i64_wrap(b.x),
                y: U64.to_i64_wrap(b.y),
                state: b.last_action,
            }
            { ..b, frames: List.append(b.frames, frame) }
        }
    })

count_relays_owned : List(Relay), Str -> U64
count_relays_owned = |relays, team|
    List.len(List.keep_if(relays, |r| r.owner == team))

player_bot : List(Bot) -> Try(Bot, [Missing])
player_bot = |bots|
    match List.get(bots, 0) {
        Ok(b) => Ok(b)
        Err(_) => Err(Missing)
    }

player_hp : List(Bot) -> U64
player_hp = |bots| match player_bot(bots) {
    Ok(b) => b.hp
    Err(_) => 0
}

rival_total_hp : List(Bot) -> U64
rival_total_hp = |bots|
    List.fold(bots, 0, |acc, b| if b.team != "p1" { acc + b.hp } else { acc })

count_dead_rivals : List(Bot) -> U64
count_dead_rivals = |bots|
    List.len(List.keep_if(bots, |b| b.team != "p1" and b.hp == 0))

bot_name_by_id : List(Bot), Str -> Str
bot_name_by_id = |bots, id| {
    found = List.keep_if(bots, |b| b.id == id)
    match List.get(found, 0) {
        Ok(b) => b.name
        Err(_) => ""
    }
}

evaluate_phase : U64, List(Bot), U64, U64 -> Str
evaluate_phase = |ticks, bots, p1_ctrl, rv_ctrl| {
    p_hp = player_hp(bots)
    r_hp = rival_total_hp(bots)
    if p_hp == 0 {
        "lost"
    } else if r_hp == 0 {
        "won"
    } else if p1_ctrl >= control_goal and p1_ctrl > rv_ctrl {
        "won"
    } else if rv_ctrl >= control_goal and rv_ctrl > p1_ctrl {
        "lost"
    } else if ticks >= max_ticks {
        if p1_ctrl > rv_ctrl { "won" }
        else if p1_ctrl < rv_ctrl { "lost" }
        else if p_hp > r_hp { "won" }
        else if p_hp < r_hp { "lost" }
        else { "draw" }
    } else {
        "in_progress"
    }
}

match_death_cause : Model -> Str
match_death_cause = |m| {
    killer_id = match player_bot(m.bots) {
        Ok(p) => p.last_hit_by
        Err(_) => ""
    }
    killer_name = bot_name_by_id(m.bots, killer_id)
    if !Str.is_empty(killer_name) {
        killer_name
    } else {
        rival_tier_name(m.rival_tier)
    }
}

score : Model -> U64
score = |m| {
    win_bonus = if m.phase == "won" { 200 + m.rival_tier * 100 + m.endless_level * 50 } else { 0 }
    speed_bonus = if m.phase == "won" and max_ticks > m.ticks { (max_ticks - m.ticks) * 5 } else { 0 }
    relay_pts = m.p1_control * 8
    ko_pts = count_dead_rivals(m.bots) * 60
    hp_pts = player_hp(m.bots) * 10
    base = win_bonus + speed_bonus + relay_pts + ko_pts + hp_pts
    # Hint/forfeit debt: 25 each, survives reset/retry, can drive a
    # would-be score to zero but never below it.
    debt = (m.hints_used + m.forfeits) * 25
    if base > debt { base - debt } else { 0 }
}

grade : Model -> Str
grade = |m| {
    if m.phase == "won" {
        if m.ticks <= 15 and player_hp(m.bots) >= 7 and m.hints_used + m.forfeits == 0 { "S" }
        else if m.ticks <= 25 and player_hp(m.bots) >= 4 { "A" }
        else if m.hints_used + m.forfeits >= 3 { "C" }
        else { "B" }
    } else if m.phase == "draw" {
        "C"
    } else if m.phase == "lost" {
        if m.p1_control >= 15 or rival_total_hp(m.bots) <= 3 { "D" } else { "F" }
    } else {
        "-"
    }
}

script_mentions : List(Op), Str -> Bool
script_mentions = |ops, word| List.any(ops, |op| Str.contains(op_to_str(op), word))

hint_text : Model -> Str
hint_text = |m| {
    if List.is_empty(m.player_script) {
        "empty script: load a preset with [Preset] or prog add MOVE E / HACK / FIRE E before running."
    } else if !script_mentions(m.player_script, "HACK") {
        "no HACK in script: relays at column 6 pay control every tick; route MOVE E to a relay and HACK it."
    } else if !script_mentions(m.player_script, "FIRE") {
        "no FIRE in script: control alone is slow; add SCAN then IF_SEEN FIRE E (it aims at the sighting)."
    } else if !script_mentions(m.player_script, "SCAN") {
        "no SCAN in script: IF_SEEN only triggers after SCAN sees a rival in line of sight."
    } else if !script_mentions(m.player_script, "SHIELD") and m.rival_tier >= 3 {
        "no SHIELD vs Tier ${U64.to_str(m.rival_tier)}: shield halves packet damage; weave SHIELD between FIRE/HACK ops."
    } else if !script_mentions(m.player_script, "MOVE") {
        "no MOVE in script: a stationary bot cannot reach relays; add MOVE E toward column 6."
    } else {
        "script covers move/scan/fire/hack: vs ${rival_tier_name(m.rival_tier)}, step a few ticks, watch pc/last_action, and reorder ops so HACK lands beside a relay and FIRE follows SCAN."
    }
}

bots_to_overlay_attempts : Model, U64, Str -> List(Overlay.Attempt)
bots_to_overlay_attempts = |m, match_num, phase| {
    cause_default = match_death_cause(m)
    List.map(m.bots, |b| {
        bot_won = (b.team == "p1" and phase == "won") or (b.team != "p1" and phase == "lost")
        outcome : Overlay.Outcome
        outcome = if b.hp == 0 {
            killer = bot_name_by_id(m.bots, b.last_hit_by)
            cause = if Str.is_empty(killer) { "packet" } else { killer }
            Failed({
                tick: b.death_tick,
                x: U64.to_i64_wrap(b.x),
                y: U64.to_i64_wrap(b.y),
                cause,
            })
        } else if bot_won {
            Cleared
        } else {
            cause = if phase == "draw" { "timeout-draw" } else if b.team == "p1" { cause_default } else { "control-loss" }
            Failed({
                tick: m.ticks,
                x: U64.to_i64_wrap(b.x),
                y: U64.to_i64_wrap(b.y),
                cause,
            })
        }
        {
            attempt_id: "m${U64.to_str(match_num)}-${b.id}",
            player_id: b.team,
            label: "${b.name} (M${U64.to_str(match_num)})",
            seed: m.seed,
            frames: b.frames,
            outcome,
        }
    })
}

commit_match : Model -> Model
commit_match = |m| {
    if m.committed or (m.phase != "won" and m.phase != "lost" and m.phase != "draw") {
        m
    } else {
        attempts = bots_to_overlay_attempts(m, m.match_num, m.phase)
        next_overlay = List.fold(attempts, m.overlay, |ovl, att| Overlay.add_attempt(ovl, att))
        p_pos = match player_bot(m.bots) {
            Ok(p) => { floor: m.rival_tier, x: U64.to_i64_wrap(p.x), y: U64.to_i64_wrap(p.y) }
            Err(_) => { floor: m.rival_tier, x: 0, y: 0 }
        }
        hist_outcome : RunHistory.Outcome
        hist_outcome = if m.phase == "won" {
            Cleared
        } else if m.phase == "lost" {
            Failed
        } else {
            Abandoned
        }
        death_cause = if m.phase == "won" {
            ""
        } else if m.phase == "draw" {
            "timeout-draw"
        } else {
            match_death_cause(m)
        }
        recorded = RunHistory.record(m.history, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.rival_tier,
            score: score(m),
            duration_ticks: m.ticks,
            death_cause,
            death_position: p_pos,
            loadout: List.map(m.player_script, op_to_str),
            outcome: hist_outcome,
        })
        next_best = if m.phase == "won" and (m.best_clear_ticks == 0 or m.ticks < m.best_clear_ticks) {
            m.ticks
        } else {
            m.best_clear_ticks
        }
        {
            ..m,
            unlocked_tier: if m.phase == "won" and m.rival_tier >= m.unlocked_tier and m.unlocked_tier < 5 { m.unlocked_tier + 1 } else { m.unlocked_tier },
            committed: Bool.True,
            overlay: next_overlay,
            playhead_tick: m.ticks,
            history: recorded.ledger,
            best_clear_ticks: next_best,
        }
    }
}

step_once : Model -> Model
step_once = |m| {
    if m.phase == "won" or m.phase == "lost" or m.phase == "draw" {
        m
    } else {
        next_tick = m.ticks + 1
        existing_projs = List.len(m.projectiles)
        st0 = {
            bots: m.bots,
            relays: m.relays,
            projectiles: m.projectiles,
            p1_control: m.p1_control,
            rival_control: m.rival_control,
        }
        st1 = run_bot_actions(st0, 0)
        resolved = resolve_projectiles(st1.bots, st1.projectiles, existing_projs, next_tick)
        decayed = decay_shields(resolved.bots)
        next_p1 = st1.p1_control + count_relays_owned(st1.relays, "p1")
        next_rv = st1.rival_control + count_relays_owned(st1.relays, "rival")
        framed = record_frames(decayed, next_tick)
        next_phase = evaluate_phase(next_tick, framed, next_p1, next_rv)
        summary = if next_phase == "won" {
            if m.rival_tier >= 5 {
                "CHAMPION! Victory vs ${rival_tier_name(m.rival_tier)} at tick ${U64.to_str(next_tick)} - ladder cleared! [Next] for an endless rematch (rivals +1 HP each win)."
            } else {
                "Victory vs ${rival_tier_name(m.rival_tier)} at tick ${U64.to_str(next_tick)}! Tier ${U64.to_str(m.rival_tier + 1)} unlocked - [Next] to advance, script kept."
            }
        } else if next_phase == "lost" {
            "Defeated by ${rival_tier_name(m.rival_tier)} at tick ${U64.to_str(next_tick)}. [Next] to retry Tier ${U64.to_str(m.rival_tier)}, script kept."
        } else if next_phase == "draw" {
            "Draw at tick ${U64.to_str(next_tick)}. [Next] to retry Tier ${U64.to_str(m.rival_tier)}, script kept."
        } else {
            "Tick ${U64.to_str(next_tick)} complete."
        }
        stepped = {
            ..m,
            ticks: next_tick,
            phase: next_phase,
            bots: framed,
            relays: st1.relays,
            projectiles: resolved.projectiles,
            p1_control: next_p1,
            rival_control: next_rv,
            playhead_tick: next_tick,
            notice: summary,
            show_records: Bool.False,
        }
        commit_match(stepped)
    }
}

step_n : Model, U64 -> Model
step_n = |m, count| {
    if count == 0 or m.phase == "won" or m.phase == "lost" or m.phase == "draw" {
        m
    } else {
        step_n(step_once(m), count - 1)
    }
}

run_to_end : Model -> Model
run_to_end = |m| step_n(m, max_ticks + 1)

# ---------------------------------------------------------------------------
# Command handling & state transitions
# ---------------------------------------------------------------------------

# Declared buttons (see view) send their bracketed label or bare word;
# both parse as the same command. The raw line stays in the snapshot log
# and replays deterministically, so the snapshot format is unchanged.
button_head : Str -> Str
button_head = |head| match head {
    "[step]" => "step"
    "[run]" => "run"
    "[reset]" => "reset"
    "[next]" => "next"
    "[preset]" => "preset"
    "[rival]" => "rival"
    "[arena]" => "arena"
    "[history]" => "history"
    "[replay]" => "replay"
    "[help]" => "help"
    "[hint]" => "hint"
    "tip" => "hint"
    "s" => "step"
    "r" => "run"
    "new" => "reset"
    "?" => "help"
    # Word-command aliases (text box / Quake terminal): same command, the
    # raw line is what the snapshot log stores, so replay is unchanged.
    "play" => "run"
    "fight" => "run"
    "battle" => "run"
    "go" => "run"
    "turn" => "step"
    "continue" => "next"
    "rematch" => "next"
    "restart" => "reset"
    "retry" => "reset"
    "again" => "reset"
    "script" => "prog"
    "program" => "prog"
    "bot" => "prog"
    "loadout" => "preset"
    "build" => "preset"
    "opponent" => "rival"
    "tier" => "rival"
    "level" => "rival"
    "difficulty" => "rival"
    "ledger" => "history"
    "board" => "arena"
    "map" => "arena"
    "playback" => "replay"
    "commands" => "help"
    "menu" => "help"
    other => other
}

# Extra words are never silently ignored (notably `wipe foo` must not wipe).
# `prog` subcommand arity is checked in handle_prog.
valid_arity : Str, List(Str) -> Bool
valid_arity = |head, tokens| {
    n = List.len(tokens)
    if head == "step" or head == "s" or head == "rival" or head == "preset" {
        n <= 2
    } else if head == "replay" {
        n <= 3
    } else if head == "prog" {
        Bool.True
    } else if List.any(["wipe", "help", "reset", "next", "run", "history", "arena", "records", "hint"], |c| c == head) {
        n == 1
    } else {
        Bool.True
    }
}

match_over : Model -> Bool
match_over = |m| m.phase == "won" or m.phase == "lost" or m.phase == "draw"

script_is_preset : Model, Str -> Bool
script_is_preset = |m, name| match preset_script(name) {
    Ok(ops) => m.player_script == ops
    Err(_) => Bool.False
}

# Bare `preset` / [Preset] cycles hunter -> fortress -> hacker -> swarmer
# -> hunter (a custom script cycles to hunter), so the button needs no arg.
next_preset_name : Model -> Str
next_preset_name = |m| {
    if script_is_preset(m, "hunter") { "fortress" }
    else if script_is_preset(m, "fortress") { "hacker" }
    else if script_is_preset(m, "hacker") { "swarmer" }
    else { "hunter" }
}

load_preset : Model, Str -> Model
load_preset = |m, name| match preset_script(name) {
    Ok(ops) =>
        reset_arena({ ..m, player_script: ops }, m.rival_tier, "Loaded preset '${name}' (${U64.to_str(List.len(ops))} ops); arena reset, Tier ${U64.to_str(m.rival_tier)} kept. [Preset] cycles presets.")
    Err(_) =>
        { ..m, notice: "Unknown preset '${name}'. Choose: hunter, fortress, hacker, swarmer.", show_records: Bool.False }
}

# `next` after match end: a win advances the rival tier (capped at 5,
# where it becomes an endless rematch), a loss/draw retries the same
# tier. reset_arena carries player_script/history/overlay over via `..m`,
# so the script is always kept. Mid-match it only explains itself.
advance_next : Model -> Model
advance_next = |m| {
    if m.phase == "won" {
        next_tier = if m.rival_tier >= 5 { 5 } else { m.rival_tier + 1 }
        notice = if m.rival_tier >= 5 {
            "Endless rematch Lv${U64.to_str(m.endless_level + 1)}: Tier 5 ${rival_tier_name(5)} rivals +${U64.to_str(if m.endless_level + 1 > 10 { 10 } else { m.endless_level + 1 })} HP, script kept."
        } else {
            "Next: Tier ${U64.to_str(next_tier)} ${rival_tier_name(next_tier)}, script kept."
        }
        seeded = if m.rival_tier >= 5 { { ..m, endless_level: m.endless_level + 1 } } else { m }
        base = reset_arena(seeded, next_tier, notice)
        { ..base, unlocked_tier: if m.unlocked_tier > next_tier { m.unlocked_tier } else { next_tier } }
    } else if m.phase == "lost" or m.phase == "draw" {
        reset_arena(m, m.rival_tier, "Retry Tier ${U64.to_str(m.rival_tier)} ${rival_tier_name(m.rival_tier)}, script kept.")
    } else {
        { ..m, notice: "Next unlocks after the match ends - [Step]/[Run] to finish, then [Next].", show_records: Bool.False }
    }
}

apply_command : Model, Str -> Model
apply_command = |m, raw| {
    line = trim_ascii(raw)
    if Str.is_empty(line) {
        { ..m, notice: "Type a command or tap a button below - [Help] lists commands.", show_records: Bool.False }
    } else if has_pipe(line) {
        # `|` is the snapshot separator; explain instead of silently
        # ignoring. update() does not log this line (see there).
        { ..m, notice: "Commands cannot contain '|'. Try help.", show_records: Bool.False }
    } else {
        tokens = split_spaces(line)
        head = button_head(match List.get(tokens, 0) {
            Ok(h) => to_lower_ascii(h)
            Err(_) => ""
        })
        if head == "tick" {
            m
        } else if !valid_arity(head, tokens) {
            { ..m, notice: "Too many words for '${head}'. Try help.", show_records: Bool.False }
        } else if head == "wipe" {
            init(m.seed)
        } else if head == "help" or head == "?" {
            {
                ..m,
                notice: "GOAL: destroy rivals or reach 25 control with a lead by tick 40; win tiers 1-5, then endless rematches. prog clear|add <op>|preset [name]|load <s1;s2>|export | preset [name] | rival [1-5] | step [1-50] | run (play/fight) | reset (restart) | next (continue) | hint (max 3, -25 score debt each) | replay [tick n] | history | arena | wipe",
                show_records: Bool.False,
            }
        } else if head == "reset" or head == "new" {
            # reset_arena spreads `..m` and respawns from m.player_script,
            # so reset keeps both the script and the current rival tier.
            reset_arena(m, m.rival_tier, "Arena reset for Tier ${U64.to_str(m.rival_tier)} ${rival_tier_name(m.rival_tier)}, script kept.")
        } else if head == "next" {
            advance_next(m)
        } else if head == "preset" {
            match List.get(tokens, 1) {
                Err(_) => load_preset(m, next_preset_name(m))
                Ok(name) => load_preset(m, to_lower_ascii(name))
            }
        } else if head == "step" or head == "s" {
            if match_over(m) {
                { ..m, notice: "Match over (${m.phase}). [Next] to continue or [Reset] to replay Tier ${U64.to_str(m.rival_tier)}.", show_records: Bool.False }
            } else {
                match List.get(tokens, 1) {
                    Err(_) => step_once(m)
                    Ok(n_str) => match U64.from_str(n_str) {
                        Ok(n) =>
                            if n >= 1 and n <= 50 {
                                step_n(m, n)
                            } else {
                                { ..m, notice: "Usage: step [1-50] (got ${n_str})", show_records: Bool.False }
                            }
                        Err(_) => { ..m, notice: "Usage: step [1-50]", show_records: Bool.False }
                    }
                }
            }
        } else if head == "run" or head == "r" {
            if match_over(m) {
                { ..m, notice: "Match over (${m.phase}). [Next] to continue or [Reset] to replay Tier ${U64.to_str(m.rival_tier)}.", show_records: Bool.False }
            } else {
                run_to_end(m)
            }
        } else if head == "rival" {
            match List.get(tokens, 1) {
                Ok(t_str) => match U64.from_str(t_str) {
                    Ok(t) =>
                        if t >= 1 and t <= 5 and t > m.unlocked_tier {
                            { ..m, notice: "Tier ${U64.to_str(t)} locked. Beat Tier ${U64.to_str(m.unlocked_tier)} (${rival_tier_name(m.unlocked_tier)}) to unlock it.", show_records: Bool.False }
                        } else if t >= 1 and t <= 5 {
                            reset_arena(m, t, "Loaded Tier ${U64.to_str(t)} rival: ${rival_tier_name(t)}.")
                        } else {
                            { ..m, notice: "Rival tier must be 1..5.", show_records: Bool.False }
                        }
                    Err(_) => { ..m, notice: "Usage: rival <1-5>", show_records: Bool.False }
                }
                Err(_) =>
                    # Bare `rival` / [Rival] cycles unlocked tiers only;
                    # with nothing unlocked it explains instead of resetting.
                    if m.unlocked_tier <= 1 {
                        { ..m, notice: "Tier 2 locked. Beat Tier 1 (${rival_tier_name(1)}) to unlock more rivals.", show_records: Bool.False }
                    } else {
                        next_tier = if m.rival_tier >= m.unlocked_tier { 1 } else { m.rival_tier + 1 }
                        reset_arena(m, next_tier, "Loaded Tier ${U64.to_str(next_tier)} rival: ${rival_tier_name(next_tier)} (unlocked ${U64.to_str(m.unlocked_tier)}/5), script kept.")
                    }
            }
        } else if head == "history" {
            { ..m, view_mode: History, notice: "Viewing RunHistory match ledger.", show_records: Bool.False }
        } else if head == "arena" {
            { ..m, view_mode: Arena, notice: "Viewing arena.", show_records: Bool.False }
        } else if head == "replay" {
            match tokens {
                [_] => {
                    next_mode = match m.view_mode {
                        Replay => Arena
                        _ => Replay
                    }
                    { ..m, view_mode: next_mode, notice: "Overlay replay view toggled.", show_records: Bool.False }
                }
                [_, sub, tick_str] =>
                    if to_lower_ascii(sub) == "tick" {
                        match U64.from_str(tick_str) {
                            Ok(t) => {
                                dur = Overlay.duration_ticks(active_overlay(m))
                                clamped = if t > dur { dur } else { t }
                                {
                                    ..m,
                                    view_mode: Replay,
                                    playhead_tick: clamped,
                                    notice: "Overlay playhead at tick ${U64.to_str(clamped)}/${U64.to_str(dur)}.",
                                    show_records: Bool.False,
                                }
                            }
                            Err(_) => { ..m, notice: "Usage: replay tick <n>", show_records: Bool.False }
                        }
                    } else {
                        { ..m, notice: "Usage: replay [tick <n>]", show_records: Bool.False }
                    }
                _ => { ..m, notice: "Usage: replay [tick <n>]", show_records: Bool.False }
            }
        } else if head == "prog" {
            handle_prog(m, tokens, line)
        } else if head == "hint" {
            if match_over(m) {
                { ..m, notice: "Match over (${m.phase}, grade ${grade(m)}). No hint needed - [Next] to continue.", show_records: Bool.False }
            } else if m.hints_used >= 3 {
                { ..m, notice: "Hints exhausted (3/3). Reprogram from the bot lines: pc, last_action, seen_dir.", show_records: Bool.False }
            } else {
                used = m.hints_used + 1
                { ..m, hints_used: used, notice: "HINT ${U64.to_str(used)}/3 (-25 score debt): ${hint_text(m)}", show_records: Bool.False }
            }
        } else if head == "records" {
            { ..m, notice: "records is stdio-only; here use history/replay, or prog export for your script.", show_records: Bool.False }
        } else {
            { ..m, notice: "Unknown command: ${line}. Try help.", show_records: Bool.False }
        }
    }
}

handle_prog : Model, List(Str), Str -> Model
handle_prog = |m, tokens, full_line| {
    sub = match List.get(tokens, 1) {
        Ok(s) => to_lower_ascii(s)
        Err(_) => ""
    }
    if sub == "clear" {
        if List.len(tokens) > 2 {
            { ..m, notice: "Usage: prog clear", show_records: Bool.False }
        } else {
            reset_arena({ ..m, player_script: [] }, m.rival_tier, "Script cleared (0/${U64.to_str(max_script_len)}); arena reset. Add ops or load a preset before running.")
        }
    } else if sub == "preset" {
        if List.len(tokens) > 3 {
            { ..m, notice: "Usage: prog preset [hunter|fortress|hacker|swarmer]", show_records: Bool.False }
        } else {
            match List.get(tokens, 2) {
                Ok(n) => load_preset(m, to_lower_ascii(n))
                Err(_) => load_preset(m, next_preset_name(m))
            }
        }
    } else if sub == "add" {
        if List.len(m.player_script) >= max_script_len {
            { ..m, notice: "Script full (${U64.to_str(max_script_len)} ops max).", show_records: Bool.False }
        } else {
            op_tokens = List.drop_first(tokens, 2)
            op_text = Str.join_with(op_tokens, " ")
            match parse_op(op_text) {
                Ok(op) => {
                    next_script = List.append(m.player_script, op)
                    reset_arena({ ..m, player_script: next_script }, m.rival_tier, "Added: ${op_to_str(op)} (${U64.to_str(List.len(next_script))}/${U64.to_str(max_script_len)}); arena reset, Tier ${U64.to_str(m.rival_tier)} kept.")
                }
                Err(_) =>
                    { ..m, notice: "Invalid op '${op_text}'. Use MOVE|FIRE N|E|S|W (or north/east/south/west), SCAN, SHIELD, HACK, NOP, IF_SEEN <op>.", show_records: Bool.False }
            }
        }
    } else if sub == "load" {
        payload = trim_ascii(Str.join_with(List.drop_first(tokens, 2), " "))
        match parse_script(payload) {
            Ok(ops) =>
                reset_arena({ ..m, player_script: ops }, m.rival_tier, "Loaded ${U64.to_str(List.len(ops))} ops from text script; arena reset, Tier ${U64.to_str(m.rival_tier)} kept.")
            Err(_) =>
                { ..m, notice: "Invalid script. Use semicolon-separated ops (1..${U64.to_str(max_script_len)}).", show_records: Bool.False }
        }
    } else if sub == "export" or sub == "share" or sub == "show" {
        if List.len(tokens) > 2 {
            { ..m, notice: "Usage: prog export", show_records: Bool.False }
        } else {
            { ..m, notice: "SHARE: ${script_to_str(m.player_script)}", show_records: Bool.False }
        }
    } else {
        { ..m, notice: "Usage: prog clear|add <op>|preset <name>|load <ops>|export (${full_line})", show_records: Bool.False }
    }
}

canonical_num : Str -> Str
canonical_num = |s| match U64.from_str(s) {
    Ok(n) => U64.to_str(n)
    Err(_) => to_lower_ascii(s)
}

# Canonical form logged on the snapshot tape: aliases/brackets/case/tabs/
# extra spaces/leading zeros and script-op spellings all collapse, so the
# same play always snapshots identically however it was typed.
canonical_command : Str -> Str
canonical_command = |line| {
    tokens = split_spaces(line)
    head = button_head(match List.get(tokens, 0) {
        Ok(h) => to_lower_ascii(h)
        Err(_) => ""
    })
    rest = List.drop_first(tokens, 1)
    lower_rest = List.map(rest, to_lower_ascii)
    if head == "prog" {
        sub = match List.get(tokens, 1) {
            Ok(s0) => to_lower_ascii(s0)
            Err(_) => ""
        }
        tail = List.drop_first(tokens, 2)
        if sub == "add" {
            match parse_op(Str.join_with(tail, " ")) {
                Ok(op) => "prog add ${op_to_str(op)}"
                Err(_) => Str.join_with(List.concat(["prog", "add"], List.map(tail, to_lower_ascii)), " ")
            }
        } else if sub == "load" {
            match parse_script(Str.join_with(tail, " ")) {
                Ok(ops) => "prog load ${script_to_str(ops)}"
                Err(_) => Str.join_with(List.concat(["prog", "load"], List.map(tail, to_lower_ascii)), " ")
            }
        } else if sub == "share" or sub == "show" {
            Str.join_with(List.concat(["prog", "export"], List.map(tail, to_lower_ascii)), " ")
        } else {
            Str.join_with(List.concat(["prog"], lower_rest), " ")
        }
    } else if head == "step" or head == "rival" {
        match List.get(tokens, 1) {
            Ok(arg) => "${head} ${canonical_num(arg)}"
            Err(_) => head
        }
    } else if head == "replay" and List.len(tokens) == 3 {
        sub = match List.get(tokens, 1) {
            Ok(s0) => to_lower_ascii(s0)
            Err(_) => ""
        }
        arg = match List.get(tokens, 2) {
            Ok(a0) => canonical_num(a0)
            Err(_) => ""
        }
        "replay ${sub} ${arg}"
    } else {
        Str.join_with(List.concat([head], lower_rest), " ")
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    line = trim_ascii(raw)
    if to_lower_ascii(line) == "tick" {
        m
    } else if Str.is_empty(line) or has_pipe(line) {
        # Explain, but never log: an empty/pipe line cannot round-trip in
        # the pipe-delimited snapshot. Only the notice differs on restore.
        apply_command(m, line)
    } else {
        canonical = canonical_command(line)
        if canonical == "wipe" {
            init(m.seed)
        } else {
            next = apply_command(m, canonical)
            # Notice-only outcomes (unknown/usage/locked/help/export...)
            # change no game state: explain, but keep them off the tape.
            if { ..next, notice: m.notice, show_records: m.show_records } == m {
                next
            } else {
                { ..next, log: List.append(m.log, canonical), show_records: Bool.False }
            }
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
replay_step : [Live(Model), Forged(Model)], Str -> [Live(Model), Forged(Model)]
replay_step = |acc, cmd| match acc {
    Forged(_) => acc
    Live(m) => {
        lowered = to_lower_ascii(trim_ascii(cmd))
        if Str.is_empty(trim_ascii(cmd)) or has_pipe(cmd) or lowered == "tick" or lowered == "wipe" {
            Forged(m)
        } else {
            next = apply_command(m, cmd)
            if next == m {
                Forged(m)
            } else {
                Live({ ..next, log: List.append(m.log, cmd), show_records: Bool.False })
            }
        }
    }
}

restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init,
        update: stdio_update,
        view: stdio_view,
    }
}

grid_w : U64
grid_w = 13

grid_h : U64
grid_h = 9

max_ticks : U64
max_ticks = 40

control_goal : U64
control_goal = 25

max_script_len : U64
max_script_len = 16

player_max_hp : U64
player_max_hp = 10

default_overlay_cap : U64
default_overlay_cap = 64

# ---------------------------------------------------------------------------
# Arena geometry & presets
# ---------------------------------------------------------------------------

is_wall : U64, U64 -> Bool
is_wall = |x, y| {
    if x == 0 or y == 0 or x >= grid_w - 1 or y >= grid_h - 1 {
        Bool.True
    } else if (x == 4 or x == 8) and (y == 3 or y == 5) {
        Bool.True
    } else {
        Bool.False
    }
}

initial_relays : List(Relay)
initial_relays = [
    { id: "relay-n", x: 6, y: 2, owner: "" },
    { id: "relay-c", x: 6, y: 4, owner: "" },
    { id: "relay-s", x: 6, y: 6, owner: "" },
]

hunter_script : List(Op)
hunter_script = [
    Base(Scan),
    IfSeen(Fire(E)),
    Base(Move(E)),
    Base(Scan),
    IfSeen(Fire(E)),
    Base(Shield),
    Base(Hack),
    Base(Fire(E)),
]

preset_script : Str -> Try(List(Op), [UnknownPreset])
preset_script = |name| match name {
    "hunter" => Ok(hunter_script)
    "fortress" => Ok([
        Base(Shield),
        Base(Scan),
        IfSeen(Fire(E)),
        Base(Hack),
        Base(Shield),
        Base(Fire(E)),
        Base(Scan),
        IfSeen(Fire(S)),
    ])
    "hacker" => Ok([
        Base(Move(E)),
        Base(Move(E)),
        Base(Move(E)),
        Base(Hack),
        Base(Shield),
        Base(Scan),
        IfSeen(Fire(E)),
        Base(Move(N)),
        Base(Hack),
        Base(Move(S)),
        Base(Move(S)),
        Base(Hack),
    ])
    "swarmer" => Ok([
        Base(Move(E)),
        Base(Fire(E)),
        Base(Move(E)),
        Base(Fire(E)),
        Base(Hack),
        Base(Move(N)),
        Base(Fire(E)),
        Base(Move(S)),
        Base(Fire(E)),
    ])
    _ => Err(UnknownPreset)
}

default_script : List(Op)
default_script = hunter_script

rival_tier_name : U64 -> Str
rival_tier_name = |tier| {
    if tier == 1 { "RelayScout" }
    else if tier == 2 { "Gatekeeper" }
    else if tier == 3 { "CipherNode" }
    else if tier == 4 { "SentinelPair" }
    else { "ApexCluster" }
}

make_bot : Str, Str, Str, Str, U64, U64, U64, List(Op) -> Bot
make_bot = |id, name, team, glyph, x, y, hp, script| {
    id,
    name,
    team,
    glyph,
    x,
    y,
    hp,
    max_hp: hp,
    shield: 0,
    pc: 0,
    seen: Bool.False,
    seen_dir: if team == "p1" { E } else { W },
    script,
    last_action: "spawn",
    last_hit_by: "",
    death_tick: 0,
    frames: [{ tick: 0, x: U64.to_i64_wrap(x), y: U64.to_i64_wrap(y), state: "spawn" }],
}

rival_bots_for_tier : U64 -> List(Bot)
rival_bots_for_tier = |tier| {
    if tier == 1 {
        [
            make_bot("r1", "RelayScout", "rival", "R", 10, 4, 6, [
                Base(Move(W)),
                Base(Nop),
                Base(Scan),
                Base(Fire(W)),
                Base(Nop),
                Base(Move(W)),
                Base(Hack),
                Base(Nop),
            ]),
        ]
    } else if tier == 2 {
        [
            make_bot("r1", "Gatekeeper", "rival", "R", 10, 4, 8, [
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Fire(W)),
                Base(Shield),
                Base(Move(W)),
            ]),
        ]
    } else if tier == 3 {
        [
            make_bot("r1", "Cipher-A", "rival", "1", 10, 4, 7, [
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
                Base(Fire(W)),
            ]),
            make_bot("r2", "Cipher-B", "rival", "2", 10, 2, 7, [
                Base(Move(W)),
                Base(Move(W)),
                Base(Fire(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Scan),
                IfSeen(Fire(W)),
                Base(Shield),
            ]),
        ]
    } else if tier == 4 {
        [
            make_bot("r1", "Sentinel-A", "rival", "1", 10, 2, 9, [
                Base(Shield),
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Fire(W)),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
            make_bot("r2", "Sentinel-B", "rival", "2", 10, 6, 9, [
                Base(Shield),
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Fire(W)),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
        ]
    } else {
        [
            make_bot("r1", "Apex-Core", "rival", "1", 10, 4, 8, [
                Base(Move(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Fire(W)),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
            make_bot("r2", "Apex-North", "rival", "2", 10, 2, 8, [
                Base(Move(W)),
                Base(Fire(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
            make_bot("r3", "Apex-South", "rival", "3", 10, 6, 8, [
                Base(Move(W)),
                Base(Fire(W)),
                Base(Move(W)),
                Base(Move(W)),
                Base(Hack),
                Base(Shield),
                Base(Scan),
                IfSeen(Fire(W)),
            ]),
        ]
    }
}

spawn_bots : U64, List(Op) -> List(Bot)
spawn_bots = |tier, script| spawn_bots_seeded(tier, script, 0)

# The seed rotates each rival's starting program counter, so rival timing
# (when it moves, scans, fires, hacks) varies by seed. Seed 0 is the legacy
# spawn (pc 0 for everyone), preserving old seed-0 snapshots exactly.
spawn_bots_seeded : U64, List(Op), U64 -> List(Bot)
spawn_bots_seeded = |tier, script, seed| {
    p1 = make_bot("p1", "Player", "p1", "@", 2, 4, player_max_hp, script)
    rivals = List.map_with_index(rival_bots_for_tier(tier), |b, i| {
        n = List.len(b.script)
        if seed == 0 or n == 0 { b } else { { ..b, pc: (seed + i) % n } }
    })
    List.concat([p1], rivals)
}

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    {
        seed: clean_seed,
        rival_tier: 1,
        unlocked_tier: 1,
        endless_level: 0,
        forfeits: 0,
        hints_used: 0,
        ticks: 0,
        match_num: 1,
        phase: "ready",
        player_script: default_script,
        bots: spawn_bots_seeded(1, default_script, clean_seed),
        relays: initial_relays,
        projectiles: [],
        p1_control: 0,
        rival_control: 0,
        committed: Bool.False,
        overlay: Overlay.empty_with_cap(default_overlay_cap),
        playhead_tick: 0,
        history: RunHistory.empty,
        best_clear_ticks: 0,
        view_mode: Arena,
        notice: "Edit script with prog commands, then step or run.",
        log: [],
        show_records: Bool.False,
    }
}

reset_arena : Model, U64, Str -> Model
reset_arena = |m, tier, notice| {
    next_match = if m.committed or m.ticks > 0 { m.match_num + 1 } else { m.match_num }
    # Endless rematches escalate: each Tier 5 win adds +1 HP to every rival
    # bot in later Tier 5 arenas (capped at +10). reset/rival keep the level
    # via `..m`; only wipe clears it.
    buff = if tier >= 5 { if m.endless_level > 10 { 10 } else { m.endless_level } } else { 0 }
    buffed = List.map(spawn_bots_seeded(tier, m.player_script, m.seed), |b|
        if b.team != "p1" and buff > 0 { { ..b, hp: b.hp + buff, max_hp: b.max_hp + buff } } else { b }
    )
    # Abandoning a live (started, unfinished) match via reset / preset /
    # rival / script edit is a recorded forfeit with score debt, so a loss
    # cannot be dodged for free. Finished or unstarted arenas are free.
    live = m.ticks > 0 and !m.committed and m.phase == "in_progress"
    next_forfeits = if live { m.forfeits + 1 } else { m.forfeits }
    next_history = if live {
        p_pos = match player_bot(m.bots) {
            Ok(pb) => { floor: m.rival_tier, x: U64.to_i64_wrap(pb.x), y: U64.to_i64_wrap(pb.y) }
            Err(_) => { floor: m.rival_tier, x: 0, y: 0 }
        }
        hist_outcome : RunHistory.Outcome
        hist_outcome = Abandoned
        recorded = RunHistory.record(m.history, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.rival_tier,
            score: score({ ..m, forfeits: next_forfeits }),
            duration_ticks: m.ticks,
            death_cause: "forfeit",
            death_position: p_pos,
            loadout: List.map(m.player_script, op_to_str),
            outcome: hist_outcome,
        })
        recorded.ledger
    } else {
        m.history
    }
    next_notice = if live {
        "${notice} Live match forfeited: recorded in history, -25 score debt (forfeits ${U64.to_str(next_forfeits)})."
    } else {
        notice
    }
    {
        ..m,
        forfeits: next_forfeits,
        history: next_history,
        rival_tier: tier,
        ticks: 0,
        match_num: next_match,
        phase: "ready",
        bots: buffed,
        relays: initial_relays,
        projectiles: [],
        p1_control: 0,
        rival_control: 0,
        committed: Bool.False,
        playhead_tick: 0,
        view_mode: Arena,
        notice: next_notice,
        show_records: Bool.False,
    }
}

# ---------------------------------------------------------------------------
# Instruction encoding & parsing
# ---------------------------------------------------------------------------

dir_to_str : Dir -> Str
dir_to_str = |d| match d {
    N => "N"
    E => "E"
    S => "S"
    W => "W"
}

dir_glyph : Dir -> Str
dir_glyph = |d| match d {
    N => "^"
    E => ">"
    S => "v"
    W => "<"
}

parse_dir : Str -> Try(Dir, [BadDir])
parse_dir = |s| {
    u = to_upper_ascii(s)
    if u == "N" or u == "NORTH" or u == "UP" { Ok(N) }
    else if u == "E" or u == "EAST" or u == "RIGHT" { Ok(E) }
    else if u == "S" or u == "SOUTH" or u == "DOWN" { Ok(S) }
    else if u == "W" or u == "WEST" or u == "LEFT" { Ok(W) }
    else { Err(BadDir) }
}

base_op_to_str : BaseOp -> Str
base_op_to_str = |op| match op {
    Move(d) => "MOVE ${dir_to_str(d)}"
    Scan => "SCAN"
    Fire(d) => "FIRE ${dir_to_str(d)}"
    Shield => "SHIELD"
    Hack => "HACK"
    Nop => "NOP"
}

op_to_str : Op -> Str
op_to_str = |op| match op {
    Base(b) => base_op_to_str(b)
    IfSeen(b) => "IF_SEEN ${base_op_to_str(b)}"
}

script_to_str : List(Op) -> Str
script_to_str = |ops|
    if List.is_empty(ops) {
        "(empty)"
    } else {
        Str.join_with(List.map(ops, op_to_str), ";")
    }

parse_base_tokens : List(Str) -> Try(BaseOp, [BadOp])
parse_base_tokens = |tokens| match tokens {
    [head] => {
        u = to_upper_ascii(head)
        if u == "SCAN" { Ok(Scan) }
        else if u == "SHIELD" { Ok(Shield) }
        else if u == "HACK" { Ok(Hack) }
        else if u == "NOP" { Ok(Nop) }
        else { Err(BadOp) }
    }
    [head, arg] => {
        u = to_upper_ascii(head)
        if u == "MOVE" {
            match parse_dir(arg) {
                Ok(d) => Ok(Move(d))
                Err(_) => Err(BadOp)
            }
        } else if u == "FIRE" {
            match parse_dir(arg) {
                Ok(d) => Ok(Fire(d))
                Err(_) => Err(BadOp)
            }
        } else {
            Err(BadOp)
        }
    }
    _ => Err(BadOp)
}

parse_op : Str -> Try(Op, [BadOp])
parse_op = |raw| {
    tokens = split_spaces(raw)
    match tokens {
        [first, .. as rest] =>
            if to_upper_ascii(first) == "IF_SEEN" {
                match parse_base_tokens(rest) {
                    Ok(b) => Ok(IfSeen(b))
                    Err(_) => Err(BadOp)
                }
            } else {
                match parse_base_tokens(tokens) {
                    Ok(b) => Ok(Base(b))
                    Err(_) => Err(BadOp)
                }
            }
        [] => Err(BadOp)
    }
}

parse_script : Str -> Try(List(Op), [BadScript])
parse_script = |raw| {
    parts = List.keep_if(List.map(split_byte(raw, 59), trim_ascii), |p| !Str.is_empty(p))
    if List.is_empty(parts) or List.len(parts) > max_script_len {
        Err(BadScript)
    } else {
        result = List.fold(parts, Ok([]), |acc, part| match acc {
            Err(_) => Err(BadScript)
            Ok(ops) => match parse_op(part) {
                Ok(op) => Ok(List.append(ops, op))
                Err(_) => Err(BadScript)
            }
        })
        result
    }
}

# ---------------------------------------------------------------------------
# Pure UTF-8 ASCII helpers
# ---------------------------------------------------------------------------

is_space_byte : U8 -> Bool
is_space_byte = |b| b == 32 or b == 9 or b == 13 or b == 10

trim_bytes_start : List(U8), U64 -> U64
trim_bytes_start = |bytes, idx| {
    if idx >= List.len(bytes) {
        idx
    } else {
        b = List.get(bytes, idx) ?? 32
        if is_space_byte(b) { trim_bytes_start(bytes, idx + 1) } else { idx }
    }
}

trim_bytes_end : List(U8), U64 -> U64
trim_bytes_end = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = List.get(bytes, end - 1) ?? 32
        if is_space_byte(b) { trim_bytes_end(bytes, end - 1) } else { end }
    }
}

trim_ascii : Str -> Str
trim_ascii = |s| {
    bytes = Str.to_utf8(s)
    start = trim_bytes_start(bytes, 0)
    end = trim_bytes_end(bytes, List.len(bytes))
    if end <= start { "" } else { RocText.text_of(List.sublist(bytes, { start, len: end - start })) }
}

to_lower_ascii : Str -> Str
to_lower_ascii = |s|
    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

to_upper_ascii : Str -> Str
to_upper_ascii = |s|
    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

split_byte : Str, U8 -> List(Str)
split_byte = |s, sep| split_byte_loop(Str.to_utf8(s), sep, 0, [], [])

split_byte_loop : List(U8), U8, U64, List(U8), List(Str) -> List(Str)
split_byte_loop = |bytes, sep, idx, cur, out| {
    if idx >= List.len(bytes) {
        List.append(out, RocText.text_of(cur))
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == sep {
            split_byte_loop(bytes, sep, idx + 1, [], List.append(out, RocText.text_of(cur)))
        } else {
            split_byte_loop(bytes, sep, idx + 1, List.append(cur, b), out)
        }
    }
}

split_spaces : Str -> List(Str)
split_spaces = |s| {
    spaced = RocText.text_of(List.map(Str.to_utf8(trim_ascii(s)), |b| if b == 9 or b == 13 { 32 } else { b }))
    List.keep_if(List.map(split_byte(spaced, 32), trim_ascii), |tok| !Str.is_empty(tok))
}

has_pipe : Str -> Bool
has_pipe = |s| List.any(Str.to_utf8(s), |b| b == 124)

# ---------------------------------------------------------------------------
# Deterministic Tick VM
# ---------------------------------------------------------------------------

step_coord : U64, U64, Dir -> Try({ x : U64, y : U64 }, [OutOfBounds])
step_coord = |x, y, dir| match dir {
    N => if y == 0 { Err(OutOfBounds) } else { Ok({ x, y: y - 1 }) }
    S => if y + 1 >= grid_h { Err(OutOfBounds) } else { Ok({ x, y: y + 1 }) }
    W => if x == 0 { Err(OutOfBounds) } else { Ok({ x: x - 1, y }) }
    E => if x + 1 >= grid_w { Err(OutOfBounds) } else { Ok({ x: x + 1, y }) }
}

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2| RocNum.abs_diff(x1, x2) + RocNum.abs_diff(y1, y2)

living_bot_at : List(Bot), U64, U64 -> Bool
living_bot_at = |bots, x, y| List.any(bots, |b| b.hp > 0 and b.x == x and b.y == y)

los_enemy_in_dir : List(Bot), Str, U64, U64, Dir -> Bool
los_enemy_in_dir = |bots, my_team, x, y, dir| {
    match step_coord(x, y, dir) {
        Err(_) => Bool.False
        Ok(next) =>
            if is_wall(next.x, next.y) {
                Bool.False
            } else if List.any(bots, |b| b.hp > 0 and b.team != my_team and b.x == next.x and b.y == next.y) {
                Bool.True
            } else {
                los_enemy_in_dir(bots, my_team, next.x, next.y, dir)
            }
    }
}

scan_for_enemy : List(Bot), Bot -> { seen : Bool, dir : Dir }
scan_for_enemy = |bots, bot| {
    if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, N) { { seen: Bool.True, dir: N } }
    else if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, E) { { seen: Bool.True, dir: E } }
    else if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, S) { { seen: Bool.True, dir: S } }
    else if los_enemy_in_dir(bots, bot.team, bot.x, bot.y, W) { { seen: Bool.True, dir: W } }
    else { { seen: Bool.False, dir: bot.seen_dir } }
}

hack_nearby_relay : List(Relay), Bot -> { relays : List(Relay), captured : Bool }
hack_nearby_relay = |relays, bot|
    hack_loop(relays, bot, 0, [])

hack_loop : List(Relay), Bot, U64, List(Relay) -> { relays : List(Relay), captured : Bool }
hack_loop = |relays, bot, idx, acc| {
    match List.get(relays, idx) {
        Err(_) => { relays: acc, captured: Bool.False }
        Ok(r) =>
            if r.owner != bot.team and manhattan(bot.x, bot.y, r.x, r.y) <= 1 {
                updated = { ..r, owner: bot.team }
                rest = List.sublist(relays, { start: idx + 1, len: List.len(relays) - (idx + 1) })
                { relays: List.concat(List.append(acc, updated), rest), captured: Bool.True }
            } else {
                hack_loop(relays, bot, idx + 1, List.append(acc, r))
            }
    }
}

replace_bot : List(Bot), U64, Bot -> List(Bot)
replace_bot = |bots, target_idx, updated|
    List.map_with_index(bots, |b, i| if i == target_idx { updated } else { b })

fetch_op : Bot -> Op
fetch_op = |bot| {
    n = List.len(bot.script)
    if n == 0 {
        Base(Nop)
    } else {
        match List.get(bot.script, bot.pc % n) {
            Ok(op) => op
            Err(_) => Base(Nop)
        }
    }
}

execute_base_op :
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 },
    U64,
    Bot,
    BaseOp ->
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 }
execute_base_op = |st, idx, bot, base| match base {
    Nop => {
        next_bot = { ..bot, last_action: "nop" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Shield => {
        next_shield = if bot.shield < 2 { 2 } else { bot.shield }
        next_bot = { ..bot, shield: next_shield, last_action: "shield" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Scan => {
        res = scan_for_enemy(st.bots, bot)
        next_bot = { ..bot, seen: res.seen, seen_dir: res.dir, last_action: "scan" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Move(dir) => {
        next_bot = match step_coord(bot.x, bot.y, dir) {
            Ok(pos) =>
                if !is_wall(pos.x, pos.y) and !living_bot_at(st.bots, pos.x, pos.y) {
                    { ..bot, x: pos.x, y: pos.y, last_action: "move" }
                } else {
                    { ..bot, last_action: "blocked" }
                }
            Err(_) => { ..bot, last_action: "blocked" }
        }
        { ..st, bots: replace_bot(st.bots, idx, next_bot) }
    }
    Fire(dir) => {
        next_projs = match step_coord(bot.x, bot.y, dir) {
            Ok(pos) =>
                if !is_wall(pos.x, pos.y) {
                    List.append(st.projectiles, { x: pos.x, y: pos.y, dir, owner_id: bot.id, team: bot.team })
                } else {
                    st.projectiles
                }
            Err(_) => st.projectiles
        }
        next_bot = { ..bot, last_action: "fire" }
        { ..st, bots: replace_bot(st.bots, idx, next_bot), projectiles: next_projs }
    }
    Hack => {
        res = hack_nearby_relay(st.relays, bot)
        next_p1 = if res.captured and bot.team == "p1" { st.p1_control + 2 } else { st.p1_control }
        next_rv = if res.captured and bot.team != "p1" { st.rival_control + 2 } else { st.rival_control }
        next_bot = { ..bot, last_action: if res.captured { "hack" } else { "hack-miss" } }
        {
            ..st,
            bots: replace_bot(st.bots, idx, next_bot),
            relays: res.relays,
            p1_control: next_p1,
            rival_control: next_rv,
        }
    }
}

run_bot_actions :
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 },
    U64 ->
    { bots : List(Bot), relays : List(Relay), projectiles : List(Projectile), p1_control : U64, rival_control : U64 }
run_bot_actions = |st, idx| {
    match List.get(st.bots, idx) {
        Err(_) => st
        Ok(bot) =>
            if bot.hp == 0 {
                run_bot_actions(st, idx + 1)
            } else {
                op = fetch_op(bot)
                advanced = { ..bot, pc: bot.pc + 1 }
                st1 = { ..st, bots: replace_bot(st.bots, idx, advanced) }
                st2 = match op {
                    Base(b) => execute_base_op(st1, idx, advanced, b)
                    IfSeen(b) =>
                        if advanced.seen {
                            # Fire/Move aim where the enemy was actually seen,
                            # and the sighting is consumed (no stale firing).
                            aimed = match b {
                                Fire(_) => Fire(advanced.seen_dir)
                                Move(_) => Move(advanced.seen_dir)
                                other => other
                            }
                            st_exec = execute_base_op(st1, idx, advanced, aimed)
                            match List.get(st_exec.bots, idx) {
                                Ok(nb) => { ..st_exec, bots: replace_bot(st_exec.bots, idx, { ..nb, seen: Bool.False }) }
                                Err(_) => st_exec
                            }
                        } else {
                            { ..st1, bots: replace_bot(st1.bots, idx, { ..advanced, last_action: "skip" }) }
                        }
                }
                run_bot_actions(st2, idx + 1)
            }
    }
}

hit_enemy_at : List(Bot), Projectile, U64 -> { bots : List(Bot), hit : Bool }
hit_enemy_at = |bots, proj, tick| hit_enemy_loop(bots, proj, tick, 0, [])

hit_enemy_loop : List(Bot), Projectile, U64, U64, List(Bot) -> { bots : List(Bot), hit : Bool }
hit_enemy_loop = |bots, proj, tick, idx, acc| {
    match List.get(bots, idx) {
        Err(_) => { bots: acc, hit: Bool.False }
        Ok(b) =>
            if b.hp > 0 and b.team != proj.team and b.x == proj.x and b.y == proj.y {
                dmg = if b.shield > 0 { 1 } else { 2 }
                next_hp = if dmg >= b.hp { 0 } else { b.hp - dmg }
                next_death = if next_hp == 0 { tick } else { b.death_tick }
                updated = {
                    ..b,
                    hp: next_hp,
                    last_action: if next_hp == 0 { "dead" } else { "hit" },
                    last_hit_by: proj.owner_id,
                    death_tick: next_death,
                }
                rest = List.sublist(bots, { start: idx + 1, len: List.len(bots) - (idx + 1) })
                { bots: List.concat(List.append(acc, updated), rest), hit: Bool.True }
            } else {
                hit_enemy_loop(bots, proj, tick, idx + 1, List.append(acc, b))
            }
    }
}

resolve_projectiles : List(Bot), List(Projectile), U64, U64 -> { bots : List(Bot), projectiles : List(Projectile) }
resolve_projectiles = |bots, projs, existing_count, tick| {
    resolve_proj_loop(bots, projs, existing_count, tick, 0, [])
}

resolve_proj_loop : List(Bot), List(Projectile), U64, U64, U64, List(Projectile) -> { bots : List(Bot), projectiles : List(Projectile) }
resolve_proj_loop = |bots, projs, existing_count, tick, idx, kept| {
    match List.get(projs, idx) {
        Err(_) => { bots, projectiles: kept }
        Ok(p) => {
            moved_res = if idx < existing_count {
                step_coord(p.x, p.y, p.dir)
            } else {
                Ok({ x: p.x, y: p.y })
            }
            match moved_res {
                Err(_) => resolve_proj_loop(bots, projs, existing_count, tick, idx + 1, kept)
                Ok(pos) =>
                    if is_wall(pos.x, pos.y) {
                        resolve_proj_loop(bots, projs, existing_count, tick, idx + 1, kept)
                    } else {
                        mp = { ..p, x: pos.x, y: pos.y }
                        hit = hit_enemy_at(bots, mp, tick)
                        if hit.hit {
                            resolve_proj_loop(hit.bots, projs, existing_count, tick, idx + 1, kept)
                        } else {
                            resolve_proj_loop(bots, projs, existing_count, tick, idx + 1, List.append(kept, mp))
                        }
                    }
            }
        }
    }
}

decay_shields : List(Bot) -> List(Bot)
decay_shields = |bots|
    List.map(bots, |b| if b.shield > 0 { { ..b, shield: b.shield - 1 } } else { b })

record_frames : List(Bot), U64 -> List(Bot)
record_frames = |bots, tick|
    List.map(bots, |b| {
        if b.hp == 0 and b.death_tick < tick {
            b
        } else {
            frame = {
                tick,
                x: U64.to_i64_wrap(b.x),
                y: U64.to_i64_wrap(b.y),
                state: b.last_action,
            }
            { ..b, frames: List.append(b.frames, frame) }
        }
    })

count_relays_owned : List(Relay), Str -> U64
count_relays_owned = |relays, team|
    List.len(List.keep_if(relays, |r| r.owner == team))

player_bot : List(Bot) -> Try(Bot, [Missing])
player_bot = |bots|
    match List.get(bots, 0) {
        Ok(b) => Ok(b)
        Err(_) => Err(Missing)
    }

player_hp : List(Bot) -> U64
player_hp = |bots| match player_bot(bots) {
    Ok(b) => b.hp
    Err(_) => 0
}

rival_total_hp : List(Bot) -> U64
rival_total_hp = |bots|
    List.fold(bots, 0, |acc, b| if b.team != "p1" { acc + b.hp } else { acc })

count_dead_rivals : List(Bot) -> U64
count_dead_rivals = |bots|
    List.len(List.keep_if(bots, |b| b.team != "p1" and b.hp == 0))

bot_name_by_id : List(Bot), Str -> Str
bot_name_by_id = |bots, id| {
    found = List.keep_if(bots, |b| b.id == id)
    match List.get(found, 0) {
        Ok(b) => b.name
        Err(_) => ""
    }
}

evaluate_phase : U64, List(Bot), U64, U64 -> Str
evaluate_phase = |ticks, bots, p1_ctrl, rv_ctrl| {
    p_hp = player_hp(bots)
    r_hp = rival_total_hp(bots)
    if p_hp == 0 {
        "lost"
    } else if r_hp == 0 {
        "won"
    } else if p1_ctrl >= control_goal and p1_ctrl > rv_ctrl {
        "won"
    } else if rv_ctrl >= control_goal and rv_ctrl > p1_ctrl {
        "lost"
    } else if ticks >= max_ticks {
        if p1_ctrl > rv_ctrl { "won" }
        else if p1_ctrl < rv_ctrl { "lost" }
        else if p_hp > r_hp { "won" }
        else if p_hp < r_hp { "lost" }
        else { "draw" }
    } else {
        "in_progress"
    }
}

match_death_cause : Model -> Str
match_death_cause = |m| {
    killer_id = match player_bot(m.bots) {
        Ok(p) => p.last_hit_by
        Err(_) => ""
    }
    killer_name = bot_name_by_id(m.bots, killer_id)
    if !Str.is_empty(killer_name) {
        killer_name
    } else {
        rival_tier_name(m.rival_tier)
    }
}

score : Model -> U64
score = |m| {
    win_bonus = if m.phase == "won" { 200 + m.rival_tier * 100 + m.endless_level * 50 } else { 0 }
    speed_bonus = if m.phase == "won" and max_ticks > m.ticks { (max_ticks - m.ticks) * 5 } else { 0 }
    relay_pts = m.p1_control * 8
    ko_pts = count_dead_rivals(m.bots) * 60
    hp_pts = player_hp(m.bots) * 10
    base = win_bonus + speed_bonus + relay_pts + ko_pts + hp_pts
    # Hint/forfeit debt: 25 each, survives reset/retry, can drive a
    # would-be score to zero but never below it.
    debt = (m.hints_used + m.forfeits) * 25
    if base > debt { base - debt } else { 0 }
}

grade : Model -> Str
grade = |m| {
    if m.phase == "won" {
        if m.ticks <= 15 and player_hp(m.bots) >= 7 and m.hints_used + m.forfeits == 0 { "S" }
        else if m.ticks <= 25 and player_hp(m.bots) >= 4 { "A" }
        else if m.hints_used + m.forfeits >= 3 { "C" }
        else { "B" }
    } else if m.phase == "draw" {
        "C"
    } else if m.phase == "lost" {
        if m.p1_control >= 15 or rival_total_hp(m.bots) <= 3 { "D" } else { "F" }
    } else {
        "-"
    }
}

script_mentions : List(Op), Str -> Bool
script_mentions = |ops, word| List.any(ops, |op| Str.contains(op_to_str(op), word))

hint_text : Model -> Str
hint_text = |m| {
    if List.is_empty(m.player_script) {
        "empty script: load a preset with [Preset] or prog add MOVE E / HACK / FIRE E before running."
    } else if !script_mentions(m.player_script, "HACK") {
        "no HACK in script: relays at column 6 pay control every tick; route MOVE E to a relay and HACK it."
    } else if !script_mentions(m.player_script, "FIRE") {
        "no FIRE in script: control alone is slow; add SCAN then IF_SEEN FIRE E (it aims at the sighting)."
    } else if !script_mentions(m.player_script, "SCAN") {
        "no SCAN in script: IF_SEEN only triggers after SCAN sees a rival in line of sight."
    } else if !script_mentions(m.player_script, "SHIELD") and m.rival_tier >= 3 {
        "no SHIELD vs Tier ${U64.to_str(m.rival_tier)}: shield halves packet damage; weave SHIELD between FIRE/HACK ops."
    } else if !script_mentions(m.player_script, "MOVE") {
        "no MOVE in script: a stationary bot cannot reach relays; add MOVE E toward column 6."
    } else {
        "script covers move/scan/fire/hack: vs ${rival_tier_name(m.rival_tier)}, step a few ticks, watch pc/last_action, and reorder ops so HACK lands beside a relay and FIRE follows SCAN."
    }
}

bots_to_overlay_attempts : Model, U64, Str -> List(Overlay.Attempt)
bots_to_overlay_attempts = |m, match_num, phase| {
    cause_default = match_death_cause(m)
    List.map(m.bots, |b| {
        bot_won = (b.team == "p1" and phase == "won") or (b.team != "p1" and phase == "lost")
        outcome : Overlay.Outcome
        outcome = if b.hp == 0 {
            killer = bot_name_by_id(m.bots, b.last_hit_by)
            cause = if Str.is_empty(killer) { "packet" } else { killer }
            Failed({
                tick: b.death_tick,
                x: U64.to_i64_wrap(b.x),
                y: U64.to_i64_wrap(b.y),
                cause,
            })
        } else if bot_won {
            Cleared
        } else {
            cause = if phase == "draw" { "timeout-draw" } else if b.team == "p1" { cause_default } else { "control-loss" }
            Failed({
                tick: m.ticks,
                x: U64.to_i64_wrap(b.x),
                y: U64.to_i64_wrap(b.y),
                cause,
            })
        }
        {
            attempt_id: "m${U64.to_str(match_num)}-${b.id}",
            player_id: b.team,
            label: "${b.name} (M${U64.to_str(match_num)})",
            seed: m.seed,
            frames: b.frames,
            outcome,
        }
    })
}

commit_match : Model -> Model
commit_match = |m| {
    if m.committed or (m.phase != "won" and m.phase != "lost" and m.phase != "draw") {
        m
    } else {
        attempts = bots_to_overlay_attempts(m, m.match_num, m.phase)
        next_overlay = List.fold(attempts, m.overlay, |ovl, att| Overlay.add_attempt(ovl, att))
        p_pos = match player_bot(m.bots) {
            Ok(p) => { floor: m.rival_tier, x: U64.to_i64_wrap(p.x), y: U64.to_i64_wrap(p.y) }
            Err(_) => { floor: m.rival_tier, x: 0, y: 0 }
        }
        hist_outcome : RunHistory.Outcome
        hist_outcome = if m.phase == "won" {
            Cleared
        } else if m.phase == "lost" {
            Failed
        } else {
            Abandoned
        }
        death_cause = if m.phase == "won" {
            ""
        } else if m.phase == "draw" {
            "timeout-draw"
        } else {
            match_death_cause(m)
        }
        recorded = RunHistory.record(m.history, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.rival_tier,
            score: score(m),
            duration_ticks: m.ticks,
            death_cause,
            death_position: p_pos,
            loadout: List.map(m.player_script, op_to_str),
            outcome: hist_outcome,
        })
        next_best = if m.phase == "won" and (m.best_clear_ticks == 0 or m.ticks < m.best_clear_ticks) {
            m.ticks
        } else {
            m.best_clear_ticks
        }
        {
            ..m,
            unlocked_tier: if m.phase == "won" and m.rival_tier >= m.unlocked_tier and m.unlocked_tier < 5 { m.unlocked_tier + 1 } else { m.unlocked_tier },
            committed: Bool.True,
            overlay: next_overlay,
            playhead_tick: m.ticks,
            history: recorded.ledger,
            best_clear_ticks: next_best,
        }
    }
}

step_once : Model -> Model
step_once = |m| {
    if m.phase == "won" or m.phase == "lost" or m.phase == "draw" {
        m
    } else {
        next_tick = m.ticks + 1
        existing_projs = List.len(m.projectiles)
        st0 = {
            bots: m.bots,
            relays: m.relays,
            projectiles: m.projectiles,
            p1_control: m.p1_control,
            rival_control: m.rival_control,
        }
        st1 = run_bot_actions(st0, 0)
        resolved = resolve_projectiles(st1.bots, st1.projectiles, existing_projs, next_tick)
        decayed = decay_shields(resolved.bots)
        next_p1 = st1.p1_control + count_relays_owned(st1.relays, "p1")
        next_rv = st1.rival_control + count_relays_owned(st1.relays, "rival")
        framed = record_frames(decayed, next_tick)
        next_phase = evaluate_phase(next_tick, framed, next_p1, next_rv)
        summary = if next_phase == "won" {
            if m.rival_tier >= 5 {
                "CHAMPION! Victory vs ${rival_tier_name(m.rival_tier)} at tick ${U64.to_str(next_tick)} - ladder cleared! [Next] for an endless rematch (rivals +1 HP each win)."
            } else {
                "Victory vs ${rival_tier_name(m.rival_tier)} at tick ${U64.to_str(next_tick)}! Tier ${U64.to_str(m.rival_tier + 1)} unlocked - [Next] to advance, script kept."
            }
        } else if next_phase == "lost" {
            "Defeated by ${rival_tier_name(m.rival_tier)} at tick ${U64.to_str(next_tick)}. [Next] to retry Tier ${U64.to_str(m.rival_tier)}, script kept."
        } else if next_phase == "draw" {
            "Draw at tick ${U64.to_str(next_tick)}. [Next] to retry Tier ${U64.to_str(m.rival_tier)}, script kept."
        } else {
            "Tick ${U64.to_str(next_tick)} complete."
        }
        stepped = {
            ..m,
            ticks: next_tick,
            phase: next_phase,
            bots: framed,
            relays: st1.relays,
            projectiles: resolved.projectiles,
            p1_control: next_p1,
            rival_control: next_rv,
            playhead_tick: next_tick,
            notice: summary,
            show_records: Bool.False,
        }
        commit_match(stepped)
    }
}

step_n : Model, U64 -> Model
step_n = |m, count| {
    if count == 0 or m.phase == "won" or m.phase == "lost" or m.phase == "draw" {
        m
    } else {
        step_n(step_once(m), count - 1)
    }
}

run_to_end : Model -> Model
run_to_end = |m| step_n(m, max_ticks + 1)

# ---------------------------------------------------------------------------
# Command handling & state transitions
# ---------------------------------------------------------------------------

# Declared buttons (see view) send their bracketed label or bare word;
# both parse as the same command. The raw line stays in the snapshot log
# and replays deterministically, so the snapshot format is unchanged.
button_head : Str -> Str
button_head = |head| match head {
    "[step]" => "step"
    "[run]" => "run"
    "[reset]" => "reset"
    "[next]" => "next"
    "[preset]" => "preset"
    "[rival]" => "rival"
    "[arena]" => "arena"
    "[history]" => "history"
    "[replay]" => "replay"
    "[help]" => "help"
    "[hint]" => "hint"
    "tip" => "hint"
    "s" => "step"
    "r" => "run"
    "new" => "reset"
    "?" => "help"
    # Word-command aliases (text box / Quake terminal): same command, the
    # raw line is what the snapshot log stores, so replay is unchanged.
    "play" => "run"
    "fight" => "run"
    "battle" => "run"
    "go" => "run"
    "turn" => "step"
    "continue" => "next"
    "rematch" => "next"
    "restart" => "reset"
    "retry" => "reset"
    "again" => "reset"
    "script" => "prog"
    "program" => "prog"
    "bot" => "prog"
    "loadout" => "preset"
    "build" => "preset"
    "opponent" => "rival"
    "tier" => "rival"
    "level" => "rival"
    "difficulty" => "rival"
    "ledger" => "history"
    "board" => "arena"
    "map" => "arena"
    "playback" => "replay"
    "commands" => "help"
    "menu" => "help"
    other => other
}

# Extra words are never silently ignored (notably `wipe foo` must not wipe).
# `prog` subcommand arity is checked in handle_prog.
valid_arity : Str, List(Str) -> Bool
valid_arity = |head, tokens| {
    n = List.len(tokens)
    if head == "step" or head == "s" or head == "rival" or head == "preset" {
        n <= 2
    } else if head == "replay" {
        n <= 3
    } else if head == "prog" {
        Bool.True
    } else if List.any(["wipe", "help", "reset", "next", "run", "history", "arena", "records", "hint"], |c| c == head) {
        n == 1
    } else {
        Bool.True
    }
}

match_over : Model -> Bool
match_over = |m| m.phase == "won" or m.phase == "lost" or m.phase == "draw"

script_is_preset : Model, Str -> Bool
script_is_preset = |m, name| match preset_script(name) {
    Ok(ops) => m.player_script == ops
    Err(_) => Bool.False
}

# Bare `preset` / [Preset] cycles hunter -> fortress -> hacker -> swarmer
# -> hunter (a custom script cycles to hunter), so the button needs no arg.
next_preset_name : Model -> Str
next_preset_name = |m| {
    if script_is_preset(m, "hunter") { "fortress" }
    else if script_is_preset(m, "fortress") { "hacker" }
    else if script_is_preset(m, "hacker") { "swarmer" }
    else { "hunter" }
}

load_preset : Model, Str -> Model
load_preset = |m, name| match preset_script(name) {
    Ok(ops) =>
        reset_arena({ ..m, player_script: ops }, m.rival_tier, "Loaded preset '${name}' (${U64.to_str(List.len(ops))} ops); arena reset, Tier ${U64.to_str(m.rival_tier)} kept. [Preset] cycles presets.")
    Err(_) =>
        { ..m, notice: "Unknown preset '${name}'. Choose: hunter, fortress, hacker, swarmer.", show_records: Bool.False }
}

# `next` after match end: a win advances the rival tier (capped at 5,
# where it becomes an endless rematch), a loss/draw retries the same
# tier. reset_arena carries player_script/history/overlay over via `..m`,
# so the script is always kept. Mid-match it only explains itself.
advance_next : Model -> Model
advance_next = |m| {
    if m.phase == "won" {
        next_tier = if m.rival_tier >= 5 { 5 } else { m.rival_tier + 1 }
        notice = if m.rival_tier >= 5 {
            "Endless rematch Lv${U64.to_str(m.endless_level + 1)}: Tier 5 ${rival_tier_name(5)} rivals +${U64.to_str(if m.endless_level + 1 > 10 { 10 } else { m.endless_level + 1 })} HP, script kept."
        } else {
            "Next: Tier ${U64.to_str(next_tier)} ${rival_tier_name(next_tier)}, script kept."
        }
        seeded = if m.rival_tier >= 5 { { ..m, endless_level: m.endless_level + 1 } } else { m }
        base = reset_arena(seeded, next_tier, notice)
        { ..base, unlocked_tier: if m.unlocked_tier > next_tier { m.unlocked_tier } else { next_tier } }
    } else if m.phase == "lost" or m.phase == "draw" {
        reset_arena(m, m.rival_tier, "Retry Tier ${U64.to_str(m.rival_tier)} ${rival_tier_name(m.rival_tier)}, script kept.")
    } else {
        { ..m, notice: "Next unlocks after the match ends - [Step]/[Run] to finish, then [Next].", show_records: Bool.False }
    }
}

apply_command : Model, Str -> Model
apply_command = |m, raw| {
    line = trim_ascii(raw)
    if Str.is_empty(line) {
        { ..m, notice: "Type a command or tap a button below - [Help] lists commands.", show_records: Bool.False }
    } else if has_pipe(line) {
        # `|` is the snapshot separator; explain instead of silently
        # ignoring. update() does not log this line (see there).
        { ..m, notice: "Commands cannot contain '|'. Try help.", show_records: Bool.False }
    } else {
        tokens = split_spaces(line)
        head = button_head(match List.get(tokens, 0) {
            Ok(h) => to_lower_ascii(h)
            Err(_) => ""
        })
        if head == "tick" {
            m
        } else if !valid_arity(head, tokens) {
            { ..m, notice: "Too many words for '${head}'. Try help.", show_records: Bool.False }
        } else if head == "wipe" {
            init(m.seed)
        } else if head == "help" or head == "?" {
            {
                ..m,
                notice: "GOAL: destroy rivals or reach 25 control with a lead by tick 40; win tiers 1-5, then endless rematches. prog clear|add <op>|preset [name]|load <s1;s2>|export | preset [name] | rival [1-5] | step [1-50] | run (play/fight) | reset (restart) | next (continue) | hint (max 3, -25 score debt each) | replay [tick n] | history | arena | wipe",
                show_records: Bool.False,
            }
        } else if head == "reset" or head == "new" {
            # reset_arena spreads `..m` and respawns from m.player_script,
            # so reset keeps both the script and the current rival tier.
            reset_arena(m, m.rival_tier, "Arena reset for Tier ${U64.to_str(m.rival_tier)} ${rival_tier_name(m.rival_tier)}, script kept.")
        } else if head == "next" {
            advance_next(m)
        } else if head == "preset" {
            match List.get(tokens, 1) {
                Err(_) => load_preset(m, next_preset_name(m))
                Ok(name) => load_preset(m, to_lower_ascii(name))
            }
        } else if head == "step" or head == "s" {
            if match_over(m) {
                { ..m, notice: "Match over (${m.phase}). [Next] to continue or [Reset] to replay Tier ${U64.to_str(m.rival_tier)}.", show_records: Bool.False }
            } else {
                match List.get(tokens, 1) {
                    Err(_) => step_once(m)
                    Ok(n_str) => match U64.from_str(n_str) {
                        Ok(n) =>
                            if n >= 1 and n <= 50 {
                                step_n(m, n)
                            } else {
                                { ..m, notice: "Usage: step [1-50] (got ${n_str})", show_records: Bool.False }
                            }
                        Err(_) => { ..m, notice: "Usage: step [1-50]", show_records: Bool.False }
                    }
                }
            }
        } else if head == "run" or head == "r" {
            if match_over(m) {
                { ..m, notice: "Match over (${m.phase}). [Next] to continue or [Reset] to replay Tier ${U64.to_str(m.rival_tier)}.", show_records: Bool.False }
            } else {
                run_to_end(m)
            }
        } else if head == "rival" {
            match List.get(tokens, 1) {
                Ok(t_str) => match U64.from_str(t_str) {
                    Ok(t) =>
                        if t >= 1 and t <= 5 and t > m.unlocked_tier {
                            { ..m, notice: "Tier ${U64.to_str(t)} locked. Beat Tier ${U64.to_str(m.unlocked_tier)} (${rival_tier_name(m.unlocked_tier)}) to unlock it.", show_records: Bool.False }
                        } else if t >= 1 and t <= 5 {
                            reset_arena(m, t, "Loaded Tier ${U64.to_str(t)} rival: ${rival_tier_name(t)}.")
                        } else {
                            { ..m, notice: "Rival tier must be 1..5.", show_records: Bool.False }
                        }
                    Err(_) => { ..m, notice: "Usage: rival <1-5>", show_records: Bool.False }
                }
                Err(_) =>
                    # Bare `rival` / [Rival] cycles unlocked tiers only;
                    # with nothing unlocked it explains instead of resetting.
                    if m.unlocked_tier <= 1 {
                        { ..m, notice: "Tier 2 locked. Beat Tier 1 (${rival_tier_name(1)}) to unlock more rivals.", show_records: Bool.False }
                    } else {
                        next_tier = if m.rival_tier >= m.unlocked_tier { 1 } else { m.rival_tier + 1 }
                        reset_arena(m, next_tier, "Loaded Tier ${U64.to_str(next_tier)} rival: ${rival_tier_name(next_tier)} (unlocked ${U64.to_str(m.unlocked_tier)}/5), script kept.")
                    }
            }
        } else if head == "history" {
            { ..m, view_mode: History, notice: "Viewing RunHistory match ledger.", show_records: Bool.False }
        } else if head == "arena" {
            { ..m, view_mode: Arena, notice: "Viewing arena.", show_records: Bool.False }
        } else if head == "replay" {
            match tokens {
                [_] => {
                    next_mode = match m.view_mode {
                        Replay => Arena
                        _ => Replay
                    }
                    { ..m, view_mode: next_mode, notice: "Overlay replay view toggled.", show_records: Bool.False }
                }
                [_, sub, tick_str] =>
                    if to_lower_ascii(sub) == "tick" {
                        match U64.from_str(tick_str) {
                            Ok(t) => {
                                dur = Overlay.duration_ticks(active_overlay(m))
                                clamped = if t > dur { dur } else { t }
                                {
                                    ..m,
                                    view_mode: Replay,
                                    playhead_tick: clamped,
                                    notice: "Overlay playhead at tick ${U64.to_str(clamped)}/${U64.to_str(dur)}.",
                                    show_records: Bool.False,
                                }
                            }
                            Err(_) => { ..m, notice: "Usage: replay tick <n>", show_records: Bool.False }
                        }
                    } else {
                        { ..m, notice: "Usage: replay [tick <n>]", show_records: Bool.False }
                    }
                _ => { ..m, notice: "Usage: replay [tick <n>]", show_records: Bool.False }
            }
        } else if head == "prog" {
            handle_prog(m, tokens, line)
        } else if head == "hint" {
            if match_over(m) {
                { ..m, notice: "Match over (${m.phase}, grade ${grade(m)}). No hint needed - [Next] to continue.", show_records: Bool.False }
            } else if m.hints_used >= 3 {
                { ..m, notice: "Hints exhausted (3/3). Reprogram from the bot lines: pc, last_action, seen_dir.", show_records: Bool.False }
            } else {
                used = m.hints_used + 1
                { ..m, hints_used: used, notice: "HINT ${U64.to_str(used)}/3 (-25 score debt): ${hint_text(m)}", show_records: Bool.False }
            }
        } else if head == "records" {
            { ..m, notice: "records is stdio-only; here use history/replay, or prog export for your script.", show_records: Bool.False }
        } else {
            { ..m, notice: "Unknown command: ${line}. Try help.", show_records: Bool.False }
        }
    }
}

handle_prog : Model, List(Str), Str -> Model
handle_prog = |m, tokens, full_line| {
    sub = match List.get(tokens, 1) {
        Ok(s) => to_lower_ascii(s)
        Err(_) => ""
    }
    if sub == "clear" {
        if List.len(tokens) > 2 {
            { ..m, notice: "Usage: prog clear", show_records: Bool.False }
        } else {
            reset_arena({ ..m, player_script: [] }, m.rival_tier, "Script cleared (0/${U64.to_str(max_script_len)}); arena reset. Add ops or load a preset before running.")
        }
    } else if sub == "preset" {
        if List.len(tokens) > 3 {
            { ..m, notice: "Usage: prog preset [hunter|fortress|hacker|swarmer]", show_records: Bool.False }
        } else {
            match List.get(tokens, 2) {
                Ok(n) => load_preset(m, to_lower_ascii(n))
                Err(_) => load_preset(m, next_preset_name(m))
            }
        }
    } else if sub == "add" {
        if List.len(m.player_script) >= max_script_len {
            { ..m, notice: "Script full (${U64.to_str(max_script_len)} ops max).", show_records: Bool.False }
        } else {
            op_tokens = List.drop_first(tokens, 2)
            op_text = Str.join_with(op_tokens, " ")
            match parse_op(op_text) {
                Ok(op) => {
                    next_script = List.append(m.player_script, op)
                    reset_arena({ ..m, player_script: next_script }, m.rival_tier, "Added: ${op_to_str(op)} (${U64.to_str(List.len(next_script))}/${U64.to_str(max_script_len)}); arena reset, Tier ${U64.to_str(m.rival_tier)} kept.")
                }
                Err(_) =>
                    { ..m, notice: "Invalid op '${op_text}'. Use MOVE|FIRE N|E|S|W (or north/east/south/west), SCAN, SHIELD, HACK, NOP, IF_SEEN <op>.", show_records: Bool.False }
            }
        }
    } else if sub == "load" {
        payload = trim_ascii(Str.join_with(List.drop_first(tokens, 2), " "))
        match parse_script(payload) {
            Ok(ops) =>
                reset_arena({ ..m, player_script: ops }, m.rival_tier, "Loaded ${U64.to_str(List.len(ops))} ops from text script; arena reset, Tier ${U64.to_str(m.rival_tier)} kept.")
            Err(_) =>
                { ..m, notice: "Invalid script. Use semicolon-separated ops (1..${U64.to_str(max_script_len)}).", show_records: Bool.False }
        }
    } else if sub == "export" or sub == "share" or sub == "show" {
        if List.len(tokens) > 2 {
            { ..m, notice: "Usage: prog export", show_records: Bool.False }
        } else {
            { ..m, notice: "SHARE: ${script_to_str(m.player_script)}", show_records: Bool.False }
        }
    } else {
        { ..m, notice: "Usage: prog clear|add <op>|preset <name>|load <ops>|export (${full_line})", show_records: Bool.False }
    }
}

canonical_num : Str -> Str
canonical_num = |s| match U64.from_str(s) {
    Ok(n) => U64.to_str(n)
    Err(_) => to_lower_ascii(s)
}

# Canonical form logged on the snapshot tape: aliases/brackets/case/tabs/
# extra spaces/leading zeros and script-op spellings all collapse, so the
# same play always snapshots identically however it was typed.
canonical_command : Str -> Str
canonical_command = |line| {
    tokens = split_spaces(line)
    head = button_head(match List.get(tokens, 0) {
        Ok(h) => to_lower_ascii(h)
        Err(_) => ""
    })
    rest = List.drop_first(tokens, 1)
    lower_rest = List.map(rest, to_lower_ascii)
    if head == "prog" {
        sub = match List.get(tokens, 1) {
            Ok(s0) => to_lower_ascii(s0)
            Err(_) => ""
        }
        tail = List.drop_first(tokens, 2)
        if sub == "add" {
            match parse_op(Str.join_with(tail, " ")) {
                Ok(op) => "prog add ${op_to_str(op)}"
                Err(_) => Str.join_with(List.concat(["prog", "add"], List.map(tail, to_lower_ascii)), " ")
            }
        } else if sub == "load" {
            match parse_script(Str.join_with(tail, " ")) {
                Ok(ops) => "prog load ${script_to_str(ops)}"
                Err(_) => Str.join_with(List.concat(["prog", "load"], List.map(tail, to_lower_ascii)), " ")
            }
        } else if sub == "share" or sub == "show" {
            Str.join_with(List.concat(["prog", "export"], List.map(tail, to_lower_ascii)), " ")
        } else {
            Str.join_with(List.concat(["prog"], lower_rest), " ")
        }
    } else if head == "step" or head == "rival" {
        match List.get(tokens, 1) {
            Ok(arg) => "${head} ${canonical_num(arg)}"
            Err(_) => head
        }
    } else if head == "replay" and List.len(tokens) == 3 {
        sub = match List.get(tokens, 1) {
            Ok(s0) => to_lower_ascii(s0)
            Err(_) => ""
        }
        arg = match List.get(tokens, 2) {
            Ok(a0) => canonical_num(a0)
            Err(_) => ""
        }
        "replay ${sub} ${arg}"
    } else {
        Str.join_with(List.concat([head], lower_rest), " ")
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    line = trim_ascii(raw)
    if to_lower_ascii(line) == "tick" {
        m
    } else if Str.is_empty(line) or has_pipe(line) {
        # Explain, but never log: an empty/pipe line cannot round-trip in
        # the pipe-delimited snapshot. Only the notice differs on restore.
        apply_command(m, line)
    } else {
        canonical = canonical_command(line)
        if canonical == "wipe" {
            init(m.seed)
        } else {
            next = apply_command(m, canonical)
            # Notice-only outcomes (unknown/usage/locked/help/export...)
            # change no game state: explain, but keep them off the tape.
            if { ..next, notice: m.notice, show_records: m.show_records } == m {
                next
            } else {
                { ..next, log: List.append(m.log, canonical), show_records: Bool.False }
            }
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
                        replayed = List.fold(cmds, Live(init(seed)), replay_step)
                        match replayed {
                            Live(m) => if snapshot(m) == raw { m } else { init(0) }
                            Forged(_) => init(0)
                        }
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
