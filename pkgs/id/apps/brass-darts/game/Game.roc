# 101 double-out. Record points taken off the start total rather than
# the remaining deficit so the high score always belongs to a leader.
import lib.RocText
import rng.Rng
import kit.Tape
import primitives.Cohort

Model : {
    seed : U64, rng : U64, humans : U64, difficulty : U64, seat : U64,
    scores : List(U64), path : Str, notice : Str, done : Bool,
    cursor : U64, visit : U64, thrown : U64, baseline : U64,
    visit_points : U64, best_visit : U64, busts : U64, autos : U64, level : U64,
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
    cursor: 0, visit: 1, thrown: 0, baseline: 0, visit_points: 0, best_visit: 0, busts: 0, autos: 0, level: 1,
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
        best_visit: if last and !bust and m.seat <= m.humans and visit_total > m.best_visit { visit_total } else { m.best_visit },
        busts: if bust and m.seat <= m.humans { m.busts + 1 } else { m.busts },
        baseline: if change { (List.get(scores, seat - 1) ?? 0) } else { m.baseline },
        cursor: if change { 0 } else { m.cursor },
    }
}

launch : Model, U64 -> Model
launch = |m, aim| {
    draw = Rng.park_miller_sample(m.rng, 100)
    cpu_base = if m.difficulty == 3 { 82 } else if m.difficulty == 2 { 68 } else { 47 }
    cpu_bonus = if m.level > 4 { 9 } else { (m.level - 1) * 3 }
    cpu_accuracy = if cpu_base + cpu_bonus > 90 { 90 } else { cpu_base + cpu_bonus }
    accuracy =
        if cpu(m) { cpu_accuracy }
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

# Restart/next keep the chosen setup. A human win escalates the next
# match one difficulty step (capped at Hard) and one level (CPU aim
# sharpens); a CPU win or draw keeps both, so the challenge can be
# retried -- but never on a seed already seen. Restarting before the
# first throw is a no-op reset of the setup screen; restarting after
# any throw, and every next match, derives a fresh seed from the
# hidden rng state, so memorised drift/CPU sequences cannot be farmed.
rematch : Model, U64, U64, U64 -> Model
rematch = |m, seed, difficulty, level| { ..init(seed), humans: m.humans, difficulty: difficulty, level: level }

derived_seed : Model -> U64
derived_seed = |m| (m.rng + m.visit * 7919 + high(m.scores) * 104729 + m.level * 1299709) % 2147483646

next_difficulty : Model -> U64
next_difficulty = |m|
    if winner_seat(m) >= 1 and winner_seat(m) <= m.humans and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }

next_level : Model -> U64
next_level = |m|
    if winner_seat(m) >= 1 and winner_seat(m) <= m.humans and m.level < 99 { m.level + 1 } else { m.level }

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, key|
    if key == "reset" or key == "r" {
        if m.path == "" { rematch(m, m.seed, m.difficulty, m.level) }
        else { rematch(m, derived_seed(m), m.difficulty, m.level) }
    }
    else if key == "n" and m.done { rematch(m, derived_seed(m), next_difficulty(m), next_level(m)) }
    else if m.done { { ..m, notice: "NOTICE: match over — [n] next match or [r] restart on a fresh seed." } }
    else if key == "tick" { m }
    else if key == "n" { { ..m, notice: "NOTICE: next match unlocks at the end — [r] restarts now." } }
    else if m.path == "" and key == "u" { { ..m, humans: m.humans % 4 + 1 } }
    else if m.path == "" and key == "v" { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if key == "u" or key == "v" { { ..m, notice: "NOTICE: setup locked after the first throw; restart to change humans or difficulty." } }
    else if cpu(m) and key == "f" {
        # Fast-forward every CPU dart until a human seat (or the end).
        # Each dart still goes through "c", so the saved path replays
        # exactly as if C had been pressed dart by dart.
        List.fold(List.repeat("", 12), m, |acc, _v| if cpu(acc) { update(acc, 1, "c") } else { acc })
    }
    else if cpu(m) and key != "c" { { ..m, notice: "NOTICE: CPU P${m.seat.to_str()} to throw — [c] one dart or [f] fast-forward." } }
    else if !cpu(m) and key == "c" { { ..m, notice: "NOTICE: your throw — [x] throws the aim, [b] coach dart." } }
    else if !cpu(m) and key == "f" { { ..m, notice: "NOTICE: fast-forward is for CPU turns; your throw — [x] or [b]." } }
    else if key == "b" and m.autos >= 3 { { ..m, notice: "ERROR: no coach darts left (3 per match) — aim with [a]/[d]/[w]/[s], [x] throws." } }
    else if key == "b" { launch({ ..m, autos: m.autos + 1 }, policy(remaining(m), m.difficulty)) }
    else if key == "c" { launch(m, policy(remaining(m), m.difficulty)) }
    else if key == "x" { launch(m, m.cursor) }
    else if key == "a" or key == "d" or key == "w" or key == "s" {
        aimed = adjust(m.cursor, key)
        if aimed == m.cursor { { ..m, notice: "NOTICE: bull has no sector — [w]/[s] change ring, [x] throws." } }
        else { { ..m, cursor: aimed } }
    }
    else { { ..m, notice: "ERROR: unknown command '${key}' — exact keys only: a d w s x b c f u v n r reset." } }

## The finish, spelled out: the exact double (or bull) that checks out.
## Setup play is the player's own call -- no optimal-aim oracle.
checkout_guide : Model -> Str
checkout_guide = |m| {
    left = remaining(m)
    if m.done { "Match over" }
    else if left == 50 { "Checkout: B 50" }
    else if left <= 40 and left % 2 == 0 { "Checkout: D ${(left / 2).to_str()}" }
    else { "Setup: leave 50 or an even number up to 40, then finish on the double" }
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
    if m.done { "Next: [n] fresh seed at ${level_name(next_difficulty(m))} Lv${next_level(m).to_str()}; [r] fresh seed, same level" }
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

# Match score and S-F grade, from the best human seat: points earned,
# a checkout bonus, a capped winning margin and best-visit credit,
# minus bust and coach-dart penalties. A close loss can still grade
# well; a blowout grades F. Live, the same formula is the projection.
human_best : Model -> U64
human_best = |m| List.fold(seats, 0, |a, p|
    if p <= m.humans and (List.get(m.scores, p - 1) ?? 0) > a { List.get(m.scores, p - 1) ?? 0 } else { a })

match_points : Model -> U64
match_points = |m| {
    winner = winner_seat(m)
    human_won = winner >= 1 and winner <= m.humans
    checkout_bonus = if human_won and high(m.scores) == 101 { 49 } else { 0 }
    runner = high(List.map(seats, |p| if p == winner { 0 } else { List.get(m.scores, p - 1) ?? 0 }))
    margin_raw = if human_won { high(m.scores) - runner } else { 0 }
    margin = if margin_raw > 10 { 10 } else { margin_raw }
    gross = human_best(m) + checkout_bonus + margin + m.best_visit / 10
    penalty = m.busts * 8 + m.autos * 10
    if gross > penalty { gross - penalty } else { 0 }
}

grade_letter : Model -> Str
grade_letter = |m| {
    points_total = match_points(m)
    if !m.done { "-" }
    else if points_total >= 140 { "S" }
    else if points_total >= 115 { "A" }
    else if points_total >= 90 { "B" }
    else if points_total >= 65 { "C" }
    else if points_total >= 40 { "D" }
    else { "F" }
}

score_line : Model -> Str
score_line = |m|
    if m.done { "Score  ${match_points(m).to_str()}   Grade  ${grade_letter(m)}   (busts ${m.busts.to_str()}, coach ${m.autos.to_str()}/3)" }
    else { "Score  ${match_points(m).to_str()} projected   Coach darts  ${(3 - m.autos).to_str()} left" }

# Declared action buttons, re-read from the view text on every paint by
# the default-controls deck / text box / Quake terminal. Only actions
# that work right now are declared: no sector buttons on the bull, no
# setup buttons once play starts, only C/F on a CPU turn, N/R at the end.
buttons : Model -> Str
buttons = |m| {
    setup_seg = if m.path == "" { "[u] humans  [v] difficulty  " } else { "" }
    sector_seg = if m.cursor >= 60 { "" } else { "[a] sector-  [d] sector+  " }
    coach_seg = if m.autos < 3 { "[b] coach (${(3 - m.autos).to_str()} left)  " } else { "" }
    if m.done { "Buttons: [n] next match  [r] restart  [reset] fresh seed" }
    else if cpu(m) { "Buttons: [c] CPU dart  [f] fast-forward  [r] restart" }
    else { "Buttons: ${setup_seg}${sector_seg}[w] ring+  [s] ring-  [x] throw  ${coach_seg}[r] restart" }
}

view : Model -> Str
view = |m| {
    round = (m.visit + 3) / 4
    title = if m.done { "BRASS DARTS  101  Lv${m.level.to_str()}  final" } else { "BRASS DARTS  101  Lv${m.level.to_str()}  ${round.to_str()}/8" }
    goal = "Goal: exactly 101 finishing on a double or bull; else highest after 8 rounds. Bust voids the visit."
    shown = if cpu(m) { policy(remaining(m), m.difficulty) } else { m.cursor }
    aim = if m.done { "Final points" } else { "Aim  ${label(shown)}" }
    left =
        if m.done { "Best visit  ${m.best_visit.to_str()}" }
        else { "Left  ${remaining(m).to_str()}   Darts  ${(3 - m.thrown).to_str()}   Best visit  ${m.best_visit.to_str()}" }
    guide = if m.done { result_line(m) } else { checkout_guide(m) }
    "${title}\n${goal}\n${standings(m)}\n${aim}\n${left}\n${guide}\n${pace_line(m)}\n${danger_line(m)}\n${score_line(m)}\n${m.notice}\n${buttons(m)}\n${settings(m)}"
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
    else if m.path == "" { "U humans ${m.humans.to_str()}  V ${level}  B coach" }
    else { "P${m.seat.to_str()} to play  /  B coach" }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    phase = outcome(m)
    score = high(m.scores).to_str()
    automatic = if cpu(m) { "true" } else { "false" }
    summary = "Brass Darts ${phase}, ${standings(m)}"
    result = "{\"app_id\":\"brass-darts\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${phase}\",\"summary\":\"${summary}\"}"
    totals = "\"p1\":${(List.get(m.scores, 0) ?? 0).to_str()},\"p2\":${(List.get(m.scores, 1) ?? 0).to_str()},\"p3\":${(List.get(m.scores, 2) ?? 0).to_str()},\"p4\":${(List.get(m.scores, 3) ?? 0).to_str()}"
    "{${totals},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${automatic},\"score\":${score},\"points\":${match_points(m).to_str()},\"grade\":\"${grade_letter(m)}\",\"level\":${m.level.to_str()},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |acc, b| update(acc, 1, b))

# Recompute scores and secret information from the initial seed. Reject
# noncanonical, invalid or trailing actions by exact round-trip equality.
# Legacy B4 core, byte-identical while no coach dart is spent and the
# level is 1. Otherwise an additive A<autos>L<100+level> suffix carries
# the two fields replay cannot recompute (a coach aim is indistinguish-
# able from the same manual aim; level changes CPU accuracy on replay).
snapshot : Model -> Str
snapshot = |m| {
    seed = m.seed + 10000000000
    core = "B4${seed.to_str()}${m.humans.to_str()}${m.difficulty.to_str()}${(10 + m.cursor).to_str()}${m.path}"
    if m.autos == 0 and m.level == 1 { core }
    else { "${core}A${m.autos.to_str()}L${(100 + m.level).to_str()}" }
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 17 or n > 215 { init(0) }
    else {
        has_suffix = n >= 23 and (List.get(bytes, n - 6) ?? 0) == 65 and (List.get(bytes, n - 4) ?? 0) == 76
        core_len = if has_suffix { n - 6 } else { n }
        saved_autos = if has_suffix { number(bytes, n - 5, 1) } else { 0 }
        level_code = if has_suffix { number(bytes, n - 3, 3) } else { 101 }
        seed = number(bytes, 2, 11)
        humans = number(bytes, 13, 1)
        difficulty = number(bytes, 14, 1)
        if core_len < 17 or core_len > 209 or core_len % 2 == 0 or saved_autos > 3 or level_code < 101 or level_code > 199
            or seed < 10000000000 or humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            start = init(seed - 10000000000)
            ready = { ..start, humans: humans, difficulty: difficulty, autos: saved_autos, level: level_code - 100 }
            base = ready
            steps = List.map_with_index(List.repeat("", (core_len - 17) / 2), |_v, i| i)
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
    and Str.contains(denied.notice, "your throw")
}
expect play(init(3), "uuvv").humans == 3 and play(init(3), "uuvv").difficulty == 1
expect restore(snapshot(play(init(3), "uuvv"))) == play(init(3), "uuvv")
expect restore("bad") == init(0) and restore("XK1000000000012") == init(0)
expect update(init(10), 1, "tick") == init(10)
expect layout(init(4), 320, 480) == view(init(4)) and Str.starts_with(wants(init(4)), "{")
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
    and Str.contains(locked.notice, "setup locked")
}
expect {
    next = play(init(1), "xxx")
    denied = play(next, "wxdab")
    next.seat == 2 and cpu(next) and denied.path == next.path and denied.scores == next.scores
    and Str.contains(denied.notice, "CPU P2 to throw") and restore(snapshot(next)) == next
}
finish = List.fold(List.repeat("", 96), play(init(2147483645), "v"), |m, _v| if m.done { m } else { update(m, 1, if cpu(m) { "c" } else { "x" }) })
expect finish.done and !cpu(finish) and high(finish.scores) <= 101
expect {
    denied = play(finish, "wxsdcvb")
    denied.done and denied.scores == finish.scores and denied.path == finish.path
    and Str.contains(denied.notice, "match over")
    and update(finish, 1, "reset").difficulty == 3 and update(finish, 1, "reset").path == ""
    and !update(finish, 1, "reset").done and update(finish, 1, "reset").seed != 2147483645
    and update(finish, 1, "r") == update(finish, 1, "reset")
    and update(finish, 1, "n").seed != 2147483645 and update(finish, 1, "n").difficulty == 3
    and !update(finish, 1, "n").done and update(finish, 1, "n").path == ""
}
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}11") == init(0)
expect Str.contains(records(finish), "brass-darts") and Str.contains(view(finish), "Final points")
# Checkout guidance, visit scoring and the big-visit cheer.
expect checkout_guide({ ..init(1), scores: [61, 0, 0, 0] }) == "Checkout: D 20"
expect checkout_guide({ ..init(1), scores: [51, 0, 0, 0] }) == "Checkout: B 50"
expect Str.contains(checkout_guide(init(1)), "Setup: leave 50") and !Str.contains(checkout_guide(init(1)), "aim T")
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
    and Str.contains(play(bull, "a").notice, "bull has no sector") and play(bull, "a").cursor == 60
}
expect Str.contains(update(init(1), 1, "?").notice, "ERROR: unknown command") and update(init(1), 1, "?").path == ""
expect Str.contains(play(init(1), "c").notice, "your throw") and Str.contains(play(init(1), "f").notice, "fast-forward")
expect Str.contains(play(init(1), "n").notice, "next match unlocks")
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
# The fixture carries the path launch would have recorded (aims 0, 20):
# resolve alone leaves path == "", and "r" on an empty path is the
# setup-screen no-op reset that deliberately keeps the seed, so a
# pathless won state can never restart onto a fresh seed.
# Split one conjunct per expect so a failure names its own cause.
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    won.done
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    outcome(won) == "p1"
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    Str.contains(view(won), "YOU WIN")
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    Str.contains(view(won), "[n] next match")
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    Str.contains(view(won), "Margin:")
}
# derived_seed: rng 2 + visit 1*7919 + high 101*104729 + level 1*1299709.
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "n").seed == 11885259
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "n").difficulty == 3
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "n").level == 2
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "n").humans == 1
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "n").path == ""
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    !update(won, 1, "n").done
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "r").difficulty == 2
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "r").level == 1
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    update(won, 1, "r").seed == 11885259
}
# match_points: best 101 + checkout 49 + margin capped 10 + best_visit 60/10.
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    match_points(won) == 166
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    grade_letter(won) == "S"
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    Str.contains(view(won), "Grade  S")
}
expect {
    start = { ..init(1), scores: [41, 0, 0, 0], baseline: 41, path: "1030" }
    won = resolve(resolve(start, 0), 20)
    Str.contains(update(won, 1, "x").notice, "match over")
}
# Lose to completion, both ways: CPU checkout and CPU ahead at time.
expect {
    start = { ..init(1), seat: 4, visit: 32, thrown: 2, scores: [20, 5, 6, 61], baseline: 61 }
    lost = resolve(start, 20)
    next = update(lost, 1, "n")
    lost.done and outcome(lost) == "p4" and Str.contains(view(lost), "CPU P4 WINS")
    and Str.contains(view(lost), "you lose") and next.seed != 1 and next.difficulty == 2 and next.level == 1 and !next.done
    and grade_letter(lost) == "F"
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

# Junk / extra-arg / capitalised input: loud ERROR, zero state change
# (notice aside), and "reset now" must not restart.
expect {
    aimed = play(init(1), "d")
    junk = update(aimed, 1, "x junk")
    caps = update(aimed, 1, "X")
    empty = update(aimed, 1, "")
    thrown = play(init(1), "x")
    fake_reset = update(thrown, 1, "reset now")
    Str.contains(junk.notice, "ERROR: unknown command") and junk.path == aimed.path
    and junk.scores == aimed.scores and junk.cursor == aimed.cursor and junk.rng == aimed.rng
    and caps.path == "" and caps.cursor == aimed.cursor and empty.path == ""
    and Str.contains(fake_reset.notice, "ERROR") and fake_reset.path == thrown.path
    and fake_reset.scores == thrown.scores and fake_reset.seed == thrown.seed
}
# Coach darts: capped at 3, counted in the snapshot suffix, exhausted
# is a loud ERROR with no throw, and the button row drops [b].
expect {
    coached = play(init(1), "b")
    spent = { ..init(1), autos: 3 }
    denied_coach = update(spent, 1, "b")
    coached.autos == 1 and Str.ends_with(snapshot(coached), "A1L101")
    and restore(snapshot(coached)) == coached
    and Str.contains(denied_coach.notice, "ERROR: no coach darts left")
    and denied_coach.path == "" and denied_coach.autos == 3
    and !Str.contains(view(spent), "[b] coach") and Str.contains(view(init(1)), "[b] coach (3 left)")
    and Str.contains(view(init(1)), "Coach darts  3 left")
}
# Snapshot suffix forgery: out-of-range autos/level and the
# noncanonical zero suffix are rejected; a level-2 state round-trips.
expect restore("B4100000000011210A9L101") == init(0)
expect restore("B4100000000011210A1L100") == init(0)
expect restore("B4100000000011210A0L101") == init(0)
expect restore(snapshot({ ..init(1), level: 2 })) == { ..init(1), level: 2 }
    and Str.ends_with(snapshot({ ..init(1), level: 2 }), "A0L102")
# Restart after throws cannot replay a memorised seed: the fresh seed
# is derived from hidden state (hand-traced: 100 + 2*7919 + 30*104729
# + 3*1299709 = 7056935), setup/level survive, penalties reset.
expect {
    mid = { ..init(5), path: "101010", rng: 100, visit: 2, scores: [30, 0, 0, 0], autos: 2, busts: 1, level: 3, difficulty: 3, humans: 2 }
    fresh = update(mid, 1, "r")
    fresh.seed == 7056935 and fresh.path == "" and fresh.autos == 0 and fresh.busts == 0
    and fresh.level == 3 and fresh.difficulty == 3 and fresh.humans == 2 and !fresh.done
}
# Grade ladder, hand-traced from the scoring formula, incl. a close
# loss grading B and coach/bust penalties pulling an A down to C.
expect match_points({ ..init(1), done: Bool.True, scores: [100, 90, 0, 0], best_visit: 60 }) == 116
    and grade_letter({ ..init(1), done: Bool.True, scores: [100, 90, 0, 0], best_visit: 60 }) == "A"
expect match_points({ ..init(1), done: Bool.True, scores: [95, 101, 0, 0], best_visit: 60 }) == 101
    and grade_letter({ ..init(1), done: Bool.True, scores: [95, 101, 0, 0], best_visit: 60 }) == "B"
expect grade_letter({ ..init(1), done: Bool.True, scores: [70, 101, 0, 0] }) == "C"
    and grade_letter({ ..init(1), done: Bool.True, scores: [45, 101, 0, 0] }) == "D"
    and match_points({ ..init(1), done: Bool.True, scores: [10, 101, 0, 0], best_visit: 20 }) == 12
    and grade_letter({ ..init(1), done: Bool.True, scores: [10, 101, 0, 0], best_visit: 20 }) == "F"
expect match_points({ ..init(1), done: Bool.True, scores: [100, 90, 0, 0], best_visit: 60, autos: 3, busts: 1 }) == 78
    and grade_letter({ ..init(1), done: Bool.True, scores: [100, 90, 0, 0], best_visit: 60, autos: 3, busts: 1 }) == "C"
    and grade_letter(init(1)) == "-" and Str.contains(records(init(1)), "\"grade\":\"-\"")
# Busts and best visit are the human seats' own: CPU busts/big visits
# neither penalise nor pad the human score.
expect {
    human_bust = resolve({ ..init(1), scores: [90, 0, 0, 0], baseline: 90 }, 40)
    cpu_bust = resolve({ ..init(1), seat: 2, scores: [0, 90, 0, 0], baseline: 90 }, 40)
    cpu_big = resolve({ ..init(1), seat: 2, thrown: 2, visit_points: 40, scores: [0, 40, 0, 0], baseline: 0 }, 0)
    human_bust.busts == 1 and cpu_bust.busts == 0 and cpu_big.best_visit == 0
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
