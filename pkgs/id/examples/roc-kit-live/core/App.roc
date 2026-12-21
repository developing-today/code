import foundation.Decimal
import live.Controls
import live.Seed
import live.TickLoop
import world.RocJson

## The host supplies a clock and held buttons. Everything else lives here.
App := {}.{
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
        init: init,
        update: |m, line| update(m, 0, Str.trim(line)),
        view: view,
    }
}

Pilot : {
    x : I64, y : I64, vx : I64, vy : I64,
    dash : U64, cool : U64, hit : U64, mask : U64,
}
Seat : { pid : U64, held : U64, ttl : U64 }
Model : {
    seed : U64, tick : U64, score : U64, lives : U64, combo : U64,
    first : Pilot, second : Pilot, a : Seat, b : Seat, taken : List(U64),
    lifecycle : TickLoop.State,
    mode_variant : Str,
}
Item : { x : I64, y : I64, id : U64, kind : Str }

app_id = "driftline"
title = "Driftline"
limit : U64
limit = 1875
endurance_limit : U64
endurance_limit = 2500
goal : U64
goal = 2600
endurance_goal : U64
endurance_goal = 3400
absent : U64
absent = 32

pilot : I64 -> Pilot
pilot = |x| { x, y: 630, vx: 0, vy: 0, dash: 0, cool: 0, hit: 0, mask: absent }

empty_seat : Seat
empty_seat = { pid: 0, held: absent, ttl: 0 }

active_limit : Model -> U64
active_limit = |m| if m.mode_variant == "endurance" { endurance_limit } else { limit }

active_goal : Model -> U64
active_goal = |m| if m.mode_variant == "endurance" { endurance_goal } else { goal }

init_with : U64, Str -> Model
init_with = |seed, variant| {
    s = seed % 65536
    {
        seed: s, tick: 0, score: 0, lives: 5, combo: 0,
        first: pilot(245), second: pilot(395), a: empty_seat, b: empty_seat, taken: [],
        lifecycle: TickLoop.start(s, Bool.False),
        mode_variant: if variant == "endurance" { "endurance" } else { "standard" },
    }
}

init : U64 -> Model
init = |seed| init_with(seed, "standard")

finished : Model -> Bool
finished = |m| m.tick >= active_limit(m) or m.lives == 0 or m.lifecycle.run_mode == Ended

phase : Model -> Str
phase = |m| {
    if m.lives == 0 { "lost" }
    else if m.tick >= active_limit(m) or m.lifecycle.run_mode == Ended {
        if m.score >= active_goal(m) { "won" } else { "lost" }
    }
    else if m.tick == 0 { "ready" }
    else { "running" }
}

## Only native holds need a server timer. Empty worlds and frame-driven
## browser sessions do no clock work. The final lease keeps aging after
## the finish so an idle world can accept a new round.
occupied : Model -> Bool
occupied = |m| m.a.pid != 0 or m.b.pid != 0

wants : Model -> Str
wants = |m| if occupied(m) { "{\"subscribe\":[\"time.tick:40\"]}" } else { "{}" }

clamp : I64, I64, I64 -> I64
clamp = |n, low, high| if n < low { low } else if n > high { high } else { n }

dec : U64 -> U64
dec = |n| if n == 0 { 0 } else { n - 1 }

## Inertia is integral on purpose. Decay both signs toward zero identically.
accelerate : I64, I64, I64 -> I64
accelerate = |velocity, axis, cap| {
    change = axis * 3
    if axis == 0 {
        if velocity > 1 { velocity - 2 } else if velocity < -1 { velocity + 2 } else { 0 }
    } else { clamp(velocity + change, 0 - cap, cap) }
}

move : Pilot, U64 -> Pilot
move = |p, mask| {
    if mask == absent {
        { ..p, mask, vx: 0, vy: 0, dash: 0, cool: dec(p.cool), hit: dec(p.hit) }
    } else {
        axis = Controls.axis(mask)
        pressed = Controls.is_down(mask, 16) and !Controls.is_down(p.mask, 16)
        fire = pressed and p.cool <= 1
        dash = if fire { 10 } else { dec(p.dash) }
        vx = accelerate(p.vx, axis.x, 11)
        vy = accelerate(p.vy, axis.y, 8)
        dx = if dash > 0 { vx + 6 * axis.x } else { vx }
        dy = if dash == 0 { vy } else if axis.y == 0 and axis.x == 0 { vy - 7 } else { vy + axis.y * 5 }
        x = clamp(p.x + dx, 44, 596)
        y = clamp(p.y + dy, 260, 724)
        {
            x, y, vx: if x == 44 or x == 596 { 0 } else { vx },
            vy: if y == 260 or y == 724 { 0 } else { vy },
            dash, cool: if fire { 65 } else { dec(p.cool) }, hit: dec(p.hit), mask,
        }
    }
}

## A 160-pixel row every 16–27 ticks. Absolute world distance gives a
## stable identity to every item without saving or scanning the whole course.
distance : U64 -> U64
distance = |t| {
    extra = if t > 625 { (t - 625) * 2 } else { 0 }
    final = if t > 1250 { (t - 1250) * 2 } else { 0 }
    480 + t * 6 + extra + final
}

item : U64, U64, U64, U64 -> Item
item = |row, slot, lane, y| {
    x: (92 + lane * 76).to_i64_wrap(), y: y.to_i64_wrap(),
    id: row * 3 + slot, kind: if slot == 0 { "mote" } else { "rock" },
}

course : U64, U64, List(Item) -> List(Item)
course = |seed, along, acc| {
    row = along / 160
    y = along % 160
    rows(seed, row, y, acc)
}

rows : U64, U64, U64, List(Item) -> List(Item)
rows = |seed, row, y, acc| {
    if y >= 800 { acc }
    else {
        wave = (row + seed) % 12
        center = if wave < 7 { wave } else { 12 - wave }
        salt = (row * row + row * 23 + seed * 47) % 31
        # Give each pilot a clear first pickup before the seeded slalom.
        lane = if row == 0 { 2 } else if row == 1 { 4 }
        else if salt < 5 and center > 0 { center - 1 }
        else if salt > 26 and center < 6 { center + 1 }
        else { center }
        offset = 2 + salt % 4
        rock = if row == 0 { 6 } else if row == 1 { 0 } else { (lane + offset) % 7 }
        other = (lane + (if offset < 4 { 5 } else { 2 })) % 7
        pair = List.append(List.append(acc, item(row, 0, lane, y)), item(row, 1, rock, y))
        next = if row >= 56 or (row > 22 and row % 3 == 0) {
            List.append(pair, item(row, 2, other, y))
        } else { pair }
        if row == 0 { next } else { rows(seed, row - 1, y + 160, next) }
    }
}

visible : Model -> List(Item)
visible = |m| List.keep_if(course(m.seed, distance(m.tick), []), |obj|
    !List.any(m.taken, |id| id == obj.id))

touch : Pilot, Item, I64 -> Bool
touch = |p, obj, radius| {
    dx = p.x - obj.x
    dy = p.y - obj.y
    p.mask < absent and dx * dx + dy * dy <= radius * radius
}

vulnerable : Pilot, Item -> Bool
vulnerable = |p, obj| p.dash == 0 and p.hit == 0 and touch(p, obj, 38)

## Resolve each object once even if both pilots overlap it. Reaching a
## mote on the same tick as a teammate still grants one team pickup.
contact : Model, Item -> Model
contact = |m, obj| {
    if obj.kind == "mote" {
        if touch(m.first, obj, 46) or touch(m.second, obj, 46) {
            combo = if m.combo >= 5 { 5 } else { m.combo + 1 }
            { ..m, score: m.score + 80 + 20 * combo, combo, taken: List.append(m.taken, obj.id) }
        } else if obj.y > 770 {
            { ..m, combo: 0, taken: List.append(m.taken, obj.id) }
        } else { m }
    } else if vulnerable(m.first, obj) {
        { ..m, first: stunned(m.first), lives: dec(m.lives), combo: 0, taken: List.append(m.taken, obj.id) }
    } else if vulnerable(m.second, obj) {
        { ..m, second: stunned(m.second), lives: dec(m.lives), combo: 0, taken: List.append(m.taken, obj.id) }
    } else { m }
}

step_physics : Model, U64, U64, TickLoop.State -> Model
step_physics = |m, one, two, next_lifecycle| {
    tick = m.tick + 1
    along = distance(tick)
    active = List.keep_if(m.taken, |id| id / 3 * 160 + 800 > along)
    moved = {
        ..m,
        tick,
        lifecycle: next_lifecycle,
        first: move(m.first, one),
        second: move(m.second, two),
        taken: active,
    }
    List.fold(visible(moved), moved, contact)
}

advance : Model, U64, U64, U64 -> Model
advance = |m, one, two, count| {
    if count == 0 or finished(m) or TickLoop.is_paused(m.lifecycle) or (one == absent and two == absent) { m }
    else {
        match TickLoop.step_play(m.lifecycle) {
            Err(_) => m
            Ok(next_lifecycle) => {
                after = step_physics(m, one, two, next_lifecycle)
                advance(after, one, two, count - 1)
            }
        }
    }
}

step_single_next_tick : Model, U64, U64 -> Model
step_single_next_tick = |m, one, two| {
    if finished(m) or !TickLoop.is_paused(m.lifecycle) or (one == absent and two == absent) { m }
    else {
        match TickLoop.step_next_tick(m.lifecycle) {
            Err(_) => m
            Ok(next_lifecycle) => step_physics(m, one, two, next_lifecycle)
        }
    }
}

stunned : Pilot -> Pilot
stunned = |p| { ..p, hit: 35 }

## The world host, browser and Worker send only clock/input events.
## A participant supplies one held mask and cannot pick or advance a seat.
is_timer : Str -> Bool
is_timer = |raw| match RocJson.decode(raw) {
    Ok(event) => {
        time_cap = match RocJson.get(event, "cap") {
            Ok(tag) => match RocJson.as_string(tag) {
                Ok("time.tick") => Bool.True
                _ => Bool.False
            }
            Err(_) => Bool.False
        }
        period = match RocJson.get(event, "interval") {
            Ok(value) => match RocJson.as_number(value) {
                Ok("40") => Bool.True
                _ => Bool.False
            }
            Err(_) => Bool.False
        }
        time_cap and period
    }
    Err(_) => Bool.False
}

expire : Seat -> Seat
expire = |s| if s.ttl <= 1 { empty_seat } else { { ..s, ttl: s.ttl - 1 } }

## A skimmer stays where it was parked. Drop momentum and button edges
## immediately, but never refill a boost by leaving and reclaiming a seat.
park : Pilot -> Pilot
park = |p| { ..p, mask: absent, vx: 0, vy: 0, dash: 0 }

native_tick : Model -> Model
native_tick = |m| {
    if TickLoop.is_paused(m.lifecycle) {
        m
    } else {
        next = advance(m, m.a.held, m.b.held, 1)
        a = expire(m.a)
        b = expire(m.b)
        {
            ..next, a, b,
            first: if a.pid == 0 { park(next.first) } else { next.first },
            second: if b.pid == 0 { park(next.second) } else { next.second },
        }
    }
}

hold : Model, U64, U64 -> Model
hold = |m, pid, held| {
    seat = { pid, held, ttl: 10 }
    if held >= absent or finished(m) { m }
    else if m.a.pid == pid { { ..m, a: seat } }
    else if m.b.pid == pid { { ..m, b: seat } }
    else if m.a.pid == 0 { { ..m, a: seat } }
    else if m.b.pid == 0 { { ..m, b: seat } }
    else { m }
}

parse_u64 : Str -> Try(U64, [InvalidUint])
parse_u64 = |s| match Decimal.parse(s, 0) {
    Ok(value) if value.to_str() == s => Ok(value)
    _ => Err(InvalidUint)
}

## An invalid or noncanonical integer is never a valid mask or step count.
number : Str -> U64
number = |s| parse_u64(s) ?? 999999

restart_round : Model, U64 -> Model
restart_round = |m, next_seed| {
    s = next_seed % 65536
    base = init_with(s, m.mode_variant)
    next_lifecycle = match TickLoop.restart(m.lifecycle, s) {
        Ok(life) => life
        Err(_) => {
            ..base.lifecycle,
            seq: m.lifecycle.seq + 1,
            round: m.lifecycle.round + 1,
            rev: m.lifecycle.rev,
            next_tick_assisted: m.lifecycle.next_tick_assisted,
            adjusted: Bool.True,
            offline: m.lifecycle.offline,
        }
    }
    { ..base, lifecycle: next_lifecycle }
}

apply_variant_setting : Model, Str -> Model
apply_variant_setting = |m, variant| {
    if !(variant == "standard" or variant == "endurance") or variant == m.mode_variant or finished(m) or m.tick > 0 or m.lifecycle.round > 1 {
        m
    } else if !m.lifecycle.next_tick_assisted and !m.lifecycle.adjusted {
        # Pre-start configuration before tick 1 sets cohort cleanly without latching adjusted.
        {
            ..m,
            mode_variant: variant,
            lifecycle: { ..m.lifecycle, seq: m.lifecycle.seq + 1, rev: m.lifecycle.rev + 1 },
        }
    } else {
        match TickLoop.apply_settings(m.lifecycle) {
            Err(_) => m
            Ok(next_lifecycle) => { ..m, mode_variant: variant, lifecycle: next_lifecycle }
        }
    }
}

apply_json_command : Model, Str -> Model
apply_json_command = |m, raw| {
    if is_timer(raw) {
        if occupied(m) { native_tick(m) } else { m }
    } else {
        match RocJson.decode(raw) {
            Err(_) => m
            Ok(doc) => {
                cmd = match RocJson.get(doc, "cmd") {
                    Ok(v) => match RocJson.as_string(v) {
                        Ok(s) => s
                        Err(_) => ""
                    }
                    Err(_) => ""
                }
                if cmd == "pause" {
                    match TickLoop.pause(m.lifecycle) {
                        Ok(next) => { ..m, lifecycle: next }
                        Err(_) => m
                    }
                } else if cmd == "resume" {
                    match TickLoop.resume(m.lifecycle) {
                        Ok(next) => { ..m, lifecycle: next }
                        Err(_) => m
                    }
                } else if cmd == "next_tick" {
                    step_single_next_tick(m, 0, absent)
                } else if cmd == "end" {
                    match TickLoop.end(m.lifecycle) {
                        Ok(next) => { ..m, lifecycle: next }
                        Err(_) => m
                    }
                } else if cmd == "restart" {
                    match RocJson.get(doc, "seed") {
                        Err(_) => restart_round(m, m.seed)
                        Ok(v) => match RocJson.as_number(v) {
                            Err(_) => m
                            Ok(ns) => match parse_u64(ns) {
                                Ok(val) if val < 65536 => restart_round(m, val)
                                _ => m
                            }
                        }
                    }
                } else if cmd == "settings" {
                    mode_val = match RocJson.get(doc, "mode") {
                        Ok(v) => match RocJson.as_string(v) {
                            Ok(s) => s
                            Err(_) => ""
                        }
                        Err(_) => ""
                    }
                    apply_variant_setting(m, mode_val)
                } else {
                    m
                }
            }
        }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    if Str.count_utf8_bytes(raw) > 256 { m }
    else if pid == 0 {
        if raw == "restart" { restart_round(m, m.seed) }
        else if raw == "pause" {
            match TickLoop.pause(m.lifecycle) {
                Ok(next) => { ..m, lifecycle: next }
                Err(_) => m
            }
        } else if raw == "resume" {
            match TickLoop.resume(m.lifecycle) {
                Ok(next) => { ..m, lifecycle: next }
                Err(_) => m
            }
        } else if raw == "next_tick" {
            step_single_next_tick(m, 0, absent)
        } else if raw == "end" {
            match TickLoop.end(m.lifecycle) {
                Ok(next) => { ..m, lifecycle: next }
                Err(_) => m
            }
        } else if Str.starts_with(raw, "{") {
            apply_json_command(m, raw)
        } else {
            match Str.split_on(raw, " ") {
                ["restart", seed_s] => match parse_u64(seed_s) {
                    Ok(val) if val < 65536 => restart_round(m, val)
                    _ => m
                }
                ["settings", spec] => {
                    variant = if spec == "mode=endurance" or spec == "endurance" {
                        "endurance"
                    } else if spec == "mode=standard" or spec == "standard" {
                        "standard"
                    } else {
                        ""
                    }
                    apply_variant_setting(m, variant)
                }
                ["next_tick", s1, s2] => {
                    one = number(s1)
                    two = number(s2)
                    if one <= absent and two <= absent {
                        step_single_next_tick(m, one, two)
                    } else { m }
                }
                ["frame", s1, s2, steps] => {
                    one = number(s1)
                    two = number(s2)
                    count = number(steps)
                    if one <= absent and two <= absent and count >= 1 and count <= 5 {
                        advance(m, one, two, count)
                    } else { m }
                }
                _ => m
            }
        }
    } else {
        match Str.split_on(raw, " ") {
            ["hold", mask] => hold(m, pid, number(mask))
            ["leave"] => {
                if m.a.pid == pid { { ..m, a: empty_seat, first: park(m.first) } }
                else if m.b.pid == pid { { ..m, b: empty_seat, second: park(m.second) } }
                else { m }
            }
            ["again"] => {
                if finished(m) and !occupied(m) and m.first.mask == absent and m.second.mask == absent {
                    restart_round(m, m.seed)
                } else { m }
            }
            _ => m
        }
    }
}

## Wire values are private numeric fields or fixed labels. User strings are
## never interpolated. The five visible rows contain at most fifteen items.
describe_pilot : Pilot -> Str
describe_pilot = |p| {
    active = if p.mask == absent { "false" } else { "true" }
    "{\"x\":${p.x.to_str()},\"y\":${p.y.to_str()},\"dash\":${p.dash.to_str()},\"cool\":${p.cool.to_str()},\"hit\":${p.hit.to_str()},\"active\":${active}}"
}

describe_item : Item -> Str
describe_item = |obj| "{\"x\":${obj.x.to_str()},\"y\":${obj.y.to_str()},\"id\":${obj.id.to_str()},\"kind\":\"${obj.kind}\"}"

records : Model -> Str
records = |m| {
    items = Str.join_with(List.map(visible(m), describe_item), ",")
    cur_limit = active_limit(m)
    cur_goal = active_goal(m)
    cur_phase = phase(m)
    paused_s = if TickLoop.is_paused(m.lifecycle) { "true" } else { "false" }
    assisted_s = if m.lifecycle.next_tick_assisted { "true" } else { "false" }
    adjusted_s = if m.lifecycle.adjusted { "true" } else { "false" }
    offline_s = if m.lifecycle.offline { "true" } else { "false" }
    eligible = finished(m) and !m.lifecycle.next_tick_assisted and !m.lifecycle.adjusted and !m.lifecycle.offline
    eligible_s = if eligible { "true" } else { "false" }
    outcome = if cur_phase == "won" or cur_phase == "lost" { cur_phase } else { "in_progress" }
    step_label = TickLoop.step_mode_label(m.lifecycle.last_step_mode)
    cohort = "mode=${m.mode_variant}"
    Str.join_with([
        "{\"app_id\":\"${app_id}\",\"title\":\"${title}\",\"phase\":\"${cur_phase}\"",
        "\"tick\":${m.tick.to_str()},\"limit\":${cur_limit.to_str()},\"score\":${m.score.to_str()}",
        "\"goal\":${cur_goal.to_str()},\"combo\":${m.combo.to_str()},\"lives\":${m.lives.to_str()}",
        "\"run_schema\":\"id.run/v1\",\"seed\":${m.seed.to_str()},\"paused\":${paused_s}",
        "\"last_step_mode\":\"${step_label}\",\"next_tick_assisted\":${assisted_s}",
        "\"adjusted\":${adjusted_s},\"offline\":${offline_s},\"round\":${m.lifecycle.round.to_str()}",
        "\"seq\":${m.lifecycle.seq.to_str()},\"settings_rev\":${m.lifecycle.rev.to_str()}",
        "\"cohort\":\"${cohort}\",\"ranked\":${eligible_s}",
        "\"settings\":{\"mode\":\"${m.mode_variant}\",\"hz\":25}",
        "\"pilots\":[${describe_pilot(m.first)},${describe_pilot(m.second)}],\"items\":[${items}]",
        "\"app_result\":{\"app_id\":\"${app_id}\",\"result_kind\":\"score\",\"metric\":\"points\",\"cohort\":\"${cohort}\",\"players\":[\"pilot-1\",\"pilot-2\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome}\",\"provenance\":\"self_reported\",\"leaderboard_eligible\":${eligible_s},\"summary\":\"${title} (${m.mode_variant}) ${m.score.to_str()}/${cur_goal.to_str()} points\"}}",
    ], ",")
}

location : Pilot -> Str
location = |p| {
    if p.mask == absent { "open" }
    else { "x${p.x.to_str()} y${p.y.to_str()} · dash ${p.cool.to_str()}" }
}

view : Model -> Str
view = |m| {
    cur_limit = active_limit(m)
    cur_goal = active_goal(m)
    left = if m.tick >= cur_limit { 0 } else { (cur_limit - m.tick + 24) / 25 }
    track = List.map(visible(m), |obj| {
        symbol = if obj.kind == "rock" { "R" } else { "*" }
        "${symbol}${obj.x.to_str()},${obj.y.to_str()}"
    })
    paused_note = if TickLoop.is_paused(m.lifecycle) { " · paused" } else { "" }
    Str.join_with([
        "${title} · ${phase(m)}${paused_note} · ${left.to_str()}s · ${m.score.to_str()}/${cur_goal.to_str()} points · ${m.lives.to_str()} lives · seed ${m.seed.to_str()}",
        "1 ${location(m.first)}  2 ${location(m.second)}",
        "Catch * motes, dodge R rocks. Reach the finish with ${cur_goal.to_str()} points.",
        Str.join_with(track, " "),
        "World: repeat hold MASK within 400 ms. Use leave to park, then again after the finish when both seats are free.",
        "Local: frame MASK 32 5, pause, resume, next_tick, settings mode=endurance, or restart.",
    ], "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

## Compact, bounded state for host checkpoints. The river is reconstructed
## from seed and tick. Only removed items need to survive a round trip.
pack_pilot : Pilot -> List(U64)
pack_pilot = |p| [
    p.x.to_u64_wrap(), p.y.to_u64_wrap(), (p.vx + 11).to_u64_wrap(), (p.vy + 8).to_u64_wrap(),
    p.dash, p.cool, p.hit, p.mask,
]

snapshot : Model -> Str
snapshot = |m| {
    header = [m.seed, m.tick, m.score, m.lives, m.combo, m.a.pid, m.a.held, m.a.ttl, m.b.pid, m.b.held, m.b.ttl]
    paused_u = if TickLoop.is_paused(m.lifecycle) { 1.U64 } else { 0.U64 }
    ended_u = if m.lifecycle.run_mode == Ended { 1.U64 } else { 0.U64 }
    step_u = match m.lifecycle.last_step_mode {
        Init => 0.U64
        Play => 1.U64
        NextTick => 2.U64
    }
    assisted_u = if m.lifecycle.next_tick_assisted { 1.U64 } else { 0.U64 }
    adjusted_u = if m.lifecycle.adjusted { 1.U64 } else { 0.U64 }
    offline_u = if m.lifecycle.offline { 1.U64 } else { 0.U64 }
    variant_u = if m.mode_variant == "endurance" { 1.U64 } else { 0.U64 }
    life_nums = [
        paused_u, ended_u, step_u, assisted_u, adjusted_u, offline_u,
        m.lifecycle.round, m.lifecycle.seq, m.lifecycle.rev, variant_u,
    ]
    boats = List.concat(pack_pilot(m.first), pack_pilot(m.second))
    data = List.concat(header, List.concat(life_nums, List.concat(boats, m.taken)))
    Str.concat("d2 ", Str.join_with(List.map(data, U64.to_str), " "))
}

unpack_pilot : List(U64) -> Try(Pilot, [Invalid])
unpack_pilot = |nums| match List.take_first(nums, 8) {
    [x, y, vx, vy, dash, cool, hit, mask] => {
        if x < 44 or x > 596 or y < 260 or y > 724 or vx > 22 or vy > 16 or dash > 10 or cool > 65 or hit > 35 or mask > absent {
            Err(Invalid)
        } else {
            Ok({ x: x.to_i64_wrap(), y: y.to_i64_wrap(), vx: vx.to_i64_wrap() - 11, vy: vy.to_i64_wrap() - 8, dash, cool, hit, mask })
        }
    }
    _ => Err(Invalid)
}

valid_seat : Seat -> Bool
valid_seat = |s| s == empty_seat or (s.pid > 0 and s.ttl > 0 and s.ttl <= 10 and s.held < absent)

valid_taken : List(U64), List(Item) -> Bool
valid_taken = |ids, objects| {
    if List.is_empty(ids) { Bool.True }
    else {
        id = List.first(ids) ?? 999999
        rest = List.drop_first(ids, 1)
        List.any(objects, |obj| obj.id == id) and !List.any(rest, |other| other == id) and valid_taken(rest, objects)
    }
}

unpack_v1 : List(U64) -> Model
unpack_v1 = |nums| match List.take_first(nums, 11) {
    [seed, tick, score, lives, combo, pid1, held1, ttl1, pid2, held2, ttl2] => {
        a = { pid: pid1, held: held1, ttl: ttl1 }
        b = { pid: pid2, held: held2, ttl: ttl2 }
        taken = List.drop_first(nums, 27)
        if seed > 65535 or tick > limit or score > 18000 or lives > 5 or combo > 5 or !valid_seat(a) or !valid_seat(b) or (pid1 != 0 and pid1 == pid2) or List.len(taken) > 15 {
            init(0)
        } else if !valid_taken(taken, course(seed, distance(tick), [])) {
            init(0)
        } else {
            match unpack_pilot(List.drop_first(nums, 11)) {
                Err(_) => init(0)
                Ok(first) => match unpack_pilot(List.drop_first(nums, 19)) {
                    Err(_) => init(0)
                    Ok(second) => {
                        base_life = TickLoop.start(seed, Bool.False)
                        {
                            seed, tick, score, lives, combo, first, second, a, b, taken,
                            lifecycle: { ..base_life, tick, seq: tick },
                            mode_variant: "standard",
                        }
                    }
                }
            }
        }
    }
    _ => init(0)
}

unpack_v2 : List(U64) -> Model
unpack_v2 = |nums| match List.take_first(nums, 11) {
    [seed, tick, score, lives, combo, pid1, held1, ttl1, pid2, held2, ttl2] =>
        match List.take_first(List.drop_first(nums, 11), 10) {
            [paused_u, ended_u, step_u, assisted_u, adjusted_u, offline_u, round, seq, rev, variant_u] => {
                a = { pid: pid1, held: held1, ttl: ttl1 }
                b = { pid: pid2, held: held2, ttl: ttl2 }
                taken = List.drop_first(nums, 37)
                variant = if variant_u == 1 { "endurance" } else { "standard" }
                max_tick = if variant == "endurance" { endurance_limit } else { limit }
                if seed > 65535 or tick > max_tick or score > 25000 or lives > 5 or combo > 5 or
                    paused_u > 1 or ended_u > 1 or (paused_u == 1 and ended_u == 1) or
                    step_u > 2 or assisted_u > 1 or adjusted_u > 1 or offline_u > 1 or variant_u > 1 or
                    round == 0 or !valid_seat(a) or !valid_seat(b) or (pid1 != 0 and pid1 == pid2) or List.len(taken) > 15 {
                    init(0)
                } else if !valid_taken(taken, course(seed, distance(tick), [])) {
                    init(0)
                } else {
                    match unpack_pilot(List.drop_first(nums, 21)) {
                        Err(_) => init(0)
                        Ok(first) => match unpack_pilot(List.drop_first(nums, 29)) {
                            Err(_) => init(0)
                            Ok(second) => {
                                run_mode : TickLoop.RunMode
                                run_mode = if ended_u == 1 { Ended } else if paused_u == 1 { Paused } else { Playing }
                                last_step_mode : TickLoop.StepMode
                                last_step_mode = if step_u == 2 { NextTick } else if step_u == 1 { Play } else { Init }
                                base_seed = Seed.from_u64(seed)
                                lifecycle : TickLoop.State
                                lifecycle = {
                                    run_mode,
                                    last_step_mode,
                                    tick,
                                    seq,
                                    round,
                                    rev,
                                    seed: base_seed,
                                    next_tick_assisted: assisted_u == 1,
                                    adjusted: adjusted_u == 1,
                                    offline: offline_u == 1,
                                }
                                { seed, tick, score, lives, combo, first, second, a, b, taken, lifecycle, mode_variant: variant }
                            }
                        }
                    }
                }
            }
            _ => init(0)
        }
    _ => init(0)
}

restore : Str -> Model
restore = |raw| {
    if Str.count_utf8_bytes(raw) > 512 {
        init(0)
    } else if Str.starts_with(raw, "d2 ") {
        parts = List.drop_first(Str.split_on(raw, " "), 1)
        if List.len(parts) < 37 or List.len(parts) > 52 { init(0) }
        else {
            restored = unpack_v2(List.map(parts, number))
            if snapshot(restored) == raw { restored } else { init(0) }
        }
    } else if Str.starts_with(raw, "d1 ") {
        parts = List.drop_first(Str.split_on(raw, " "), 1)
        if List.len(parts) < 27 or List.len(parts) > 42 { init(0) }
        else { unpack_v1(List.map(parts, number)) }
    } else {
        init(0)
    }
}

## Oracle: only participant zero can move the simulation clock. A missing
## player is distinct from an idle one, and one batch equals its individual ticks.
start = init(0)
running = update(start, 0, "frame 2 32 5")
expect phase(start) == "ready"
expect running.tick == 5
expect running.first.x > start.first.x and running.second.mask == absent
expect update(start, 0, "frame 32 32 4") == start
expect update(start, 0, "frame 2 32 6") == start
expect update(start, 0, "frame 2 99 1") == start
expect update(start, 0, "frame 1 2 0") == start
expect update(start, 0, "frame 1.0 2 3") == start
expect update(start, 0, "frame 1\n2 2 1") == start
expect update(start, 1, "frame 0 0 1") == start
expect update(running, 1, "restart") == running
expect {
    restarted = update(running, 0, "restart")
    restarted.tick == 0 and restarted.score == 0 and restarted.lives == 5 and
        restarted.seed == start.seed and restarted.lifecycle.round == 2 and
        restarted.lifecycle.adjusted and !TickLoop.is_paused(restarted.lifecycle)
}
expect update(update(start, 0, "frame 2 32 1"), 0, "frame 2 32 4") == running
expect {
    opening = advance(init(65535), 0, 0, 45)
    opening.score == 220 and opening.lives == 5
}
expect move(pilot(596), 2).x == 596
expect move(pilot(44), 1).x == 44
expect move(pilot(320), 3).vx == 0
expect move(pilot(320), 4).vy < 0
expect move(pilot(320), 8).vy > 0

## Oracle: shared pickups, escalating combo, rock contact and dodge protection.
expect {
    crew = move(pilot(245), 0)
    pair = { ..start, first: crew, second: crew }
    mote = item(1, 0, 2, 630)
    caught = contact(pair, mote)
    next = contact(caught, item(2, 0, 2, 630))
    hit = contact(next, item(3, 1, 2, 630))
    caught.score == 100 and next.score == 220 and hit.lives == 4 and
        hit.first.hit == 35 and hit.combo == 0 and hit.taken == [3, 6, 10]
}
expect {
    burst = move(pilot(245), 16)
    safe = { ..start, first: burst }
    dodge = contact(safe, item(3, 1, 2, 630))
    dodge.lives == 5 and burst.dash == 10 and burst.cool == 65 and
        move(burst, 16).dash == 9 and move(burst, 16).cool == 64
}

## Oracle: exact 75-second finish, target and no movement after the result.
expect {
    end_m = { ..running, tick: 1874, score: goal }
    won = advance(end_m, 0, 32, 5)
    lost = { ..won, score: 0 }
    won.tick == limit and phase(won) == "won" and phase(lost) == "lost" and
        advance(won, 16, 2, 1) == won and phase({ ..end_m, lives: 0 }) == "lost"
}

## Oracle: a valid host tick consumes one lease tick. A third participant
## cannot claim an occupied seat or inject time. Leave frees just one seat.
timer = "{\"cap\":\"time.tick\",\"interval\":40,\"now\":125}"
expect {
    first = update(start, 17, "hold 1")
    both = update(first, 39, "hold 2")
    stepped = update(both, 0, timer)
    left = update(stepped, 17, "leave")
    update(both, 52, "hold 1") == both and update(both, 17, timer) == both and
        stepped.first.x < 245 and stepped.second.x > 395 and stepped.a.ttl == 9 and
        left.a == empty_seat and left.b.pid == 39 and update(left, 52, "hold 1").a.pid == 52 and
        left.first.mask == absent and left.first.vx == 0 and left.second == stepped.second
}
expect {
    held = update(start, 81, "hold 2")
    expired = List.fold(List.repeat(timer, 12), held, |m, event| update(m, 0, event))
    claimed = update(update(expired, 82, "hold 0"), 0, timer)
    expired.a == empty_seat and expired.tick == 10 and expired.first.mask == absent and
        expired.first.vx == 0 and claimed.first.x == expired.first.x and
        wants(start) == "{}" and Str.contains(wants(held), "time.tick:40") and wants(expired) == "{}"
}

## Oracle: a participant can request a rematch only after the native game
## ends and both leases have cleared. A stray timer never drives a browser game.
expect {
    held = update(update(init(8), 33, "hold 18"), 45, "hold 1")
    near = { ..held, tick: 1874, score: goal }
    done = update(near, 0, timer)
    alone = update(done, 45, "leave")
    open = update(alone, 33, "leave")
    idle = List.fold(List.repeat(timer, 9), done, |m, event| update(m, 0, event))
    external = { ..running, tick: limit }
    rematch = update(open, 45, "again")
    idle_rematch = update(idle, 76, "again")
    update(near, 33, "again") == near and update(alone, 33, "again") == alone and
        open.first.dash == 0 and open.first.cool == 65 and open.second.mask == absent and
        rematch.tick == 0 and rematch.seed == 8 and rematch.lifecycle.round == 2 and rematch.lifecycle.adjusted and
        idle_rematch.tick == 0 and idle_rematch.seed == 8 and idle_rematch.lifecycle.round == 2 and
        wants(idle) == "{}" and update(external, 33, "again") == external and update(running, 0, timer) == running
}

## Oracle: canonical host snapshots restore a matching next tick, including
## collected objects, both pilots' momentum, pause/next_tick, and settings.
expect {
    checkpoint = advance(init(0), 0, 0, 79)
    loaded = restore(snapshot(checkpoint))
    loaded.score > 0 and loaded == checkpoint and
        advance(loaded, 18, 1, 3) == advance(checkpoint, 18, 1, 3)
}
expect restore("d2 1 2") == start
expect restore("d1 1 2") == start
expect restore(Str.join_with(List.repeat("999 ", 90), "")) == start
expect Str.contains(view(running), title)
expect Str.contains(records(running), app_id)
expect match RocJson.decode(records(running)) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

## Oracle: pre-start settings configure cohort without latching adjusted, mid-run/post-finish
## variant switching is refused without U64 underflow or resurrection, pause/next_tick enforce
## assisted gating and dynamic ranked=eligible, JSON/text restart seeds unify cleanly, and d2 preserves flags.
expect {
    configured = update(start, 0, "settings mode=endurance")
    mid_refused = update(running, 0, "settings mode=endurance")
    done_endurance = { ..configured, tick: endurance_limit, score: endurance_goal, lifecycle: { ..configured.lifecycle, tick: endurance_limit } }
    no_shrink_or_resurrect = update(done_endurance, 0, "settings mode=standard")
    no_resurrect_up = update({ ..running, tick: limit, lifecycle: { ..running.lifecycle, tick: limit } }, 0, "settings mode=endurance")
    overtime_view = view({ ..running, tick: endurance_limit + 50 })
    paused = update(running, 0, "pause")
    ignored_play = update(paused, 0, "frame 2 32 1")
    stepped = update(paused, 0, "next_tick 2 32")
    unpaused_step = update(running, 0, "next_tick 2 32")
    restored = restore(snapshot(stepped))
    resumed = update(stepped, 0, "resume")
    ended_rematch = restart_round(update(stepped, 0, "end"), 12)
    json_oob_seed = update(running, 0, "{\"cmd\":\"restart\",\"seed\":999999}")
    json_valid_seed = update(running, 0, "{\"cmd\":\"restart\",\"seed\":65535}")
    text_oob_seed = update(running, 0, "restart 65536")
    configured.mode_variant == "endurance" and
        configured.lifecycle.rev == 1 and
        !configured.lifecycle.adjusted and
        Str.contains(records(done_endurance), "\"leaderboard_eligible\":true") and
        Str.contains(records(done_endurance), "\"ranked\":true") and
        Str.contains(records(configured), "\"cohort\":\"mode=endurance\"") and
        mid_refused == running and
        no_shrink_or_resurrect == done_endurance and
        no_resurrect_up.mode_variant == "standard" and
        Str.contains(overtime_view, "0s ·") and
        TickLoop.is_paused(paused.lifecycle) and
        ignored_play == paused and
        unpaused_step == running and
        TickLoop.is_paused(stepped.lifecycle) and
        stepped.tick == running.tick + 1 and
        stepped.lifecycle.next_tick_assisted and
        stepped.lifecycle.last_step_mode == NextTick and
        restored == stepped and
        !TickLoop.is_paused(resumed.lifecycle) and
        ended_rematch.lifecycle.next_tick_assisted and
        json_oob_seed == running and
        text_oob_seed == running and
        json_valid_seed.seed == 65535 and
        Str.contains(records(running), "\"ranked\":false") and
        Str.contains(records(stepped), "\"leaderboard_eligible\":false") and
        Str.contains(records(stepped), "\"ranked\":false") and
        Str.contains(records(stepped), "\"last_step_mode\":\"next_tick\"")
}
