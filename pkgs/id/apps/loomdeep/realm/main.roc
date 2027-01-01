app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Seat n is always index n-1. World time and sequential seat allocation
# come from the authoritative host. No client can supply a clock value.
Site : {
    hall : Game.Hall, x : U64, y : U64, tx : U64, ty : U64,
    link : U64, falls : U64, aid : U64, next_aid : U64,
    guild : U64, crest : U64, signal : U64, until : U64,
    guild_at : U64, pledges : U64, pledge_at : U64,
}
Model : { world : U64, day : U64, sites : List(Site), totals : List(U64), legacy : Bool }
Bid : { id : U64, rank : U64 }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| { world: if seed >= 1 and seed <= 64 { seed } else { 1 }, day: 0, sites: [], totals: List.repeat(0, 8), legacy: Bool.False }

# Four neighbouring founders per valley, with 128 valleys across the map.
# The first 32 valleys in worlds 1–16 and 64 valleys in worlds 17–20
# retain their coordinates. The second half fills the gaps on the x axis.
found : U64, U64 -> Site
found = |world, id| {
    valley = (id - 1) / 4
    column = if world > 16 { valley / 64 } else { valley / 32 % 2 }
    valley_row = if world > 16 { valley / 8 % 8 } else { (valley / 8 % 4) * 2 + valley / 64 }
    x = ((valley % 8) * 512 + column * 256 + world * 173 + ((id - 1) % 2) * 80) % 4096
    y = (valley_row * 512 + world * 263 + ((id - 1) % 4 / 2) * 80) % 4096
    {
        hall: (Game.rules.assign)((Game.rules.start)(Game.rules.builder), id),
        x: x, y: y, tx: x, ty: y, link: 0, falls: 0, aid: 0, next_aid: 0,
        guild: 0, crest: 0, signal: 0, until: 0, guild_at: 0, pledges: 0, pledge_at: 0,
    }
}

get : List(Site), U64 -> Site
get = |sites, id| match List.get(sites, id - 1) {
    Ok(site) => site
    Err(_) => crash "missing seat in validated roster"
}

put : List(Site), Site -> List(Site)
put = |sites, site| match List.set(sites, site.hall.owner - 1, site) {
    Ok(updated) => updated
    Err(_) => crash "missing seat in validated roster"
}

distance : U64, U64 -> U64
distance = |a, b| {
    d = (b + 4096 - a) % 4096
    if d <= 2048 { d } else { 4096 - d }
}

near : Site, Site -> Bool
near = |a, b| distance(a.x, b.x) <= 128 and distance(a.y, b.y) <= 128

move_axis : U64, U64 -> U64
move_axis = |a, b|
    if distance(a, b) <= 32 { b }
    else if (b + 4096 - a) % 4096 <= 2048 { (a + 32) % 4096 }
    else { (a + 4064) % 4096 }

terrain : U64, Site -> U64
terrain = |world, s| {
    x = s.x / 64
    y = s.y / 64
    (x * 7 + y * 11 + x * y + world) % 5
}

# Aid is an atomic transfer. The daily allowance belongs to the sender.
give : Model, Site, Site -> Model
give = |m, sender, receiver| {
    a = sender.hall
    b = receiver.hall
    if !near(sender, receiver) or sender.next_aid > m.day or a.food < 5 or a.ore < 5 or b.food > 43 or b.ore > 43 {
        m
    } else {
        debit = { ..sender, hall: { ..a, food: a.food - 5, ore: a.ore - 5 }, aid: sender.aid + 1, next_aid: m.day + 1 }
        credit = { ..receiver, hall: { ..b, food: b.food + 5, ore: b.ore + 5 } }
        { ..m, sites: put(put(m.sites, debit), credit) }
    }
}

# Personal supplies and the guild ledger change in one host transition.
# Leave completed levels in place even if everybody later moves on.
total_for : List(U64), U64 -> U64
total_for = |totals, guild| if guild == 0 { 0 } else {
    match List.get(totals, guild - 1) {
        Ok(total) => total
        Err(_) => 0
    }
}

delivery : Site -> Site
delivery = |s| {
    h = s.hall
    restocked = { ..h, hp: (Game.rules.cap)(h.hp + 4, 20), food: (Game.rules.cap)(h.food + 8, 48), ore: (Game.rules.cap)(h.ore + 8, 48) }
    { ..s, hall: restocked }
}

pledge : Model, Site -> Model
pledge = |m, s| {
    h = s.hall
    if s.guild == 0 or s.pledge_at > m.day or h.food < 4 or h.ore < 4 {
        m
    } else {
        paid = { ..h, food: h.food - 4, ore: h.ore - 4 }
        donor = { ..s, hall: paid, pledges: s.pledges + 1, pledge_at: m.day + 1 }
        n = total_for(m.totals, s.guild) + 1
        totals = match List.set(m.totals, s.guild - 1, n) {
            Ok(values) => values
            Err(_) => crash "missing guild in validated ledger"
        }
        roster = put(m.sites, donor)
        sites = if n % 6 == 0 {
            List.map(roster, |site| if site.guild == s.guild { delivery(site) } else { site })
        } else { roster }
        { ..m, sites: sites, totals: totals }
    }
}

# Food and ore arrive before the day's orders. Extra shelter is checked
# at each season boundary. A landing can still be lost to hunger.
provisions : Model, Site -> Game.Hall
provisions = |m, s| {
    h = s.hall
    if s.guild == 0 or (m.day + 1) % 6 != 0 { h }
    else {
        level = total_for(m.totals, s.guild) / 6
        {
            ..h,
            food: if level > 0 { (Game.rules.cap)(h.food + 1, 48) } else { h.food },
            ore: if level > 1 { (Game.rules.cap)(h.ore + 1, 48) } else { h.ore },
            hp: if level > 2 and (m.day + 1) % 12 == 0 { (Game.rules.cap)(h.hp + 1, 20) } else { h.hp },
        }
    }
}

order : Model, Site, Str -> Model
order = |m, s, key|
    if (Game.rules.valid)(key, Bool.False) {
        h = (Game.rules.install)(s.hall, key)
        { ..m, sites: put(m.sites, { ..s, hall: h }) }
    } else {
        parts = Str.split_on(key, " ")
        a = (Game.rules.num)(parts, 1)
        b = (Game.rules.num)(parts, 2)
        if a < 4096 and b < 4096 and key == "go ${a.to_str()} ${b.to_str()}" {
            { ..m, sites: put(m.sites, { ..s, tx: a, ty: b }) }
        } else if key == "pledge" {
            pledge(m, s)
        } else if a <= 8 and key == "guild ${a.to_str()}" and a != s.guild and s.guild_at <= m.day {
            { ..m, sites: put(m.sites, { ..s, guild: a, guild_at: m.day + 12 }) }
        } else if a < 64 and key == "crest ${a.to_str()}" {
            { ..m, sites: put(m.sites, { ..s, crest: a }) }
        } else if a <= 4 and key == "signal ${a.to_str()}" {
            expiry = if a == 0 { 0 } else { m.day + 12 }
            { ..m, sites: put(m.sites, { ..s, signal: a, until: expiry }) }
        } else if a > List.len(m.sites) or a == s.hall.owner {
            m
        } else if key == "link ${a.to_str()}" {
            { ..m, sites: put(m.sites, { ..s, link: a }) }
        } else if a > 0 and key == "aid ${a.to_str()}" {
            give(m, s, get(m.sites, a))
        } else { m }
    }

# Every target has one port. Rotate among its in-range contenders,
# independent of the size and seat numbers of the rest of the realm.
ports : Model -> List(Bid)
ports = |m| {
    n = List.len(m.sites)
    links = List.map(m.sites, |s|
        if s.link == 0 or !near(s, get(m.sites, s.link)) { 0 } else { s.link }
    )
    blank = { id: 0, rank: 0 }
    counts = List.fold(links, List.repeat(blank, n), |rows, target|
        if target == 0 { rows } else {
            index = target - 1
            prior = match List.get(rows, index) {
                Ok(item) => item
                Err(_) => blank
            }
            match List.set(rows, index, { id: prior.id, rank: prior.rank + 1 }) {
                Ok(updated) => updated
                Err(_) => rows
            }
        }
    )
    # Skip exactly day % count valid links before assigning a sender.
    skips = List.map(counts, |b|
        if b.rank == 0 { blank } else { { id: b.id, rank: m.day % b.rank } }
    )
    List.fold(m.sites, skips, |rows, site| {
        target = match List.get(links, site.hall.owner - 1) {
            Ok(v) => v
            Err(_) => 0
        }
        if target == 0 { rows } else {
            index = target - 1
            prior = match List.get(rows, index) {
                Ok(item) => item
                Err(_) => blank
            }
            if prior.id > 0 { rows } else {
                next = if prior.rank == 0 { { id: site.hall.owner, rank: 0 } }
                    else { { id: prior.id, rank: prior.rank - 1 } }
                match List.set(rows, index, next) {
                    Ok(updated) => updated
                    Err(_) => rows
                }
            }
        }
    })
}

shift : Model, Site -> Game.Shift
shift = |m, s| {
    rival = if s.link == 0 { s } else { get(m.sites, s.link) }
    h = provisions(m, s)
    tile = terrain(m.world, s)
    supplied = if tile == 0 { { ..h, food: (Game.rules.cap)(h.food + 1, 48) } }
        else if tile == 1 { { ..h, ore: (Game.rules.cap)(h.ore + 1, 48) } }
        else if tile == 2 and (m.day + 1) % 12 == 0 { { ..h, hp: (Game.rules.cap)(h.hp + 1, 20) } }
        else { h }
    (Game.rules.work)(supplied, if near(s, rival) { rival.hall } else { h }, m.day)
}

settle : Site, Game.Shift, Game.Shift, U64 -> Site
settle = |s, own, incoming, day| {
    h = (Game.rules.commit)(own, incoming, day)
    moved = { ..s, hall: h, x: move_axis(s.x, s.tx), y: move_axis(s.y, s.ty) }
    if h.hp == 0 {
        fresh = (Game.rules.start)(Game.rules.builder)
        restored = { ..fresh, depth: h.depth, works: h.works, owner: h.owner }
        { ..moved, hall: restored, link: 0, falls: s.falls + 1, tx: moved.x, ty: moved.y }
    } else { moved }
}

tick : Model -> Model
tick = |m| {
    receivers = ports(m)
    actions = List.map(m.sites, |s| shift(m, s))
    sites = List.map_with_index(m.sites, |s, i| {
        own = match List.get(actions, i) {
            Ok(a) => a
            Err(_) => crash "one shift per seat"
        }
        sender = match List.get(receivers, i) {
            Ok(bid) => bid.id
            Err(_) => 0
        }
        incoming = if sender == 0 {
            { ..own, incoming: s.hall.ram, hit: 0 }
        } else {
            match List.get(actions, sender - 1) {
                Ok(a) => a
                Err(_) => crash "one shift per sender"
            }
        }
        settle(s, own, incoming, m.day + 1)
    })
    { ..m, sites: sites, day: m.day + 1 }
}

update : Model, U64, Str -> Model
update = |m, pid, key| {
    next = transition(m, pid, key)
    if m.legacy and next != m { { ..next, legacy: Bool.False } } else { next }
}

transition : Model, U64, Str -> Model
transition = |m, pid, key| {
    n = List.len(m.sites)
    if pid == 0 {
        if key == "day" and n > 0 and m.day < 1000000000000 { tick(m) } else { m }
    } else if pid == n + 1 and n < 512 and key == "join" {
        { ..m, sites: List.append(m.sites, found(m.world, pid)) }
    } else if pid <= n and List.len(Str.to_utf8(key)) <= 32 {
        order(m, get(m.sites, pid), key)
    } else { m }
}

# LR1 remains byte-identical until the first successful change. LR2
# stores eight cumulative guild totals and bounded per-hall metadata.
encode : Site, Bool -> Str
encode = |s, legacy| {
    fields = [
        (Game.rules.pack)(s.hall), s.x.to_str(), s.y.to_str(), s.tx.to_str(), s.ty.to_str(),
        s.link.to_str(), s.falls.to_str(), s.aid.to_str(), s.next_aid.to_str(),
    ]
    extended = if legacy { fields } else {
        List.concat(fields, [
            s.guild.to_str(), s.crest.to_str(), s.signal.to_str(), s.until.to_str(),
            s.guild_at.to_str(), s.pledges.to_str(), s.pledge_at.to_str(),
        ])
    }
    Str.join_with(extended, ":")
}

snapshot : Model -> Str
snapshot = |m| {
    rows = List.map(m.sites, |s| encode(s, m.legacy))
    totals = Str.join_with(List.map(m.totals, |n| n.to_str()), ",")
    header = if m.legacy { ["LR1", m.world.to_str(), m.day.to_str()] }
        else { ["LR2", m.world.to_str(), m.day.to_str(), totals] }
    Str.join_with(List.concat(header, rows), "|")
}

decode : Str -> Site
decode = |line| {
    f = Str.split_on(line, ":")
    num = Game.rules.num
    {
        hall: (Game.rules.unpack)((Game.rules.at)(f, 0)),
        x: num(f, 1), y: num(f, 2), tx: num(f, 3), ty: num(f, 4),
        link: num(f, 5), falls: num(f, 6), aid: num(f, 7), next_aid: num(f, 8),
        guild: num(f, 9), crest: num(f, 10), signal: num(f, 11), until: num(f, 12),
        guild_at: num(f, 13), pledges: num(f, 14), pledge_at: num(f, 15),
    }
}

sane : Site, U64, U64, U64 -> Bool
sane = |s, id, n, day|
    s.hall.owner == id and s.hall.ready == 0 and s.hall.cursor == 0 and s.hall.hp > 0
    and s.x < 4096 and s.y < 4096 and s.tx < 4096 and s.ty < 4096
    and s.link <= n and s.link != id and s.falls <= day and s.next_aid <= day + 1
    and s.aid <= s.next_aid and (Game.rules.sane)(s.hall, day)
    and s.guild <= 8 and s.crest < 64 and s.signal <= 4 and s.until <= day + 12
    and s.guild_at <= day + 12 and s.pledges <= s.pledge_at and s.pledge_at <= day + 1

ledger_ok : Model -> Bool
ledger_ok = |m| {
    zero : U64
    zero = 0
    List.len(m.totals) == 8 and List.all(m.totals, |v| v <= (m.day + 1) * List.len(m.sites))
        and List.fold(m.sites, zero, |acc, s| acc + s.pledges) == List.fold(m.totals, zero, |acc, n| acc + n)
}

restore : Str -> Model
restore = |raw| if List.len(Str.to_utf8(raw)) > 163840 { init(1) } else {
    f = Str.split_on(raw, "|")
    legacy = (Game.rules.at)(f, 0) == "LR1"
    world = (Game.rules.num)(f, 1)
    day = (Game.rules.num)(f, 2)
    if List.len(f) > 516 or day > 1000000000000 or world < 1 or world > 64
        or (legacy and (world > 20 or List.len(f) > 259 or (world <= 16 and List.len(f) > 131))) { init(1) }
    else {
        totals = if legacy { List.repeat(0, 8) } else {
            List.map(Str.split_on((Game.rules.at)(f, 3), ","), |v| match U64.from_str(v) {
                Ok(value) => value
                Err(_) => 0
            })
        }
        sites = List.map(List.drop_first(f, if legacy { 3 } else { 4 }), decode)
        n = List.len(sites)
        m = { world: world, day: day, sites: sites, legacy: legacy, totals: totals }
        checks = List.map_with_index(sites, |s, i| sane(s, i + 1, n, day))
        if List.all(checks, |ok| ok) and ledger_ok(m) and snapshot(m) == raw { m } else { init(1) }
    }
}

# Only integer counters and validated ASCII instructions enter the feed.
row : Site, U64 -> Str
row = |s, day| {
    active = if s.until > day { s.signal } else { 0 }
    h = s.hall
    "{\"id\":${h.owner.to_str()},\"x\":${s.x.to_str()},\"y\":${s.y.to_str()},\"tx\":${s.tx.to_str()},\"ty\":${s.ty.to_str()},\"link\":${s.link.to_str()},\"food\":${h.food.to_str()},\"ore\":${h.ore.to_str()},\"hp\":${h.hp.to_str()},\"depth\":${h.depth.to_str()},\"works\":${h.works.to_str()},\"falls\":${s.falls.to_str()},\"aid\":${s.aid.to_str()},\"aidAt\":${s.next_aid.to_str()},\"guild\":${s.guild.to_str()},\"crest\":${s.crest.to_str()},\"signal\":${active.to_str()},\"signalUntil\":${s.until.to_str()},\"guildAt\":${s.guild_at.to_str()},\"pledges\":${s.pledges.to_str()},\"pledgeAt\":${s.pledge_at.to_str()},\"plan\":\"${h.plan}\",\"ram\":\"${h.ram}\",\"a\":${h.a.to_str()},\"b\":${h.b.to_str()},\"c\":${h.c.to_str()},\"crew\":${(Game.rules.crew)(h).to_str()}}"
}

records : Model -> Str
records = |m| {
    lines = Str.join_with(List.map(m.sites, |s| row(s, m.day)), ",")
    guilds = Str.join_with(List.map_with_index(m.totals, |v, i| {
        id = i + 1
        level = v / 6
        progress = v % 6
        "{\"id\":${id.to_str()},\"level\":${level.to_str()},\"total\":${v.to_str()},\"progress\":${progress.to_str()},\"goal\":6}"
    }), ",")
    zero : U64
    zero = 0
    total = List.fold(m.sites, zero, |sum, s| sum + s.hall.depth + s.aid)
    "{\"world\":${m.world.to_str()},\"day\":${m.day.to_str()},\"progress\":${total.to_str()},\"guilds\":[${guilds}],\"sites\":[${lines}]}"
}

view : Model -> Str
view = |m| "Loomdeep Realms · world ${m.world.to_str()} · day ${m.day.to_str()} · ${List.len(m.sites).to_str()} halls"

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Rule oracles: wraparound, late join, clock authority, checkpoint
# equivalence, and fair rotation at a contested port.
pair = update(update(init(3), 1, "join"), 2, "join")
expect distance(4090, 5) == 11 and move_axis(4090, 80) == 26 and move_axis(4, 4050) == 4068
expect update(pair, 7, "join") == pair and update(pair, 1, "day") == pair
expect update(pair, 1, "go 4096 9") == pair and update(pair, 2, "link 2") == pair
expect update(pair, 1, "go 01 9") == pair and update(pair, 1, "aid 0") == pair
expect {
    later = tick(update(pair, 1, "link 2"))
    grown = update(later, 3, "join")
    List.len(grown.sites) == 3 and restore(snapshot(grown)) == grown
    and tick(restore(snapshot(grown))) == tick(grown)
}
expect {
    three = update(pair, 3, "join")
    rivals = update(update(three, 1, "link 3"), 2, "link 3")
    before = List.get(ports(rivals), 2)
    after = List.get(ports(tick(rivals)), 2)
    more = update(update(rivals, 4, "join"), 5, "join")
    later = List.get(ports({ ..more, day: 3 }), 2)
    before == Ok({ id: 1, rank: 0 }) and after == Ok({ id: 2, rank: 0 }) and later == after
}
expect {
    stock = tick(pair)
    paid = update(stock, 1, "aid 2")
    donor = get(paid.sites, 1)
    target = get(paid.sites, 2)
    donor.aid == 1 and target.hall.food == get(stock.sites, 2).hall.food + 5
    and donor.hall.ore + 5 == get(stock.sites, 1).hall.ore and update(paid, 1, "aid 2") == paid
}
expect restore("bad") == init(1)

# Guild benefit oracles and a hard season boundary on transfers.
expect {
    joined = update(pair, 1, "guild 8")
    marked = update(update(joined, 1, "signal 2"), 1, "crest 63")
    paid = update(marked, 1, "pledge")
    s = get(paid.sites, 1)
    s.guild == 8 and s.crest == 63 and s.signal == 2 and s.until == 12
    and s.hall.food == 12 and s.hall.ore == 0 and total_for(paid.totals, 8) == 1
    and restore(snapshot(paid)) == paid and update(paid, 1, "pledge") == paid
    and update(paid, 1, "guild 4") == paid and update(paid, 1, "crest 64") == paid
    and update({ ..paid, day: 12 }, 1, "guild 4") != { ..paid, day: 12 }
}
expect {
    old = { ..pair, legacy: Bool.True }
    loaded = restore(snapshot(old))
    loaded == old and update(loaded, 1, "bad") == old and update(loaded, 0, "day") == tick(pair)
}
expect {
    one = get(pair.sites, 1)
    s = { ..one, guild: 1 }
    gift = delivery(s)
    gift.hall.ore == 12 and gift.hall.food == 24 and gift.hall.hp == 20
}
expect init(65) == init(1)
expect found(17, 1).y != found(17, 129).y and near(found(20, 255), found(20, 256))
expect found(17, 1).x != found(17, 257).x and found(17, 1).x == found(17, 129).x
