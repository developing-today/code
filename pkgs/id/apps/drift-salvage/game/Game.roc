import lib.RocJson
import lib.RocText

# A rescue tug drifts under inertia on a toroidal cargo yard. Centered
# velocities 0..4 encode -2..+2. Both half-steps visit cells, so a fast
# pass cannot skip a crate or ghost through a rock on a cardinal lane.
Model : {
    shift : U64,
    pos : U64,
    vx : U64,
    vy : U64,
    remaining : List(U64),
    ticks : U64,
    fuel : U64,
    pending : Str,
    phase : Str,
    logbook : Str,
    sector : U64,
    bank : U64,
    hints : U64,
    retries : U64,
    relief : U64,
    notice : Str,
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

dock : U64
dock = 87

cargo_for : U64 -> List(U64)
cargo_for = |sector| List.map([91, 95, 163, 155], |p| (p + 37 * (sector - 1)) % 187)

fuel_for : U64 -> U64
fuel_for = |sector| if sector >= 6 { 14 } else { 24 - 2 * (sector - 1) }

time_for : U64 -> U64
time_for = |sector| if sector >= 7 { 60 } else { 120 - 10 * (sector - 1) }

# Loss relief (earned only by resetting after a loss, max 3) eases a
# retry: +2 fuel and +10 ticks per level, and a slower clock in wants.
# It is bought with retry debt below, so easing can never yield an S.
time_limit_for : U64, U64 -> U64
time_limit_for = |sector, relief| time_for(sector) + 10 * relief

start : U64, U64, U64, U64, U64, U64 -> Model
start = |shift, sector, bank, hints, retries, relief| {
    shift: shift % 17, pos: dock, vx: 2, vy: 2,
    remaining: cargo_for(sector), ticks: 0, fuel: fuel_for(sector) + 2 * relief,
    pending: ".", phase: "in_progress", logbook: "",
    sector: sector, bank: bank, hints: hints, retries: retries, relief: relief, notice: "",
}

init : U64 -> Model
init = |seed| start(seed, 1, 0, 0, 0, 0)

# Hints (max 3/sector) and retries after progress each cost 25 points
# scaled by sector, so late-sector hints are not trivially cheap and
# reset cannot wipe the debt (see update); penalty floors at 0 earned.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "docked" and 220 + m.fuel > m.ticks { 220 + m.fuel - m.ticks } else { 0 }
    earned = (count(m) * 100 + bonus) * m.sector
    penalty = (m.hints + m.retries) * 25 * m.sector
    m.bank + (if earned > penalty { earned - penalty } else { 0 })
}

# Debt caps the grade: S needs a clean first attempt, A allows one
# hint/retry, B two; three of either caps a docking at C. The S fuel
# bar scales with the sector tank, so S stays reachable in late sectors.
grade_for : Model -> Str
grade_for = |m|
    if m.phase == "docked" {
        if m.ticks <= 32 and m.fuel * 2 >= fuel_for(m.sector) + 2 * m.relief and m.hints == 0 and m.retries == 0 { "S" }
        else if m.ticks <= 50 and m.hints <= 1 and m.retries <= 1 { "A" }
        else if m.ticks <= 80 and m.hints <= 2 and m.retries <= 2 { "B" }
        else { "C" }
    } else if m.phase == "in_progress" { "-" }
    else if count(m) >= 3 and m.hints < 3 and m.retries < 3 { "C" }
    else if count(m) == 2 or count(m) >= 3 { "D" }
    else { "F" }

# Four independent orbit lanes. The clock includes the seed offset.
rock : U64, U64 -> Bool
rock = |p, t|
    p == 51 + ((32 - (t % 17)) % 17) or p == 119 + ((t + 3) % 17) or p == 8 + 17 * ((t + 3) % 11) or p == 13 + 17 * ((19 - (t % 11)) % 11)

impulse : U64, Str, Str, Str -> U64
impulse = |v, key, negative, positive|
    if key == "x" { 2 }
    else if key == negative and v > 0 { v - 1 }
    else if key == positive and v < 4 { v + 1 }
    else { v }

step_axis : U64, U64, U64, Bool -> U64
step_axis = |coord, span, v, second|
    if second and v > 0 and v < 4 { coord }
    else if v < 2 { (coord + span - 1) % span }
    else if v > 2 { (coord + 1) % span }
    else { coord }

advance : U64, U64, U64, Bool -> U64
advance = |p, vx, vy, second| {
    x = step_axis(p % 17, 17, vx, second)
    y = step_axis(p / 17, 11, vy, second)
    y * 17 + x
}

# The tug moves first, then the rocks. Thrust takes effect once per tick
# and coasting costs no fuel. A full hold must stop on the dock to win.
tick : Model -> Model
tick = |m|
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        vx = impulse(m.vx, m.pending, "a", "d")
        vy = impulse(m.vy, m.pending, "w", "s")
        mid = advance(m.pos, vx, vy, Bool.False)
        end_pos = advance(mid, vx, vy, Bool.True)
        now = m.ticks + m.shift
        pos = if rock(mid, now) { mid } else { end_pos }
        hit = rock(pos, now) or rock(pos, now + 1)
        fuel = if m.pending == "." or m.pending == "c" or m.fuel == 0 { m.fuel } else { m.fuel - 1 }
        # A collision tick collects nothing: suicide-grabbing a crate
        # on the rock's cell must not bank cargo, score or grade.
        cargo = if hit { m.remaining } else { List.keep_if(m.remaining, |p| p != mid and p != pos) }
        phase =
            if hit { "collision" }
            else if pos == dock and vx == 2 and vy == 2 and List.len(cargo) == 0 { "docked" }
            else if fuel == 0 { "out_of_fuel" }
            else if m.ticks + 1 >= time_limit_for(m.sector, m.relief) { "timeout" }
            else { "in_progress" }
        {
            ..m,
            pos: pos,
            vx: vx,
            vy: vy,
            remaining: cargo,
            fuel: fuel,
            ticks: m.ticks + 1,
            pending: ".",
            phase: phase,
            logbook: "${m.logbook}${m.pending}",
        }
    }

control : Str -> Bool
control = |key| key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "c"

# Input is canonicalised BEFORE it can reach pending/logbook, so the
# tape (and every snapshot) only ever holds wasdxc: case, surrounding
# spaces/brackets and word aliases all fold to the same key. Typing a
# Buttons label verbatim, "[stop]", "STOP" or "brake" are one command.
clean_key : Str -> Str
clean_key = |raw| {
    lowered = List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    squeezed = List.keep_if(lowered, |b| b != 32 and b != 9)
    inner =
        if List.len(squeezed) >= 2 and List.get(squeezed, 0) == Ok(91) and List.get(squeezed, List.len(squeezed) - 1) == Ok(93) {
            List.sublist(squeezed, { start: 1, len: List.len(squeezed) - 2 })
        } else {
            squeezed
        }
    RocText.text_of(inner)
}

normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "up" or key == "north" or key == "w" { "w" }
    else if key == "<" or key == "left" or key == "west" or key == "a" { "a" }
    else if key == "v" or key == "down" or key == "south" or key == "s" { "s" }
    else if key == ">" or key == "right" or key == "east" or key == "d" { "d" }
    else if key == "stop" or key == "brake" or key == "halt" or key == "x" or key == "xstop" or key == "stopx" { "x" }
    else if key == "coast" or key == "wait" or key == "drift" or key == "c" or key == "." { "c" }
    else if key == "n" { "next" }
    else if key == "r" { "reset" }
    else if key == "h" { "hint" }
    else if key == "?" { "help" }
    else if key == "t" { "tick" }
    else { key }

axis_gap : U64, U64, U64 -> U64
axis_gap = |a, b, span| {
    diff = if a > b { a - b } else { b - a }
    if diff * 2 > span { span - diff } else { diff }
}

# A hint points at the nearest crate (or home) the short way round the
# wrap; it never reveals a route. Capped and score-costly in update.
hint_for : Model -> Str
hint_for = |m| {
    first_box = match List.first(m.remaining) { Ok(box) => box, Err(_) => dock }
    target = List.fold(m.remaining, first_box, |best, box|
        if axis_gap(m.pos % 17, box % 17, 17) + axis_gap(m.pos / 17, box / 17, 11) < axis_gap(m.pos % 17, best % 17, 17) + axis_gap(m.pos / 17, best / 17, 11) { box } else { best })
    east_dist = (target % 17 + 17 - m.pos % 17) % 17
    south_dist = (target / 17 + 11 - m.pos / 17) % 11
    horiz = if axis_gap(m.pos % 17, target % 17, 17) == 0 { "" } else if east_dist <= 8 { "east" } else { "west" }
    vert = if axis_gap(m.pos / 17, target / 17, 11) == 0 { "" } else if south_dist <= 5 { "south" } else { "north" }
    target_label = if List.len(m.remaining) == 0 { "home dock H" } else { "nearest crate" }
    direction =
        if vert == "" and horiz == "" { "here - stop on it" }
        else if vert == "" { horiz }
        else if horiz == "" { vert }
        else { "${vert} ${horiz}" }
    gap = axis_gap(m.pos % 17, target % 17, 17) + axis_gap(m.pos / 17, target / 17, 11)
    brake_note = if gap <= 2 and (m.vx != 2 or m.vy != 2) { " You are drifting close to it: queue stop soon or you will overshoot." } else { "" }
    fuel_note = if m.fuel <= 4 { " Fuel is low: coast, burn only to brake/dock." } else { "" }
    "Hint: ${target_label} lies ${direction} (edges wrap). Drift is ${velocity(m.vx)},${velocity(m.vy)}; brake with stop before H.${brake_note}${fuel_note}"
}

# Would the queued (or coasting) move touch a rock on the next tick,
# using exactly the collision rule tick applies?
danger_ahead : Model -> Bool
danger_ahead = |m|
    if m.phase != "in_progress" { Bool.False } else {
        next_vx = impulse(m.vx, m.pending, "a", "d")
        next_vy = impulse(m.vy, m.pending, "w", "s")
        mid = advance(m.pos, next_vx, next_vy, Bool.False)
        end_pos = advance(mid, next_vx, next_vy, Bool.True)
        now = m.ticks + m.shift
        landing = if rock(mid, now) { mid } else { end_pos }
        rock(mid, now) or rock(landing, now) or rock(landing, now + 1)
    }

help_text : Str
help_text = "Help: queue one burn (^ < v > / w a s d), stop (x) or coast, then tick/clock moves you. Collect 4 crates (*), return to H and stop. hint costs 25 pts/sector (max 3/sector). reset keeps sector, bank, hints and retry debt (-25 pts/sector per retry, grade capped); resetting after a loss adds relief (+2 fuel, +10 ticks, slower clock, max 3). next only after docking."

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(clean_key(raw_key))
    waiting = m.ticks == 0 and m.pending == "."
    if key == "help" {
        { ..m, notice: help_text }
    } else if key == "reset" {
        # No amnesty: hints already spent stay spent, and resetting
        # after any progress is a retry that costs score and caps the
        # grade, so memorised replays cannot farm a clean S. Only a
        # reset after a loss eases the retry (relief, max 3); a
        # voluntary or post-docking reset gets no easing. Cancelling a
        # queued order before launch is free and keeps prior debt.
        if m.ticks == 0 and m.phase == "in_progress" {
            start(m.shift, m.sector, m.bank, m.hints, m.retries, m.relief)
        } else {
            retries = if m.retries >= 9 { 9 } else { m.retries + 1 }
            lost = m.phase == "collision" or m.phase == "out_of_fuel" or m.phase == "timeout"
            relief = if lost and m.relief < 3 { m.relief + 1 } else { m.relief }
            relief_note = if relief > m.relief { " Loss relief ${relief.to_str()}/3: +${(2 * relief).to_str()} fuel, +${(10 * relief).to_str()} ticks, slower clock." } else { "" }
            { ..start(m.shift, m.sector, m.bank, m.hints, retries, relief), notice: "Retry ${retries.to_str()}: hint/retry debt carries (-25 pts/sector each, grade capped).${relief_note}" }
        }
    } else if key == "next" {
        if m.phase == "docked" and m.sector < 20 {
            start(m.shift, m.sector + 1, score(m), 0, 0, 0)
        } else if m.phase == "docked" {
            { ..m, notice: "Campaign complete: sector 20 was the last. reset replays it with your bank intact." }
        } else {
            { ..m, notice: "next is locked: dock with all 4 crates first. No turn or fuel used." }
        }
    } else if m.phase != "in_progress" {
        if control(key) or key == "hint" or key == "tick" {
            next_note = if m.phase == "docked" { ", or next to advance" } else { "" }
            { ..m, notice: "Run over (${m.phase}, grade ${grade_for(m)}): reset to retry this sector${next_note}." }
        } else {
            { ..m, notice: "ERROR: Unknown command. Use a Buttons label or help. No turn, fuel or state used." }
        }
    } else if key == "hint" {
        if m.hints >= 3 {
            { ..m, notice: "No hints left this sector (3/3 used). No turn or fuel used." }
        } else {
            { ..m, hints: m.hints + 1, notice: "${hint_for(m)} (hint ${(m.hints + 1).to_str()}/3, -${(25 * m.sector).to_str()} pts, grade capped)" }
        }
    } else if control(key) {
        warning =
            if key == "d" and m.vx == 4 { "East thrust saturated at +2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "a" and m.vx == 0 { "West thrust saturated at -2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "s" and m.vy == 4 { "South thrust saturated at +2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "w" and m.vy == 0 { "North thrust saturated at -2: queueing it still burns 1 fuel. Queue coast to cancel." }
            else if key == "x" and m.vx == 2 and m.vy == 2 { "Already stopped: stop still burns 1 fuel. Queue coast to drift free." }
            else { "" }
        { ..m, pending: key, notice: warning }
    } else if key == "tick" {
        if waiting {
            { ..m, notice: "Waiting to launch: queue thrust, stop or coast first. No turn or fuel used." }
        } else {
            tick({ ..m, notice: "" })
        }
    } else {
        match RocJson.decode(clean_key(raw_key)) {
            Ok(doc) =>
                match RocJson.get(doc, "cap") {
                    Ok(cap) =>
                        match RocJson.as_string(cap) {
                            Ok(name) =>
                                if name == "time.tick" {
                                    if waiting { { ..m, notice: "Waiting to launch: queue thrust, stop or coast first." } } else { tick(m) }
                                } else {
                                    { ..m, notice: "ERROR: Ignored unknown host event. No turn, fuel or state used." }
                                }
                            Err(_) => { ..m, notice: "ERROR: Ignored malformed host event. No turn, fuel or state used." }
                        }
                    Err(_) => { ..m, notice: "ERROR: Unknown command. Use a Buttons label or help. No turn, fuel or state used." }
                }
            Err(_) => { ..m, notice: "ERROR: Unknown command. Use a Buttons label or help. No turn, fuel or state used." }
        }
    }
}

tile : Model, U64 -> Str
tile = |m, p| {
    now = m.ticks + m.shift
    if p == m.pos { if m.phase == "collision" { "!" } else { "@" } }
    else if p == dock { "H" }
    else if rock(p, now) { "O" }
    else if rock(p, now + 1) { "+" }
    else if List.any(m.remaining, |box| p == box) { "*" }
    else if (p + m.shift) % 19 == 0 { "." }
    else { " " }
}

velocity : U64 -> Str
velocity = |v|
    if v == 0 { "-2" }
    else if v == 1 { "-1" }
    else if v == 2 { "0" }
    else if v == 3 { "+1" }
    else { "+2" }

count : Model -> U64
count = |m| 4 - List.len(m.remaining)

pending_label : Model -> Str
pending_label = |m|
    if m.pending == "w" { "north (w)" }
    else if m.pending == "a" { "west (a)" }
    else if m.pending == "s" { "south (s)" }
    else if m.pending == "d" { "east (d)" }
    else if m.pending == "x" { "stop (x)" }
    else if m.pending == "c" { "coast" }
    else if m.ticks == 0 { "none - waiting to launch" }
    else { "coast" }

view : Model -> Str
view = |m| {
    grid = List.fold(
        List.map_with_index(List.repeat("", 187), |_v, i| i),
        "",
        |acc, p| {
            edge = if p % 17 == 0 { "\n|" } else { "" }
            tail = if p % 17 == 16 { "|" } else { " " }
            "${acc}${edge}${tile(m, p)}${tail}"
        },
    )
    time_left = if time_limit_for(m.sector, m.relief) > m.ticks { time_limit_for(m.sector, m.relief) - m.ticks } else { 0 }
    status =
        if m.phase == "docked" and m.sector >= 20 { "Docked! Campaign complete - GRADE ${grade_for(m)}. reset replays sector 20 (retry debt applies)." }
        else if m.phase == "docked" { "Docked! GRADE ${grade_for(m)} - next sails sector ${(m.sector + 1).to_str()}: less fuel, faster clock" }
        else if m.phase != "in_progress" { "${m.phase} - GRADE ${grade_for(m)}. reset to retry sector ${m.sector.to_str()} (bank and debt kept, loss relief added)" }
        else if m.fuel <= 4 { "LOW FUEL - coast, burn only to dock!" }
        else if time_left <= 10 { "LOW TIME - ${time_left.to_str()} ticks left!" }
        else if count(m) == 4 { "Hold full: return to H and stop there (passing at speed does not dock)" }
        else { "Collect *  Avoid O (+ is a rock's next spot)" }
    danger_line =
        if danger_ahead(m) { "\nDANGER: a rock is on your next-tick path - queue a burn or stop to change course!" }
        else if m.phase != "in_progress" { "\nDANGER: run over (${m.phase}); reset retries with debt kept." }
        else { "\nDANGER: rocks O move every tick (+ is a rock's next spot); a collision tick collects no cargo, and fuel/time ending loses the sector." }
    notice_line = if m.notice == "" { "" } else { "\nNotice: ${m.notice}" }
    buttons =
        if m.phase == "docked" and m.sector < 20 { "Buttons: [next] [reset] [help]" }
        else if m.phase != "in_progress" { "Buttons: [reset] [help]" }
        else {
            hint_btn = if m.hints < 3 { " [hint]" } else { "" }
            tick_btn = if m.ticks == 0 and m.pending == "." { "" } else { " [tick]" }
            reset_btn = if m.ticks > 0 or m.hints > 0 or m.pending != "." { " [reset]" } else { "" }
            "Buttons: [^] [<] [v] [>] [stop] [coast]${hint_btn} [help]${tick_btn}${reset_btn}"
        }
    "DRIFT SALVAGE   SECTOR ${m.sector.to_str()}/20   HOLD ${count(m).to_str()}/4   SCORE ${score(m).to_str()}   GRADE ${grade_for(m)}   HINTS ${m.hints.to_str()}/3   RETRIES ${m.retries.to_str()}   RELIEF ${m.relief.to_str()}/3\nGOAL: collect all 4 crates (*), return to home dock H and stop there before fuel/time run out. S needs a clean first attempt; hints/retries cap the grade.${grid}\nFuel ${m.fuel.to_str()}   Time ${time_left.to_str()}   Drift ${velocity(m.vx)},${velocity(m.vy)}   Queued: ${pending_label(m)}\n${status}${danger_line}${notice_line}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase == "in_progress" {
        # Win escalates (faster clock per sector); loss relief eases it.
        speed = (if m.sector >= 7 { 200 } else { 350 - 25 * (m.sector - 1) }) + 50 * m.relief
        "{\"v\":1,\"subscribe\":[\"time.tick:${speed.to_str()}\"],\"requests\":[]}"
    } else {
        "{}"
    }

records : Model -> Str
records = |m| {
    points = score(m)
    "{\"fuel\":${m.fuel.to_str()},\"ticks\":${m.ticks.to_str()},\"cargo\":${count(m).to_str()},\"sector\":${m.sector.to_str()},\"hints\":${m.hints.to_str()},\"retries\":${m.retries.to_str()},\"relief\":${m.relief.to_str()},\"grade\":\"${grade_for(m)}\",\"app_result\":{\"app_id\":\"drift-salvage\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${m.phase}\",\"score\":${points.to_str()},\"summary\":\"sector ${m.sector.to_str()}, ${count(m).to_str()}/4 crates, ${m.phase}\"}}"
}

# D1/D2/D3 + two offset digits + (sector/bank[/hints]) + pending + tape.
# Replay never parses nested JSON or accepts impossible terminal states.
symbol : U64 -> Str
symbol = |i| match List.get(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"), i % 64) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(text) => text
        Err(_) => "A"
    }
    Err(_) => "A"
}

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 65 and b <= 90 { b.to_u64() - 65 }
        else if b >= 97 and b <= 122 { b.to_u64() - 71 }
        else if b >= 48 and b <= 57 { b.to_u64() + 4 }
        else if b == 45 { 62 }
        else if b == 95 { 63 }
        else { 64 }
    Err(_) => 64
}

# D2 is the clean form (no hints/retries/relief: byte-identical to
# before); D3 adds hints; D4 (additive) adds hints/retries/relief so
# restoring cannot refund debt or relief. Legacy D1 still restores.
# Notice is transient and never stored.
snapshot = |m| {
    pad = if m.shift < 10 { "0" } else { "" }
    bank = "${symbol(m.bank / 4096)}${symbol(m.bank / 64)}${symbol(m.bank)}"
    if m.retries > 0 or m.relief > 0 {
        "D4${pad}${m.shift.to_str()}${symbol(m.sector - 1)}${bank}${symbol(m.hints)}${symbol(m.retries)}${symbol(m.relief)}${m.pending}${m.logbook}"
    } else if m.hints == 0 {
        "D2${pad}${m.shift.to_str()}${symbol(m.sector - 1)}${bank}${m.pending}${m.logbook}"
    } else {
        "D3${pad}${m.shift.to_str()}${symbol(m.sector - 1)}${bank}${symbol(m.hints)}${m.pending}${m.logbook}"
    }
}

queue_key : Model, Str -> Model
queue_key = |m, key|
    if m.phase == "in_progress" and control(key) { { ..m, pending: key } } else { m }

byte_at : List(U8), U64 -> U64
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b.to_u64()
    Err(_) => 0
}

# Most bank a pilot could have earned before this sector: each prior
# sector s pays at most (400 cargo + 220 bonus + 24 fuel) * s = 644*s.
# A forged header claiming more (or any bank in sector 1) is rejected
# before replay, instead of trusting sector/bank as free inputs.
max_bank : U64 -> U64
max_bank = |sector| 644 * sector * (sector - 1) / 2

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    version = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    legacy = version == "D1"
    head = if legacy { 5 } else if version == "D2" { 9 } else if version == "D3" { 10 } else if version == "D4" { 12 } else { 0 }
    if text == "" {
        init(0)
    } else if head == 0 or List.len(bytes) < head or List.len(bytes) > 162 {
        { ..init(0), notice: "ERROR: Snapshot rejected (bad format): started fresh at sector 1." }
    } else {
        # Every header field is range-checked before it feeds any
        # arithmetic or replay: shift digits/value, sector, bank
        # digits and earnable cap, hints/retries/relief (relief can
        # never exceed retries), pending key, and tape alphabet/length.
        shift_tens = byte_at(bytes, 2)
        shift_ones = byte_at(bytes, 3)
        shift_ok = shift_tens >= 48 and shift_tens <= 57 and shift_ones >= 48 and shift_ones <= 57
        shift = if shift_ok { (shift_tens - 48) * 10 + (shift_ones - 48) } else { 99 }
        sector_digit = if legacy { 0 } else { number(bytes, 4) }
        bank_ok = legacy or (number(bytes, 5) < 64 and number(bytes, 6) < 64 and number(bytes, 7) < 64)
        bank = if bank_ok and legacy == Bool.False { number(bytes, 5) * 4096 + number(bytes, 6) * 64 + number(bytes, 7) } else { 0 }
        hint_count = if version == "D3" or version == "D4" { number(bytes, 8) } else { 0 }
        retry_count = if version == "D4" { number(bytes, 9) } else { 0 }
        relief_count = if version == "D4" { number(bytes, 10) } else { 0 }
        pending = RocText.text_of(List.sublist(bytes, { start: head - 1, len: 1 }))
        tape = List.drop_first(bytes, head)
        tape_ok = List.fold(tape, Bool.True, |ok, b| ok and (b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 99))
        header_ok =
            shift_ok and shift <= 16 and sector_digit <= 19 and bank_ok
            and bank <= max_bank(sector_digit + 1)
            and hint_count <= 3 and retry_count <= 9 and relief_count <= 3
            and relief_count <= retry_count
            and (pending == "." or control(pending))
            and tape_ok and List.len(tape) <= time_limit_for(sector_digit + 1, relief_count)
        if header_ok == Bool.False {
            { ..init(0), notice: "ERROR: Snapshot rejected (forged or out of range): started fresh at sector 1." }
        } else {
            sector = sector_digit + 1
            played = List.fold(tape, start(shift, sector, bank, hint_count, retry_count, relief_count), |acc, b| tick(queue_key(acc, RocText.text_of([b]))))
            replayed = queue_key(played, pending)
            if snapshot(replayed) == text or (legacy and replayed.sector == 1 and replayed.bank == 0 and "D1${RocText.zero_pad(replayed.shift, 2)}${replayed.pending}${replayed.logbook}" == text) {
                replayed
            } else {
                { ..init(0), notice: "ERROR: Snapshot rejected (does not replay): started fresh at sector 1." }
            }
        }
    }
}

# Oracles: modular coordinates, fixed orbits, conserved fuel, scripted route.
coast : Model, Str, U64 -> Model
coast = |m, key, n| List.fold(List.repeat("tick", n), update(m, 1, key), |acc, ev| update(acc, 0, ev))

depart = update(init(0), 1, "d")
east = coast(init(0), "d", 8)
south = coast(coast(east, "x", 1), "s", 4)
west = coast(coast(south, "x", 1), "a", 8)
north = coast(coast(west, "x", 1), "w", 4)
delivered = coast(north, "x", 1)

expect tick(init(0)) == init(0) and Str.contains(update(init(1), 1, "?").notice, "Help:") and Str.contains(update(init(1), 1, "warp").notice, "Unknown command")
expect update(depart, 0, "{\"cap\":\"time.tick\"}") == update(depart, 0, "tick")
expect update(depart, 1, "w") == update(init(0), 1, "w")
expect coast(init(0), "a", 3).pos == 101
expect coast(coast(init(0), "d", 1), "d", 2).pos == 92
expect count(coast(coast(init(0), "d", 1), "d", 2)) == 1
expect coast(init(7), "d", 6).phase == "collision"
expect coast(init(0), "x", 120).phase == "timeout"
expect List.fold(List.repeat("x", 24), init(0), |m, k| coast(m, k, 1)).phase == "out_of_fuel"
expect count(east) == 2 and count(south) == 3 and count(west) == 4
expect north.pos == dock and north.phase == "in_progress"
expect delivered.phase == "docked" and delivered.ticks == 28 and delivered.fuel == 16
expect tick(delivered) == delivered and update(delivered, 1, "reset").retries == 1 and update(delivered, 1, "reset").relief == 0 and update(depart, 1, "reset") == init(0)
expect restore(snapshot(depart)) == depart and restore(snapshot(west)) == west
expect restore(snapshot(delivered)) == delivered and Str.contains(restore("D101...").notice, "Snapshot rejected") and restore("D101...").sector == 1
expect Str.contains(restore("D115?a").notice, "Snapshot rejected") and Str.contains(restore("${snapshot(delivered)}.").notice, "Snapshot rejected")
expect Str.contains(records(delivered), "\"outcome\":\"docked\"")
expect coast(init(0), ">", 8) == east and update(init(0), 1, "brake").pending == "x"
expect update(delivered, 1, "next").sector == 2 and Str.contains(update(init(0), 1, "next").notice, "next is locked") and update(init(0), 1, "next").ticks == 0
expect Str.contains(view(delivered), "[next]") and Str.contains(view({ ..init(0), fuel: 3 }), "LOW FUEL")

# Sector escalation: docking banks 608, next starts sector 2 with
# shifted cargo, less fuel/time, faster clock. Legacy D1 saves load.
expect {
    next = update(delivered, 1, "n")
    next.sector == 2 and next.bank == 608 and next.fuel == 22 and time_for(2) == 110
    and next.remaining == [128, 132, 13, 5] and restore(snapshot(next)) == next
    and Str.contains(wants(next), "time.tick:325")
}
expect restore("D100.${delivered.logbook}") == delivered

# Second pass: verbatim Buttons, canonical aliases, feedback, hints.
expect Str.contains(view(init(0)), "GOAL: collect all 4 crates") and Str.contains(view(init(0)), "SCORE 0") and Str.contains(view(init(0)), "GRADE -") and Str.contains(view(init(0)), "Buttons: [^] [<] [v] [>] [stop] [coast] [hint] [help]") and Str.contains(view(depart), "[tick] [reset]")
expect update(init(0), 1, "^").pending == "w" and update(init(0), 1, "<").pending == "a" and update(init(0), 1, "v").pending == "s" and update(init(0), 1, ">").pending == "d" and update(init(0), 1, "stop").pending == "x" and update(init(0), 1, "coast").pending == "c" and update(depart, 1, "tick").ticks == 1
expect update(init(0), 1, " [W] ").pending == "w" and update(init(0), 1, "STOP").pending == "x" and update(init(0), 1, "X stop").pending == "x" and update(delivered, 1, "[next]").sector == 2 and coast(init(0), "EAST", 8) == east
expect Str.contains(update(depart, 1, "warp").notice, "Unknown command") and update(depart, 1, "warp").pending == "d" and update(depart, 1, "warp").fuel == 24 and update(depart, 1, "warp").ticks == 0
expect Str.contains(update(init(0), 1, "tick").notice, "Waiting to launch") and update(init(0), 1, "tick").ticks == 0 and Str.contains(update(depart, 0, "{\"cap\":\"bogus\"}").notice, "unknown host event")
expect coast(init(0), "coast", 1).ticks == 1 and coast(init(0), "coast", 1).fuel == 24 and update(update(init(0), 1, "d"), 1, "coast").pending == "c"
expect Str.contains(update({ ..init(0), vx: 4 }, 1, "d").notice, "saturated") and Str.contains(update(init(0), 1, "stop").notice, "Already stopped")
expect {
    hinted_model = update(init(0), 1, "hint")
    capped_model = List.fold(List.repeat("hint", 4), init(0), |acc, k| update(acc, 1, k))
    hinted_model.hints == 1 and Str.contains(hinted_model.notice, "nearest crate") and capped_model.hints == 3 and Str.contains(capped_model.notice, "No hints left")
    and score({ ..delivered, hints: 2 }) == score(delivered) - 50 and snapshot(hinted_model) == "D300AAAAB." and restore(snapshot(hinted_model)).hints == 1
}
expect snapshot(init(0)) == "D200AAAA." and restore("") == init(0) and Str.contains(restore("D300AAAAE.").notice, "Snapshot rejected")
expect grade_for(delivered) == "S" and Str.contains(view(delivered), "GRADE S") and Str.contains(view(delivered), "Buttons: [next] [reset] [help]")
expect {
    crashed_model = coast(init(7), "d", 6)
    crashed_model.phase == "collision" and Str.contains(view(crashed_model), "Buttons: [reset] [help]") and Str.contains(update(crashed_model, 1, "d").notice, "Run over") and Str.contains(update(crashed_model, 1, "help").notice, "Help:")
}
expect Str.contains(view({ ..init(0), pos: 64, pending: "d", ticks: 1 }), "DANGER: a rock is on your next-tick path") and Str.contains(view(init(0)), "DANGER: rocks O move")
expect {
    reset_model = update({ ..delivered, sector: 3, bank: 1000, hints: 2 }, 1, "reset")
    reset_model.sector == 3 and reset_model.bank == 1000 and reset_model.fuel == 20 and reset_model.hints == 2 and reset_model.retries == 1 and reset_model.relief == 0 and update(init(7), 1, "reset").shift == 7
}
expect {
    final_model = { ..delivered, sector: 20 }
    Str.contains(view(final_model), "Campaign complete") and Str.contains(view(final_model), "[next]") == Bool.False and Str.contains(update(final_model, 1, "next").notice, "Campaign complete") and update(final_model, 1, "next").sector == 20
}

# Third pass: no reset amnesty, loss relief, forgery bounds, loud junk.
expect {
    hinted_run = coast(update(init(0), 1, "hint"), "d", 1)
    reset_run = update(hinted_run, 1, "reset")
    reset_run.hints == 1 and reset_run.retries == 1 and reset_run.relief == 0 and reset_run.fuel == 24
    and update(update(init(0), 1, "hint"), 1, "reset").hints == 1
    and update(update(init(0), 1, "hint"), 1, "reset").retries == 0
    and update(east, 1, "reset").relief == 0 and update(east, 1, "reset").retries == 1
}
expect {
    lost_model = { ..init(0), phase: "collision", ticks: 10 }
    retry_model = update(lost_model, 1, "reset")
    retry_east = coast(retry_model, "d", 8)
    retry_south = coast(coast(retry_east, "x", 1), "s", 4)
    retry_west = coast(coast(retry_south, "x", 1), "a", 8)
    retry_north = coast(coast(retry_west, "x", 1), "w", 4)
    retry_done = coast(retry_north, "x", 1)
    retry_model.retries == 1 and retry_model.relief == 1 and retry_model.fuel == 26
    and time_limit_for(1, retry_model.relief) == 130
    and Str.contains(wants(retry_model), "time.tick:400")
    and retry_done.phase == "docked" and retry_done.ticks == 28 and retry_done.fuel == 18
    and grade_for(retry_done) == "A" and score(retry_done) == 585
    and snapshot({ ..retry_model, notice: "" }) == "D400AAAAABB."
    and restore(snapshot({ ..retry_model, notice: "" })) == { ..retry_model, notice: "" }
    and Str.contains(records(retry_model), "\"retries\":1")
    and update({ ..init(0), phase: "timeout", ticks: 120, retries: 3, relief: 3 }, 1, "reset").relief == 3
}
expect {
    junk_model = update(depart, 1, "@@@")
    Str.contains(junk_model.notice, "ERROR: Unknown command")
    and snapshot(junk_model) == snapshot(depart) and junk_model.pending == depart.pending
    and junk_model.logbook == depart.logbook and junk_model.fuel == depart.fuel and junk_model.ticks == depart.ticks
    and snapshot(update(delivered, 1, "warp")) == snapshot(delivered)
    and Str.contains(update(depart, 0, "{\"cap\":\"bogus\"}").notice, "ERROR:")
}
expect Str.contains(restore("D200AAB.").notice, "Snapshot rejected") and Str.contains(restore("D200B---.").notice, "Snapshot rejected") and Str.contains(restore("D217AAAA.").notice, "Snapshot rejected")
expect Str.contains(restore("D200AAAAz").notice, "Snapshot rejected") and Str.contains(restore("D200AAAA.z").notice, "Snapshot rejected") and Str.contains(restore("D400AAAAAAB.").notice, "Snapshot rejected") and Str.contains(restore("D300AAAAA.").notice, "Snapshot rejected")
expect {
    grab_model = tick({ ..init(0), pos: 64, vx: 3, ticks: 1, pending: "c", remaining: [65, 91, 95, 163] })
    grab_model.phase == "collision" and count(grab_model) == 0 and List.len(grab_model.remaining) == 4
}
expect grade_for({ ..delivered, hints: 3 }) == "C" and grade_for({ ..delivered, retries: 1 }) == "A" and grade_for({ ..delivered, retries: 3 }) == "C" and grade_for({ ..delivered, sector: 6, fuel: 7 }) == "S"
expect score({ ..delivered, sector: 2 }) - score({ ..delivered, sector: 2, hints: 1 }) == 50
expect {
    next_debt = update({ ..delivered, hints: 2, retries: 1 }, 1, "next")
    next_debt.sector == 2 and next_debt.bank == 533 and next_debt.hints == 0 and next_debt.retries == 0 and next_debt.relief == 0
}
expect Str.contains(update({ ..init(0), remaining: [] }, 1, "hint").notice, "here - stop on it") and Str.contains(update({ ..init(0), pos: 90, vx: 3, remaining: [91] }, 1, "hint").notice, "overshoot")
