import lib.RocText
import lib.Key
import lib.RocGrid
import lib.RocJson
import lib.Screen
import graph.RunGraph
import sim.SimSnapshot
import primitives.OptionalCap
import primitives.Cohort

# Territory: Tactical 8-Seat Conquest with AI Bots, Seeded Terrain, Fortify & Capture.
#
# init(0) / init(1) opens on the classic open 16x8 grid with 0 bots for 100% backward
# compatibility with multiplayer `players` presence, Claim/Reset, cursor keys, and
# UTF-8 seat names.
#
# Upgraded mechanics:
# - Maximum U64 selects the local replay preset on seed-zero rules.
# - Other seeds >= 2 enable terrain, also selectable via SetMap.
#   with Mountains (#), Gold nodes ($, +2 bonus pts), and Relay Towers (^, reach 2).
# - Deterministic AI Bots (greedy|expander|fortress) filling seats A..H; bots answer
#   every successful human action (no free-standing bot turn to hand them the board).
# - Fortify (immune to capture, +1 pt, cap 1 per 3 cells) & Supply-Line Capture
#   (seize enemy unfortified tile with >= 3 orthogonal friendly neighbors).
# - Match victory conditions (goal score race with bots / 0 claimable / turn limit /
#   60% control in classic no-goal play), yield, escalating `next` rounds, grades.
# - Verbatim state-aware `Buttons:` row: every label is a command typed exactly as
#   shown (text box / terminal / deck), listed only while it is currently valid.
#   Setup commands (solo/bot/map) lock once land is claimed; reset/next unlock only
#   after the match ends (yield first to abandon), so a loss cannot be wiped away.
# - id.run/v1 metadata, RunGraph proposals, pinned_permanent persistence, v2+v1 snapshots.

grid_w : U64
grid_w = 16

grid_h : U64
grid_h = 8

max_seats : U64
max_seats = 8

empty : U8
empty = 46 # '.'

terrain_open : U8
terrain_open = 46 # '.'

terrain_mountain : U8
terrain_mountain = 35 # '#'

terrain_gold : U8
terrain_gold = 36 # '$'

terrain_relay : U8
terrain_relay = 94 # '^'

Seat : {
    mark : U8,
    pid : U64,
    name : Str,
    x : U64,
    y : U64,
    online : Bool,
    is_bot : Bool,
    personality : Str,
}

Model : {
    local_only : Bool,
    grid : RocGrid,
    terrain : RocGrid,
    fortified : List(U64),
    seats : List(Seat),
    seed : U64,
    map_preset : Str,
    turn : U64,
    turn_limit : U64,
    auto_bots : Bool,
    outcome : Str,
    goal : U64,
    round : U64,
    finished : Bool,
    winner : Str,
    wins : U64,
    losses : U64,
    difficulty : Str,
    refused_caps : List(Str),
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

init : U64 -> Model
init = |launch_seed| {
    local_only = launch_seed == 18446744073709551615
    seed = if local_only { 0 } else { launch_seed }
    if seed <= 1 {
        {
            local_only: local_only,
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: RocGrid.new(grid_w, grid_h, terrain_open),
            fortified: [],
            seats: [],
            seed: seed,
            map_preset: "open",
            turn: 0,
            turn_limit: 0,
            auto_bots: Bool.False,
            outcome: "",
            goal: 0,
            round: 1,
            finished: Bool.False,
            winner: "",
            wins: 0,
            losses: 0,
            difficulty: "normal",
            refused_caps: [],
        }
    } else {
        {
            local_only: Bool.False,
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: build_terrain("seeded", seed),
            fortified: [],
            seats: [],
            seed: seed,
            map_preset: "seeded",
            turn: 0,
            turn_limit: 72,
            auto_bots: Bool.False,
            outcome: "map-seeded",
            goal: 24,
            round: 1,
            finished: Bool.False,
            winner: "",
            wins: 0,
            losses: 0,
            difficulty: "normal",
            refused_caps: [],
        }
    }
}

build_terrain : Str, U64 -> RocGrid
build_terrain = |preset, seed| {
    base = RocGrid.new(grid_w, grid_h, terrain_open)
    if preset == "open" {
        base
    } else if preset == "citadel" {
        m_pts = [
            { x: 5, y: 2 }, { x: 6, y: 2 }, { x: 9, y: 2 }, { x: 10, y: 2 },
            { x: 5, y: 5 }, { x: 6, y: 5 }, { x: 9, y: 5 }, { x: 10, y: 5 },
        ]
        g_pts = [{ x: 7, y: 3 }, { x: 8, y: 3 }, { x: 7, y: 4 }, { x: 8, y: 4 }]
        r_pts = [{ x: 2, y: 1 }, { x: 13, y: 1 }, { x: 2, y: 6 }, { x: 13, y: 6 }]
        with_mountains = List.fold(m_pts, base, |g, p| RocGrid.set(g, p.x, p.y, terrain_mountain))
        with_gold = List.fold(g_pts, with_mountains, |g, p| RocGrid.set(g, p.x, p.y, terrain_gold))
        List.fold(r_pts, with_gold, |g, p| RocGrid.set(g, p.x, p.y, terrain_relay))
    } else if preset == "archipelago" {
        m_pts = [
            { x: 4, y: 0 }, { x: 4, y: 1 }, { x: 4, y: 6 }, { x: 4, y: 7 },
            { x: 11, y: 0 }, { x: 11, y: 1 }, { x: 11, y: 6 }, { x: 11, y: 7 },
            { x: 7, y: 3 }, { x: 8, y: 4 },
        ]
        g_pts = [{ x: 2, y: 3 }, { x: 7, y: 1 }, { x: 8, y: 6 }, { x: 13, y: 4 }]
        r_pts = [{ x: 6, y: 4 }, { x: 9, y: 3 }]
        with_mountains = List.fold(m_pts, base, |g, p| RocGrid.set(g, p.x, p.y, terrain_mountain))
        with_gold = List.fold(g_pts, with_mountains, |g, p| RocGrid.set(g, p.x, p.y, terrain_gold))
        List.fold(r_pts, with_gold, |g, p| RocGrid.set(g, p.x, p.y, terrain_relay))
    } else {
        rng0 = SimSnapshot.mix_seed(seed, 313)
        m_res = scatter_terrain(rng0, base, 10, terrain_mountain)
        g_res = scatter_terrain(m_res.rng, m_res.grid, 6, terrain_gold)
        r_res = scatter_terrain(g_res.rng, g_res.grid, 3, terrain_relay)
        r_res.grid
    }
}

scatter_terrain : U64, RocGrid, U64, U8 -> { rng : U64, grid : RocGrid }
scatter_terrain = |rng, grid, count, kind|
    if count == 0 {
        { rng: rng, grid: grid }
    } else {
        r1 = SimSnapshot.mix_seed(rng, count * 17 + 5)
        r2 = SimSnapshot.mix_seed(r1, count * 31 + 11)
        # Interior only: spawn borders stay clear of mountains/gold/relays.
        x = 1 + r1 % (grid_w - 2)
        y = 1 + r2 % (grid_h - 2)
        cur = RocGrid.get(grid, x, y, terrain_open)
        next_g = if cur == terrain_open { RocGrid.set(grid, x, y, kind) } else { grid }
        scatter_terrain(r2, next_g, count - 1, kind)
    }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d }
                Err(_) => m_cap
            }
        } else {
            { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, ev|
    if pid == 0 {
        if model.local_only { model } else { presence(model, ev) }
    } else {
        match RocJson.decode(ev) {
            Ok(cmd) => apply_json_cmd(model, pid, cmd)
            Err(_) => apply_text_or_keys(model, pid, ev)
        }
    }

apply_text_or_keys : Model, U64, Str -> Model
apply_text_or_keys = |model, pid, raw_ev| {
    ev = RocText.trim(raw_ev)
    if ev == "help" {
        { ..model, outcome: "help" }
    } else if ev == "next" {
        next_round(model, pid)
    } else if ev == "reset" {
        reset_match(model, pid)
    } else if is_match_over(model) {
        # Finished matches are frozen: only help/next/reset above may act.
        model
    } else if ev == "yield" {
        yield_match(model, pid)
    } else if ev == "solo" {
        start_solo(model, pid)
    } else if ev == "bot" {
        add_bot(model, rotating_personality(model), "")
    } else if ev == "bot add greedy" {
        add_bot(model, "greedy", "")
    } else if ev == "bot add expander" {
        add_bot(model, "expander", "")
    } else if ev == "bot add fortress" {
        add_bot(model, "fortress", "")
    } else if ev == "bot-turn" {
        # Bots already answer every successful human action; a free-standing
        # bot turn would let anyone hand the board to the bots, so refuse it.
        { ..model, outcome: "refused-bot-turn" }
    } else if ev == "map" {
        set_map(model, next_preset(model.map_preset))
    } else if ev == "map open" {
        set_map(model, "open")
    } else if ev == "map seeded" {
        set_map(model, "seeded")
    } else if ev == "map archipelago" {
        set_map(model, "archipelago")
    } else if ev == "map citadel" {
        set_map(model, "citadel")
    } else if ev == "claim" {
        List.fold(Key.parse(" "), model, |m, key| act_key(m, pid, key))
    } else if ev == "fortify" {
        List.fold(Key.parse("f"), model, |m, key| act_key(m, pid, key))
    } else if ev == "capture" {
        List.fold(Key.parse("c"), model, |m, key| act_key(m, pid, key))
    } else if is_single_key(ev) or is_escape_key(ev) {
        List.fold(Key.parse(ev), model, |m, key| act_key(m, pid, key))
    } else {
        # Junk / multi-word text is an exact no-op: it must not seat a player,
        # move a cursor (typing "hello" used to walk h/l), or touch the board.
        model
    }
}

is_single_key : Str -> Bool
is_single_key = |ev|
    ev == "w" or ev == "a" or ev == "s" or ev == "d"
    or ev == "h" or ev == "j" or ev == "k" or ev == "l"
    or ev == "f" or ev == "c" or ev == " "

is_escape_key : Str -> Bool
is_escape_key = |ev|
    match List.first(Str.to_utf8(ev)) {
        Ok(b) => b == 27 and Str.count_utf8_bytes(ev) <= 4
        Err(_) => Bool.False
    }

next_preset : Str -> Str
next_preset = |preset|
    if preset == "open" {
        "seeded"
    } else if preset == "seeded" {
        "archipelago"
    } else if preset == "archipelago" {
        "citadel"
    } else {
        "open"
    }

rotating_personality : Model -> Str
rotating_personality = |model| {
    bots = List.len(List.keep_if(model.seats, |seat| seat.is_bot))
    if bots % 3 == 0 {
        "greedy"
    } else if bots % 3 == 1 {
        "expander"
    } else {
        "fortress"
    }
}

start_solo : Model, U64 -> Model
start_solo = |model, pid|
    if has_bots(model.seats) {
        model
    } else if total_claimed(model) > 0 {
        { ..model, outcome: "refused-setup-locked" }
    } else {
        seated = ensure_seat(model, pid)
        with_bots = add_bot(add_bot(seated, "greedy", ""), "expander", "")
        {
            ..with_bots,
            goal: if with_bots.goal == 0 { 24 } else { with_bots.goal },
            turn_limit: if with_bots.turn_limit == 0 { 72 } else { with_bots.turn_limit },
            outcome: "solo",
        }
    }

apply_json_cmd : Model, U64, RocJson -> Model
apply_json_cmd = |model, pid, cmd| {
    kind = RocJson.get_string_or(cmd, "kind", "")
    if is_match_over(model) and (kind == "Claim" or kind == "Fortify" or kind == "Capture") {
        model
    } else if kind == "Claim" {
        match read_coords(cmd) {
            Err(_) => { ..model, outcome: "refused-oob" }
            Ok(pt) => {
                seated = ensure_seat(model, pid)
                match find_seat(seated.seats, |s| s.pid == pid and s.online and !s.is_bot) {
                    Err(_) => { ..seated, outcome: "refused-spectator" }
                    Ok(seat) => maybe_run_bots(claim_at(seated, seat, pt.x, pt.y))
                }
            }
        }
    } else if kind == "Fortify" {
        match read_coords(cmd) {
            Err(_) => { ..model, outcome: "refused-oob" }
            Ok(pt) => {
                seated = ensure_seat(model, pid)
                match find_seat(seated.seats, |s| s.pid == pid and s.online and !s.is_bot) {
                    Err(_) => { ..seated, outcome: "refused-spectator" }
                    Ok(seat) => maybe_run_bots(fortify_at(seated, seat, pt.x, pt.y))
                }
            }
        }
    } else if kind == "Capture" {
        match read_coords(cmd) {
            Err(_) => { ..model, outcome: "refused-oob" }
            Ok(pt) => {
                seated = ensure_seat(model, pid)
                match find_seat(seated.seats, |s| s.pid == pid and s.online and !s.is_bot) {
                    Err(_) => { ..seated, outcome: "refused-spectator" }
                    Ok(seat) => maybe_run_bots(capture_at(seated, seat, pt.x, pt.y))
                }
            }
        }
    } else if kind == "Help" {
        { ..model, outcome: "help" }
    } else if kind == "Next" {
        next_round(model, pid)
    } else if kind == "Reset" {
        reset_match(model, pid)
    } else if is_match_over(model) {
        model
    } else if kind == "Yield" {
        yield_match(model, pid)
    } else if kind == "AddBot" {
        add_bot(model, RocJson.get_string_or(cmd, "personality", ""), RocJson.get_string_or(cmd, "name", ""))
    } else if kind == "BotTurn" {
        { ..model, outcome: "refused-bot-turn" }
    } else if kind == "SetMap" {
        set_map(model, RocJson.get_string_or(cmd, "preset", ""))
    } else {
        # Unknown JSON kinds are junk: exact no-op, no seat, no outcome churn.
        model
    }
}

set_map : Model, Str -> Model
set_map = |model, raw_preset| {
    preset =
        if raw_preset == "seeded" or raw_preset == "archipelago" or raw_preset == "citadel" or raw_preset == "open" {
            raw_preset
        } else {
            ""
        }
    if preset == "" {
        { ..model, outcome: "refused" }
    } else if total_claimed(model) > 0 or is_match_over(model) {
        # Changing the map mid-match used to wipe the board and erase a loss.
        { ..model, outcome: "refused-setup-locked" }
    } else {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        classic = preset == "open" and !has_bots(model.seats)
        {
            ..model,
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: build_terrain(preset, use_seed),
            fortified: [],
            map_preset: preset,
            turn: 0,
            turn_limit: if classic { 0 } else if model.turn_limit == 0 { 72 } else { model.turn_limit },
            goal: if classic { 0 } else if model.goal == 0 { 24 } else { model.goal },
            outcome: "map-${preset}",
        }
    }
}

add_bot : Model, Str, Str -> Model
add_bot = |model, raw_p, raw_name| {
    personality =
        if raw_p == "greedy" or raw_p == "expander" or raw_p == "fortress" {
            raw_p
        } else {
            ""
        }
    if personality == "" {
        { ..model, outcome: "refused" }
    } else if total_claimed(model) > 0 or is_match_over(model) {
        # No dropping a fresh bot (first claim anywhere) into a live match.
        { ..model, outcome: "refused-setup-locked" }
    } else if List.len(model.seats) >= max_seats {
        { ..model, outcome: "refused-full" }
    } else {
        idx = List.len(model.seats)
        wanted = if raw_name == "" { "Bot-${personality}-${(idx + 1).to_str()}" } else { sanitize(raw_name) }
        bot_name =
            if wanted == "" or List.any(model.seats, |seat| seat.name == wanted) {
                "Bot-${personality}-${(idx + 1).to_str()}"
            } else {
                wanted
            }
        seat = {
            mark: mark_for(idx),
            pid: 0,
            name: bot_name,
            x: 0,
            y: 0,
            online: Bool.True,
            is_bot: Bool.True,
            personality: personality,
        }
        {
            ..model,
            seats: List.append(model.seats, seat),
            auto_bots: Bool.True,
            turn_limit: if model.turn_limit == 0 { 72 } else { model.turn_limit },
            goal: if model.goal == 0 { 24 } else { model.goal },
            outcome: "bot-added",
        }
    }
}

has_bots : List(Seat) -> Bool
has_bots = |seats| List.any(seats, |s| s.is_bot)

maybe_run_bots : Model -> Model
maybe_run_bots = |model|
    if model.auto_bots and has_bots(model.seats) and !is_match_over(model)
        and (model.outcome == "claimed" or model.outcome == "fortified" or model.outcome == "captured") {
        finish_if_over(run_bot_turns(model))
    } else {
        finish_if_over(model)
    }

run_bot_turns : Model -> Model
run_bot_turns = |model|
    if is_match_over(model) {
        model
    } else {
        List.fold(model.seats, model, |acc, seat|
            if !seat.is_bot or is_match_over(acc) {
                acc
            } else {
                bot_step(acc, seat)
            })
    }

bot_step : Model, Seat -> Model
bot_step = |model, seat| {
    owned = RocGrid.count(model.grid, seat.mark)
    fort_owned = count_fortified_for(model, seat.mark)
    if seat.personality == "fortress" and owned >= 3 and fort_owned * 3 < owned {
        match best_fortify_cell(model, seat.mark) {
            Found(pt) => fortify_at(model, seat, pt.x, pt.y)
            None => bot_capture_or_claim(model, seat)
        }
    } else {
        bot_capture_or_claim(model, seat)
    }
}

bot_capture_or_claim : Model, Seat -> Model
bot_capture_or_claim = |model, seat|
    match best_capture_cell(model, seat.mark) {
        Found(pt) => capture_at(model, seat, pt.x, pt.y)
        None =>
            match best_claim_cell(model, seat) {
                Found(pt) => claim_at(model, seat, pt.x, pt.y)
                None => model
            }
    }

best_fortify_cell : Model, U8 -> [Found({ x : U64, y : U64 }), None]
best_fortify_cell = |model, mark|
    List.fold(all_coords, { best: None, score: 0 }, |acc, pt| {
        idx = pt.y * grid_w + pt.x
        if RocGrid.get(model.grid, pt.x, pt.y, empty) == mark and !has_u64(model.fortified, idx) {
            t = RocGrid.get(model.terrain, pt.x, pt.y, terrain_open)
            sc = 10 + (if t == terrain_gold { 30 } else if t == terrain_relay { 20 } else { 0 })
            if sc > acc.score { { best: Found(pt), score: sc } } else { acc }
        } else {
            acc
        }
    }).best

best_capture_cell : Model, U8 -> [Found({ x : U64, y : U64 }), None]
best_capture_cell = |model, mark|
    List.fold(all_coords, { best: None, score: 0 }, |acc, pt| {
        owner = RocGrid.get(model.grid, pt.x, pt.y, empty)
        idx = pt.y * grid_w + pt.x
        if owner != empty and owner != mark and !has_u64(model.fortified, idx)
            and friendly_neighbors4(model.grid, mark, pt.x, pt.y) >= 3 {
            t = RocGrid.get(model.terrain, pt.x, pt.y, terrain_open)
            sc = 20 + (if t == terrain_gold { 40 } else if t == terrain_relay { 25 } else { 0 })
            if sc > acc.score { { best: Found(pt), score: sc } } else { acc }
        } else {
            acc
        }
    }).best

best_claim_cell : Model, Seat -> [Found({ x : U64, y : U64 }), None]
best_claim_cell = |model, seat| {
    owned = RocGrid.count(model.grid, seat.mark)
    List.fold(all_coords, { best: None, score: 0 }, |acc, pt| {
        cell = RocGrid.get(model.grid, pt.x, pt.y, empty)
        t = RocGrid.get(model.terrain, pt.x, pt.y, terrain_open)
        legal = cell == empty and t != terrain_mountain and (owned == 0 or can_reach(model, seat.mark, pt.x, pt.y))
        if !legal {
            acc
        } else {
            open_n = open_neighbors4(model, pt.x, pt.y)
            friend_n = friendly_neighbors4(model.grid, seat.mark, pt.x, pt.y)
            t_bonus = if t == terrain_gold { 40 } else if t == terrain_relay { 25 } else { 0 }
            base_sc =
                if seat.personality == "greedy" {
                    10 + t_bonus * 2 + open_n * 2
                } else if seat.personality == "expander" {
                    10 + open_n * 8 + (if t == terrain_relay { 35 } else { t_bonus })
                } else {
                    10 + friend_n * 10 + t_bonus
                }
            tie = (SimSnapshot.mix_seed(model.seed + model.turn + model.round * 131 + Str.count_utf8_bytes(seat.personality), pt.y * grid_w + pt.x) % 5) + 1
            sc = base_sc + tie
            if sc > acc.score { { best: Found(pt), score: sc } } else { acc }
        }
    }).best
}

read_coords : RocJson -> Try({ x : U64, y : U64 }, {})
read_coords = |cmd|
    match opt_i64_field(cmd, "x") {
        Err(_) => Err({})
        Ok(xi) =>
            match opt_i64_field(cmd, "y") {
                Err(_) => Err({})
                Ok(yi) =>
                    if xi >= 0 and xi < 16 and yi >= 0 and yi < 8 {
                        Ok({ x: xi.to_u64_wrap(), y: yi.to_u64_wrap() })
                    } else {
                        Err({})
                    }
            }
    }

# --- presence --------------------------------------------------------------

presence : Model, Str -> Model
presence = |model, ev|
    match RocJson.decode(ev) {
        Err(_) => model
        Ok(event) => {
            cap_name = RocJson.get_string_or(event, "cap", "")
            if cap_name != "" and cap_name != "players" {
                model
            } else {
                event_name = RocJson.get_string_or(event, "event", "")
                part = RocJson.get_or_null(event, "participant")
                pid = RocJson.get_number_u64_or(part, "id", 0)
                name = sanitize(RocJson.get_string_or(part, "name", ""))
                if event_name == "joined" {
                    join(model, pid, name)
                } else if event_name == "left" {
                    leave(model, pid)
                } else {
                    model
                }
            }
        }
    }

join : Model, U64, Str -> Model
join = |model, pid, name|
    if pid == 0 {
        model
    } else {
        shown = if name == "" { "p${pid.to_str()}" } else { name }
        match find_seat(model.seats, |seat| seat.pid == pid and !seat.is_bot) {
            Ok(seat) => set_seat(model, { ..seat, name: shown, online: Bool.True })
            Err(_) =>
                match find_seat(model.seats, |seat| !seat.online and !seat.is_bot and seat.name == shown) {
                    Ok(seat) => set_seat(model, { ..seat, pid: pid, online: Bool.True })
                    Err(_) =>
                        if List.any(model.seats, |seat| seat.name == shown) {
                            add_seat(model, pid, "${shown}-${(List.len(model.seats) + 1).to_str()}")
                        } else {
                            add_seat(model, pid, shown)
                        }
                }
        }
    }

leave : Model, U64 -> Model
leave = |model, pid|
    if pid == 0 {
        model
    } else {
        match find_seat(model.seats, |seat| seat.pid == pid and !seat.is_bot) {
            Ok(seat) => set_seat(model, { ..seat, pid: 0, online: Bool.False })
            Err(_) => model
        }
    }

add_seat : Model, U64, Str -> Model
add_seat = |model, pid, name|
    if List.len(model.seats) < max_seats {
        seat = {
            mark: mark_for(List.len(model.seats)),
            pid: pid,
            name: name,
            x: 0,
            y: 0,
            online: Bool.True,
            is_bot: Bool.False,
            personality: "",
        }
        { ..model, seats: List.append(model.seats, seat) }
    } else {
        model
    }

ensure_seat : Model, U64 -> Model
ensure_seat = |model, pid|
    match find_seat(model.seats, |seat| seat.pid == pid and !seat.is_bot) {
        Ok(_) => model
        Err(_) => add_seat(model, pid, "p${pid.to_str()}")
    }

# --- play ------------------------------------------------------------------

act_key : Model, U64, Key -> Model
act_key = |model, pid, key| {
    seated = ensure_seat(model, pid)
    match find_seat(seated.seats, |seat| seat.pid == pid and seat.online and !seat.is_bot) {
        Ok(seat) => step_key(seated, seat, key)
        Err(_) => seated
    }
}

step_key : Model, Seat, Key -> Model
step_key = |model, seat, key|
    match key {
        Left | Char("h") | Char("a") => if seat.x > 0 { go(model, seat, seat.x - 1, seat.y) } else { model }
        Right | Char("l") | Char("d") => go(model, seat, seat.x + 1, seat.y)
        Up | Char("k") | Char("w") => if seat.y > 0 { go(model, seat, seat.x, seat.y - 1) } else { model }
        Down | Char("j") | Char("s") => go(model, seat, seat.x, seat.y + 1)
        Enter | Char(" ") => maybe_run_bots(claim_at(model, seat, seat.x, seat.y))
        Char("f") => maybe_run_bots(fortify_at(model, seat, seat.x, seat.y))
        Char("c") => maybe_run_bots(capture_at(model, seat, seat.x, seat.y))
        _ => model
    }

go : Model, Seat, U64, U64 -> Model
go = |model, seat, x, y|
    if x < grid_w and y < grid_h {
        { ..model, seats: set_seat_list(model.seats, { ..seat, x: x, y: y }) }
    } else {
        model
    }

claim_at : Model, Seat, U64, U64 -> Model
claim_at = |model, seat, x, y|
    if x >= grid_w or y >= grid_h {
        { ..model, outcome: "refused-oob" }
    } else if RocGrid.get(model.terrain, x, y, terrain_open) == terrain_mountain {
        { ..model, outcome: "refused-mountain" }
    } else if RocGrid.get(model.grid, x, y, empty) != empty {
        { ..model, outcome: "refused-occupied" }
    } else if RocGrid.count(model.grid, seat.mark) > 0 and !can_reach(model, seat.mark, x, y) {
        { ..model, outcome: "refused-nonadjacent" }
    } else {
        {
            ..model,
            grid: RocGrid.set(model.grid, x, y, seat.mark),
            seats: set_seat_list(model.seats, { ..seat, x: x, y: y }),
            turn: model.turn + 1,
            outcome: "claimed",
        }
    }

fortify_at : Model, Seat, U64, U64 -> Model
fortify_at = |model, seat, x, y| {
    idx = y * grid_w + x
    owned = RocGrid.count(model.grid, seat.mark)
    fort_owned = count_fortified_for(model, seat.mark)
    if x >= grid_w or y >= grid_h {
        { ..model, outcome: "refused-oob" }
    } else if RocGrid.get(model.grid, x, y, empty) != seat.mark {
        { ..model, outcome: "refused-not-owned" }
    } else if has_u64(model.fortified, idx) {
        { ..model, outcome: "refused-already-fortified" }
    } else if (fort_owned + 1) * 3 > owned {
        { ..model, outcome: "refused-fortify-cap" }
    } else {
        {
            ..model,
            fortified: List.append(model.fortified, idx),
            seats: set_seat_list(model.seats, { ..seat, x: x, y: y }),
            turn: model.turn + 1,
            outcome: "fortified",
        }
    }
}

capture_at : Model, Seat, U64, U64 -> Model
capture_at = |model, seat, x, y| {
    idx = y * grid_w + x
    owner = RocGrid.get(model.grid, x, y, empty)
    if x >= grid_w or y >= grid_h {
        { ..model, outcome: "refused-oob" }
    } else if owner == empty or owner == seat.mark {
        { ..model, outcome: "refused-not-enemy" }
    } else if has_u64(model.fortified, idx) {
        { ..model, outcome: "refused-fortified" }
    } else if friendly_neighbors4(model.grid, seat.mark, x, y) < 3 {
        { ..model, outcome: "refused-surround" }
    } else {
        {
            ..model,
            grid: RocGrid.set(model.grid, x, y, seat.mark),
            seats: set_seat_list(model.seats, { ..seat, x: x, y: y }),
            turn: model.turn + 1,
            outcome: "captured",
        }
    }
}

can_reach : Model, U8, U64, U64 -> Bool
can_reach = |model, mark, x, y|
    touches_at(model.grid, mark, x, y) or relay_reach(model, mark, x, y)

touches_at : RocGrid, U8, U64, U64 -> Bool
touches_at = |grid, mark, x, y|
    List.fold(RocGrid.neighbors4(grid, x, y), Bool.False, |found, cell|
        found or RocGrid.get(grid, cell.x, cell.y, empty) == mark)

relay_reach : Model, U8, U64, U64 -> Bool
relay_reach = |model, mark, x, y|
    List.any(all_coords, |pt| {
        RocGrid.get(model.terrain, pt.x, pt.y, terrain_open) == terrain_relay
        and RocGrid.get(model.grid, pt.x, pt.y, empty) == mark
        and manhattan(pt.x, pt.y, x, y) <= 2
    })

friendly_neighbors4 : RocGrid, U8, U64, U64 -> U64
friendly_neighbors4 = |grid, mark, x, y|
    List.fold(RocGrid.neighbors4(grid, x, y), 0, |acc, cell|
        if RocGrid.get(grid, cell.x, cell.y, empty) == mark { acc + 1 } else { acc })

open_neighbors4 : Model, U64, U64 -> U64
open_neighbors4 = |model, x, y|
    List.fold(RocGrid.neighbors4(model.grid, x, y), 0, |acc, cell|
        if RocGrid.get(model.grid, cell.x, cell.y, empty) == empty
            and RocGrid.get(model.terrain, cell.x, cell.y, terrain_open) != terrain_mountain {
            acc + 1
        } else {
            acc
        })

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2|
    (if x1 >= x2 { x1 - x2 } else { x2 - x1 }) + (if y1 >= y2 { y1 - y2 } else { y2 - y1 })

# --- Scoring & Match Victory -----------------------------------------------

count_gold_for : Model, U8 -> U64
count_gold_for = |model, mark|
    List.fold(all_coords, 0, |acc, pt|
        if RocGrid.get(model.grid, pt.x, pt.y, empty) == mark
            and RocGrid.get(model.terrain, pt.x, pt.y, terrain_open) == terrain_gold {
            acc + 1
        } else {
            acc
        })

count_fortified_for : Model, U8 -> U64
count_fortified_for = |model, mark|
    List.fold(model.fortified, 0, |acc, idx| {
        x = idx % grid_w
        y = idx // grid_w
        if RocGrid.get(model.grid, x, y, empty) == mark { acc + 1 } else { acc }
    })

seat_score : Model, U8 -> U64
seat_score = |model, mark|
    RocGrid.count(model.grid, mark) + 2 * count_gold_for(model, mark) + count_fortified_for(model, mark)

claimable_total : Model -> U64
claimable_total = |model|
    grid_w * grid_h - RocGrid.count(model.terrain, terrain_mountain)

claimable_free : Model -> U64
claimable_free = |model|
    List.fold(all_coords, 0, |acc, pt|
        if RocGrid.get(model.grid, pt.x, pt.y, empty) == empty
            and RocGrid.get(model.terrain, pt.x, pt.y, terrain_open) != terrain_mountain {
            acc + 1
        } else {
            acc
        })

total_claimed : Model -> U64
total_claimed = |model| claimable_total(model) - claimable_free(model)

natural_over : Model -> Bool
natural_over = |model| {
    free = claimable_free(model)
    tot = claimable_total(model)
    claimed = total_claimed(model)
    dominance =
        List.len(model.seats) >= 2
        and claimed >= 10
        and List.any(model.seats, |seat| RocGrid.count(model.grid, seat.mark) * 100 >= tot * 60)
    goal_hit =
        model.goal > 0
        and List.any(model.seats, |seat| seat_score(model, seat.mark) >= model.goal)
    goal_hit or free == 0 or (model.turn_limit > 0 and model.turn >= model.turn_limit) or dominance
}

is_match_over : Model -> Bool
is_match_over = |model| model.finished or natural_over(model)

leader_info : Model -> { name : Str, cells : U64, score : U64 }
leader_info = |model|
    List.fold(model.seats, { name: "none", cells: 0, score: 0 }, |acc, seat| {
        sc = seat_score(model, seat.mark)
        c = RocGrid.count(model.grid, seat.mark)
        if sc > acc.score or (sc == acc.score and c > acc.cells) {
            { name: seat.name, cells: c, score: sc }
        } else {
            acc
        }
    })

# Unique top scorer by (score, cells); an exact tie at the top is a draw,
# not a win for whichever seat happens to sit first.
winner_name : Model -> Str
winner_name = |model| {
    leader = leader_info(model)
    tied = List.len(List.keep_if(model.seats, |seat|
        seat_score(model, seat.mark) == leader.score
        and RocGrid.count(model.grid, seat.mark) == leader.cells))
    if leader.name == "none" or leader.score == 0 or tied != 1 {
        "draw"
    } else {
        leader.name
    }
}

best_human_score : Model -> U64
best_human_score = |model|
    List.fold(model.seats, 0, |acc, seat|
        if !seat.is_bot and seat_score(model, seat.mark) > acc { seat_score(model, seat.mark) } else { acc })

grade_for : Model -> Str
grade_for = |model| {
    target = if model.goal > 0 { model.goal } else { 40 }
    best = best_human_score(model)
    if best >= target {
        "S"
    } else if best * 4 >= target * 3 {
        "A"
    } else if best * 2 >= target {
        "B"
    } else {
        "C"
    }
}

match_limit : U64, U64 -> U64
match_limit = |goal, seat_count|
    if goal == 0 {
        0
    } else if seat_count < 3 {
        goal * 3
    } else {
        goal * seat_count
    }

# Record the result exactly once, when play first crosses an ending line.
finish_if_over : Model -> Model
finish_if_over = |model|
    if model.finished or !natural_over(model) {
        model
    } else {
        winner = winner_name(model)
        winner_is_bot = List.any(model.seats, |seat| seat.is_bot and seat.name == winner)
        {
            ..model,
            finished: Bool.True,
            winner: winner,
            wins: if winner != "draw" and !winner_is_bot { model.wins + 1 } else { model.wins },
            losses: if winner_is_bot { model.losses + 1 } else { model.losses },
        }
    }

can_control : Model, U64 -> Bool
can_control = |model, pid|
    !List.any(model.seats, |seat| !seat.is_bot)
    or List.any(model.seats, |seat| !seat.is_bot and seat.online and seat.pid == pid)

yield_match : Model, U64 -> Model
yield_match = |model, pid|
    if !can_control(model, pid) {
        { ..model, outcome: "refused-spectator" }
    } else if total_claimed(model) == 0 {
        { ..model, outcome: "refused-yield" }
    } else {
        others = List.keep_if(model.seats, |seat| seat.is_bot or seat.pid != pid)
        winner = winner_name({ ..model, seats: others })
        {
            ..model,
            finished: Bool.True,
            winner: winner,
            losses: model.losses + 1,
            outcome: "yielded",
        }
    }

stagger_seats : List(Seat) -> List(Seat)
stagger_seats = |seats|
    List.fold(seats, [], |acc, seat| {
        idx = List.len(acc)
        List.append(acc, { ..seat, x: (idx * 2) % grid_w, y: 0 })
    })

rotate_personality : Str -> Str
rotate_personality = |personality|
    if personality == "greedy" {
        "expander"
    } else if personality == "expander" {
        "fortress"
    } else if personality == "fortress" {
        "greedy"
    } else {
        personality
    }

# Restart the same round (same map/seed/goal/seats). Only after the match
# ends, so the recorded win/loss already stands and cannot be farmed away.
reset_match : Model, U64 -> Model
reset_match = |model, pid|
    if !can_control(model, pid) {
        { ..model, outcome: "refused-spectator" }
    } else if !is_match_over(model) {
        { ..model, outcome: "refused-reset" }
    } else {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        {
            ..model,
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: build_terrain(model.map_preset, use_seed),
            fortified: [],
            seats: stagger_seats(model.seats),
            turn: 0,
            finished: Bool.False,
            winner: "",
            outcome: "reset",
        }
    }

# Escalating next round: derived seed (not the memorised map), rotated map
# preset and bot personalities, higher goal, tighter relative turn budget.
next_round : Model, U64 -> Model
next_round = |model, pid|
    if !can_control(model, pid) {
        { ..model, outcome: "refused-spectator" }
    } else if !is_match_over(model) {
        { ..model, outcome: "refused-next" }
    } else {
        round2 = model.round + 1
        mixed = SimSnapshot.mix_seed(model.seed + round2 * 101, 7919)
        seed2 = if mixed >= 2 { mixed } else { mixed + 2 }
        preset2 = next_preset(model.map_preset)
        classic = preset2 == "open" and !has_bots(model.seats)
        goal2 =
            if classic {
                0
            } else if model.goal == 0 {
                24
            } else if model.goal + 2 > 32 {
                32
            } else {
                model.goal + 2
            }
        rotated = List.map(model.seats, |seat|
            if seat.is_bot { { ..seat, personality: rotate_personality(seat.personality) } } else { seat })
        seats2 = stagger_seats(rotated)
        {
            ..model,
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: build_terrain(preset2, seed2),
            fortified: [],
            seats: seats2,
            seed: seed2,
            map_preset: preset2,
            turn: 0,
            turn_limit: match_limit(goal2, List.len(seats2)),
            goal: goal2,
            round: round2,
            finished: Bool.False,
            winner: "",
            outcome: "next",
        }
    }


# --- view ------------------------------------------------------------------

view : Model -> Str
view = |model| {
    plain = { fg: 0, bg: 0, bold: Bool.False }
    edge = [{ text: Screen.box_edge(18, "territory"), style: plain }]
    bottom = [{ text: Screen.box_edge(18, ""), style: plain }]
    grid_rows = List.map(row_indices, |y| grid_row(model, y))
    status = [
        [{ text: goal_line(model), style: plain }],
        [{ text: danger_line(model), style: plain }],
        [{ text: feedback_line(model), style: plain }],
        [{ text: buttons_line(model), style: plain }],
    ]
    help_rows =
        if model.outcome == "help" {
            [
                [{ text: "^ relay reach 2, # mountain blocked.", style: plain }],
                [{ text: "Surround enemy x3 to capture; fortify 1/3.", style: plain }],
                [{ text: "Yield = loss. Next/reset after match end.", style: plain }],
            ]
        } else {
            []
        }
    scores = List.map(model.seats, |seat| [{ text: seat_line(model, seat), style: mark_style(seat.mark) }])
    rows = List.concat(List.concat([edge], grid_rows), List.concat([bottom], List.concat(status, List.concat(help_rows, scores))))
    Screen.render_rows_json(44, 24, rows)
}

goal_line : Model -> Str
goal_line = |model|
    if is_match_over(model) {
        winner = if model.winner == "" { winner_name(model) } else { model.winner }
        if winner == "draw" {
            "DRAW grade ${grade_for(model)} W${model.wins.to_str()}-L${model.losses.to_str()} round ${model.round.to_str()}"
        } else if List.any(model.seats, |seat| seat.is_bot and seat.name == winner) {
            "LOSE ${Screen.fit(winner, 12).text} wins grade ${grade_for(model)} W${model.wins.to_str()}-L${model.losses.to_str()}"
        } else {
            "WIN ${Screen.fit(winner, 12).text} grade ${grade_for(model)} W${model.wins.to_str()}-L${model.losses.to_str()}"
        }
    } else if List.is_empty(model.seats) {
        "GOAL: Solo vs 2 bots, first to 24pt"
    } else if model.goal > 0 {
        "GOAL: first to ${model.goal.to_str()}pt round ${model.round.to_str()} (gold +2, fort +1)"
    } else {
        "GOAL: claim 60% of land or fill the board"
    }

danger_line : Model -> Str
danger_line = |model| {
    leader = leader_info(model)
    free = claimable_free(model)
    turns_left =
        if model.turn_limit > 0 and model.turn_limit > model.turn {
            ", ${(model.turn_limit - model.turn).to_str()} turns left"
        } else if model.turn_limit > 0 {
            ", no turns left"
        } else {
            ""
        }
    if is_match_over(model) {
        "DANGER: match over; next or reset"
    } else if leader.name == "none" {
        "DANGER: ${free.to_str()} free cells${turns_left}"
    } else if model.goal > 0 and leader.score < model.goal {
        "DANGER: ${Screen.fit(leader.name, 12).text} ${leader.score.to_str()}pt, ${(model.goal - leader.score).to_str()} to goal${turns_left}"
    } else {
        "DANGER: ${Screen.fit(leader.name, 12).text} leads ${leader.score.to_str()}pt, ${free.to_str()} free${turns_left}"
    }
}

feedback_line : Model -> Str
feedback_line = |model|
    if model.outcome == "help" {
        "w/a/s/d move, claim beside your land; $ +2."
    } else if model.outcome == "claimed" {
        "Claimed a cell."
    } else if model.outcome == "fortified" {
        "Fortified: immune to capture, +1pt."
    } else if model.outcome == "captured" {
        "Captured an enemy cell."
    } else if model.outcome == "refused-nonadjacent" {
        "Refused: claim beside land / near relay."
    } else if model.outcome == "refused-occupied" {
        "Refused: occupied; capture needs 3 neighbours."
    } else if model.outcome == "refused-mountain" {
        "Refused: mountains cannot be claimed."
    } else if model.outcome == "refused-not-owned" {
        "Refused: fortify only your own land."
    } else if model.outcome == "refused-fortify-cap" {
        "Refused: fortify cap is 1 per 3 cells owned."
    } else if model.outcome == "refused-already-fortified" {
        "Refused: already fortified."
    } else if model.outcome == "refused-not-enemy" {
        "Refused: capture only enemy land."
    } else if model.outcome == "refused-fortified" {
        "Refused: fortified land cannot be captured."
    } else if model.outcome == "refused-surround" {
        "Refused: capture needs 3 friendly neighbours."
    } else if model.outcome == "refused-setup-locked" {
        "Refused: setup locked once land is claimed."
    } else if model.outcome == "refused-bot-turn" {
        "Refused: bots answer your successful moves."
    } else if model.outcome == "refused-reset" {
        "Refused: reset after match (yield first)."
    } else if model.outcome == "refused-next" {
        "Refused: next unlocks after the match ends."
    } else if model.outcome == "refused-yield" {
        "Refused: claim land before yielding."
    } else if model.outcome == "refused-spectator" {
        "Refused: spectators cannot do that."
    } else if model.outcome == "refused-full" {
        "Refused: all 8 seats are taken."
    } else if model.outcome == "refused-oob" {
        "Refused: outside the board."
    } else if model.outcome == "solo" {
        "Solo started: you plus 2 bots. Claim land!"
    } else if model.outcome == "bot-added" {
        "Bot added. Claim land to start."
    } else if model.outcome == "yielded" {
        "You yielded."
    } else if model.outcome == "next" {
        "Round ${model.round.to_str()}: new map, goal ${model.goal.to_str()}pt."
    } else if model.outcome == "reset" {
        "Same round restarted. Claim land!"
    } else if Str.starts_with(model.outcome, "map-") {
        "Map: ${model.map_preset}. Claim land!"
    } else if List.is_empty(model.seats) {
        "Type solo, or claim to take a seat."
    } else {
        "Claim land beside your territory."
    }

# The action that is legal at the first online human's cursor right now,
# or "" when none is (the player must move first).
legal_action : Model, Seat -> Str
legal_action = |model, seat| {
    owner = RocGrid.get(model.grid, seat.x, seat.y, empty)
    idx = seat.y * grid_w + seat.x
    if owner == empty {
        if RocGrid.get(model.terrain, seat.x, seat.y, terrain_open) != terrain_mountain
            and (RocGrid.count(model.grid, seat.mark) == 0 or can_reach(model, seat.mark, seat.x, seat.y)) {
            "claim"
        } else {
            ""
        }
    } else if owner == seat.mark {
        owned = RocGrid.count(model.grid, seat.mark)
        if !has_u64(model.fortified, idx) and (count_fortified_for(model, seat.mark) + 1) * 3 <= owned {
            "fortify"
        } else {
            ""
        }
    } else if !has_u64(model.fortified, idx) and friendly_neighbors4(model.grid, seat.mark, seat.x, seat.y) >= 3 {
        "capture"
    } else {
        ""
    }
}

# Verbatim, state-aware buttons: each label is typed exactly as shown and
# is listed only while valid. Setup (solo/bot/map) before first claim;
# action + in-bounds moves + yield during play; next/reset after the end.
buttons_line : Model -> Str
buttons_line = |model| {
    cmds =
        if is_match_over(model) {
            ["next", "reset", "help"]
        } else {
            setup =
                if total_claimed(model) > 0 {
                    []
                } else {
                    solo_cmd = if has_bots(model.seats) { [] } else { ["solo"] }
                    bot_cmd = if List.len(model.seats) < max_seats { ["bot"] } else { [] }
                    List.concat(solo_cmd, List.concat(bot_cmd, ["map"]))
                }
            play =
                match find_seat(model.seats, |seat| seat.online and !seat.is_bot) {
                    Err(_) => []
                    Ok(seat) => {
                        action = legal_action(model, seat)
                        action_cmd = if action == "" { [] } else { [action] }
                        up = if seat.y > 0 { ["w"] } else { [] }
                        left = if seat.x > 0 { ["a"] } else { [] }
                        down = if seat.y + 1 < grid_h { ["s"] } else { [] }
                        right = if seat.x + 1 < grid_w { ["d"] } else { [] }
                        yield_cmd = if total_claimed(model) > 0 { ["yield"] } else { [] }
                        List.concat(action_cmd, List.concat(up, List.concat(left, List.concat(down, List.concat(right, yield_cmd)))))
                    }
                }
            List.concat(setup, List.concat(play, ["help"]))
        }
    "Buttons: ${Str.join_with(cmds, "|")}"
}


layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

grid_row : Model, U64 -> List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })
grid_row = |model, y| {
    plain = { fg: 0, bg: 0, bold: Bool.False }
    bytes = List.map(column_indices, |x| cell_byte(model, x, y))
    List.concat([{ text: "|", style: plain }], List.append(style_runs(bytes), { text: "|", style: plain }))
}

style_runs : List(U8) -> List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })
style_runs = |bytes| {
    start = { runs: [], run: [], style: { fg: 0, bg: 0, bold: Bool.False } }
    done = List.fold(bytes, start, |acc, b| {
        style = style_for_cell(b)
        if List.is_empty(acc.run) or same_style(style, acc.style) {
            { runs: acc.runs, run: List.append(acc.run, b), style: style }
        } else {
            { runs: List.append(acc.runs, { text: RocText.text_of(acc.run), style: acc.style }), run: [b], style: style }
        }
    })
    if List.is_empty(done.run) { done.runs } else { List.append(done.runs, { text: RocText.text_of(done.run), style: done.style }) }
}

same_style : { fg : U8, bg : U8, bold : Bool }, { fg : U8, bg : U8, bold : Bool } -> Bool
same_style = |a, b| a.fg == b.fg and a.bg == b.bg and a.bold == b.bold

cursor_at : List(Seat), U64, U64 -> U8
cursor_at = |seats, x, y|
    List.fold(seats, 0, |found, seat|
        if found == 0 and seat.online and !seat.is_bot and seat.x == x and seat.y == y { seat.mark + 32 } else { found })

cell_byte : Model, U64, U64 -> U8
cell_byte = |model, x, y| {
    cursor = cursor_at(model.seats, x, y)
    if cursor != 0 {
        cursor
    } else {
        owner = RocGrid.get(model.grid, x, y, empty)
        if owner != empty {
            owner
        } else {
            RocGrid.get(model.terrain, x, y, terrain_open)
        }
    }
}

seat_line : Model, Seat -> Str
seat_line = |model, seat| {
    status = if seat.is_bot { "bot" } else if seat.online { "on" } else { "away" }
    short_name = Screen.fit(seat.name, 10).text
    "${RocText.text_of([seat.mark])} ${short_name} ${seat_score(model, seat.mark).to_str()}pt ${status}"
}

# --- records, wants, snapshot ----------------------------------------------

state_hash_hex : Model -> Str
state_hash_hex = |model| {
    vals = [
        model.seed,
        model.turn,
        model.turn_limit,
        List.len(model.seats),
        List.len(model.fortified),
        model.goal,
        model.round,
        model.wins,
        model.losses,
        if model.finished { 1 } else { 0 },
        SimSnapshot.fnv1a64(RocGrid.bytes(model.grid)),
        SimSnapshot.fnv1a64(RocGrid.bytes(model.terrain)),
        SimSnapshot.fnv1a64(Str.to_utf8(model.winner)),
        SimSnapshot.fnv1a64(Str.to_utf8(Str.join_with(List.map(model.seats, |seat| seat.name), ","))),
        SimSnapshot.fnv1a64(Str.to_utf8(model.map_preset)),
        SimSnapshot.checksum_u64s(model.fortified),
        SimSnapshot.checksum_u64s(List.map(model.seats, |seat| seat.pid)),
        SimSnapshot.checksum_u64s(List.map(model.seats, |seat| seat.x * grid_w + seat.y)),
    ]
    # Preserve ordinary saves byte for byte. Only local sessions append a flag.
    checked = if model.local_only { List.append(vals, 1) } else { vals }
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(checked))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "territory-s${model.seed.to_str()}-t${model.turn.to_str()}"
    leader = leader_info(model)
    if model.local_only {
        ""
    } else if is_match_over(model) {
        match RunGraph.plan_leaderboard_entry({
            app_id: "territory",
            run_id: run_id,
            player_id: if model.winner == "" { winner_name(model) } else { model.winner },
            cohort: model.map_preset,
            score: leader.score,
            metric: "weighted_territory",
            provenance: "self_reported",
            next_tick_assisted: Bool.False,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "territory",
            build_sha256: "territory-v2",
            seed: model.seed,
            cohort: model.map_preset,
            offline: Bool.False,
            started_at: model.turn,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

encode_str : Str -> Str
encode_str = |s| encode_or_crash(RocJson.String(s))

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

u64_list_str : List(U64) -> Str
u64_list_str = |xs| "[${Str.join_with(List.map(xs, |n| n.to_str()), ",")}]"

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
    grid_str = RocText.text_of(RocGrid.bytes(model.grid))
    terrain_str = RocText.text_of(RocGrid.bytes(model.terrain))
    seats_s = "[${Str.join_with(List.map(model.seats, |s| seat_record_str(model, s)), ",")}]"
    players_s = "[${Str.join_with(List.map(model.seats, |s| encode_str(s.name)), ",")}]"
    leader = leader_info(model)
    free = claimable_free(model)
    over = is_match_over(model)
    winner = if model.winner == "" { winner_name(model) } else { model.winner }
    res_outcome = if over { winner } else { "in_progress" }
    winner_is_human = !model.local_only and over and winner != "draw" and List.any(model.seats, |seat| !seat.is_bot and seat.name == winner)
    milestone = over or (model.turn > 0 and model.turn % 10 == 0)
    summary = "Territory (${model.map_preset}) round ${model.round.to_str()}: ${List.len(model.seats).to_str()} seats, ${free.to_str()} free cells"
    Str.join_with([
        "{\"width\":${grid_w.to_str()}",
        "\"height\":${grid_h.to_str()}",
        "\"grid\":${encode_str(grid_str)}",
        "\"cells\":${encode_str(grid_str)}",
        "\"terrain\":${encode_str(terrain_str)}",
        "\"fortified\":${u64_list_str(model.fortified)}",
        "\"outcome\":${encode_str(model.outcome)}",
        "\"seats\":${seats_s}",
        "\"run_schema\":\"id.run/v1\"",
        "\"seed\":${model.seed.to_str()}",
        "\"map_preset\":\"${model.map_preset}\"",
        "\"turn\":${model.turn.to_str()}",
        "\"turn_limit\":${model.turn_limit.to_str()}",
        "\"match_over\":${bool_str(over)}",
        "\"goal\":${model.goal.to_str()}",
        "\"round\":${model.round.to_str()}",
        "\"winner\":${encode_str(if over { winner } else { "" })}",
        "\"grade\":\"${grade_for(model)}\"",
        "\"wins\":${model.wins.to_str()}",
        "\"losses\":${model.losses.to_str()}",
        "\"persistence_hint\":\"pinned_permanent\"",
        "\"autosave_milestone\":${bool_str(milestone)}",
        "\"state_hash\":\"${state_hash_hex(model)}\"",
        "\"graph_proposal\":${encode_str(graph_proposal_json(model))}",
        "\"app_result\":{\"app_id\":\"territory\",\"result_kind\":\"match\",\"players\":${players_s},\"score\":${leader.score.to_str()},\"outcome\":${encode_str(res_outcome)},\"leaderboard_eligible\":${bool_str(winner_is_human)},\"summary\":${encode_str(summary)}}}",
    ], ",")
}

seat_record_str : Model, Seat -> Str
seat_record_str = |model, seat|
    Str.join_with([
        "{\"mark\":${encode_str(RocText.text_of([seat.mark]))}",
        "\"name\":${encode_str(seat.name)}",
        "\"cells\":${RocGrid.count(model.grid, seat.mark).to_str()}",
        "\"score\":${seat_score(model, seat.mark).to_str()}",
        "\"fortified\":${count_fortified_for(model, seat.mark).to_str()}",
        "\"online\":${bool_str(seat.online)}",
        "\"is_bot\":${bool_str(seat.is_bot)}",
        "\"personality\":\"${seat.personality}\"",
        "\"x\":${seat.x.to_str()}",
        "\"y\":${seat.y.to_str()}}",
    ], ",")

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    }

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
    seats_s = "[${Str.join_with(List.map(model.seats, seat_snap_str), ",")}]"
    header = if model.local_only { "{\"v\":2,\"local_only\":1" } else { "{\"v\":2" }
    Str.join_with([
        header,
        "\"seed\":${model.seed.to_str()}",
        "\"map_preset\":\"${model.map_preset}\"",
        "\"turn\":${model.turn.to_str()}",
        "\"turn_limit\":${model.turn_limit.to_str()}",
        "\"auto_bots\":${bool_str(model.auto_bots)}",
        "\"grid\":${encode_str(RocText.text_of(RocGrid.bytes(model.grid)))}",
        "\"terrain\":${encode_str(RocText.text_of(RocGrid.bytes(model.terrain)))}",
        "\"fortified\":${u64_list_str(model.fortified)}",
        "\"outcome\":${encode_str(model.outcome)}",
        "\"goal\":${model.goal.to_str()}",
        "\"round\":${model.round.to_str()}",
        "\"finished\":${bool_str(model.finished)}",
        "\"winner\":${encode_str(model.winner)}",
        "\"wins\":${model.wins.to_str()}",
        "\"losses\":${model.losses.to_str()}",
        "\"check\":\"${state_hash_hex(model)}\"",
        "\"seats\":${seats_s}}",
    ], ",")
}

seat_snap_str : Seat -> Str
seat_snap_str = |seat|
    Str.join_with([
        "{\"mark\":${seat.mark.to_str()}",
        "\"pid\":${seat.pid.to_str()}",
        "\"name\":${encode_str(seat.name)}",
        "\"x\":${seat.x.to_str()}",
        "\"y\":${seat.y.to_str()}",
        "\"online\":${bool_str(seat.online)}",
        "\"is_bot\":${bool_str(seat.is_bot)}",
        "\"personality\":\"${seat.personality}\"}",
    ], ",")

# Legacy v1/v2 snapshots (no goal/round/check fields) still restore with
# defaults. Everything is re-sanitised to game invariants -- grid bytes only
# for seats that exist, terrain bytes whitelisted with a mountain cap,
# fortifications deduped/owned/within cap, unique pids and names, clamped
# counters, whitelisted outcome/winner -- and when the additive `check`
# checksum is present it must match, or the snapshot is rejected whole.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                ver = RocJson.get_number_u64_or(doc, "v", 0)
                if ver != 1 and ver != 2 {
                    init(0)
                } else {
                    seats = List.fold(RocJson.get_array_or(doc, "seats", []), [], |acc, item|
                        if List.len(acc) < max_seats {
                            idx = List.len(acc)
                            is_bot = RocJson.get_bool_or(item, "is_bot", Bool.False)
                            raw_pers = RocJson.get_string_or(item, "personality", "")
                            pers =
                                if raw_pers == "greedy" or raw_pers == "expander" or raw_pers == "fortress" {
                                    raw_pers
                                } else if is_bot {
                                    "greedy"
                                } else {
                                    ""
                                }
                            raw_pid = RocJson.get_number_u64_or(item, "pid", 0)
                            pid =
                                if is_bot or List.any(acc, |seat| !seat.is_bot and seat.pid == raw_pid and raw_pid != 0) {
                                    0
                                } else {
                                    raw_pid
                                }
                            wanted = sanitize(RocJson.get_string_or(item, "name", ""))
                            base_name =
                                if wanted != "" {
                                    wanted
                                } else if is_bot {
                                    "Bot-${pers}-${(idx + 1).to_str()}"
                                } else if pid != 0 {
                                    "p${pid.to_str()}"
                                } else {
                                    "away-${(idx + 1).to_str()}"
                                }
                            name =
                                if List.any(acc, |seat| seat.name == base_name) {
                                    "${base_name}-${RocText.text_of([mark_for(idx)])}"
                                } else {
                                    base_name
                                }
                            List.append(acc, {
                                mark: mark_for(idx),
                                pid: pid,
                                name: name,
                                x: clamp(RocJson.get_number_u64_or(item, "x", 0), 0, grid_w - 1),
                                y: clamp(RocJson.get_number_u64_or(item, "y", 0), 0, grid_h - 1),
                                online: RocJson.get_bool_or(item, "online", Bool.False) and (is_bot or pid != 0),
                                is_bot: is_bot,
                                personality: pers,
                            })
                        } else {
                            acc
                        })
                    seat_count = List.len(seats)
                    raw_grid = RocJson.get_string_or(doc, "grid", "")
                    grid_bytes = Str.to_utf8(raw_grid)
                    clean_grid =
                        if List.len(grid_bytes) == grid_w * grid_h {
                            List.map(grid_bytes, |b|
                                if b == empty or (b >= 65 and b < 65 + seat_count.to_u8_wrap()) { b } else { empty })
                        } else {
                            List.map(row_indices, |_y| empty)
                        }
                    board =
                        if List.len(grid_bytes) == grid_w * grid_h {
                            RocGrid.from_cells(grid_w, grid_h, clean_grid, empty)
                        } else {
                            RocGrid.new(grid_w, grid_h, empty)
                        }
                    raw_terrain = RocJson.get_string_or(doc, "terrain", "")
                    terrain_bytes = Str.to_utf8(raw_terrain)
                    clean_terrain =
                        if List.len(terrain_bytes) == grid_w * grid_h {
                            List.fold(terrain_bytes, { bytes: [], mountains: 0 }, |acc, b|
                                if b == terrain_mountain and acc.mountains < 24 {
                                    { bytes: List.append(acc.bytes, b), mountains: acc.mountains + 1 }
                                } else if b == terrain_gold or b == terrain_relay or b == terrain_open {
                                    { bytes: List.append(acc.bytes, b), mountains: acc.mountains }
                                } else {
                                    { bytes: List.append(acc.bytes, terrain_open), mountains: acc.mountains }
                                }).bytes
                        } else {
                            []
                        }
                    terrain =
                        if List.len(terrain_bytes) == grid_w * grid_h {
                            RocGrid.from_cells(grid_w, grid_h, clean_terrain, terrain_open)
                        } else {
                            RocGrid.new(grid_w, grid_h, terrain_open)
                        }
                    raw_forts = List.keep_if(
                        List.map(RocJson.get_array_or(doc, "fortified", []), |item|
                            match RocJson.as_number(item) {
                                Ok(num) => U64.from_str(num) ?? 999
                                Err(_) => 999
                            }),
                        |i| i < grid_w * grid_h,
                    )
                    forts = List.fold(raw_forts, [], |acc, idx| {
                        owner = RocGrid.get(board, idx % grid_w, idx // grid_w, empty)
                        owned = if owner == empty { 0 } else { RocGrid.count(board, owner) }
                        already = List.len(List.keep_if(acc, |other|
                            RocGrid.get(board, other % grid_w, other // grid_w, empty) == owner))
                        if owner != empty and !has_u64(acc, idx) and already * 3 + 3 <= owned {
                            List.append(acc, idx)
                        } else {
                            acc
                        }
                    })
                    raw_preset = RocJson.get_string_or(doc, "map_preset", "")
                    preset =
                        if raw_preset == "seeded" or raw_preset == "archipelago" or raw_preset == "citadel" {
                            raw_preset
                        } else {
                            "open"
                        }
                    raw_goal = RocJson.get_number_u64_or(doc, "goal", 0)
                    raw_round = RocJson.get_number_u64_or(doc, "round", 1)
                    raw_limit = clamp(RocJson.get_number_u64_or(doc, "turn_limit", 0), 0, 10000)
                    raw_turn = clamp(RocJson.get_number_u64_or(doc, "turn", 0), 0, 100000)
                    finished = RocJson.get_bool_or(doc, "finished", Bool.False)
                    raw_winner = sanitize(RocJson.get_string_or(doc, "winner", ""))
                    winner =
                        if raw_winner == "draw" or List.any(seats, |seat| seat.name == raw_winner) {
                            raw_winner
                        } else if finished {
                            "draw"
                        } else {
                            ""
                        }
                    raw_outcome = RocJson.get_string_or(doc, "outcome", "")
                    outcome =
                        if List.any(
                            ["", "claimed", "fortified", "captured", "bot-added", "solo", "help", "yielded", "next", "reset", "map-open", "map-seeded", "map-archipelago", "map-citadel"],
                            |known| known == raw_outcome,
                        ) or Str.starts_with(raw_outcome, "refused-") {
                            raw_outcome
                        } else {
                            ""
                        }
                    restored = {
                        local_only: RocJson.get_number_u64_or(doc, "local_only", 0) == 1,
                        grid: board,
                        terrain: terrain,
                        fortified: forts,
                        seats: seats,
                        seed: RocJson.get_number_u64_or(doc, "seed", 0),
                        map_preset: preset,
                        turn: if raw_limit > 0 and raw_turn > raw_limit { raw_limit } else { raw_turn },
                        turn_limit: raw_limit,
                        auto_bots: RocJson.get_bool_or(doc, "auto_bots", Bool.False) and has_bots(seats),
                        outcome: outcome,
                        goal: if raw_goal == 0 { 0 } else { clamp(raw_goal, 8, 64) },
                        round: clamp(raw_round, 1, 99),
                        finished: finished,
                        winner: winner,
                        wins: clamp(RocJson.get_number_u64_or(doc, "wins", 0), 0, 10000),
                        losses: clamp(RocJson.get_number_u64_or(doc, "losses", 0), 0, 10000),
                        difficulty: "normal",
                        refused_caps: [],
                    }
                    check = RocJson.get_string_or(doc, "check", "")
                    if (restored.local_only and (ver != 2 or check == "")) or (check != "" and check != state_hash_hex(restored)) {
                        init(0)
                    } else {
                        restored
                    }
                }
            }
        }
    }

# --- helpers ---------------------------------------------------------------

find_seat = |seats, pred| List.first(List.keep_if(seats, pred))

has_u64 : List(U64), U64 -> Bool
has_u64 = |items, needle| List.any(items, |x| x == needle)

row_indices : List(U64)
row_indices = [0, 1, 2, 3, 4, 5, 6, 7]

column_indices : List(U64)
column_indices = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]

all_coords : List({ x : U64, y : U64 })
all_coords = List.fold(row_indices, [], |acc, y|
    List.fold(column_indices, acc, |inner, x| List.append(inner, { x: x, y: y })))

set_seat : Model, Seat -> Model
set_seat = |model, seat| { ..model, seats: set_seat_list(model.seats, seat) }

set_seat_list : List(Seat), Seat -> List(Seat)
set_seat_list = |seats, seat| List.map(seats, |other| if other.mark == seat.mark { seat } else { other })

mark_for : U64 -> U8
mark_for = |n|
    if n < 8 { 65 + n.to_u8_wrap() } else { 63 }

mark_style : U8 -> { fg : U8, bg : U8, bold : Bool }
mark_style = |mark|
    match mark {
        65 => { fg: 10, bg: 0, bold: Bool.True }
        66 => { fg: 12, bg: 0, bold: Bool.True }
        67 => { fg: 11, bg: 0, bold: Bool.True }
        68 => { fg: 13, bg: 0, bold: Bool.True }
        69 => { fg: 14, bg: 0, bold: Bool.True }
        70 => { fg: 9, bg: 0, bold: Bool.True }
        71 => { fg: 15, bg: 0, bold: Bool.True }
        72 => { fg: 8, bg: 0, bold: Bool.True }
        _ => { fg: 0, bg: 0, bold: Bool.False }
    }

cursor_style : U8 -> { fg : U8, bg : U8, bold : Bool }
cursor_style = |cursor_mark|
    match cursor_mark {
        97 => { fg: 0, bg: 10, bold: Bool.True }
        98 => { fg: 0, bg: 12, bold: Bool.True }
        99 => { fg: 0, bg: 11, bold: Bool.True }
        100 => { fg: 0, bg: 13, bold: Bool.True }
        101 => { fg: 0, bg: 14, bold: Bool.True }
        102 => { fg: 0, bg: 9, bold: Bool.True }
        103 => { fg: 0, bg: 15, bold: Bool.True }
        104 => { fg: 15, bg: 8, bold: Bool.True }
        _ => { fg: 0, bg: 7, bold: Bool.True }
    }

style_for_cell : U8 -> { fg : U8, bg : U8, bold : Bool }
style_for_cell = |b|
    if b >= 97 and b <= 104 {
        cursor_style(b)
    } else if b >= 65 and b <= 72 {
        mark_style(b)
    } else if b == terrain_gold {
        { fg: 11, bg: 0, bold: Bool.True }
    } else if b == terrain_relay {
        { fg: 14, bg: 0, bold: Bool.True }
    } else if b == terrain_mountain {
        { fg: 7, bg: 0, bold: Bool.True }
    } else {
        { fg: 8, bg: 0, bold: Bool.False }
    }

clamp : U64, U64, U64 -> U64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

sanitize : Str -> Str
sanitize = |name| {
    filtered = List.keep_if(Str.to_utf8(name), |b| b >= 32 and b != 127)
    match Str.from_utf8(filtered) {
        Ok(text) => Screen.fit(text, 64).text
        Err(_) => ""
    }
}

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "territory attempted to encode an invalid JSON value"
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

# --- tests -----------------------------------------------------------------

join_ev : U64, Str -> Str
join_ev = |pid, name| "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":${pid.to_str()},\"name\":\"${name}\"}}"

leave_ev : U64 -> Str
leave_ev = |pid| "{\"cap\":\"players\",\"event\":\"left\",\"participant\":{\"id\":${pid.to_str()}}}"

# Compare the complete state, including both opaque grids.
same_grid = |a, b| RocGrid.dimensions(a) == RocGrid.dimensions(b) and RocGrid.bytes(a) == RocGrid.bytes(b)

same_model : Model, Model -> Bool
same_model = |a, b|
    same_grid(a.grid, b.grid)
    and same_grid(a.terrain, b.terrain)
    and a.local_only == b.local_only
    and a.fortified == b.fortified
    and a.seats == b.seats
    and a.seed == b.seed
    and a.map_preset == b.map_preset
    and a.turn == b.turn
    and a.turn_limit == b.turn_limit
    and a.auto_bots == b.auto_bots
    and a.outcome == b.outcome
    and a.goal == b.goal
    and a.round == b.round
    and a.finished == b.finished
    and a.winner == b.winner
    and a.wins == b.wins
    and a.losses == b.losses

t1 = update(init(1), 0, join_ev(1, "Alice"))
t2 = update(t1, 1, "{\"kind\":\"Claim\",\"x\":3,\"y\":2}")
t3 = update(t2, 1, "{\"kind\":\"Claim\",\"x\":4,\"y\":2}")
t_nonadj = update(t2, 1, "{\"kind\":\"Claim\",\"x\":10,\"y\":5}")

expect t2.outcome == "claimed" and t3.outcome == "claimed"
expect RocGrid.count(t3.grid, 65) == 2
expect t_nonadj.outcome == "refused-nonadjacent" and RocGrid.count(t_nonadj.grid, 65) == 1
expect snapshot(restore(snapshot(t3))) == snapshot(t3)
expect snapshot(restore("<<<bad>>>")) == snapshot(init(0))

t_left = update(t2, 0, leave_ev(1))
t_rejoin = update(t_left, 0, join_ev(42, "Alice"))
expect (List.first(t_left.seats) ?? { mark: 0, pid: 0, name: "", x: 0, y: 0, online: Bool.True, is_bot: Bool.False, personality: "" }).online == Bool.False
expect (List.first(t_rejoin.seats) ?? { mark: 0, pid: 0, name: "", x: 0, y: 0, online: Bool.False, is_bot: Bool.False, personality: "" }).online == Bool.True
expect RocGrid.count(t_rejoin.grid, 65) == 1

# Seeded terrain, AI bots, Fortify, Capture & pinned_permanent persistence
tm0 = init(55)
expect tm0.map_preset == "seeded" and RocGrid.count(tm0.terrain, terrain_gold) > 0 and RocGrid.count(tm0.terrain, terrain_mountain) > 0
expect Str.contains(records(tm0), "\"persistence_hint\":\"pinned_permanent\"")
expect Str.contains(records(tm0), "\"result_kind\":\"match\"")

tb1 = update(t1, 1, "{\"kind\":\"AddBot\",\"personality\":\"greedy\"}")
tb2 = update(tb1, 1, "{\"kind\":\"Claim\",\"x\":3,\"y\":2}")
expect List.len(tb2.seats) == 2 and RocGrid.count(tb2.grid, 65) == 1 and RocGrid.count(tb2.grid, 66) == 1

# Fortify requires >= 3 cells and grants +1 pt; Capture requires >= 3 surrounding cells
tf1 = update(t3, 1, "{\"kind\":\"Claim\",\"x\":5,\"y\":2}")
tf2 = update(tf1, 1, "{\"kind\":\"Fortify\",\"x\":4,\"y\":2}")
expect tf2.outcome == "fortified" and seat_score(tf2, 65) == 4

tc0 = update(t1, 0, join_ev(2, "Bob"))
tc1 = update(tc0, 2, "{\"kind\":\"Claim\",\"x\":5,\"y\":5}")
tc2 = update(tc1, 1, "{\"kind\":\"Claim\",\"x\":4,\"y\":5}")
tc3 = update(tc2, 1, "{\"kind\":\"Claim\",\"x\":4,\"y\":4}")
tc4 = update(tc3, 1, "{\"kind\":\"Claim\",\"x\":5,\"y\":4}")
tc5 = update(tc4, 1, "{\"kind\":\"Claim\",\"x\":6,\"y\":4}")
tc6 = update(tc5, 1, "{\"kind\":\"Claim\",\"x\":6,\"y\":5}")
tc7 = update(tc6, 1, "{\"kind\":\"Capture\",\"x\":5,\"y\":5}")
expect tc7.outcome == "captured" and RocGrid.get(tc7.grid, 5, 5, empty) == 65

# Attempting to Capture a fortified tile returns refused-fortified
tcf1 = update(update(tc1, 2, "{\"kind\":\"Claim\",\"x\":5,\"y\":6}"), 2, "{\"kind\":\"Claim\",\"x\":5,\"y\":7}")
tcf2 = update(tcf1, 2, "{\"kind\":\"Fortify\",\"x\":5,\"y\":5}")
tcf3 = update(update(update(update(update(tcf2, 1, "{\"kind\":\"Claim\",\"x\":4,\"y\":5}"), 1, "{\"kind\":\"Claim\",\"x\":4,\"y\":4}"), 1, "{\"kind\":\"Claim\",\"x\":5,\"y\":4}"), 1, "{\"kind\":\"Claim\",\"x\":6,\"y\":4}"), 1, "{\"kind\":\"Claim\",\"x\":6,\"y\":5}")
tcf4 = update(tcf3, 1, "{\"kind\":\"Capture\",\"x\":5,\"y\":5}")
expect tcf2.outcome == "fortified" and tcf4.outcome == "refused-fortified" and RocGrid.get(tcf4.grid, 5, 5, empty) == 66

# Hostile v2 snapshot enum sanitization (guards snapshot/records against JSON injection)
expect {
    hostile = "{\"v\":2,\"seed\":7,\"map_preset\":\"evil\\\",\\\"m\\\":1\",\"turn\":1,\"turn_limit\":0,\"auto_bots\":false,\"grid\":\"\",\"terrain\":\"\",\"fortified\":[],\"outcome\":\"ok\",\"seats\":[{\"pid\":1,\"name\":\"Alice\",\"x\":1,\"y\":1,\"online\":true,\"is_bot\":false,\"personality\":\"bad\\\",\\\"h\\\":2\"},{\"pid\":2,\"name\":\"Bot\",\"x\":2,\"y\":2,\"online\":true,\"is_bot\":true,\"personality\":\"pwn\\\",\\\"b\\\":3\"}]}"
    restored = restore(hostile)
    human_ok = match List.get(restored.seats, 0) {
        Ok(s) => !s.is_bot and s.personality == ""
        Err(_) => Bool.False
    }
    bot_ok = match List.get(restored.seats, 1) {
        Ok(s) => s.is_bot and s.personality == "greedy"
        Err(_) => Bool.False
    }
    snap_ok = match RocJson.decode(snapshot(restored)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    rec_ok = match RocJson.decode(records(restored)) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    restored.map_preset == "open" and human_ok and bot_ok and snap_ok and rec_ok
}

expect {
    solo = update(init(0), 7, "solo")
    List.len(solo.seats) == 3 and has_bots(solo.seats) and same_model(update(solo, 7, "solo"), solo)
}
expect total_claimed(update(init(0), 7, "claim")) == 1
expect Str.contains(view(init(0)), "Solo")
expect Str.contains(view(update(init(0), 7, "claim")), "Claim")

# --- second-pass expects: buttons, junk, locks, win/lose to completion -----

# Button-only snake: claim, then step along the row (boustrophedon).
snake_claims : Model, U64, U64 -> Model
snake_claims = |model, pid, steps|
    if steps == 0 or is_match_over(model) {
        model
    } else {
        claimed = update(model, pid, "claim")
        match find_seat(claimed.seats, |seat| seat.pid == pid and !seat.is_bot) {
            Err(_) => claimed
            Ok(seat) => {
                move =
                    if seat.y % 2 == 0 {
                        if seat.x + 1 < grid_w { "d" } else { "s" }
                    } else if seat.x > 0 {
                        "a"
                    } else {
                        "s"
                    }
                snake_claims(update(claimed, pid, move), pid, steps - 1)
            }
        }
    }

expect Str.contains(view(init(0)), "Buttons: solo|bot|map|help")
expect Str.contains(view(init(0)), "GOAL:")
expect Str.contains(view(init(0)), "DANGER:")
expect {
    solo = update(init(0), 7, "solo")
    Str.contains(view(solo), "Buttons: bot|map|claim|s|d|help")
}
expect {
    solo = update(update(init(0), 7, "solo"), 7, "claim")
    Str.contains(view(solo), "|yield|help") and !Str.contains(view(solo), "solo|")
}

# Junk input is an exact no-op (no seat, no cursor walk, no outcome churn).
expect same_model(update(init(0), 99, "hello"), init(0))
expect same_model(update(t3, 99, "wasd wasd"), t3)
expect same_model(update(t3, 1, "{\"kind\":\"Nope\"}"), t3)
expect update(t3, 1, "bot-turn").outcome == "refused-bot-turn"
    and total_claimed(update(t3, 1, "bot-turn")) == total_claimed(t3)

# Setup and reset locks: a live match cannot be wiped or re-mapped.
expect update(t3, 1, "reset").outcome == "refused-reset"
    and RocGrid.count(update(t3, 1, "reset").grid, 65) == 2
expect update(t3, 1, "map citadel").outcome == "refused-setup-locked"
expect update(t3, 1, "bot add greedy").outcome == "refused-setup-locked"
expect update(t3, 1, "next").outcome == "refused-next"

# Win to completion, button-only: classic dominance snake vs an idle seat.
tw0 = update(t1, 0, join_ev(2, "Bob"))
tw = snake_claims(tw0, 1, 90)
expect is_match_over(tw) and tw.winner == "Alice" and tw.wins == 1 and tw.losses == 0
expect Str.contains(view(tw), "WIN Alice grade S")
expect Str.contains(view(tw), "Buttons: next|reset|help")
expect same_model(update(tw, 1, "claim"), tw)
expect {
    next = update(tw, 1, "next")
    next.round == 2 and next.goal == 24 and total_claimed(next) == 0 and !is_match_over(next)
}
expect {
    retry = update(tw, 1, "reset")
    retry.round == 1 and retry.wins == 1 and total_claimed(retry) == 0
}

# Lose to completion, button-only: plain corner snake while bots take gold.
tl1 = update(update(init(0), 7, "map citadel"), 7, "solo")
tl = snake_claims(tl1, 7, 40)
expect is_match_over(tl) and tl.losses == 1 and tl.winner != "p7" and tl.winner != "draw"
expect Str.contains(view(tl), "LOSE")
expect {
    next = update(tl, 7, "next")
    next.round == 2 and next.goal == 26 and next.losses == 1 and total_claimed(next) == 0
}

# Yield records the loss; reset afterwards cannot erase it.
expect {
    yielded = update(update(update(init(0), 7, "solo"), 7, "claim"), 7, "yield")
    retry = update(yielded, 7, "reset")
    yielded.finished and yielded.losses == 1 and retry.losses == 1 and total_claimed(retry) == 0
}

# Forged snapshots are sanitised; a present-but-wrong checksum rejects whole.
expect {
    junk_grid = Str.join_with(List.map(row_indices, |_y| "ZZZZZZZZZZZZZZZZ"), "")
    forged = restore("{\"v\":2,\"grid\":\"${junk_grid}\",\"fortified\":[0,0,1],\"seats\":[{\"pid\":1,\"name\":\"Alice\",\"x\":0,\"y\":0,\"online\":true,\"is_bot\":false}]}")
    total_claimed(forged) == 0 and List.is_empty(forged.fortified)
}
expect snapshot(restore("{\"v\":2,\"check\":\"deadbeef\",\"seats\":[]}")) == snapshot(init(0))
expect {
    legacy_grid = Str.join_with(
        List.concat(["A..............."], List.map([1, 2, 3, 4, 5, 6, 7], |_y| "................")),
        "",
    )
    legacy = restore("{\"v\":1,\"grid\":\"${legacy_grid}\",\"seats\":[{\"pid\":1,\"name\":\"Alice\",\"x\":0,\"y\":0,\"online\":true}]}")
    RocGrid.count(legacy.grid, 65) == 1 and legacy.round == 1 and legacy.goal == 0
}

# Oracle: only the reserved launch seed opts out of multiplayer presence.
expect {
    online = init(0)
    offline = init(18446744073709551615)
    joined = join_ev(1, "Host name")
    wants(online) == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    and wants(init(18446744073709551614)) == wants(online)
    and !(Str.contains(snapshot(online), "local_only"))
    and same_model(restore(snapshot(online)), online)
    and List.len(update(online, 0, joined).seats) == 1
    and same_model(offline, { ..online, local_only: Bool.True })
    and wants(offline) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and same_model(update(offline, 0, joined), offline)
    and same_model(restore(snapshot(offline)), offline)
}

# Oracle: the recorded six-cell opening claims seat A without host input.
expect {
    offline = init(18446744073709551615)
    moves = [
        "{\"kind\":\"Claim\",\"x\":3,\"y\":2}",
        "{\"kind\":\"Claim\",\"x\":4,\"y\":2}",
        "{\"kind\":\"Claim\",\"x\":4,\"y\":3}",
        "{\"kind\":\"Claim\",\"x\":4,\"y\":4}",
        "{\"kind\":\"Claim\",\"x\":5,\"y\":4}",
        "{\"kind\":\"Claim\",\"x\":6,\"y\":4}",
    ]
    played = List.fold(moves, offline, |m, move| update(m, 1, move))
    loaded = restore(snapshot(played))
    same_model(loaded, played) and loaded.turn == 6 and loaded.outcome == "claimed"
    and RocGrid.count(loaded.grid, 65) == 6 and List.len(loaded.seats) == 1
    and List.any(loaded.seats, |s| s.pid == 1 and s.name == "p1" and s.x == 6 and s.y == 4)
    and same_model(update(loaded, 0, leave_ev(1)), loaded)
    and same_model(update(loaded, 0, join_ev(1, "Host name")), loaded)
    and graph_proposal_json(loaded) == "" and wants(loaded) == wants(offline)
}

# Oracle: a local human victory stays off the public board across rounds.
expect {
    offline = init(18446744073709551615)
    played = update(update(offline, 1, "claim"), 2, "d")
    won = update(played, 2, "yield")
    retry = update(won, 1, "reset")
    next = update(won, 1, "next")
    won.finished and won.winner == "p1" and graph_proposal_json(won) == ""
    and Str.contains(records(won), "\"leaderboard_eligible\":false")
    and retry.outcome == "reset" and retry.seed == 0 and wants(retry) == wants(offline)
    and next.outcome == "next" and next.round == 2 and wants(next) == wants(offline)
    and same_model(restore(snapshot(next)), next) and same_model(restore(snapshot(retry)), retry)
}

# Oracle: adding or stripping the mode marker invalidates a checked save.
expect {
    ordinary = { ..init(0), turn: 1 }
    preset = { ..ordinary, local_only: Bool.True }
    normal_check = state_hash_hex(ordinary)
    local_check = state_hash_hex(preset)
    normal_check != local_check
    and same_model(restore("{\"v\":2,\"turn\":1,\"local_only\":1,\"check\":\"${normal_check}\"}"), init(0))
    and same_model(restore("{\"v\":2,\"turn\":1,\"check\":\"${local_check}\"}"), init(0))
    and same_model(restore("{\"v\":2,\"turn\":1,\"local_only\":1}"), init(0))
}

# Oracle: OptionalCap refusal suppresses players in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":true}")
    Str.contains(wants(active), "players")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "players")
        and Str.contains(wants(granted), "players")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
