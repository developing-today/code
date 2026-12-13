import foundation.Decimal
import live.Controls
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
}
Item : { x : I64, y : I64, id : U64, kind : Str }

app_id = "driftline"
title = "Driftline"
limit : U64
limit = 1875
goal : U64
goal = 2600
absent : U64
absent = 32

pilot : I64 -> Pilot
pilot = |x| { x, y: 630, vx: 0, vy: 0, dash: 0, cool: 0, hit: 0, mask: absent }

empty_seat : Seat
empty_seat = { pid: 0, held: absent, ttl: 0 }

init : U64 -> Model
init = |seed| {
    seed: seed % 65536, tick: 0, score: 0, lives: 5, combo: 0,
    first: pilot(245), second: pilot(395), a: empty_seat, b: empty_seat, taken: [],
}

finished : Model -> Bool
finished = |m| m.tick >= limit or m.lives == 0

phase : Model -> Str
phase = |m| {
    if m.lives == 0 { "lost" }
    else if m.tick >= limit { if m.score >= goal { "won" } else { "lost" } }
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

advance : Model, U64, U64, U64 -> Model
advance = |m, one, two, count| {
    if count == 0 or finished(m) or (one == absent and two == absent) { m }
    else {
        tick = m.tick + 1
        along = distance(tick)
        active = List.keep_if(m.taken, |id| id / 3 * 160 + 800 > along)
        moved = { ..m, tick, first: move(m.first, one), second: move(m.second, two), taken: active }
        after = List.fold(visible(moved), moved, contact)
        advance(after, one, two, count - 1)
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
    next = advance(m, m.a.held, m.b.held, 1)
    a = expire(m.a)
    b = expire(m.b)
    {
        ..next, a, b,
        first: if a.pid == 0 { park(next.first) } else { next.first },
        second: if b.pid == 0 { park(next.second) } else { next.second },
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

## An invalid or noncanonical integer is never a valid mask or step count.
number : Str -> U64
number = |s| {
    value = Decimal.parse(s, 0) ?? 999999
    if value.to_str() == s { value } else { 999999 }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    if Str.count_utf8_bytes(raw) > 256 { m }
    else if pid == 0 {
        if raw == "restart" { init(m.seed) }
        else if Str.starts_with(raw, "{") {
            if occupied(m) and is_timer(raw) { native_tick(m) } else { m }
        } else {
            match Str.split_on(raw, " ") {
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
                    init(m.seed)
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
    Str.join_with([
        "{\"app_id\":\"${app_id}\",\"title\":\"${title}\",\"phase\":\"${phase(m)}\"",
        "\"tick\":${m.tick.to_str()},\"limit\":${limit.to_str()},\"score\":${m.score.to_str()}",
        "\"goal\":${goal.to_str()},\"combo\":${m.combo.to_str()},\"lives\":${m.lives.to_str()}",
        "\"pilots\":[${describe_pilot(m.first)},${describe_pilot(m.second)}],\"items\":[${items}]}",
    ], ",")
}

location : Pilot -> Str
location = |p| {
    if p.mask == absent { "open" }
    else { "x${p.x.to_str()} y${p.y.to_str()} · dash ${p.cool.to_str()}" }
}

view : Model -> Str
view = |m| {
    left = (limit - m.tick + 24) / 25
    track = List.map(visible(m), |obj| {
        symbol = if obj.kind == "rock" { "R" } else { "*" }
        "${symbol}${obj.x.to_str()},${obj.y.to_str()}"
    })
    Str.join_with([
        "${title} · ${phase(m)} · ${left.to_str()}s · ${m.score.to_str()}/${goal.to_str()} points · ${m.lives.to_str()} lives",
        "1 ${location(m.first)}  2 ${location(m.second)}",
        "Catch * motes, dodge R rocks. Reach the finish with ${goal.to_str()} points.",
        Str.join_with(track, " "),
        "World: repeat hold MASK within 400 ms. Use leave to park, then again after the finish when both seats are free.",
        "Local: frame MASK 32 5 or restart. Add left 1, right 2, up 4, down 8, dash 16.",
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
    boats = List.concat(pack_pilot(m.first), pack_pilot(m.second))
    data = List.concat(header, List.concat(boats, m.taken))
    Str.concat("d1 ", Str.join_with(List.map(data, U64.to_str), " "))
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

unpack : List(U64) -> Model
unpack = |nums| match List.take_first(nums, 11) {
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
                    Ok(second) => { seed, tick, score, lives, combo, first, second, a, b, taken }
                }
            }
        }
    }
    _ => init(0)
}

restore : Str -> Model
restore = |raw| {
    if Str.count_utf8_bytes(raw) > 300 or !Str.starts_with(raw, "d1 ") { init(0) }
    else {
        parts = List.drop_first(Str.split_on(raw, " "), 1)
        if List.len(parts) < 27 or List.len(parts) > 42 { init(0) }
        else {
            restored = unpack(List.map(parts, number))
            if snapshot(restored) == raw { restored } else { init(0) }
        }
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
expect update(running, 0, "restart") == start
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
    end = { ..running, tick: 1874, score: goal }
    won = advance(end, 0, 32, 5)
    lost = { ..won, score: 0 }
    won.tick == limit and phase(won) == "won" and phase(lost) == "lost" and
        advance(won, 16, 2, 1) == won and phase({ ..end, lives: 0 }) == "lost"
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
    update(near, 33, "again") == near and update(alone, 33, "again") == alone and
        open.first.dash == 0 and open.first.cool == 65 and open.second.mask == absent and
        update(open, 45, "again") == init(8) and update(idle, 76, "again") == init(8) and
        wants(idle) == "{}" and update(external, 33, "again") == external and update(running, 0, timer) == running
}

## Oracle: canonical host snapshots restore a matching next tick, including
## collected objects and both pilots' momentum. Oversized saves reset safely.
expect {
    checkpoint = advance(init(0), 0, 0, 79)
    loaded = restore(snapshot(checkpoint))
    loaded.score > 0 and loaded == checkpoint and
        advance(loaded, 18, 1, 3) == advance(checkpoint, 18, 1, 3)
}
expect restore("d1 1 2") == start
expect restore(Str.join_with(List.repeat("999 ", 90), "")) == start
expect Str.contains(view(running), title)
expect Str.contains(records(running), app_id)
expect match RocJson.decode(records(running)) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}
