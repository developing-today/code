# 101 double-out. Record points taken off the start total rather than
# the remaining deficit so the high score always belongs to a leader.
import lib.RocText
import rng.Rng
import kit.Tape

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    cursor : U64, visit : U64, thrown : U64, baseline : U64,
    visit_points : U64, best_visit : U64,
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

seats : List(U64)
seats = [1, 2, 3, 4]

put : List(U64), U64, U64 -> List(U64)
put = |items, i, n| match List.set(items, i, n) {
    Ok(changed) => changed
    Err(_) => items
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

init : U64 -> Model
init = |seed| {
    seed: seed % 2147483646, rng: seed % 2147483646 + 1, humans: 1, difficulty: 2, seat: 1,
    scores: [0, 0, 0, 0], path: "", notice: "Finish on a double or bull 50.", done: Bool.False,
    cursor: 0, visit: 1, thrown: 0, baseline: 0, visit_points: 0, best_visit: 0,
}

# Standard clockwise sequence. Targets 0..19 are singles, 20..39
# doubles, 40..59 triples, then 60 for the outer bull and 61 the center.
wheel : List(U64)
wheel = [20, 1, 18, 4, 13, 6, 10, 15, 2, 17, 3, 19, 7, 16, 8, 11, 14, 9, 12, 5]

sector : U64 -> U64
sector = |value| List.fold(List.map_with_index(wheel, |_v, i| i), 0, |a, i| if (List.get(wheel, i) ?? 0) == value { i } else { a })

ring : U64 -> U64
ring = |aim| if aim == 61 { 4 } else { aim / 20 }

points : U64 -> U64
points = |aim|
    if aim == 61 { 50 }
    else if aim == 60 { 25 }
    else { (ring(aim) + 1) * (List.get(wheel, aim % 20) ?? 0) }

label : U64 -> Str
label = |aim| {
    kind = if aim < 20 { "S" } else if aim < 40 { "D" } else if aim < 60 { "T" } else { "B" }
    face = if aim >= 60 { points(aim) } else { (List.get(wheel, aim % 20) ?? 0) }
    "${kind} ${face.to_str()}"
}

remaining : Model -> U64
remaining = |m| 101 - (List.get(m.scores, m.seat - 1) ?? 0)

policy : U64, U64 -> U64
policy = |left, level|
    if left <= 40 and left % 2 == 0 { 20 + sector(left / 2) }
    else if left == 50 { 61 }
    else if level == 1 { if left > 21 { 0 } else { sector(1) } }
    else if left >= 62 {
        if level == 3 and left == 101 { 40 + sector(17) } else { 40 }
    }
    else if level == 3 and left > 32 and left <= 52 { sector(left - 32) }
    else if left > 41 { 0 }
    else { sector(1) }

# Wide throws land in a neighboring sector or slide to a single.
impact : U64, U64, U64 -> U64
impact = |aim, roll, accuracy|
    if roll < accuracy { aim }
    else if aim == 61 { 60 }
    else if aim == 60 { roll % 20 }
    else if aim >= 20 and roll % 3 == 0 { aim % 20 }
    else { ring(aim) * 20 + (aim + (if roll % 2 == 0 { 1 } else { 19 })) % 20 }

resolve : Model, U64 -> Model
resolve = |m, hit| {
    old = (List.get(m.scores, m.seat - 1) ?? 0)
    value = points(hit)
    total = old + value
    win = total == 101 and (ring(hit) == 1 or hit == 61)
    bust = !win and total >= 100
    saved = if bust { m.baseline } else { total }
    scores = put(m.scores, m.seat - 1, saved)
    last = win or bust or m.thrown == 2
    done = win or (last and m.visit == 32)
    change = last and !done
    seat = if change { m.seat % 4 + 1 } else { m.seat }
    visit_total = m.visit_points + value
    bust_reason =
        if total > 101 { "overshoot" }
        else if total == 101 { "needs a double" }
        else { "leaves 1" }
    result =
        if win { "CHECKOUT!" }
        else if bust { "BUST (${bust_reason}), visit void" }
        else { "+${value.to_str()}" }
    cheer = if last and !bust and visit_total >= 60 { "  BIG VISIT!" } else { "" }
    visit_note = if last { "  visit ${visit_total.to_str()}${cheer}" } else { "" }
    notice = "P${m.seat.to_str()} hit ${label(hit)}  ${result}${visit_note}  left ${(101 - saved).to_str()}"
    {
        ..m, done: done, scores: scores, seat: seat, notice: notice,
        visit: if change { m.visit + 1 } else { m.visit },
        thrown: if change { 0 } else { m.thrown + 1 },
        visit_points: if change { 0 } else { visit_total },
        best_visit: if last and !bust and visit_total > m.best_visit { visit_total } else { m.best_visit },
        baseline: if change { (List.get(scores, seat - 1) ?? 0) } else { m.baseline },
        cursor: if change { 0 } else { m.cursor },
    }
}

launch : Model, U64 -> Model
launch = |m, aim| {
    draw = Rng.park_miller_sample(m.rng, 100)
    accuracy =
        if cpu(m) { if m.difficulty == 3 { 82 } else if m.difficulty == 2 { 68 } else { 47 } }
        else if m.difficulty == 1 { 90 }
        else if m.difficulty == 3 { 72 }
        else { 82 }
    hit = impact(aim, draw.index, accuracy)
    code = aim + 10
    thrown = resolve({ ..m, cursor: aim, rng: draw.rng, path: "${m.path}${code.to_str()}" }, hit)
    if hit == aim { thrown } else { { ..thrown, notice: "${thrown.notice} (drifted from ${label(aim)})" } }
}

position : Model, U64 -> Model
position = |m, code|
    if m.done or cpu(m) or code < 10 or code > 71 { m }
    else { { ..m, cursor: code - 10 } }

restore_move : Model, U64 -> Model
restore_move = |m, code| if code < 10 or code > 71 { m } else { launch(m, code - 10) }

adjust : U64, Str -> U64
adjust = |aim, key| {
    band = ring(aim)
    if key == "w" or key == "s" {
        next = (band + (if key == "w" { 1 } else { 4 })) % 5
        if next >= 3 { 60 + next - 3 } else { next * 20 + (if aim >= 60 { 0 } else { aim % 20 }) }
    }
    else if aim < 60 and (key == "a" or key == "d") {
        band * 20 + (aim + (if key == "a" { 19 } else { 1 })) % 20
    }
    else { aim }
}

# Restart/next keep the chosen setup: reset used to silently drop the
# humans/difficulty selection back to 1 human on Normal. A human win
# escalates the next match one difficulty step (capped at Hard); a CPU
# win or draw keeps the level so the same challenge can be retried.
rematch : Model, U64, U64 -> Model
rematch = |m, seed, level| { ..init(seed), humans: m.humans, difficulty: level }

next_difficulty : Model -> U64
next_difficulty = |m|
    if winner_seat(m) >= 1 and winner_seat(m) <= m.humans and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" or key == "r" { rematch(m, m.seed, m.difficulty) }
    else if key == "n" and m.done { rematch(m, m.seed + 1, next_difficulty(m)) }
    else if m.done { { ..m, notice: "Match over — [n] next match or [r] restart this seed." } }
    else if key == "tick" { m }
    else if key == "n" { { ..m, notice: "Next match unlocks at the end — [r] restarts now." } }
    else if m.path == "" and key == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if key == "u" or key == "v" { { ..m, notice: "Setup locked after the first throw; restart to change humans or difficulty." } }
    else if cpu(m) and key == "f" {
        # Fast-forward every CPU dart until a human seat (or the end).
        # Each dart still goes through "c", so the saved path replays
        # exactly as if C had been pressed dart by dart.
        List.fold(List.repeat("", 12), m, |acc, _v| if cpu(acc) { update(acc, 1, "c") } else { acc })
    }
    else if cpu(m) and key != "c" { { ..m, notice: "CPU P${m.seat.to_str()} to throw — [c] one dart or [f] fast-forward." } }
    else if !cpu(m) and key == "c" { { ..m, notice: "Your throw — [x] throws the aim, [b] auto-aims." } }
    else if !cpu(m) and key == "f" { { ..m, notice: "Fast-forward is for CPU turns; your throw — [x] or [b]." } }
    else if key == "b" or key == "c" { launch(m, policy(remaining(m), m.difficulty)) }
    else if key == "x" { launch(m, m.cursor) }
    else if key == "a" or key == "d" or key == "w" or key == "s" {
        aimed = adjust(m.cursor, key)
        if aimed == m.cursor { { ..m, notice: "Bull has no sector — [w]/[s] change ring, [x] throws." } }
        else { { ..m, cursor: aimed } }
    }
    else { { ..m, notice: "Unknown key — a/d sector, w/s ring, x throw, b auto, r restart." } }

## The finish, spelled out: the exact double (or bull) that checks out,
## or the setup dart that leaves one. No mental arithmetic at the oche.
checkout_guide : Model -> Str
checkout_guide = |m| {
    left = remaining(m)
    if m.done { "Match over" }
    else if left == 50 { "Checkout: B 50" }
    else if left <= 40 and left % 2 == 0 { "Checkout: D ${(left / 2).to_str()}" }
    else { "Setup: aim ${label(policy(left, 3))} to leave a double" }
}

level_name : U64 -> Str
level_name = |level| if level == 1 { "Easy" } else if level == 2 { "Normal" } else { "Hard" }

# The pace needed to finish before the visits run out; it climbs every
# round the checkout slips, which is the match's escalating pressure.
pace_line : Model -> Str
pace_line = |m| {
    round = (m.visit + 3) / 4
    visits_left = 9 - round
    pace = (remaining(m) + visits_left - 1) / visits_left
    if m.done { "Next: [n] new seed at ${level_name(next_difficulty(m))}; [r] replays this seed" }
    else { "Pace: ${pace.to_str()}/visit over ${visits_left.to_str()} visits left" }
}

danger_line : Model -> Str
danger_line = |m| {
    shown = if cpu(m) { policy(remaining(m), m.difficulty) } else { m.cursor }
    value = points(shown)
    left = remaining(m)
    bust_aim =
        if value > left { Bool.True }
        else if left - value == 1 { Bool.True }
        else if value == left and ring(shown) != 1 and shown != 61 { Bool.True }
        else { Bool.False }
    rival = List.fold(seats, 0, |a, p| {
        if p == m.seat { a }
        else if a == 0 { p }
        else if (List.get(m.scores, p - 1) ?? 0) > (List.get(m.scores, a - 1) ?? 0) { p }
        else { a }
    })
    rival_left = 101 - (List.get(m.scores, rival - 1) ?? 0)
    who = if rival > m.humans { "C" } else { "P" }
    rival_name = "${who}${rival.to_str()}"
    rival_finish = rival_left == 50 or (rival_left <= 40 and rival_left % 2 == 0)
    best = high(m.scores)
    runner = high(List.map(seats, |p| if p == winner_seat(m) { 0 } else { List.get(m.scores, p - 1) ?? 0 }))
    if m.done and winner_seat(m) == 0 { "Margin: level at ${best.to_str()}" }
    else if m.done { "Margin: ${(best - runner).to_str()} over next best ${runner.to_str()}" }
    else if bust_aim { "DANGER: ${label(shown)} busts the visit (left ${left.to_str()})" }
    else if rival_finish { "Danger: ${rival_name} is on a finish (left ${rival_left.to_str()})" }
    else if rival_left >= 101 { "Danger: none yet, rivals need 101" }
    else { "Danger: nearest rival ${rival_name} needs ${rival_left.to_str()}" }
}

result_line : Model -> Str
result_line = |m| {
    winner = winner_seat(m)
    best = high(m.scores).to_str()
    if winner == 0 { "DRAW — joint leaders at ${best}. [n] next match, [r] restart." }
    else if winner <= m.humans and m.humans == 1 { "YOU WIN — P1 takes it with ${best}. [n] next match, [r] restart." }
    else if winner <= m.humans { "P${winner.to_str()} WINS with ${best}. [n] next match, [r] restart." }
    else { "CPU P${winner.to_str()} WINS with ${best} — you lose. [n] next match, [r] restart." }
}

# Declared action buttons, re-read from the view text on every paint by
# the default-controls deck / text box / Quake terminal. Only actions
# that work right now are declared: no sector buttons on the bull, no
# setup buttons once play starts, only C/F on a CPU turn, N/R at the end.
buttons : Model -> Str
buttons = |m| {
    setup_seg = if m.path == "" { "[u] humans  [v] difficulty  " } else { "" }
    sector_seg = if m.cursor >= 60 { "" } else { "[a] sector-  [d] sector+  " }
    if m.done { "Buttons: [n] next match  [r] restart  [reset] replay seed" }
    else if cpu(m) { "Buttons: [c] CPU dart  [f] fast-forward  [r] restart" }
    else { "Buttons: ${setup_seg}${sector_seg}[w] ring+  [s] ring-  [x] throw  [b] auto  [r] restart" }
}

view : Model -> Str
view = |m| {
    round = (m.visit + 3) / 4
    title = if m.done { "BRASS DARTS  101  final" } else { "BRASS DARTS  101  ${round.to_str()}/8" }
    goal = "Goal: exactly 101 finishing on a double or bull; else highest after 8 rounds. Bust voids the visit."
    shown = if cpu(m) { policy(remaining(m), m.difficulty) } else { m.cursor }
    aim = if m.done { "Final points" } else { "Aim  ${label(shown)}" }
    left =
        if m.done { "Best visit  ${m.best_visit.to_str()}" }
        else { "Left  ${remaining(m).to_str()}   Darts  ${(3 - m.thrown).to_str()}   Best visit  ${m.best_visit.to_str()}" }
    guide = if m.done { result_line(m) } else { checkout_guide(m) }
    "${title}\n${goal}\n${standings(m)}\n${aim}\n${left}\n${guide}\n${pace_line(m)}\n${danger_line(m)}\n${m.notice}\n${buttons(m)}\n${settings(m)}"
}

# Eight visits per seat, three throws apiece. Only the final selector
# and two digits per committed aim are saved.
high : List(U64) -> U64
high = |values| List.fold(values, 0, |a, b| if a > b { a } else { b })

leaders : Model -> List(U64)
leaders = |m| List.keep_if(seats, |p| (List.get(m.scores, p - 1) ?? 0) == high(m.scores))

# Winning seat, or 0 while playing / on a draw.
winner_seat : Model -> U64
winner_seat = |m|
    if !m.done or List.len(leaders(m)) > 1 { 0 } else { List.get(leaders(m), 0) ?? 0 }

outcome : Model -> Str
outcome = |m|
    if !m.done { "in_progress" }
    else if winner_seat(m) == 0 { "draw" }
    else { "p${winner_seat(m).to_str()}" }

cpu : Model -> Bool
cpu = |m| !m.done and m.seat > m.humans

standings : Model -> Str
standings = |m| Str.join_with(List.map(seats, |p| {
    who = if p > m.humans { "C" } else { "P" }
    "${who}${p.to_str()} ${(List.get(m.scores, p - 1) ?? 0).to_str()}"
}), "   ")

settings : Model -> Str
settings = |m| {
    level = level_name(m.difficulty)
    if m.done { "${outcome(m)}  /  humans ${m.humans.to_str()}  ${level}" }
    else if cpu(m) { "P${m.seat.to_str()} CPU  /  C dart, F fast-forward" }
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level}  B auto" }
    else { "P${m.seat.to_str()} to play  /  B auto" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    phase = outcome(m)
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Brass Darts ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"brass-darts\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    totals = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${totals},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    "B4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.cursor).to_str()}${m.path}"
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 17 or n > 209 or n % 2 == 0 { init(0) }
    else {
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty }
            base = ready
            steps = List.map_with_index(List.repeat("", (n - 17) / 2), |_v, i| i)
            replay = List.fold(steps, base, |m, i| {
                code = number(bytes, 17 + i * 2, 2)
                if m.done { m }
                else if cpu(m) { update(m, 1, "c") }
                else { restore_move(m, code) }
            })
            candidate = position(replay, number(bytes, 15, 2))
            if snapshot(candidate) == s { candidate } else { init(0) }
        }
    }
}

# Oracles: user setup cycles, ABI projections and denial of invalid moves.
expect {
    denied = play(init(3), "uuuuvvv?c")
    denied.humans == 1 and denied.difficulty == 2 and denied.path == "" and denied.scores == init(3).scores
    and Str.contains(denied.notice, "Your throw")
}
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.contains(wants(init(4)), "subscribe")
expect Str.contains(records(init(3)), "\"cpu\":false") and Str.contains(records(init(3)), "\"humans\":1")
expect outcome({ ..init(4), done: Bool.True, scores: [2, 4, 4, 1] }) == "draw"
expect outcome({ ..init(4), done: Bool.True, scores: [2, 3, 4, 1] }) == "p3"

# Oracles: numbered board, exact checkout and whole-visit rollback.
expect List.all(wheel, |face| (List.get(wheel, sector(face)) ?? 0) == face)
expect points(40) == 60 and points(20) == 40 and points(60) == 25 and points(61) == 50
expect label(21) == "D 1" and label(61) == "B 50" and label(40) == "T 20"
expect impact(40, 0, 82) == 40 and impact(61, 99, 82) == 60 and impact(0, 98, 82) == 1
expect impact(60, 99, 82) == 19 and impact(40, 99, 82) == 0
expect policy(101, 1) == 0 and policy(101, 2) == 40 and points(policy(101, 3)) == 51
expect policy(50, 3) == 61 and policy(40, 1) == 20 and points(policy(41, 3)) == 9
expect {
    start = { ..init(0), scores: [41, 0, 0, 0], baseline: 41 }
    midway = resolve(start, 0)
    bust = resolve(midway, 40)
    win = resolve(midway, 20)
    bust.scores == start.scores and bust.seat == 2 and bust.thrown == 0 and win.done and outcome(win) == "p1"
}
expect {
    one = { ..init(1), scores: [81, 0, 0, 0], baseline: 81 }
    bull = { ..init(1), scores: [51, 0, 0, 0], baseline: 51 }
    resolve(one, 0).seat == 2 and resolve(one, sector(19)).seat == 2 and resolve(bull, 61).done
}
expect {
    last = { ..init(1), visit: 32, thrown: 2, seat: 4, scores: [20, 5, 6, 0] }
    outcome(resolve(last, 0)) == "draw"
}
expect play(init(1), "adwwwww") == init(1) and play(init(1), "s").cursor == 61
expect Str.contains(view(play(init(1), "w")), "Aim  D 20") and restore_move(init(1), 72) == init(1)
expect {
    turn = play(init(91), "duwxxad")
    locked = play(turn, "uv")
    restore(snapshot(turn)) == turn and locked.path == turn.path and locked.scores == turn.scores
    and Str.contains(locked.notice, "Setup locked")
}
expect {
    next = play(init(1), "xxx")
    denied = play(next, "wxdab")
    next.seat == 2 and cpu(next) and denied.path == next.path and denied.scores == next.scores
    and Str.contains(denied.notice, "CPU P2 to throw") and restore(snapshot(next)) == next
}
finish = List.fold(List.repeat("", 96), play(init(2147483645), "v"), |m, _v| if m.done { m } else { update(m, 1, if cpu(m) { "c" } else { "b" }) })
expect finish.done and !cpu(finish) and high(finish.scores) <= 101
expect {
    denied = play(finish, "wxsdcvb")
    denied.done and denied.scores == finish.scores and denied.path == finish.path
    and Str.contains(denied.notice, "Match over")
    and update(finish, 1, "reset") == { ..init(2147483645), difficulty: 3 }
    and update(finish, 1, "r") == update(finish, 1, "reset")
    and update(finish, 1, "n").seed == 0 and update(finish, 1, "n").difficulty == 3
    and !update(finish, 1, "n").done and update(finish, 1, "n").path == ""
}
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect Str.contains(records(finish), "brass-darts") and Str.contains(view(finish), "Final points")
# Checkout guidance, visit scoring and the big-visit cheer.
expect checkout_guide({ ..init(1), scores: [61, 0, 0, 0] }) == "Checkout: D 20"
expect checkout_guide({ ..init(1), scores: [51, 0, 0, 0] }) == "Checkout: B 50"
expect Str.contains(checkout_guide(init(1)), "Setup: aim T 17")
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41 }
    midway = resolve(start, 0)
    won = resolve(midway, 20)
    midway.visit_points == 20 and won.visit_points == 60 and won.best_visit == 60 and Str.contains(won.notice, "BIG VISIT")
    and Str.contains(midway.notice, "left 40")
}
# Goal/pace/danger lines, declared buttons, and feedback for dead keys.
expect Str.contains(view(init(1)), "Goal: exactly 101") and Str.contains(view(init(1)), "Pace: 13/visit")
expect Str.contains(view(init(1)), "Buttons: [u] humans") and Str.contains(view(init(1)), "[x] throw")
expect Str.contains(view({ ..init(1), scores: [61, 0, 0, 0], cursor: 40 }), "DANGER: T 20 busts")
expect Str.contains(view({ ..init(1), scores: [0, 69, 0, 0] }), "C2 is on a finish")
expect {
    bull = play(init(1), "www")
    bull.cursor == 60 and !Str.contains(view(bull), "[a] sector")
    and Str.contains(play(bull, "a").notice, "Bull has no sector") and play(bull, "a").cursor == 60
}
expect Str.contains(update(init(1), 1, "?").notice, "Unknown key") and update(init(1), 1, "?").path == ""
expect Str.contains(play(init(1), "c").notice, "Your throw") and Str.contains(play(init(1), "f").notice, "Fast-forward")
expect Str.contains(play(init(1), "n").notice, "Next match unlocks")
expect {
    setup = play(init(3), "uuvv")
    update(setup, 1, "reset") == setup and update(setup, 1, "r") == setup
}
# Fast-forward stops at a human seat OR the end of the match: a CPU
# checkout during "f" (seed 1 does exactly that) leaves the seat on the
# winning CPU, so seat == 1 is not guaranteed — done with a CPU winner is.
expect {
    cpu_turn = play(init(1), "xxx")
    fast = play(cpu_turn, "f")
    Str.contains(view(cpu_turn), "[f] fast-forward") and (fast.seat == 1 or fast.done)
    and (!fast.done or winner_seat(fast) > fast.humans) and fast.path != cpu_turn.path
    and !cpu(fast) and restore(snapshot(fast)) == fast
}
expect Str.contains(resolve({ ..init(1), scores: [80, 0, 0, 0], baseline: 80 }, 0).notice, "BUST (leaves 1)")
expect Str.contains(resolve({ ..init(1), scores: [90, 0, 0, 0], baseline: 90 }, 40).notice, "BUST (overshoot)")
# Win to completion: checkout, result line, escalating next match.
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41 }
    won = resolve(resolve(start, 0), 20)
    next = update(won, 1, "n")
    won.done and outcome(won) == "p1" and Str.contains(view(won), "YOU WIN")
    and Str.contains(view(won), "[n] next match") and Str.contains(view(won), "Margin:")
    and next.seed == 2 and next.difficulty == 3 and next.humans == 1 and next.path == "" and !next.done
    and update(won, 1, "r").difficulty == 2 and update(won, 1, "r").seed == 1
    and Str.contains(update(won, 1, "x").notice, "Match over")
}
# Lose to completion, both ways: CPU checkout and CPU ahead at time.
expect {
    start = { ..init(1), seat: 4, visit: 32, thrown: 2, scores: [20, 5, 6, 61], baseline: 61 }
    lost = resolve(start, 20)
    next = update(lost, 1, "n")
    lost.done and outcome(lost) == "p4" and Str.contains(view(lost), "CPU P4 WINS")
    and Str.contains(view(lost), "you lose") and next.seed == 2 and next.difficulty == 2 and !next.done
}
expect {
    start = { ..init(1), seat: 4, visit: 32, thrown: 2, scores: [20, 95, 6, 0], baseline: 0 }
    lost = resolve(start, 0)
    lost.done and outcome(lost) == "p2" and Str.contains(view(lost), "CPU P2 WINS")
    and Str.contains(view(lost), "[r] restart")
}
# Legacy B4 snapshots restore byte-for-byte; crafted ones are rejected
# by range checks or exact round-trip equality (prefix, cursor, setup
# digits, invalid human code, CPU code that is not the policy aim).
expect restore("B4100000000031210") == init(3)
expect restore("B4100000000011210101010") == play(init(1), "xxx")
expect restore("XX100000000031210") == init(0) and restore("B4100000000031299") == init(0)
expect restore("B4100000000039210") == init(0) and restore("B4100000000031910") == init(0)
expect restore("B410000000003121099") == init(0)
expect restore("B410000000001121010101011") == init(0)
