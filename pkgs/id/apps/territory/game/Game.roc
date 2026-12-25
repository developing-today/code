import lib.Key
import lib.RocGrid
import lib.RocJson
import lib.Screen
import graph.RunGraph
import sim.SimSnapshot

# Territory: Tactical 8-Seat Conquest with AI Bots, Seeded Terrain, Fortify & Capture.
#
# init(0) / init(1) opens on the classic open 16x8 grid with 0 bots for 100% backward
# compatibility with multiplayer `players` presence, Claim/Reset, cursor keys, and
# UTF-8 seat names.
#
# Upgraded mechanics:
# - Seeded terrain maps (init(seed >= 2) or SetMap: open|seeded|archipelago|citadel)
#   with Mountains (#), Gold nodes ($, +2 bonus pts), and Relay Towers (^, reach 2).
# - Deterministic AI Bots (AddBot greedy|expander|fortress, BotTurn) filling seats A..H.
# - Fortify (immune to capture, +1 pt, cap 1 per 3 cells) & Supply-Line Capture
#   (seize enemy unfortified tile with >= 3 orthogonal friendly neighbors).
# - Match victory conditions (0 claimable / turn limit / 60% control) & weighted scores.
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
init = |seed|
    if seed <= 1 {
        {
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
        }
    } else {
        {
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: build_terrain("seeded", seed),
            fortified: [],
            seats: [],
            seed: seed,
            map_preset: "seeded",
            turn: 0,
            turn_limit: 60,
            auto_bots: Bool.False,
            outcome: "map-seeded",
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
        t1 = List.fold(m_pts, base, |g, p| RocGrid.set(g, p.x, p.y, terrain_mountain))
        t2 = List.fold(g_pts, t1, |g, p| RocGrid.set(g, p.x, p.y, terrain_gold))
        List.fold(r_pts, t2, |g, p| RocGrid.set(g, p.x, p.y, terrain_relay))
    } else if preset == "archipelago" {
        m_pts = [
            { x: 4, y: 0 }, { x: 4, y: 1 }, { x: 4, y: 6 }, { x: 4, y: 7 },
            { x: 11, y: 0 }, { x: 11, y: 1 }, { x: 11, y: 6 }, { x: 11, y: 7 },
            { x: 7, y: 3 }, { x: 8, y: 4 },
        ]
        g_pts = [{ x: 2, y: 3 }, { x: 7, y: 1 }, { x: 8, y: 6 }, { x: 13, y: 4 }]
        r_pts = [{ x: 6, y: 4 }, { x: 9, y: 3 }]
        t1 = List.fold(m_pts, base, |g, p| RocGrid.set(g, p.x, p.y, terrain_mountain))
        t2 = List.fold(g_pts, t1, |g, p| RocGrid.set(g, p.x, p.y, terrain_gold))
        List.fold(r_pts, t2, |g, p| RocGrid.set(g, p.x, p.y, terrain_relay))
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
        x = r1 % grid_w
        y = r2 % grid_h
        cur = RocGrid.get(grid, x, y, terrain_open)
        next_g = if cur == terrain_open { RocGrid.set(grid, x, y, kind) } else { grid }
        scatter_terrain(r2, next_g, count - 1, kind)
    }

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        presence(model, ev)
    } else {
        match RocJson.decode(ev) {
            Ok(cmd) => apply_json_cmd(model, pid, cmd)
            Err(_) => apply_text_or_keys(model, pid, ev)
        }
    }

apply_text_or_keys : Model, U64, Str -> Model
apply_text_or_keys = |model, pid, ev|
    if ev == "bot-turn" {
        run_bot_turns(model)
    } else if ev == "bot add greedy" {
        add_bot(model, "greedy", "")
    } else if ev == "bot add expander" {
        add_bot(model, "expander", "")
    } else if ev == "bot add fortress" {
        add_bot(model, "fortress", "")
    } else if ev == "map open" {
        set_map(model, "open")
    } else if ev == "map seeded" {
        set_map(model, "seeded")
    } else if ev == "map archipelago" {
        set_map(model, "archipelago")
    } else if ev == "map citadel" {
        set_map(model, "citadel")
    } else if ev == "solo" {
        if has_bots(model.seats) { model } else { add_bot(add_bot(model, "greedy", ""), "expander", "") }
    } else if ev == "claim" {
        List.fold(Key.parse(" "), model, |m, key| act_key(m, pid, key))
    } else if ev == "fortify" {
        List.fold(Key.parse("f"), model, |m, key| act_key(m, pid, key))
    } else if ev == "capture" {
        List.fold(Key.parse("c"), model, |m, key| act_key(m, pid, key))
    } else if ev == "reset" {
        init(model.seed)
    } else {
        List.fold(Key.parse(ev), model, |m, key| act_key(m, pid, key))
    }

apply_json_cmd : Model, U64, RocJson -> Model
apply_json_cmd = |model, pid, cmd| {
    kind = RocJson.get_string_or(cmd, "kind", "")
    if kind == "Claim" {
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
    } else if kind == "AddBot" {
        add_bot(model, RocJson.get_string_or(cmd, "personality", ""), RocJson.get_string_or(cmd, "name", ""))
    } else if kind == "BotTurn" {
        run_bot_turns(model)
    } else if kind == "SetMap" {
        set_map(model, RocJson.get_string_or(cmd, "preset", ""))
    } else if kind == "Reset" {
        init(0)
    } else {
        { ..model, outcome: "refused" }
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
    } else {
        use_seed = if model.seed >= 2 { model.seed } else { 2 }
        {
            ..model,
            grid: RocGrid.new(grid_w, grid_h, empty),
            terrain: build_terrain(preset, use_seed),
            fortified: [],
            map_preset: preset,
            turn: 0,
            turn_limit: if preset == "open" and !has_bots(model.seats) { 0 } else { 60 },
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
            "greedy"
        }
    if List.len(model.seats) >= max_seats {
        { ..model, outcome: "refused-full" }
    } else {
        idx = List.len(model.seats)
        bot_name = if raw_name == "" { "Bot-${personality}-${(idx + 1).to_str()}" } else { sanitize(raw_name) }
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
            turn_limit: if model.turn_limit == 0 { 60 } else { model.turn_limit },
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
        run_bot_turns(model)
    } else {
        model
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
    # Fortress bots fortify when under cap and have a strong unfortified cell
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
            # Deterministic tie-break using seed + cell index
            tie = (SimSnapshot.mix_seed(model.seed + model.turn, pt.y * grid_w + pt.x) % 5) + 1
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
                    Err(_) => add_seat(model, pid, shown)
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

is_match_over : Model -> Bool
is_match_over = |model| {
    free = claimable_free(model)
    tot = claimable_total(model)
    claimed = total_claimed(model)
    dominance =
        List.len(model.seats) >= 2
        and claimed >= 10
        and List.any(model.seats, |s| RocGrid.count(model.grid, s.mark) * 100 >= tot * 60)
    free == 0 or (model.turn_limit > 0 and model.turn >= model.turn_limit) or dominance
}

leader_info : Model -> { name : Str, cells : U64, score : U64 }
leader_info = |model|
    List.fold(model.seats, { name: "none", cells: 0, score: 0 }, |acc, s| {
        sc = seat_score(model, s.mark)
        c = RocGrid.count(model.grid, s.mark)
        if sc > acc.score or (sc == acc.score and c > acc.cells) {
            { name: s.name, cells: c, score: sc }
        } else {
            acc
        }
    })

# --- view ------------------------------------------------------------------

view : Model -> Str
view = |model| {
    plain = { fg: 0, bg: 0, bold: Bool.False }
    edge = [{ text: Screen.box_edge(18, "territory"), style: plain }]
    bottom = [{ text: Screen.box_edge(18, ""), style: plain }]
    grid_rows = List.map(row_indices, |y| grid_row(model, y))
    free = claimable_free(model)
    leader = leader_info(model)
    goal = if is_match_over(model) { "WIN ${leader.name} ${leader.score.to_str()}pt [Reset]" } else if List.is_empty(model.seats) { "[Solo] bots - claim land!" } else { "free=${free.to_str()} t=${model.turn.to_str()} lead=${leader.name} ${leader.score.to_str()}pt" }
    status = [[{ text: goal, style: plain }], [{ text: "[<][^][v][>] WASD/hjkl move", style: plain }], [{ text: "[Claim][Fortify][Capture]", style: plain }]]
    scores = List.map(model.seats, |seat| [{ text: seat_line(model, seat), style: mark_style(seat.mark) }])
    rows = List.concat(List.concat([edge], grid_rows), List.concat([bottom], List.concat(status, scores)))
    Screen.render_rows_json(28, 20, rows)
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
            { runs: List.append(acc.runs, { text: bytes_to_str(acc.run), style: acc.style }), run: [b], style: style }
        }
    })
    if List.is_empty(done.run) { done.runs } else { List.append(done.runs, { text: bytes_to_str(done.run), style: done.style }) }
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
    "${bytes_to_str([seat.mark])} ${short_name} ${seat_score(model, seat.mark).to_str()}pt ${status}"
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
        SimSnapshot.fnv1a64(RocGrid.bytes(model.grid)),
        SimSnapshot.fnv1a64(RocGrid.bytes(model.terrain)),
    ]
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(vals))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |model| {
    run_id = "territory-s${model.seed.to_str()}-t${model.turn.to_str()}"
    leader = leader_info(model)
    if is_match_over(model) {
        match RunGraph.plan_leaderboard_entry({
            app_id: "territory",
            run_id: run_id,
            player_id: if leader.name == "none" { "draw" } else { leader.name },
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
records = |model| {
    grid_str = bytes_to_str(RocGrid.bytes(model.grid))
    terrain_str = bytes_to_str(RocGrid.bytes(model.terrain))
    seats_s = "[${Str.join_with(List.map(model.seats, |s| seat_record_str(model, s)), ",")}]"
    players_s = "[${Str.join_with(List.map(model.seats, |s| encode_str(s.name)), ",")}]"
    leader = leader_info(model)
    free = claimable_free(model)
    over = is_match_over(model)
    res_outcome = if over { leader.name } else { "in_progress" }
    milestone = over or (model.turn > 0 and model.turn % 10 == 0)
    summary = "Territory (${model.map_preset}): ${List.len(model.seats).to_str()} seats, ${free.to_str()} free cells"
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
        "\"persistence_hint\":\"pinned_permanent\"",
        "\"autosave_milestone\":${bool_str(milestone)}",
        "\"state_hash\":\"${state_hash_hex(model)}\"",
        "\"graph_proposal\":${encode_str(graph_proposal_json(model))}",
        "\"app_result\":{\"app_id\":\"territory\",\"result_kind\":\"match\",\"players\":${players_s},\"score\":${leader.score.to_str()},\"outcome\":${encode_str(res_outcome)},\"leaderboard_eligible\":true,\"summary\":${encode_str(summary)}}}",
    ], ",")
}

seat_record_str : Model, Seat -> Str
seat_record_str = |model, seat|
    Str.join_with([
        "{\"mark\":${encode_str(bytes_to_str([seat.mark]))}",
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
wants = |_model| "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"

snapshot : Model -> Str
snapshot = |model| {
    seats_s = "[${Str.join_with(List.map(model.seats, seat_snap_str), ",")}]"
    Str.join_with([
        "{\"v\":2",
        "\"seed\":${model.seed.to_str()}",
        "\"map_preset\":\"${model.map_preset}\"",
        "\"turn\":${model.turn.to_str()}",
        "\"turn_limit\":${model.turn_limit.to_str()}",
        "\"auto_bots\":${bool_str(model.auto_bots)}",
        "\"grid\":${encode_str(bytes_to_str(RocGrid.bytes(model.grid)))}",
        "\"terrain\":${encode_str(bytes_to_str(RocGrid.bytes(model.terrain)))}",
        "\"fortified\":${u64_list_str(model.fortified)}",
        "\"outcome\":${encode_str(model.outcome)}",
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

restore : Str -> Model
restore = |text|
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
                    raw_grid = RocJson.get_string_or(doc, "grid", "")
                    grid_bytes = Str.to_utf8(raw_grid)
                    board =
                        if List.len(grid_bytes) == grid_w * grid_h {
                            RocGrid.from_cells(grid_w, grid_h, grid_bytes, empty)
                        } else {
                            RocGrid.new(grid_w, grid_h, empty)
                        }
                    raw_terrain = RocJson.get_string_or(doc, "terrain", "")
                    terrain_bytes = Str.to_utf8(raw_terrain)
                    terrain =
                        if List.len(terrain_bytes) == grid_w * grid_h {
                            RocGrid.from_cells(grid_w, grid_h, terrain_bytes, terrain_open)
                        } else {
                            RocGrid.new(grid_w, grid_h, terrain_open)
                        }
                    forts = List.keep_if(
                        List.map(RocJson.get_array_or(doc, "fortified", []), |item|
                            match RocJson.as_number(item) {
                                Ok(s) => U64.from_str(s) ?? 999
                                Err(_) => 999
                            }),
                        |i| i < grid_w * grid_h,
                    )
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
                            List.append(acc, {
                                mark: mark_for(idx),
                                pid: RocJson.get_number_u64_or(item, "pid", 0),
                                name: sanitize(RocJson.get_string_or(item, "name", "")),
                                x: clamp(RocJson.get_number_u64_or(item, "x", 0), 0, grid_w - 1),
                                y: clamp(RocJson.get_number_u64_or(item, "y", 0), 0, grid_h - 1),
                                online: RocJson.get_bool_or(item, "online", Bool.False),
                                is_bot: is_bot,
                                personality: pers,
                            })
                        } else {
                            acc
                        })
                    raw_preset = RocJson.get_string_or(doc, "map_preset", "")
                    preset =
                        if raw_preset == "seeded" or raw_preset == "archipelago" or raw_preset == "citadel" {
                            raw_preset
                        } else {
                            "open"
                        }
                    {
                        grid: board,
                        terrain: terrain,
                        fortified: forts,
                        seats: seats,
                        seed: RocJson.get_number_u64_or(doc, "seed", 0),
                        map_preset: preset,
                        turn: RocJson.get_number_u64_or(doc, "turn", 0),
                        turn_limit: RocJson.get_number_u64_or(doc, "turn_limit", 0),
                        auto_bots: RocJson.get_bool_or(doc, "auto_bots", Bool.False),
                        outcome: RocJson.get_string_or(doc, "outcome", ""),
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

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes|
    match Str.from_utf8(bytes) {
        Ok(text) => text
        Err(_) => ""
    }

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
    List.len(solo.seats) == 2 and has_bots(solo.seats) and update(solo, 7, "solo") == solo
}
expect total_claimed(update(init(0), 7, "claim")) == 1
expect Str.contains(view(init(0)), "Solo")
expect Str.contains(view(update(init(0), 7, "claim")), "Claim")
