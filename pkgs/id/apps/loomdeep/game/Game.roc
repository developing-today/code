import lib.RocNum
import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# Loomdeep. Each colony addresses the same ring from its own origin.
# Local 0..11 are home. 12..23 execute the other colony's live code.
Colony : {
    owner : U64, ready : U64, cursor : U64,
    plan : Str, ram : Str,
    a : U64, b : U64, c : U64,
    hp : U64, food : U64, ore : U64, depth : U64, works : U64,
}

Model : {
    difficulty : Str,
    refused_caps : List(Str),
    local_only : Bool,
    moss : Colony, iris : Colony,
    seed : U64, day : U64, arena : Bool, auto : Bool, wins : U64,
    # Campaign state: difficulty level (rises after a win), paid hints
    # taken (each is a 25-point score debt that survives reset/next),
    # and the last refusal notice code (0 = none).
    level : U64, hints : U64, notice : U64,
}

Game := {}.{
    State : Model
    # The realm host has its own clock and seat model, but exactly the
    # same instruction interpreter, repair rules, stock and projects.
    Hall : Colony
    Shift : Work
    rules = { start, assign, work, commit, install, valid, sane, pack, unpack, num, at, cap, crew, builder }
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

slots : List(U64)
slots = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]

alphabet : Str
alphabet = "FMBGSPCJH?NOVD"

builder : Str
builder = "FMFMBJMGFMPJ"

raider : Str
raider = "MFSMSJFGMFPJ"

keeper : Str
keeper = "FMMGPJMF?FBJ"

architect : Str
architect = "FMVMBJMGFMPJ"

start : Str -> Colony
start = |code| {
    owner: 0, ready: 0, cursor: 0, plan: code, ram: code,
    a: 0, b: 6, c: 3, hp: 16, food: 16, ore: 4, depth: 0, works: 0,
}

opponent : U64 -> Str
opponent = |seed| if seed % 3 == 0 { keeper } else if seed % 3 == 1 { builder } else { raider }

# Seeds 0-2 are the original three rivals, untouched. Seeds 3-11 keep
# the same rival program rotated by seed / 3 slots, so the seed keeps
# varying the round after the first cycle instead of repeating it.
rotated : Str, U64 -> Str
rotated = |code, by| Str.join_with(List.map(slots, |i| letter(code, (i + by) % 12)), "")

fresh : U64, Bool, U64, U64, Bool -> Model
fresh = |seed, arena, level, hints, local_only| {
    s = seed % 12
    rival = start(rotated(opponent(s), s / 3))
    {
        difficulty: "normal",
        refused_caps: [],
        local_only: local_only,
        moss: start(builder),
        iris: { ..rival, hp: cap(rival.hp + level, 20), food: rival.food + 2 * level, ore: rival.ore + 2 * level },
        seed: s, day: 0, arena: arena, auto: Bool.False, wins: 0,
        level: level, hints: hints, notice: 0,
    }
}

init : U64 -> Model
init = |seed|
    if seed == 18446744073709551615 { fresh(0, Bool.False, 0, 0, Bool.True) }
    else { fresh(seed, Bool.False, 0, 0, Bool.False) }

letter : Str, U64 -> Str
letter = |s, i| match List.get(Str.to_utf8(s), i) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(ch) => ch
        Err(_) => ""
    }
    Err(_) => ""
}

write : Str, U64, Str -> Str
write = |s, i, ch| match List.get(Str.to_utf8(ch), 0) {
    Err(_) => s
    Ok(b) => match List.set(Str.to_utf8(s), i, b) {
        Err(_) => s
        Ok(bytes) => match Str.from_utf8(bytes) {
            Ok(t) => t
            Err(_) => s
        }
    }
}

valid : Str, Bool -> Bool
valid = |s, live| {
    allowed = if live { Str.concat(alphabet, ".") } else { alphabet }
    List.len(Str.to_utf8(s)) == 12 and List.all(slots, |i| {
        op = letter(s, i)
        op != "" and Str.contains(allowed, op)
    })
}

cap : U64, U64 -> U64
cap = |n, limit| if n < limit { n } else { limit }

crew : Colony -> U64
crew = |h| if h.depth >= 3 { 3 } else { 2 }

season : U64 -> Str
season = |day| {
    t = day % 48
    if t < 12 { "Spring" } else if t < 24 { "Summer" } else if t < 36 { "Autumn" } else { "Winter" }
}

yield_food : U64 -> U64
yield_food = |day| if day % 48 >= 36 { 1 } else if day % 48 >= 24 { 3 } else { 5 }

cost : Colony -> U64
cost = |h| if h.depth < 3 { 6 } else { 9 }

# Carve permanent infrastructure at three depths. V remains a normal
# instruction so the colony can pursue these milestones on its own.
milestone : Colony -> U64
milestone = |h| if h.works == 0 { 6 } else if h.works == 1 { 18 } else { 36 }

invest : Colony -> Colony
invest = |h| if h.works < 3 and h.depth >= milestone(h) and h.ore >= 10 and h.food >= 10 {
    { ..h, works: h.works + 1, ore: h.ore - 10, food: h.food - 10 }
} else { h }

harvest : Colony, U64 -> U64
harvest = |h, day| if h.works >= 1 and day % 48 >= 36 { 2 } else { yield_food(day) }

score : Colony -> U64
score = |h| 10 * h.depth + 2 * h.hp + h.food + h.ore

versus : Model -> Bool
versus = |m| m.iris.owner != 0

# Each paid hint is a 25-point debt against Moss's score. It is taken
# from the score, not the stock, so it cannot be farmed back, and the
# hint count survives reset/next (see update).
debt : Model -> U64
debt = |m| 25 * m.hints

eff_score : Model -> U64
eff_score = |m| RocNum.sub_floor(score(m.moss), debt(m))

# Arena: collapse, or highest score at day 48. Expedition: collapse,
# downing three rivals, completing all three works, or highest score
# at day 480 (ten years) - no endless score farming.
outcome : Model -> Str
outcome = |m|
    if m.moss.hp == 0 and m.iris.hp == 0 { "draw" }
    else if m.moss.hp == 0 { "Iris" }
    else if m.iris.hp == 0 { "Moss" }
    else if !m.arena and m.moss.works >= 3 and m.iris.works >= 3 { "draw" }
    else if !m.arena and (m.wins >= 3 or m.moss.works >= 3) { "Moss" }
    else if !m.arena and m.iris.works >= 3 { "Iris" }
    else if (m.arena and m.day >= 48) or m.day >= 480 {
        left = eff_score(m)
        right = score(m.iris)
        if left > right { "Moss" } else if left < right { "Iris" } else { "draw" }
    } else { "in_progress" }

# Grade points cap the raw score so a long farm cannot buy an S; rival
# downs and works are worth fixed credit on top.
grade : Model -> Str
grade = |m| {
    points = cap(eff_score(m), 200) + 30 * m.wins + 20 * m.moss.works
    if outcome(m) == "Iris" { "F" }
    else if outcome(m) == "draw" { "D" }
    else if points >= 170 { "S" }
    else if points >= 140 { "A" }
    else if points >= 110 { "B" }
    else if points >= 80 { "C" }
    else { "D" }
}

# All reads use the pre-tick image. Workers spend shared stock in A/B/C
# order. A patch shields the entire home segment at the commit boundary.
Work : { hall : Colony, incoming : Str, hit : U64, shield : Bool }

run_worker : Work, Str, U64, U64, U64 -> Work
run_worker = |w, ring, pc, home, day| {
    h = w.hall
    op = letter(ring, pc)
    next = if op == "J" { (pc + 19) % 24 }
        else if op == "H" { home }
        else if op == "?" and h.food >= 14 { (pc + 2) % 24 }
        else if op == "O" and h.ore >= 9 { (pc + 2) % 24 }
        else if op == "D" and h.hp == 20 and h.ram == h.plan { (pc + 2) % 24 }
        else { (pc + 1) % 24 }
    moved = if home == 0 { { ..h, a: next } }
        else if home == 6 { { ..h, b: next } }
        else { { ..h, c: next } }
    base = { ..w, hall: moved }
    if op == "F" {
        { ..base, hall: { ..moved, food: cap(h.food + harvest(h, day), 48) } }
    } else if op == "M" {
        gain = if h.works >= 2 { 4 } else { 3 }
        { ..base, hall: { ..moved, ore: cap(h.ore + gain, 48) } }
    } else if op == "V" {
        { ..base, hall: invest(moved) }
    } else if op == "B" and h.ore >= cost(h) {
        { ..base, hall: { ..moved, ore: h.ore - cost(h), depth: h.depth + 1 } }
    } else if op == "G" and h.ore >= 3 and h.hp < 20 {
        { ..base, hall: { ..moved, ore: h.ore - 3, hp: cap(h.hp + 4, 20) } }
    } else if op == "P" and h.ore >= 2 {
        { ..base, hall: { ..moved, ore: h.ore - 2 }, shield: Bool.True }
    } else if op == "S" and h.ore >= 2 {
        { ..base, hall: { ..moved, ore: h.ore - 2 }, hit: w.hit + 1,
            incoming: write(w.incoming, (pc + 2) % 12, ".") }
    } else if op == "C" and h.ore > 0 {
        copied = letter(ring, (pc + 1) % 24)
        { ..base, hall: { ..moved, ore: h.ore - 1 },
            incoming: write(w.incoming, (pc + 3) % 12, copied) }
    } else if op == "." {
        { ..base, hall: { ..moved, hp: RocNum.sub_floor(h.hp, 2) } }
    } else {
        base
    }
}

work : Colony, Colony, U64 -> Work
work = |h, rival, day| {
    ring = Str.concat(h.ram, rival.ram)
    initial = { hall: h, incoming: rival.ram, hit: 0, shield: Bool.False }
    first = run_worker(initial, ring, h.a, 0, day)
    second = run_worker(first, ring, h.b, 6, day)
    if crew(h) == 3 { run_worker(second, ring, h.c, 3, day) } else { second }
}

# A quake arrives after each season. Supply is counted before upkeep.
commit : Work, Work, U64 -> Colony
commit = |own, other, day| {
    h = own.hall
    need = if day % 2 == 0 { crew(h) } else { 0 }
    hungry = RocNum.sub_floor(need, h.food)
    quake = if day % 48 == 0 { 5 } else if day % 12 == 0 { 2 } else { 0 }
    shock = if h.works == 3 { RocNum.sub_floor(quake, 1) } else { quake }
    {
        ..h, ready: 0, ram: if own.shield { h.plan } else { other.incoming },
        food: RocNum.sub_floor(h.food, need), hp: RocNum.sub_floor(h.hp, other.hit + shock + 2 * hungry),
    }
}

step : Model -> Model
step = |m|
    if outcome(m) != "in_progress" {
        m
    } else {
        day = m.day + 1
        left = work(m.moss, m.iris, m.day)
        right = work(m.iris, m.moss, m.day)
        moss = commit(left, right, day)
        iris = commit(right, left, day)
        # In the solo expedition a new rival settles a fallen hall.
        replace = !m.arena and !versus(m) and moss.hp > 0 and iris.hp == 0
        wins = if replace { m.wins + 1 } else { m.wins }
        next = {
            ..m, day: day, moss: moss, wins: wins,
            iris: if replace { start(opponent(m.seed + wins)) } else { iris },
        }
        if outcome(next) == "in_progress" { next } else { { ..next, auto: Bool.False } }
    }

advance : Model, U64 -> Model
advance = |m, count| if count == 1 { step(m) } else { List.fold(slots, m, |state, _| step(state)) }

# Installing code never clears damaged memory. Only a P instruction
# repairs corruption. New instructions take effect at the current PC.
install : Colony, Str -> Colony
install = |h, plan| {
    # Lock the damaged slot in both images. Otherwise a player could
    # match a copied instruction, then change it back without a patch.
    List.fold(slots, h, |acc, i|
        if letter(h.ram, i) == letter(h.plan, i) {
            op = letter(plan, i)
            { ..acc, plan: write(acc.plan, i, op), ram: write(acc.ram, i, op) }
        } else { acc }
    )
}

rotate : Str, U64 -> Str
rotate = |ch, delta| {
    n = List.len(Str.to_utf8(alphabet))
    positions = List.map_with_index(Str.to_utf8(alphabet), |_b, i| i)
    index = List.fold(positions, 0, |found, i| if letter(alphabet, i) == ch { i } else { found })
    letter(alphabet, (index + delta) % n)
}

edit : Colony, Str -> Colony
edit = |h, key|
    if key == "a" { { ..h, cursor: (h.cursor + 11) % 12 } }
    else if key == "d" { { ..h, cursor: (h.cursor + 1) % 12 } }
    else if Str.starts_with(key, "slot ") {
        choices = Str.split_on(key, " ")
        i = num(choices, 1)
        if i < 12 and key == "slot ${i.to_str()}" { { ..h, cursor: i } } else { h }
    }
    else if key == "w" or key == "s" {
        op = rotate(letter(h.plan, h.cursor), if key == "w" { 1 } else { List.len(Str.to_utf8(alphabet)) - 1 })
        install(h, write(h.plan, h.cursor, op))
    } else if key == "b" { install(h, builder) }
    else if key == "f" { install(h, keeper) }
    else if key == "h" { install(h, raider) }
    else if valid(key, Bool.False) { install(h, key) }
    else { h }

seat : Model, Bool, Colony -> Model
seat = |m, left, h| if left { { ..m, moss: h } } else { { ..m, iris: h } }

clear : Colony -> Colony
clear = |h| { ..h, ready: 0 }

order : Model, Bool, U64 -> Model
order = |m, left, n| {
    self = if left { m.moss } else { m.iris }
    rival = if left { m.iris } else { m.moss }
    if versus(m) and rival.ready == 0 {
        seat(m, left, { ..self, ready: n })
    } else {
        span = if versus(m) { cap(n, rival.ready) } else { n }
        if span == 48 and m.local_only {
            # Reach the same year boundary as the live clock, at most 48 steps.
            List.fold(List.repeat(Bool.False, 48 - m.day % 48), m, |state, _| step(state))
        } else if span == 48 {
            { ..m, auto: Bool.True, moss: clear(m.moss), iris: clear(m.iris) }
        } else { advance(m, span) }
    }
}

clock : Model, Str -> Model
clock = |m, key|
    if !m.auto { m }
    else {
        tick = if key == "tick" { Bool.True } else {
            match RocJson.decode(key) {
                Ok(doc) => match RocJson.get(doc, "cap") {
                    Ok(value) => match RocJson.as_string(value) {
                        Ok(name) => name == "time.tick"
                        Err(_) => Bool.False
                    }
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
        }
        if tick {
            next = step(m)
            if next.day % 48 == 0 { { ..next, auto: Bool.False } } else { next }
        } else { m }
    }

assign : Colony, U64 -> Colony
assign = |h, pid| { ..h, owner: pid }

# Plain words, arrows, capitals and [bracketed] labels canonicalise to
# the single-letter orders below, so button rows, the text box and the
# terminal all drive the same tape. A twelve-letter plan canonicalises
# to its uppercase instruction string (either case typed). Anything
# else - unknown words, extra words after a command - canonicalises to
# "" or keeps its spaces, and update refuses it with a NOTICE instead
# of silently ignoring it or acting on stray arguments.
lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

upper_byte : U8 -> U8
upper_byte = |b| if b >= 97 and b <= 122 { b - 32 } else { b }

map_bytes : Str, (U8 -> U8) -> Str
map_bytes = |s, f| match Str.from_utf8(List.map(Str.to_utf8(s), f)) {
    Ok(t) => t
    Err(_) => s
}

slice_bytes : Str, U64, U64 -> Str
slice_bytes = |s, lo, hi| {
    kept = List.fold(List.map_with_index(Str.to_utf8(s), |b, i| { b: b, i: i }), [], |acc, p|
        if p.i >= lo and p.i <= hi { List.append(acc, p.b) } else { acc })
    match Str.from_utf8(kept) {
        Ok(t) => t
        Err(_) => s
    }
}

trimmed : Str -> Str
trimmed = |s| {
    positions = List.map_with_index(Str.to_utf8(s), |b, i| if b == 32 or b == 9 { 999 } else { i })
    lo = List.fold(positions, 999, |acc, i| if i < acc { i } else { acc })
    hi = List.fold(positions, 0, |acc, i| if i != 999 and i > acc { i } else { acc })
    if lo == 999 { "" } else { slice_bytes(s, lo, hi) }
}

unbracketed : Str -> Str
unbracketed = |s| {
    n = List.len(Str.to_utf8(s))
    if n >= 2 and letter(s, 0) == "[" and letter(s, n - 1) == "]" {
        trimmed(slice_bytes(s, 1, n - 2))
    } else { s }
}

canonical : Str -> Str
canonical = |raw| {
    key = map_bytes(unbracketed(trimmed(raw)), lower_byte)
    plan = map_bytes(key, upper_byte)
    if valid(plan, Bool.False) { plan }
    else if key == "day" or key == "step" or key == "x" { "x" }
    else if key == "season" or key == "z" { "z" }
    else if key == "run" or key == "r" { "r" }
    else if key == "stop" or key == "pause" or key == "c" { "c" }
    else if key == "mode" or key == "t" { "t" }
    else if key == "join" or key == "p" { "p" }
    else if key == "left" or key == "<" or key == "a" { "a" }
    else if key == "right" or key == ">" or key == "d" { "d" }
    else if key == "up" or key == "^" or key == "w" { "w" }
    else if key == "down" or key == "v" or key == "s" { "s" }
    else if key == "builder" or key == "build" or key == "b" { "b" }
    else if key == "keeper" or key == "keep" or key == "f" { "f" }
    else if key == "raider" or key == "raid" or key == "h" { "h" }
    else if key == "architect" or key == "works" or key == "hint" or key == "g" { "g" }
    else if key == "reset" or key == "next" or key == "tick" { key }
    else if Str.starts_with(key, "slot ") { key }
    else { "" }
}

notice_text : U64 -> Str
notice_text = |code|
    if code == 1 { "NOTICE unknown command - use a Buttons label, a plan name, slot 0-11, or a 12-letter plan; extra words are not accepted" }
    else if code == 2 { "NOTICE hint cap reached (2 per campaign) - edit the plan yourself" }
    else if code == 3 { "NOTICE hint taken: Works plan installed, 25-point score debt (survives reset)" }
    else if code == 4 { "NOTICE mode is locked once play starts or a second player joins" }
    else if code == 5 { "NOTICE join is only before day 1 and only for a free seat" }
    else if code == 6 { "NOTICE reset/next are locked during a versus match in progress" }
    else if code == 7 { "NOTICE editor locked while the clock runs or your order is ready - stop first" }
    else if code == 8 { "NOTICE match over - next for the next rival, reset to replay" }
    else if code == 9 { "NOTICE saved game was malformed or unreachable - started fresh" }
    else if code == 10 { "NOTICE Works plan already installed - hint not charged" }
    else if code == 11 { "NOTICE nothing to stop - clock is not running and no order is ready" }
    else if code == 12 { "NOTICE slot needs a number 0-11, e.g. slot 3" }
    else if code == 13 { "NOTICE hint is solo only - versus plans are your own work" }
    else if code == 14 { "NOTICE that seat belongs to another player" }
    else if code == 15 { "NOTICE command too long" }
    else if code == 16 { "NOTICE no change - that plan is already installed, or the slot is damaged and needs a patch (P) first" }
    else { "" }

refuse : Model, U64 -> Model
refuse = |m, code| { ..m, notice: code }

# The host supplies identities. The first order claims Moss. A second
# participant may join Iris explicitly before the first tick. Shorter
# orders win, so either player can insist on single stepping.
id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, pid, raw_key| {
    key = canonical(raw_key)
    if List.len(Str.to_utf8(raw_key)) > 512 {
        if pid == 0 { m } else { refuse(m, 15) }
    } else if pid == 0 and m.local_only { m }
    else if pid == 0 { clock(m, trimmed(raw_key)) }
    else if key == "tick" { m }
    else if key == "" { refuse(m, 1) }
    else if key == "p" {
        if m.day == 0 and !m.auto and !versus(m) and m.moss.owner == 0 {
            { ..m, notice: 0, moss: assign(m.moss, pid) }
        } else if m.day == 0 and !m.auto and !versus(m) and m.moss.owner != pid {
            { ..m, notice: 0, iris: assign(start(builder), pid) }
        } else { refuse(m, 5) }
    } else {
        left = m.moss.owner == 0 or pid == m.moss.owner
        h = if left { m.moss } else { m.iris }
        claimed = seat({ ..m, notice: 0 }, left, { ..h, owner: pid })
        if !left and pid != m.iris.owner { refuse(m, 14) }
        # Reset/next preserve the setup: mode, level and hint debt.
        # Next after a Moss win raises the level (a hardier rival);
        # after a loss or draw it retries at the same level.
        else if key == "reset" or key == "next" {
            if versus(m) and outcome(m) == "in_progress" { refuse(m, 6) }
            else if key == "reset" { fresh(m.seed, m.arena, m.level, m.hints, m.local_only) }
            else {
                raised = if outcome(m) == "Moss" { cap(m.level + 1, 5) } else { m.level }
                fresh(m.seed + 1, m.arena, raised, m.hints, m.local_only)
            }
        }
        else if outcome(m) != "in_progress" { refuse(m, 8) }
        else if key == "c" {
            if !m.auto and h.ready == 0 { refuse(m, 11) }
            else { seat({ ..m, auto: Bool.False, notice: 0 }, left, { ..h, ready: 0, owner: pid }) }
        }
        else if m.auto or h.ready != 0 { refuse(m, 7) }
        else if key == "t" {
            if m.day == 0 and left and !versus(m) { { ..claimed, arena: !m.arena } }
            else { refuse(m, 4) }
        }
        else if key == "x" { order(claimed, left, 1) }
        else if key == "z" { order(claimed, left, 12) }
        else if key == "r" { order(claimed, left, 48) }
        # The Works plan is a paid hint, not a free preset: at most two
        # per campaign, 25 score points of debt each, solo only.
        else if key == "g" {
            if versus(m) { refuse(m, 13) }
            else if m.hints >= 2 { refuse(m, 2) }
            else if h.plan == architect { refuse(m, 10) }
            else { seat({ ..m, hints: m.hints + 1, notice: 3 }, left, { ..install(h, architect), owner: pid }) }
        }
        else if Str.starts_with(key, "slot ") {
            i = num(Str.split_on(key, " "), 1)
            if i < 12 and key == "slot ${i.to_str()}" {
                seat({ ..m, notice: 0 }, left, { ..edit(h, key), owner: pid })
            } else { refuse(m, 12) }
        }
        else {
            next = edit(h, key)
            if next == h { refuse(m, 16) } else { seat({ ..m, notice: 0 }, left, { ..next, owner: pid }) }
        }
    }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if m.local_only {
    "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
} else if m.auto {
    "{\"v\":1,\"subscribe\":[\"players\",\"time.tick:1000\"],\"requests\":[]}"
} else {
    "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
}

# A bounded checkpoint, including both the live and intended programs.
# Keep U64 participant IDs as decimal strings on every host.
pack : Colony -> Str
pack = |h| Str.join_with([
    h.owner.to_str(), h.ready.to_str(), h.cursor.to_str(), h.plan, h.ram,
    h.a.to_str(), h.b.to_str(), h.c.to_str(), h.hp.to_str(), h.food.to_str(),
    h.ore.to_str(), h.depth.to_str(), h.works.to_str(),
], ",")

bit : Bool -> Str
bit = |yes| if yes { "1" } else { "0" }

# Legacy L1 snapshots stay byte-identical while campaign state is at
# its defaults; level/hints/notice ride in an additive suffix field.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    base = Str.join_with([
        if m.local_only { "LL" } else { "L1" }, m.seed.to_str(), m.day.to_str(), bit(m.arena), bit(m.auto),
        m.wins.to_str(), pack(m.moss), pack(m.iris),
    ], "|")
    if m.level == 0 and m.hints == 0 and m.notice == 0 { base }
    else { "${base}|${m.level.to_str()},${m.hints.to_str()},${m.notice.to_str()}" }
}

at : List(Str), U64 -> Str
at = |parts, i| match List.get(parts, i) {
    Ok(value) => value
    Err(_) => ""
}

num : List(Str), U64 -> U64
num = |parts, i| match U64.from_str(at(parts, i)) {
    Ok(n) => n
    Err(_) => 0
}

unpack : Str -> Colony
unpack = |s| {
    parts = Str.split_on(s, ",")
    {
        owner: num(parts, 0), ready: num(parts, 1), cursor: num(parts, 2),
        plan: at(parts, 3), ram: at(parts, 4),
        a: num(parts, 5), b: num(parts, 6), c: num(parts, 7),
        hp: num(parts, 8), food: num(parts, 9), ore: num(parts, 10), depth: num(parts, 11), works: num(parts, 12),
    }
}

sane : Colony, U64 -> Bool
sane = |h, day|
    h.a < 24 and h.b < 24 and h.c < 24 and h.cursor < 12
    and h.food <= 48 and h.ore <= 48 and h.hp <= 20 and h.depth <= day * 3
    and (h.works == 0 or (h.works == 1 and h.depth >= 6) or (h.works == 2 and h.depth >= 18) or (h.works == 3 and h.depth >= 36))
    and (h.ready == 0 or h.ready == 1 or h.ready == 12 or h.ready == 48)
    and valid(h.ram, Bool.True) and valid(h.plan, Bool.False)

legal : Model -> Bool
legal = |m| {
    a = m.moss
    b = m.iris
    pending = a.ready != 0 or b.ready != 0
    # Reachable-state bounds, tighter than sane (which realm shares):
    # a floor a day is already generous, works take seasons to carve,
    # three rival downs end the expedition, campaign fields are capped.
    !(m.local_only and m.auto) and m.seed < 12 and m.day <= 480 and (!m.arena or m.day <= 48)
    and m.level <= 5 and m.hints <= 2 and m.notice <= 16
    and a.depth <= m.day + 2 and b.depth <= m.day + 2
    and a.works * 12 <= m.day and b.works * 12 <= m.day
    and m.wins <= 3 and m.wins <= m.day and (m.wins == 0 or (!versus(m) and !m.arena))
    and sane(a, m.day) and sane(b, m.day)
    and (a.owner != 0 or (!versus(m) and m.day == 0 and !m.auto))
    and (!versus(m) or a.owner != b.owner)
    and (!pending or (versus(m) and !m.auto and (a.ready == 0 or b.ready == 0)))
    and ((!pending and !m.auto) or outcome(m) == "in_progress")
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |s|
    if s == "" { init(0) }
    else if List.len(Str.to_utf8(s)) > 288 { { ..init(0), notice: 9 } }
    else {
        fields = Str.split_on(s, "|")
        campaign = Str.split_on(at(fields, 8), ",")
        m = {
            difficulty: "normal",
            refused_caps: [],
            local_only: at(fields, 0) == "LL",
            seed: num(fields, 1), day: num(fields, 2), arena: at(fields, 3) == "1",
            auto: at(fields, 4) == "1", wins: num(fields, 5),
            moss: unpack(at(fields, 6)), iris: unpack(at(fields, 7)),
            level: num(campaign, 0), hints: num(campaign, 1), notice: num(campaign, 2),
        }
        if legal(m) and snapshot(m) == s { m } else { { ..init(0), notice: 9 } }
    }

mode : Model -> Str
mode = |m| if m.arena { "Arena" } else { "Expedition" }

line : Colony, Str -> Str
line = |h, name| {
    flag = if h.ready == 0 { "" } else { " READY" }
    stats = "${name}  SCORE ${score(h).to_str()}  HP ${h.hp.to_str()}  F ${h.food.to_str()}  M ${h.ore.to_str()}  B ${h.depth.to_str()} V${h.works.to_str()}${flag}"
    pcs = if crew(h) == 3 { "/${h.c.to_str()}" } else { "" }
    "${stats}\n  ${h.ram}   pc ${h.a.to_str()}/${h.b.to_str()}${pcs}\n  ${h.plan}   edit ${h.cursor.to_str()} ${letter(h.plan, h.cursor)}"
}

view : Model -> Str
view = |m| {
    year = m.day / 48 + 1
    label = if versus(m) { "Versus" } else { "Solo" }
    next_label = if outcome(m) == "Moss" { "harder rival" } else { "retry" }
    status = if outcome(m) != "in_progress" {
            "Result ${outcome(m)}  Grade ${grade(m)}  next = ${next_label}, reset = replay"
        }
        else if m.auto { "Running - stop halts the clock" }
        else if m.arena { "Highest score at day 48 wins" }
        else { "Quake in ${RocNum.sub_floor(12, m.day % 12).to_str()} days   Rivals down ${m.wins.to_str()}/3" }
    goal = if m.arena { "GOAL outscore Iris by day 48 or down Iris first; Moss collapse loses" }
        else if versus(m) { "GOAL down Iris or finish 3 works before day 480; collapse loses" }
        else { "GOAL down 3 rivals (${m.wins.to_str()}/3) or finish 3 works (${m.moss.works.to_str()}/3) before day 480; Moss collapse loses" }
    title = "LOOMDEEP  ${mode(m)}  ${label}  Level ${m.level.to_str()}"
    time = "Y${year.to_str()} ${season(m.day)}  Day ${m.day.to_str()}"
    danger = if outcome(m) == "in_progress" and m.moss.hp <= 4 { "\nDANGER Moss HP ${m.moss.hp.to_str()} - a G (guard) or P (patch) instruction before the quake" }
        else if outcome(m) == "in_progress" and m.moss.food <= 2 { "\nDANGER Moss food ${m.moss.food.to_str()} - an F (farm) instruction before upkeep starves the crew" }
        else if outcome(m) == "in_progress" and (m.day + 1) % 12 == 0 { "\nDANGER quake tomorrow - a P (patch) instruction shields the home segment" }
        else { "" }
    debt_note = if m.hints == 0 { "" } else { " (hint debt -${debt(m).to_str()})" }
    scores = "Score Moss ${eff_score(m).to_str()}${debt_note}  Iris ${score(m.iris).to_str()}"
    notice = if m.notice == 0 { "" } else { "\n${notice_text(m.notice)}" }
    help = "day/season/run advance, stop halts\nleft/right select, up/down change\nbuilder/keeper/raider plans, hint = paid Works plan (2 max, -25 each)\nmode/join before day 1; slot 0-11 selects\nInstructions: F farm M mine B dig G guard P patch\nS spoil C copy J -5 H home N wait\n? food 14 / O ore 9 / D intact skip\nV works at floor 6/18/36, 10 F+M"
    hint_button = if !versus(m) and m.hints < 2 and m.moss.plan != architect { " | hint" } else { "" }
    buttons = if outcome(m) != "in_progress" { "Buttons: next | reset" }
        else if m.auto { if versus(m) { "Buttons: stop" } else { "Buttons: stop | reset" } }
        else if versus(m) { "Buttons: day | season | run | stop | left | right | up | down | builder | keeper | raider" }
        else if m.day == 0 { "Buttons: day | season | run | left | right | up | down | builder | keeper | raider${hint_button} | mode | join | next | reset" }
        else { "Buttons: day | season | run | left | right | up | down | builder | keeper | raider${hint_button} | next | reset" }
    "${title}\n${time}\n${goal}\n${line(m.moss, "Moss")}\n${line(m.iris, "Iris")}\n${scores}\n${status}${danger}${notice}\n${buttons}\n${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

number : U64 -> RocJson
number = |n| RocJson.Number(n.to_str())

details : Colony -> RocJson
details = |h| RocJson.Object([
    { key: "owner", value: RocJson.String(h.owner.to_str()) },
    { key: "ready", value: number(h.ready) },
    { key: "cursor", value: number(h.cursor) },
    { key: "ram", value: RocJson.String(h.ram) },
    { key: "plan", value: RocJson.String(h.plan) },
    { key: "a", value: number(h.a) }, { key: "b", value: number(h.b) },
    { key: "c", value: number(h.c) }, { key: "crew", value: number(crew(h)) },
    { key: "hp", value: number(h.hp) }, { key: "food", value: number(h.food) },
    { key: "ore", value: number(h.ore) }, { key: "depth", value: number(h.depth) },
    { key: "works", value: number(h.works) },
    { key: "score", value: number(score(h)) },
])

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
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    summary = "Loomdeep ${mode(m)} day ${m.day.to_str()} - ${outcome(m)}"
    result = RocJson.Object([
        { key: "app_id", value: RocJson.String("loomdeep") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("Moss"), RocJson.String("Iris")]) },
        { key: "score", value: number(eff_score(m)) },
        { key: "outcome", value: RocJson.String(outcome(m)) },
        { key: "summary", value: RocJson.String(summary) },
    ])
    doc = RocJson.Object([
        { key: "app_result", value: result },
        { key: "moss", value: details(m.moss) }, { key: "iris", value: details(m.iris) },
        { key: "day", value: number(m.day) }, { key: "year", value: number(m.day / 48 + 1) },
        { key: "wins", value: number(m.wins) }, { key: "mode", value: RocJson.String(mode(m)) },
        { key: "season", value: RocJson.String(season(m.day)) },
        { key: "harvest", value: number(harvest(m.moss, m.day)) },
        { key: "iris_harvest", value: number(harvest(m.iris, m.day)) },
        { key: "auto", value: RocJson.Bool(m.auto) },
        { key: "level", value: number(m.level) }, { key: "hints", value: number(m.hints) },
        { key: "grade", value: RocJson.String(if outcome(m) == "in_progress" { "" } else { grade(m) }) },
    ])
    match RocJson.encode(doc) {
        Ok(text) => text
        Err(_) => crash "bounded Loomdeep records"
    }
}

# Oracles: hand-counted opening stock and simultaneous memory writes.
expect {
    m = update(init(0), 7, "x")
    m.day == 1 and m.moss.food == 21 and m.moss.ore == 7 and m.moss.a == 1 and m.moss.b == 7
}
expect {
    m = update(update(init(0), 7, "SCNNNNFNNNNN"), 7, "x")
    letter(m.iris.ram, 2) == "." and m.iris.hp == 15 and m.iris.food == 21
}
expect {
    m = update(update(init(0), 7, "CJNNNNFNNNNN"), 7, "x")
    letter(m.iris.ram, 3) == "J" and m.moss.ore == 3
}
expect update(init(0), 5, "FM").notice == 1 and update(init(0), 5, "FM").day == 0
expect update(init(0), 5, "FMFMFMFMFMF.").notice == 1
expect update(init(0), 0, "x") == init(0)
expect restore("bad").notice == 9 and restore("bad").day == 0 and restore("") == init(0)
expect restore(snapshot(update(init(2), 17, "z"))) == update(init(2), 17, "z")

# Oracles: simultaneous patching, seat separation and order symmetry.
paired : Model
paired = update(update(init(0), 11, "p"), 37, "p")

expect {
    left = update(paired, 11, "SCMMFJFMFMBJ")
    right = update(left, 37, "PFMMFJFMFMBJ")
    ready = update(right, 11, "z")
    after = update(ready, 37, "x")
    after.day == 1 and after.iris.ram == after.iris.plan and after.iris.hp == 15
    and ready.day == 0 and update(ready, 11, "h").notice == 7 and update(ready, 11, "h").moss == ready.moss
    and update(ready, 23, "x").notice == 14 and update(ready, 37, "reset").notice == 6
    and restore(snapshot(ready)) == ready
    and after == update(update(right, 37, "x"), 11, "z")
}
expect {
    live = update(init(0), 7, "r")
    update(live, 7, "tick") == live and update(live, 0, "tick").day == 1
    and update(live, 0, "{\"cap\":\"players\"}") == live
    and !update(live, 7, "c").auto
}
expect {
    camp = paired.moss
    hall = { ..camp, hp: 2 }
    quake = step({ ..paired, day: 11, moss: hall, iris: hall })
    outcome(quake) == "draw" and step(quake) == quake
}
expect {
    camp = update(init(1), 5, "slot 11")
    update(camp, 5, "d").moss.cursor == 0 and update(camp, 5, "slot 12").notice == 12
    and update(camp, 5, "slot nope").notice == 12 and update(camp, 6, "x").notice == 14
}
expect {
    m = update(init(0), 1, "NNNNNNNNNNNN")
    # B arrives at Iris slot zero after six waits. A is still at home.
    cross = List.fold([1, 2, 3, 4, 5, 6], m, |state, _| update(state, 1, "x"))
    cross.moss.a == 6 and cross.moss.b == 12 and cross.day == 6
    and update(cross, 1, "x").moss.food == cross.moss.food + 5
}
expect {
    m = update(init(1), 1, "t")
    end = List.fold([1, 2, 3, 4], m, |state, _| update(state, 1, "z"))
    end.day == 48 and outcome(end) == "draw" and restore(snapshot(end)) == end
}
expect {
    good = snapshot(paired)
    restore(Str.concat(good, "!")).notice == 9 and restore("L1|2|4").notice == 9
}

# Project gates and benefits. The same stock pays exactly once per tier.
expect {
    initial = assign(start(architect), 11)
    rich = { ..initial, food: 40, ore: 40, depth: 6 }
    cellar = invest(rich)
    mill = invest({ ..cellar, depth: 18 })
    pillars = invest({ ..mill, depth: 36 })
    invest(initial) == initial and invest(cellar) == cellar and invest(pillars) == pillars
    and harvest(rich, 40) == 1 and harvest(cellar, 40) == 2
    and mill.ore == 20 and pillars.food == 10 and pillars.works == 3
    and restore(snapshot({ ..paired, moss: pillars, day: 72 })).moss == pillars
}
expect {
    normal = start("DMNNNNNNNNNN")
    full = { ..normal, hp: 20 }
    work(full, full, 0).hall.a == 2 and work(normal, full, 0).hall.a == 1
    and rotate("D", 1) == "F" and rotate("F", 13) == "D"
}

# Adopting the copied letter, then restoring the original plan, must
# not repair its live slot or alter its saved template.
expect {
    camp = start(builder)
    infected = { ..camp, ram: write(builder, 3, "J") }
    adopted = install(infected, infected.ram)
    reverted = install(adopted, builder)
    adopted == infected and reverted == infected and install(infected, keeper).ram != keeper
}

# The first quake ends an arena but the expedition gains a new rival.
expect {
    initial = update(init(0), 1, "p")
    rival = initial.iris
    weak = { ..rival, hp: 2 }
    before = { ..initial, day: 11, iris: weak }
    expedition = step(before)
    arena = step({ ..before, arena: Bool.True })
    expedition.wins == 1 and expedition.iris == start(builder)
    and expedition.day == 12 and expedition.moss == arena.moss
    and restore(snapshot(expedition)) == expedition
    and arena.wins == 0 and outcome(arena) == "Moss"
}

# Untouched default plan must not win by itself on any seed.
expect {
    ends = List.map([0, 1, 2], |seed| List.fold([1, 2, 3, 4], update(init(seed), 1, "p"), |state, _| update(state, 1, "z")))
    List.all(ends, |e| outcome(e) != "Moss")
}

# Arcade pass: aliases canonicalise, next rotates the rival, view carries
# live score, danger and button rows.
expect {
    base = update(init(0), 7, "p")
    update(base, 7, "day") == update(base, 7, "x")
    and update(base, 7, "X") == update(base, 7, "x")
    and update(base, 7, "right").moss.cursor == 1
    and update(base, 7, "hint").moss.plan == architect
    and update(base, 7, "next") == init(1)
    and Str.contains(view(base), "Score Moss")
    and Str.contains(view(base), "Buttons: day | season | run")
    and Str.contains(view(base), "GOAL down 3 rivals")
    and Str.contains(view({ ..base, moss: { ..base.moss, hp: 3 } }), "DANGER")
    and restore(snapshot(update(base, 7, "day"))) == update(base, 7, "x")
}

# Second arcade pass regressions.
press : Model, List(Str) -> Model
press = |m, keys| List.fold(keys, m, |state, key| update(state, 7, key))

# Button-only arena win: builder outscores keeper 193-149 at day 48
# (depth 12, HP 15, food 37, ore 6 = 120+30+37+6), grade S (>= 170).
expect {
    won = press(init(0), ["mode", "season", "season", "season", "season"])
    won.day == 48 and outcome(won) == "Moss" and eff_score(won) == 193
    and score(won.iris) == 149 and grade(won) == "S"
    and Str.contains(view(won), "Grade S") and Str.contains(view(won), "Buttons: next | reset")
    and update(won, 7, "day").notice == 8
    # Next after a win: same mode, seed advances, level rises and the
    # rival starts hardier (HP 16+1, food 16+2, ore 4+2).
    and press(won, ["next"]).arena and press(won, ["next"]).level == 1
    and press(won, ["next"]).seed == 1 and press(won, ["next"]).iris.hp == 17
    and press(won, ["next"]).iris.food == 18 and press(won, ["next"]).iris.ore == 6
    and restore(snapshot(won)) == won
}

# Button-only arena loss: keeper collapses to the raider on day 26.
expect {
    lost = press(init(2), ["mode", "keeper", "season", "season", "season"])
    lost.day == 26 and outcome(lost) == "Iris" and lost.moss.hp == 0 and grade(lost) == "F"
    and press(lost, ["next"]).level == 0 and press(lost, ["reset"]).arena
    and press(lost, ["reset"]).seed == 2
}

# Hint is capped and costed; debt survives reset; no free Works preset.
expect {
    hinted = press(init(0), ["mode", "hint"])
    hinted.moss.plan == architect and hinted.hints == 1 and hinted.notice == 3
    # Opening score 2*16+16+4 = 52; one hint leaves 52-25 = 27.
    and eff_score(hinted) == 27
    and update(hinted, 7, "hint").notice == 10 and update(hinted, 7, "hint").hints == 1
    and press(hinted, ["reset"]).hints == 1 and press(hinted, ["reset"]).arena
    and press(init(0), ["Works"]).hints == 1
    and press(init(0), ["hint", "builder", "hint", "builder", "hint"]).notice == 2
    and press(init(0), ["hint", "builder", "hint", "builder"]).hints == 2
    and restore(snapshot(hinted)) == hinted
}

# Canonicalisation: case/brackets/space, lowercase plans, capital plan
# keys; extra words and unknowns refuse with a notice and do not act.
expect {
    base = init(0)
    update(base, 7, "[Day]") == update(base, 7, "day")
    and update(base, 7, " DAY ") == update(base, 7, "day")
    and update(base, 7, "day please").notice == 1 and update(base, 7, "day please").day == 0
    and update(base, 7, "dance").notice == 1
    and update(base, 7, "mfsmsjfgmfpj").moss.plan == raider
    and press(base, ["keeper", "B"]).moss.plan == builder
    and update(base, 7, "slot 3 please").notice == 12
    and update(base, 7, "stop").notice == 11
    and press(base, ["day", "mode"]).notice == 4
    and press(base, ["day", "join"]).notice == 5
}

# Seed varies past the first cycle; seeds 0-2 are the original rivals.
expect {
    init(0).iris.plan == keeper and init(3).iris.plan == "MMGPJMF?FBJF"
    and init(3).seed == 3 and init(12) == init(0)
    and restore(snapshot(init(3))) == init(3)
}

# Expedition ends: third rival down wins; legacy snapshot is unchanged
# byte-for-byte, forged campaign/depth/wins states are refused.
expect {
    camp = update(init(0), 1, "p")
    before = { ..camp, day: 11, wins: 2, iris: { ..camp.iris, hp: 2 } }
    ended = step(before)
    outcome(ended) == "Moss" and ended.wins == 3
    and snapshot(init(0)) == "L1|0|0|0|0|0|0,0,0,FMFMBJMGFMPJ,FMFMBJMGFMPJ,0,6,3,16,16,4,0,0|0,0,0,FMMGPJMF?FBJ,FMMGPJMF?FBJ,0,6,3,16,16,4,0,0"
    and restore(snapshot(init(0))) == init(0)
    and restore(snapshot({ ..init(0), hints: 3 })).notice == 9
    and restore(snapshot({ ..init(0), level: 6 })).notice == 9
    and restore(snapshot({ ..camp, moss: { ..camp.moss, depth: 40 } })).notice == 9
    and restore(snapshot({ ..camp, wins: 3 })).notice == 9
}

# Oracle: the reserved launch starts at seed zero with no live inputs.
# Ordinary saves stay compatible and participant commands survive restore.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "day")
    ran = update(played, 1, "run")
    ticking = update(update(live_start, 1, "day"), 1, "run")
    clocked = List.fold(List.repeat(Bool.False, 47), ticking, |state, _| update(state, 0, "tick"))
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and restore(snapshot(played)) == played
    and wants(played) == wants(local_start)
    and wants(update(played, 1, "reset")) == wants(local_start)
    and Str.starts_with(snapshot(live_start), "L1|")
    and played.day == 1 and update(played, 0, "tick") == played
    and ran == { ..clocked, local_only: Bool.True }
    and !ran.auto and wants(ran) == wants(local_start)
    and restore(snapshot(ran)) == ran
    and update(played, 1, "next").local_only
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:1000 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = init(1)
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:1000\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
