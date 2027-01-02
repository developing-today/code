import lib.RocNum
import lib.RocJson
import lib.Screen
import primitives.Cohort

# Cloud Cobbler: cross twelve two-lane skies with dissolving bridges.
# Movement actions advance one deterministic tick; hint/forfeit do not.
# A stitch stores its absolute expiry tick so saving near expiry cannot
# extend its lifetime.

Model : {
    stage : U64,
    stars : U64,
    lane : U64,
    gold : U64,
    picked : Bool,
    bridge : U64,
    path : Str,
    player_x : U64,
    tick : U64,
    stitch_active : Bool,
    stitch_expires_at : U64,
    phase : Str,
    outcome : Str,
    banked : U64,
    journey : U64,
    storm : U64,
    notice : Str,
    debt : U64,
    losses : U64,
    attempts : U64,
    relief : U64,
    difficulty : Str,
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

stitch_lifetime : U64
stitch_lifetime = 4

initial : Model
initial = {
    stage: 1,
    stars: 0,
    lane: 0,
    gold: 0,
    picked: Bool.False,
    bridge: 3,
    path: "",
    player_x: 2,
    tick: 0,
    stitch_active: Bool.False,
    stitch_expires_at: 0,
    phase: "crossing",
    outcome: "ready",
    banked: 0,
    journey: 1,
    storm: 0,
    notice: "",
    debt: 0,
    losses: 0,
    attempts: 0,
    relief: 0,
    difficulty: "normal",
}

# The seed sets the storm phase: lightning lands on ticks where
# (tick + storm) % 3 == 0. Seed 0 is the classic forecast, so the idle
# model and its legacy snapshot stay byte-identical.
init : U64 -> Model
init = |seed| { ..initial, storm: seed % 3 }

# Both lanes share a start and perch. A switch costs one tick and stays
# in the same column. Thunder strikes on every third tick.
Sky : { name : Str, top : Str, bottom : Str, par : U64 }

sky : U64 -> Sky
sky = |n|
    if n == 1 {
        { name: "First stitch", top: "---~-P", bottom: "-----P", par: 4 }
    } else if n == 2 {
        { name: "Twin terraces", top: "---~--~~P", bottom: "---*--*-P", par: 7 }
    } else if n == 3 {
        { name: "High orchard", top: "---*-#--*P", bottom: "----*--#-P", par: 9 }
    } else if n == 4 {
        { name: "Thread falls", top: "---~-*~-*P", bottom: "---~-#--#P", par: 9 }
    } else if n == 5 {
        { name: "Storm bells", top: "-----!-*-P", bottom: "----#--#-P", par: 8 }
    } else if n == 6 {
        { name: "Copper sails", top: "---*--#~~-*P", bottom: "---#--*-!-#P", par: 12 }
    } else if n == 7 {
        { name: "The narrows", top: "---~--*#-~-!P", bottom: "---*-#--*#--P", par: 17 }
    } else if n == 8 {
        { name: "Wind chimes", top: "---!-*#--!#-P", bottom: "---#-!*~--*-P", par: 15 }
    } else if n == 9 {
        { name: "Gilded reef", top: "---*~-#--*~!-P", bottom: "---#--!*-#--*P", par: 18 }
    } else if n == 10 {
        { name: "Forked sky", top: "---!-*#~--*#-P", bottom: "---#--*-!#--*P", par: 19 }
    } else if n == 11 {
        { name: "Night shuttle", top: "---~*-!#-*#-~-P", bottom: "---!#--*-!-*#-P", par: 21 }
    } else {
        { name: "Crown of dawn", top: "---!*--#-~*-!#-P", bottom: "---#~-*!--#-~*-P", par: 23 }
    }

finish : U64 -> U64
finish = |stage| Str.count_utf8_bytes(sky(stage).top) - 1

cell : U64, U64, U64 -> U8
cell = |stage, lane, x| {
    course = sky(stage)
    row = if lane == 0 { course.top } else { course.bottom }
    match List.get(Str.to_utf8(row), x) {
        Ok(byte) => byte
        Err(_) => 35
    }
}

gems : U64 -> U64
gems = |stage| {
    course = sky(stage)
    List.len(List.keep_if(Str.to_utf8(Str.concat(course.top, course.bottom)), |c| c == 42))
}

# Later journeys escalate: par tightens and nightfall comes sooner.
# A priced reset after a fall or forfeit eases this sky instead (relief:
# par +1 and nightfall +4 per step, capped at 2), but an eased sky can
# never earn its third star, so deliberately falling cannot farm medals.
effective_par : Model -> U64
effective_par = |m| {
    par = sky(m.stage).par
    penalty = if par > 6 and m.journey > 1 { RocNum.min_u64(2 * (m.journey - 1), par - 6) } else { 0 }
    par - penalty + m.relief
}

nightfall_limit : Model -> U64
nightfall_limit = |m| (if m.journey > 1 { 48 - RocNum.min_u64(4 * (m.journey - 1), 16) } else { 48 }) + 4 * m.relief

stage_earnings : Model -> U64
stage_earnings = |m| medals(m) * 100 + m.gold * 25 + if m.phase == "complete" { 50 } else { 0 }

# Banked earnings survive `next`, so the score never drops when a sky is
# banked; retrying a sky only forfeits that sky's unbanked earnings.
# Hint/undo/reset debt is subtracted (floored at zero for display, but the
# debt itself is kept, so it also eats into future earnings).
points : Model -> U64
points = |m| {
    gross = m.banked + stage_earnings(m)
    if m.debt >= gross { 0 } else { gross - m.debt }
}

medals : Model -> U64
medals = |m| {
    base =
        if m.phase != "complete" { 0 }
        else if m.gold == gems(m.stage) and m.tick <= effective_par(m) { 3 }
        else if m.gold == gems(m.stage) or m.tick <= effective_par(m) { 2 }
        else { 1 }
    if m.relief > 0 { RocNum.min_u64(base, 2) } else { base }
}

# A finished journey banks at least 12 stars (one per perch), so the old
# C>=12 / D-else bands made D unreachable and F impossible. These bands
# span the reachable 12..36 range: every grade can really be earned.
grade : Model -> Str
grade = |m|
    if m.stage != 12 or m.phase != "complete" { "" }
    else if m.stars + medals(m) >= 33 { "S" }
    else if m.stars + medals(m) >= 27 { "A" }
    else if m.stars + medals(m) >= 22 { "B" }
    else if m.stars + medals(m) >= 17 { "C" }
    else if m.stars + medals(m) >= 14 { "D" }
    else { "F" }

begin : U64, U64 -> Model
begin = |stage, stars| { ..initial, stage, stars, banked: stars * 100 }

# Retry / advance / undo preserve the setup: banked score, journey, storm
# phase and the debt/loss ledger are never dropped by a reset, so none of
# them can be laundered by resetting, quitting or restoring.
begin_from : Model, U64, U64 -> Model
begin_from = |m, stage, stars| {
    ..initial,
    stage,
    stars,
    banked: m.banked,
    journey: m.journey,
    storm: m.storm,
    debt: m.debt,
    losses: m.losses,
    attempts: m.attempts,
    relief: m.relief,
}

# Ledger fields saturate instead of growing past their snapshot bounds,
# so a long session can never produce a save its own restore rejects.
add_capped : U64, U64, U64 -> U64
add_capped = |value, amount, cap| RocNum.min_u64(value + amount, cap)

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, pid, ev|
    if pid == 0 { model } else { command(model, ev) }

# Exact tokens only (case-insensitive, surrounding whitespace trimmed).
# The Buttons row prints the verbatim tokens that fire; anything else --
# bracketed labels like "[east]", punctuation junk like "east!" or
# "e-a-s-t", multi-word phrases -- is an ERROR with no game-state change.
# Single-letter and one-word aliases remain for the terminal.
normalize : Str -> Str
normalize = |text| {
    bytes = List.map(Str.to_utf8(text), |c| if c >= 65 and c <= 90 { c + 32 } else { c })
    match Str.from_utf8(bytes) {
        Ok(clean) => clean
        Err(_) => ""
    }
}

decode_action : Str -> Str
decode_action = |text| {
    trimmed = Str.trim(text)
    word = if Str.starts_with(trimmed, "{") {
        match RocJson.decode(trimmed) {
            Err(_) => ""
            Ok(cmd) => normalize(RocJson.get_string_or(cmd, "kind", ""))
        }
    } else {
        normalize(trimmed)
    }
    if word == "stitch" or word == "s" or word == "bridge" or word == "sew" {
        "stitch"
    } else if word == "east" or word == "d" or word == "right" or word == "forward" or word == "arrowright" {
        "east"
    } else if word == "wait" or word == "w" or word == "hold" or word == "." {
        "wait"
    } else if word == "shift" or word == "a" or word == "switch" or word == "lane" or word == "up" or word == "down" or word == "arrowup" or word == "arrowdown" {
        "shift"
    } else if word == "undo" or word == "u" or word == "back" {
        "undo"
    } else if word == "next" or word == "n" or word == "enter" or word == "continue" {
        "next"
    } else if word == "reset" or word == "r" or word == "retry" or word == "restart" or word == "rematch" {
        "reset"
    } else if word == "hint" or word == "h" {
        "hint"
    } else if word == "forfeit" or word == "quit" or word == "exit" or word == "giveup" {
        "forfeit"
    } else {
        ""
    }
}

# A rejection never advances the tick, never touches the tape, score or
# ledger; it only sets an ERROR notice the view, records and stdio host
# surface verbatim.
reject : Model, Str -> Model
reject = |m, code| { ..m, notice: code }

# A hint is local, factual advice about the tile east and the other lane
# -- never a solution tape -- and every hint costs 25 debt, including a
# repeat of the same hint.
hint_code : Model -> Str
hint_code = |m| {
    east_cell = cell(m.stage, m.lane, m.player_x + 1)
    other_cell = if m.stage > 1 { cell(m.stage, 1 - m.lane, m.player_x) } else { 45 }
    thunder_next = (m.tick + 1 + m.storm) % 3 == 0
    if east_cell == 126 and !(m.stitch_active and m.bridge == m.player_x + 1 and m.tick + 1 < m.stitch_expires_at) {
        # Includes a bridge that dissolves on the crossing tick itself.
        "hint-stitch"
    } else if east_cell == 35 {
        "hint-wall"
    } else if east_cell == 33 and thunder_next {
        "hint-thunder"
    } else if east_cell == 80 {
        "hint-perch"
    } else if east_cell == 42 {
        "hint-gem-east"
    } else if other_cell == 42 and !m.picked {
        "hint-gem-shift"
    } else {
        "hint-east"
    }
}

# Resetting a fresh sky is free (it only clears a notice). Resetting an
# attempt in progress is a priced forfeit/loss: 25 debt (50 after the
# perch, where retrying is star farming), the storm phase advances so a
# memorised tape cannot simply be replayed, and a fall/forfeit eases the
# retry (relief) while capping that sky at two stars.
reset_sky : Model -> Model
reset_sky = |m|
    if m.tick == 0 and m.phase == "crossing" {
        begin_from(m, m.stage, m.stars)
    } else {
        cost = if m.phase == "complete" { 50 } else { 25 }
        losses =
            if m.phase == "complete" or m.outcome == "forfeit" { m.losses }
            else { add_capped(m.losses, 1, 999) }
        relief = if m.phase == "complete" { m.relief } else { RocNum.min_u64(m.relief + 1, 2) }
        {
            ..begin_from(m, m.stage, m.stars),
            debt: add_capped(m.debt, cost, 9999),
            attempts: add_capped(m.attempts, 1, 999),
            losses,
            relief,
            storm: (m.storm + 1) % 3,
        }
    }

command : Model, Str -> Model
command = |m, text| {
    act = decode_action(text)
    if act == "" {
        reject(m, "notice-unknown")
    } else if act == "reset" {
        reset_sky(m)
    } else if act == "next" and m.phase == "complete" and m.stage < 12 {
        # Relief is per-sky easing; debt and the loss ledger carry on.
        { ..begin_from(m, m.stage + 1, m.stars + medals(m)), banked: add_capped(m.banked, stage_earnings(m), 534600), relief: 0 }
    } else if act == "next" and m.phase == "complete" {
        # Journey complete: rematch as a harder journey. Stars restart so
        # they cannot be farmed past 36; banked score, debt and storm
        # carry over. Journey and banked saturate at their snapshot
        # bounds (99 / 5400*99) so a save never rejects itself.
        { ..begin_from(m, 1, 0), banked: add_capped(m.banked, stage_earnings(m), 534600), journey: RocNum.min_u64(m.journey + 1, 99), relief: 0 }
    } else if act == "next" {
        reject(m, "notice-next-early")
    } else if act == "undo" and m.path != "" and m.tick > 0 {
        # Undo rewinds the tape but is priced: 25 debt per rewind, kept
        # through reset/quit/restore, so perfecting a sky is never free.
        replay_full({ ..begin_from(m, m.stage, m.stars), debt: add_capped(m.debt, 25, 9999) }, m.path, m.tick - 1)
    } else if act == "undo" {
        reject(m, "notice-undo-empty")
    } else if act == "hint" and m.phase == "crossing" {
        { ..m, debt: add_capped(m.debt, 25, 9999), notice: hint_code(m) }
    } else if act == "forfeit" and m.phase == "crossing" and m.tick > 0 {
        # Quitting mid-sky is recorded as a loss immediately; the reset
        # that follows eases the retry without counting the loss twice.
        { ..m, phase: "fallen", outcome: "forfeit", losses: add_capped(m.losses, 1, 999), notice: "" }
    } else if act == "forfeit" and m.phase == "crossing" {
        reject(m, "notice-forfeit-early")
    } else if m.phase != "crossing" {
        reject(m, "notice-finished")
    } else if act == "east" {
        logged(m, move_east(m), "e")
    } else if act == "stitch" {
        logged(m, stitch(m), "s")
    } else if act == "wait" {
        logged(m, advance(m), "w")
    } else if act == "shift" and m.stage > 1 {
        logged(m, landing(m, m.player_x, 1 - m.lane), "a")
    } else {
        reject(m, "notice-shift-stage1")
    }
}

logged : Model, Model, Str -> Model
logged = |old, next, symbol| {
    # A legacy save starts partway through the first sky. Keep its
    # original absolute-tick format until the player retries or advances.
    path = if old.tick == 0 or old.path != "" { Str.concat(old.path, symbol) } else { "" }
    if next.tick >= nightfall_limit(next) and next.phase == "crossing" {
        { ..next, path, phase: "fallen", outcome: "nightfall", notice: "" }
    } else {
        { ..next, path, notice: "" }
    }
}

replay : U64, U64, Str, U64 -> Model
replay = |stage, stars, path, limit| replay_full(begin(stage, stars), path, limit)

replay_full : Model, Str, U64 -> Model
replay_full = |template, path, limit|
    List.fold(Str.to_utf8(path), template, |m, key|
        if m.tick >= limit { m }
        else if key == 101 { command(m, "east") }
        else if key == 115 { command(m, "stitch") }
        else if key == 119 { command(m, "wait") }
        else if key == 97 { command(m, "shift") }
        else { m }
    )

play_path : Model, Str -> Model
play_path = |start, path|
    List.fold(Str.to_utf8(path), start, |m, key|
        if key == 101 { command(m, "east") }
        else if key == 115 { command(m, "stitch") }
        else if key == 119 { command(m, "wait") }
        else if key == 97 { command(m, "shift") }
        else { m }
    )

stitch : Model -> Model
stitch = |m|
    if m.stage != 1 and cell(m.stage, m.lane, m.player_x + 1) != 126 {
        advance_with(m, "no-gap", m.stitch_expires_at)
    } else if m.stitch_active and m.bridge == m.player_x + 1 {
        advance_with(m, "stitch-already-laid", m.stitch_expires_at)
    } else {
        next_tick = m.tick + 1
        {
            ..m,
            tick: next_tick,
            bridge: if m.stage == 1 { 3 } else { m.player_x + 1 },
            stitch_active: Bool.True,
            stitch_expires_at: next_tick + stitch_lifetime,
            outcome: "stitched",
        }
    }

move_east : Model -> Model
move_east = |m| landing(m, m.player_x + 1, m.lane)

landing : Model, U64, U64 -> Model
landing = |m, x, lane| {
    next = advance(m)
    target = cell(m.stage, lane, x)
    shifting = lane != m.lane
    if target == 35 {
        { ..next, outcome: "stone-wall" }
    } else if target == 126 and (shifting or !next.stitch_active or m.bridge != x) {
        { ..next, phase: "fallen", outcome: "fell-through-gap" }
    } else if target == 33 and (next.tick + m.storm) % 3 == 0 {
        { ..next, phase: "fallen", outcome: "lightning" }
    } else if x == finish(m.stage) {
        { ..next, player_x: x, phase: "complete", outcome: "reached-perch" }
    } else {
        collect = target == 42 and !(shifting and m.picked)
        {
            ..next,
            player_x: x,
            lane,
            picked: collect or (shifting and m.picked),
            gold: if collect { m.gold + 1 } else { m.gold },
            stitch_active: next.stitch_active and !shifting,
            outcome: if collect { "sunstone" } else if shifting { "changed-lane" } else { "moved-east" },
        }
    }
}

advance : Model -> Model
advance = |model| advance_with(model, "waited", model.stitch_expires_at)

advance_with : Model, Str, U64 -> Model
advance_with = |model, outcome, expiry| {
    next_tick = model.tick + 1
    still_active = model.stitch_active and next_tick < expiry
    {
        ..model,
        tick: next_tick,
        stitch_active: still_active,
        outcome: if model.stitch_active and !still_active { "stitch-expired" } else { outcome },
    }
}

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

outcome_text : Model -> Str
outcome_text = |m|
    if m.notice == "notice-unknown" { "ERROR: Unknown command. Use a button below." }
    else if m.notice == "notice-next-early" { "ERROR: Reach the perch before next." }
    else if m.notice == "notice-undo-empty" { "ERROR: Nothing to undo yet." }
    else if m.notice == "notice-shift-stage1" { "ERROR: One lane only on sky 1: stitch, then east." }
    else if m.notice == "notice-forfeit-early" { "ERROR: Nothing to forfeit yet." }
    else if m.notice == "notice-finished" and m.phase == "complete" { "ERROR: Sky complete: next, undo or reset." }
    else if m.notice == "notice-finished" { "ERROR: You fell: undo or reset." }
    else if m.notice == "hint-stitch" { "Hint: gap east with no bridge - stitch, then cross. (-25 debt)" }
    else if m.notice == "hint-wall" { "Hint: wall east - check the other lane first. (-25 debt)" }
    else if m.notice == "hint-thunder" { "Hint: storm east strikes next tick - wait. (-25 debt)" }
    else if m.notice == "hint-perch" { "Hint: the perch is east. (-25 debt)" }
    else if m.notice == "hint-gem-east" { "Hint: sunstone east - collect it. (-25 debt)" }
    else if m.notice == "hint-gem-shift" { "Hint: sunstone in the other lane here - shift. (-25 debt)" }
    else if m.notice == "hint-east" { "Hint: east looks safe this tick. (-25 debt)" }
    else if m.phase == "complete" and m.stage == 12 { "Journey complete! Grade ${grade(m)}. Next starts a harder journey." }
    else if m.phase == "complete" and m.relief > 0 { "Reached the perch! Eased sky: capped at 2 stars. Next or reset." }
    else if m.phase == "complete" { "Reached the perch! Next, or reset (50 debt) to retry for stars." }
    else if m.phase == "fallen" and m.outcome == "forfeit" { "Forfeited: loss recorded. Undo, or reset to retry eased." }
    else if m.phase == "fallen" and m.outcome == "nightfall" { "Night fell. Undo or reset." }
    else if m.phase == "fallen" and m.outcome == "lightning" { "Lightning struck! Undo or reset." }
    else if m.phase == "fallen" { "Fell through a gap! Undo or reset." }
    else if m.outcome == "stone-wall" { "Stone wall: that way is blocked." }
    else if m.outcome == "no-gap" { "No gap east to stitch." }
    else if m.outcome == "stitch-already-laid" { "Bridge already laid there." }
    else if m.outcome == "stitch-expired" { "Your bridge dissolved." }
    else if m.outcome == "stitched" { "Bridge stitched. Cross before tick ${m.stitch_expires_at.to_str()}." }
    else if m.outcome == "sunstone" { "Sunstone collected." }
    else if m.outcome == "changed-lane" { "Changed lane." }
    else if m.stitch_active { "Bridge expires at tick ${m.stitch_expires_at.to_str()}." }
    else if m.stage == 1 { "Stitch a bridge across the gap (~), then go east." }
    else { "Cross to P. Collect every * and beat par for 3 stars." }

# State-aware deck: every listed token is a live command right now,
# printed verbatim with no brackets or decoration, so the default-controls
# deck, the text box and the terminal all send exactly what fires.
# Undo appears only with a tape to rewind; forfeit only once an attempt
# is under way; hint only while crossing.
buttons : Model -> Str
buttons = |m|
    if m.phase == "complete" {
        if m.path != "" { "Buttons: next undo reset" } else { "Buttons: next reset" }
    } else if m.phase == "fallen" {
        if m.path != "" { "Buttons: undo reset" } else { "Buttons: reset" }
    } else if m.stage == 1 {
        if m.path != "" { "Buttons: stitch east wait hint undo forfeit reset" }
        else { "Buttons: stitch east wait hint reset" }
    } else if m.path != "" {
        "Buttons: stitch east shift wait hint undo forfeit reset"
    } else {
        "Buttons: stitch east shift wait hint reset"
    }

view : Model -> Str
view = |m| {
    course = sky(m.stage)
    frame = Screen.boxed(Screen.new(72, 12), 0, 0, 72, 12, "cloud-cobbler")
    title = "Sky ${m.stage.to_str()}/12: ${course.name}  Journey ${m.journey.to_str()}"
    headline = Screen.put_text(frame, 2, 1, title, plain)
    goal =
        if m.relief > 0 { "GOAL: Reach P; eased attempt (relief ${m.relief.to_str()}) caps this sky at 2 stars." }
        else { "GOAL: Reach P; collect every * and finish by par ${effective_par(m).to_str()} for 3 stars." }
    with_goal = Screen.put_text(headline, 2, 2, goal, plain)
    strike_at = (3 - m.storm) % 3
    danger = "DANGER: ~ needs a stitch; ! strikes when tick%3=${strike_at.to_str()}; night at tick ${nightfall_limit(m).to_str()}."
    with_danger = Screen.put_text(with_goal, 2, 3, danger, plain)
    upper = Screen.put_text(with_danger, 2, 4, lane_line(m, 0), plain)
    board = if m.stage == 1 { upper } else { Screen.put_text(upper, 2, 5, lane_line(m, 1), plain) }
    tally = m.stars + medals(m)
    weather = if (m.tick + 1 + m.storm) % 3 == 0 { "Thunder next!" } else { "Clear" }
    status = "Tick ${m.tick.to_str()}/${effective_par(m).to_str()}  ${weather}  Losses ${m.losses.to_str()}  Attempts ${m.attempts.to_str()}"
    grade_text = if grade(m) == "" { "-" } else { grade(m) }
    prizes = "SCORE: ${points(m).to_str()}  Stars ${tally.to_str()}/36  Gems ${m.gold.to_str()}/${gems(m.stage).to_str()}  GRADE: ${grade_text}  Debt ${m.debt.to_str()}"
    with_status = Screen.put_text(board, 2, 6, status, plain)
    with_prizes = Screen.put_text(with_status, 2, 7, prizes, plain)
    with_hint = Screen.put_text(with_prizes, 2, 8, outcome_text(m), plain)
    with_buttons = Screen.put_text(with_hint, 2, 9, buttons(m), plain)
    Screen.render_json(Screen.put_text(with_buttons, 2, 10, "@ you  P perch  ~ gap  = bridge  * sunstone  # wall  ! storm", plain))
}

lane_line : Model, U64 -> Str
lane_line = |m, lane|
    Str.join_with(List.map(List.keep_if([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |x| x <= finish(m.stage)), |x|
        if x == m.player_x and lane == m.lane { "@" }
        else if m.stitch_active and m.bridge == x and lane == m.lane { "=" }
        else {
            c = cell(m.stage, lane, x)
            if c == 35 { "#" }
            else if c == 126 { "~" }
            else if c == 42 and x >= m.player_x and !(x == m.player_x and m.picked) { "*" }
            else if c == 33 { "!" }
            else if c == 80 { "P" }
            else { "-" }
        }
    ), " ")

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_summary : Model -> Str
result_summary = |model|
    if model.phase == "complete" {
        "Cloud Cobbler crossed the gap at tick ${model.tick.to_str()}"
    } else if model.phase == "fallen" {
        "Cloud Cobbler fell at tick ${model.tick.to_str()}"
    } else {
        "Cloud Cobbler is at tile ${model.player_x.to_str()} on tick ${model.tick.to_str()}"
    }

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
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "stage", value: RocJson.Number(model.stage.to_str()) },
        { key: "stage_name", value: RocJson.String(sky(model.stage).name) },
        { key: "top", value: RocJson.String(sky(model.stage).top) },
        { key: "bottom", value: RocJson.String(sky(model.stage).bottom) },
        { key: "par", value: RocJson.Number(sky(model.stage).par.to_str()) },
        { key: "lane", value: RocJson.Number(model.lane.to_str()) },
        { key: "stars", value: RocJson.Number((model.stars + medals(model)).to_str()) },
        { key: "earned", value: RocJson.Number(medals(model).to_str()) },
        { key: "gold", value: RocJson.Number(model.gold.to_str()) },
        { key: "goal", value: RocJson.Number(gems(model.stage).to_str()) },
        { key: "picked", value: RocJson.Number(if model.picked { "1" } else { "0" }) },
        { key: "bridge", value: RocJson.Number(model.bridge.to_str()) },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "player_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "stitch_active", value: RocJson.Number(if model.stitch_active { "1" } else { "0" }) },
        { key: "stitch_expires_at", value: RocJson.Number(model.stitch_expires_at.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "journey", value: RocJson.Number(model.journey.to_str()) },
        { key: "banked", value: RocJson.Number(model.banked.to_str()) },
        { key: "storm", value: RocJson.Number(model.storm.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "ok", value: RocJson.Number(if Str.starts_with(model.notice, "notice-") { "0" } else { "1" }) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "losses", value: RocJson.Number(model.losses.to_str()) },
        { key: "attempts", value: RocJson.Number(model.attempts.to_str()) },
        { key: "relief", value: RocJson.Number(model.relief.to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "buttons", value: RocJson.String(buttons(model)) },
        { key: "effective_par", value: RocJson.Number(effective_par(model).to_str()) },
        { key: "nightfall", value: RocJson.Number(nightfall_limit(model).to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("cloud-cobbler") },
                {
                    key: "result_kind",
                    value: RocJson.String(if model.phase == "complete" or model.phase == "fallen" { "completion" } else { "progress" }),
                },
                { key: "players", value: RocJson.Array([RocJson.String("cobbler")]) },
                { key: "score", value: RocJson.Number(points(model).to_str()) },
                { key: "outcome", value: RocJson.String(model.phase) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

wants : Model -> Str
wants = |_model| "{}"

# Legacy v1/v2/v3 shapes are emitted byte-identically whenever the new
# ledger is clean. Version 4 is additive: it carries debt/losses/
# attempts/relief and a forfeit flag (a forfeit is not on the move tape),
# and -- for a version-1 position with a pending notice or debt, which
# v2/v3 used to silently drop back to the start -- the legacy position
# itself under short keys. Worst-case v4 stays under the 256-byte cap.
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
    ledger_clean = model.debt == 0 and model.losses == 0 and model.attempts == 0 and model.relief == 0
    legacy_position = model.stage == 1 and model.path == "" and model.tick > 0
    if model.stage == 1 and model.path == "" and model.stars == 0 and model.banked == 0 and model.journey == 1 and model.storm == 0 and model.notice == "" and ledger_clean {
        legacy_snapshot(model)
    } else if !legacy_position and model.outcome != "forfeit" and ledger_clean and model.banked == model.stars * 100 and model.journey == 1 and model.storm == 0 and model.notice == "" {
        "{\"version\":2,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"path\":\"${model.path}\"}"
    } else if !legacy_position and model.outcome != "forfeit" and ledger_clean {
        "{\"version\":3,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"path\":\"${model.path}\",\"banked\":${model.banked.to_str()},\"journey\":${model.journey.to_str()},\"storm\":${model.storm.to_str()},\"notice\":\"${model.notice}\"}"
    } else {
        forfeit = if model.outcome == "forfeit" and !legacy_position { "1" } else { "0" }
        base = "{\"version\":4,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"path\":\"${model.path}\",\"banked\":${model.banked.to_str()},\"journey\":${model.journey.to_str()},\"storm\":${model.storm.to_str()},\"notice\":\"${model.notice}\",\"debt\":${model.debt.to_str()},\"losses\":${model.losses.to_str()},\"attempts\":${model.attempts.to_str()},\"relief\":${model.relief.to_str()},\"forfeit\":${forfeit}"
        if legacy_position {
            active = if model.stitch_active { "1" } else { "0" }
            "${base},\"lt\":${model.tick.to_str()},\"lx\":${model.player_x.to_str()},\"la\":${active},\"le\":${model.stitch_expires_at.to_str()},\"lp\":\"${model.phase}\",\"lo\":\"${model.outcome}\"}"
        } else {
            "${base}}"
        }
    }
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "player_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "stitch_active", value: RocJson.Number(if model.stitch_active { "1" } else { "0" }) },
        { key: "stitch_expires_at", value: RocJson.Number(model.stitch_expires_at.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "outcome", value: RocJson.String(model.outcome) },
    ]),
)

notice_ok : Str -> Bool
notice_ok = |notice|
    notice == "" or notice == "notice-unknown" or notice == "notice-next-early"
        or notice == "notice-undo-empty" or notice == "notice-shift-stage1" or notice == "notice-finished"
        or notice == "notice-forfeit-early"
        or notice == "hint-stitch" or notice == "hint-wall" or notice == "hint-thunder"
        or notice == "hint-perch" or notice == "hint-gem-east" or notice == "hint-gem-shift"
        or notice == "hint-east"

# A version 1 save must at least be internally consistent: no forged
# perch, no stitch that outlives its four ticks, no impossible outcome.
# Bounds are checked before any arithmetic on the forged fields, so a
# near-U64-max tick cannot overflow the expiry comparison. The v4 legacy
# shape additionally allows a recorded forfeit; plain v1 never had one.
legacy_ok : U64, U64, U64, Bool, Str, Str, Bool -> Bool
legacy_ok = |tick, player_x, expiry, active, phase, outcome, allow_forfeit|
    if tick > 48 or player_x > 5 or expiry > 52 {
        Bool.False
    } else {
        expiry_ok = if active { expiry > tick and expiry <= tick + stitch_lifetime } else { expiry == 0 or expiry <= tick }
        phase_ok =
            if phase == "complete" { player_x == 5 and tick >= 4 and outcome == "reached-perch" }
            else if phase == "fallen" {
                player_x >= 2 and player_x <= 4 and tick >= 1
                    and (outcome == "fell-through-gap" or (outcome == "nightfall" and tick >= 48)
                        or (allow_forfeit and outcome == "forfeit" and tick < 48))
            } else if phase == "crossing" {
                player_x >= 2 and player_x <= 4 and tick < 48 and tick + 2 >= player_x
                    and (outcome == "ready" or outcome == "stitched" or outcome == "moved-east"
                        or outcome == "waited" or outcome == "no-gap" or outcome == "stitch-already-laid"
                        or outcome == "stitch-expired")
                    and (outcome != "ready" or (tick == 0 and player_x == 2 and !active))
            } else { Bool.False }
        expiry_ok and phase_ok
    }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.count_utf8_bytes(text) > 256 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) => {
                version = number_field(doc, "version")
                tick = number_field(doc, "tick")
                player_x = number_field(doc, "player_x")
                expiry = number_field(doc, "stitch_expires_at")
                active_raw = number_field(doc, "stitch_active")
                active = active_raw == 1
                raw_phase = RocJson.get_string_or(doc, "phase", "")
                phase = if raw_phase == "complete" or raw_phase == "fallen" { raw_phase } else { "crossing" }
                outcome = RocJson.get_string_or(doc, "outcome", "")
                stage = number_field(doc, "stage")
                stars = number_field(doc, "stars")
                path = RocJson.get_string_or(doc, "path", "")
                # Every forged field is bounds-checked in sequence before
                # any arithmetic uses it (stars*100, 5400*journey,
                # 3*(stage-1) all overflow on near-U64-max inputs).
                if version == 2 or version == 3 {
                    banked_raw = number_field(doc, "banked")
                    journey = if version == 2 { 1 } else { number_field(doc, "journey") }
                    storm = if version == 2 { 0 } else { number_field(doc, "storm") }
                    notice = if version == 2 { "" } else { RocJson.get_string_or(doc, "notice", "") }
                    if stage < 1 or stage > 12 {
                        initial
                    } else if stars > 3 * (stage - 1) or Str.count_utf8_bytes(path) > 48 {
                        initial
                    } else if journey < 1 or journey > 99 or storm > 2 or !notice_ok(notice) or Str.starts_with(notice, "hint-") {
                        initial
                    } else if version == 3 and banked_raw > 5400 * journey {
                        initial
                    } else {
                        banked = if version == 2 { stars * 100 } else { banked_raw }
                        template = { ..initial, stage, stars, banked, journey, storm }
                        candidate = { ..replay_full(template, path, 48), notice }
                        if snapshot(candidate) == text { candidate } else { initial }
                    }
                } else if version == 4 {
                    banked = number_field(doc, "banked")
                    journey = number_field(doc, "journey")
                    storm = number_field(doc, "storm")
                    notice = RocJson.get_string_or(doc, "notice", "")
                    debt = number_field(doc, "debt")
                    losses = number_field(doc, "losses")
                    attempts = number_field(doc, "attempts")
                    relief = number_field(doc, "relief")
                    forfeit = number_field(doc, "forfeit")
                    lt = number_field(doc, "lt")
                    lx = number_field(doc, "lx")
                    la = number_field(doc, "la")
                    le = number_field(doc, "le")
                    lp = RocJson.get_string_or(doc, "lp", "")
                    lo = RocJson.get_string_or(doc, "lo", "")
                    if stage < 1 or stage > 12 {
                        initial
                    } else if stars > 3 * (stage - 1) or Str.count_utf8_bytes(path) > 64 {
                        initial
                    } else if journey < 1 or journey > 99 or storm > 2 or !notice_ok(notice) {
                        initial
                    } else if debt > 9999 or losses > 999 or attempts > 999 or relief > 2 or forfeit > 1 {
                        initial
                    } else if Str.starts_with(notice, "hint-") and debt < 25 {
                        # A hint notice is only ever bought with debt.
                        initial
                    } else if attempts > 0 and debt < 25 {
                        initial
                    } else if relief > 0 and (attempts < 1 or losses < 1 or debt < 25) {
                        # Relief is only granted by a priced loss reset.
                        initial
                    } else if forfeit == 1 and losses < 1 {
                        initial
                    } else if lt > 48 or lx > 5 or la > 1 or le > 52 {
                        initial
                    } else if banked > 5400 * journey {
                        initial
                    } else if lt > 0 or lp != "" {
                        # Legacy position carrying a notice/debt ledger.
                        if stage != 1 or stars != 0 or banked != 0 or journey != 1 or storm != 0
                            or path != "" or relief != 0 or forfeit != 0
                            or (lo == "forfeit" and losses < 1)
                            or (Str.starts_with(notice, "hint-") and lp != "crossing")
                            or !legacy_ok(lt, lx, le, la == 1, lp, lo, Bool.True) {
                            initial
                        } else {
                            candidate = {
                                ..initial,
                                player_x: lx,
                                tick: lt,
                                stitch_active: la == 1,
                                stitch_expires_at: le,
                                phase: lp,
                                outcome: lo,
                                notice,
                                debt,
                                losses,
                                attempts,
                            }
                            if snapshot(candidate) == text { candidate } else { initial }
                        }
                    } else if lx != 0 or la != 0 or le != 0 or lo != "" {
                        initial
                    } else {
                        template = { ..initial, stage, stars, banked, journey, storm, debt, losses, attempts, relief }
                        replayed = { ..replay_full(template, path, 64), notice }
                        candidate =
                            if forfeit == 1 and replayed.phase == "crossing" and replayed.tick > 0 {
                                { ..replayed, phase: "fallen", outcome: "forfeit" }
                            } else {
                                replayed
                            }
                        if Str.starts_with(notice, "hint-") and candidate.phase != "crossing" {
                            initial
                        } else if snapshot(candidate) == text { candidate } else { initial }
                    }
                } else if version != 1 or active_raw > 1
                    or (raw_phase != "crossing" and raw_phase != "complete" and raw_phase != "fallen")
                    or !legacy_ok(tick, player_x, expiry, active, phase, outcome, Bool.False) {
                    initial
                } else {
                    {
                        ..initial,
                        player_x: player_x,
                        tick: tick,
                        stitch_active: active,
                        stitch_expires_at: expiry,
                        phase: phase,
                        outcome: outcome,
                    }
                }
            }
        }
    }

number_field : RocJson, Str -> U64
number_field = |doc, key|
    match RocJson.as_number(RocJson.get_or_null(doc, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(value) => value
                Err(_) => 0
            }
        Err(_) => 0
    }

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "cloud-cobbler attempted to encode invalid JSON"
    }

# The oracle is the absolute tick persisted in the save: restoring a stitch
# one tick before expiry must not restart its four-tick lifetime.
stitch_placed = stitch(initial)
near_expiry = advance(advance(advance(stitch_placed)))
restored_near_expiry = restore(snapshot(near_expiry))
expired_on_saved_tick = advance(restored_near_expiry)

expect stitch_placed.stitch_expires_at == 5
expect near_expiry.tick == 4 and near_expiry.stitch_active
expect restored_near_expiry.stitch_expires_at == 5
expect expired_on_saved_tick.tick == 5 and !expired_on_saved_tick.stitch_active
expect expired_on_saved_tick.outcome == "stitch-expired"
expect move_east(expired_on_saved_tick).phase == "fallen"
expect restore(Str.repeat("x", 257)) == initial
expect restore("{\"version\":9}") == initial

expect move_east(initial).phase == "fallen"
expect move_east(move_east(move_east(stitch_placed))).phase == "complete"

# Source of truth for the timer, lane and collected items is a replay of
# the accepted moves. Rewinding a fall must restore the previous safe tile.
welcome = replay(1, 0, "seee", 48)
second = command(welcome, "next")
take_gem = replay(2, 3, "ae", 48)
expect welcome.phase == "complete" and medals(welcome) == 3 and second.stage == 2 and second.stars == 3
expect restore(snapshot(welcome)) == welcome and restore(snapshot(take_gem)) == take_gem
expect take_gem.gold == 1 and command(take_gem, "undo").gold == 0
# Undo used to rewind for free (identity expects); it now costs 25 debt
# while restoring the exact previous tile/tick/tape.
expect {
    undone = command(command(second, "east"), "undo")
    undone.tick == second.tick and undone.player_x == second.player_x and undone.path == second.path
        and undone.debt == 25 and restore(snapshot(undone)) == undone
}
expect {
    undone = command(command(take_gem, "shift"), "undo")
    undone.tick == take_gem.tick and undone.lane == take_gem.lane and undone.gold == take_gem.gold
        and undone.debt == 25
}
expect replay(5, 4, "eee", 48).outcome == "lightning"
expect replay(5, 4, "eewe", 48).phase == "crossing"
expect replay(3, 2, "eee", 48).outcome == "stone-wall"
expect restore("{\"version\":2,\"stage\":2,\"stars\":1,\"path\":\"zzz\"}") == initial
expect restore("{\"version\":2,\"stage\":2,\"stars\":1000,\"path\":\"\"}") == initial
## Lane RN: single keys/buttons, score, and next after sky 12 starts a new
## journey keeping stars instead of dead-ending.
expect command(initial, "s") == command(initial, "stitch") and command(initial, "d").phase == "fallen"
expect points(welcome) == 350
expect {
    crown = { ..begin(12, 30), phase: "complete", gold: gems(12), tick: sky(12).par }
    again = command(crown, "n")
    # Stale expectation updated: banking past 36 stars farmed the total, so
    # a rematch now starts journey 2 with stars reset and score banked.
    again.stage == 1 and again.stars == 0 and again.journey == 2 and again.banked == 3450 and restore(snapshot(again)) == again
}

# Each hand-built lane is bounded by the same finish. A column has
# at most one sunstone, so switching between lanes cannot farm points.
expect List.all([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |n| {
    course = sky(n)
    Str.count_utf8_bytes(course.top) == Str.count_utf8_bytes(course.bottom)
        and finish(n) <= 15
        and List.all([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |x| cell(n, 0, x) != 42 or cell(n, 1, x) != 42)
})

## Second pass: canonical commands, notices, state-aware buttons, seed,
## banked score, anti-forgery, and full win/lose playthroughs.
## Third pass (below) deliberately reverses the bracket-stripping
## canonicalisation: exact tokens fire, bracketed/punctuated junk ERRORs.
expect command(initial, "EAST").phase == "fallen" and command(second, "switch").lane == 1
expect command(second, "Retry") == second and command(initial, "{\"kind\":\"east\"}").phase == "fallen"
expect {
    bad = command(initial, "frobnicate")
    bad.notice == "notice-unknown" and bad.tick == 0 and bad.path == "" and bad.debt == 0
        and Str.starts_with(outcome_text(bad), "ERROR:")
}
expect command(initial, "next").notice == "notice-next-early"
expect command(initial, "shift").notice == "notice-shift-stage1"
expect command(initial, "undo").notice == "notice-undo-empty"
expect command(welcome, "east").notice == "notice-finished"
expect buttons(initial) == "Buttons: stitch east wait hint reset"
expect buttons(second) == "Buttons: stitch east shift wait hint reset"
expect buttons(welcome) == "Buttons: next undo reset"
expect buttons(command(initial, "east")) == "Buttons: undo reset"
expect buttons(command(second, "shift")) == "Buttons: stitch east shift wait hint undo forfeit reset"
expect points(second) == 350 and restore(snapshot(second)) == second
expect command(second, "reset").banked == 350 and command(second, "reset").stars == 3
expect init(0) == initial and init(1).storm == 1 and init(4).storm == 1
expect play_path({ ..begin(5, 0), storm: 1 }, "eee").phase == "crossing"
expect restore("{\"version\":1,\"tick\":0,\"player_x\":2,\"stitch_active\":0,\"stitch_expires_at\":0,\"phase\":\"complete\",\"outcome\":\"reached-perch\"}") == initial
expect restore("{\"version\":2,\"stage\":2,\"stars\":4,\"path\":\"\"}") == initial
expect restore(snapshot(command(initial, "next"))) == command(initial, "next")
expect {
    night = play_path(initial, Str.repeat("w", 48))
    retried = command(night, "reset")
    # Reset after nightfall used to restore `initial` for free; it is now
    # a priced, eased, storm-salted retry with the loss recorded.
    night.phase == "fallen" and night.outcome == "nightfall" and night.tick == 48
        and command(night, "undo").phase == "crossing"
        and retried.tick == 0 and retried.debt == 25 and retried.losses == 1
        and retried.attempts == 1 and retried.relief == 1 and retried.storm == 1
        and nightfall_limit(retried) == 52 and restore(snapshot(retried)) == retried
}
journey_win = List.fold(
    ["seee", "aeeeeee", "eeaeeaeee", "seeeseeee", "seeeeeee", "eeeaeeeeaee", "aeeaeeaeeaseeee", "eeeaeseeeeee", "seseeaeeeaeseeeae", "eeeaeeeaeeaeee", "seeeeaeeaeaeeaseee", "seeeeaeeaseeeaseeee"],
    initial,
    |m, path| {
        done = play_path(m, path)
        if done.stage < 12 { command(done, "next") } else { done }
    },
)
expect journey_win.phase == "complete" and journey_win.stage == 12
expect journey_win.stars + medals(journey_win) == 36 and grade(journey_win) == "S"
expect points(journey_win) == 5025 and restore(snapshot(journey_win)) == journey_win
expect {
    rematch = command(journey_win, "next")
    rematch.journey == 2 and rematch.stars == 0 and points(rematch) == 5025
        and nightfall_limit(rematch) == 44 and restore(snapshot(rematch)) == rematch
}

## Third pass: verbatim buttons / bracket junk ERROR, priced hint/undo/
## reset with debt that survives reset/next/restore, forfeit-as-loss,
## relief easing capped at two stars, storm-salted retries, reachable
## S-F grades, legacy-position snapshots, and overflow-safe forgery.
expect List.all(["[east]", "[S stitch]", "east!", "e-a-s-t", "switch lane", "East ->", "tick", ""], |junk| {
    bad = command(initial, junk)
    bad.notice == "notice-unknown" and bad.tick == 0 and bad.path == "" and bad.debt == 0 and bad.losses == 0
})
expect {
    started = command(second, "shift")
    bad = command(started, "[reset]")
    bad.notice == "notice-unknown" and bad.tick == started.tick and bad.path == started.path
        and bad.player_x == started.player_x and bad.lane == started.lane and bad.debt == started.debt
}
expect {
    hinted = command(initial, "hint")
    hinted.notice == "hint-stitch" and hinted.debt == 25 and hinted.tick == 0
        and restore(snapshot(hinted)) == hinted
        and command(hinted, "reset").debt == 25
        and command(hinted, "hint").debt == 50
        and command(welcome, "hint").notice == "notice-finished"
        and command(welcome, "hint").debt == 0
}
expect command(take_gem, "hint").notice == "hint-east" and command(take_gem, "hint").debt == 25
expect {
    banked_hint = command(play_path(command(initial, "hint"), "seee"), "next")
    banked_hint.stage == 2 and banked_hint.debt == 25 and banked_hint.banked == 350
        and points(banked_hint) == 325 and restore(snapshot(banked_hint)) == banked_hint
}
expect {
    retried = command(welcome, "reset")
    retried.tick == 0 and retried.debt == 50 and retried.attempts == 1 and retried.losses == 0
        and retried.relief == 0 and retried.storm == 1 and restore(snapshot(retried)) == retried
}
expect {
    retried = command(command(second, "shift"), "reset")
    eased_complete = { ..retried, phase: "complete", gold: gems(2), tick: 1 }
    advanced = command(eased_complete, "next")
    retried.stage == 2 and retried.debt == 25 and retried.losses == 1 and retried.relief == 1
        and retried.storm == 1 and effective_par(retried) == 8 and points(retried) == 325
        and restore(snapshot(retried)) == retried
        and medals(eased_complete) == 2
        and command(eased_complete, "reset").relief == 1
        and command(eased_complete, "reset").debt == 75
        and advanced.stage == 3 and advanced.relief == 0 and advanced.debt == 25
        and advanced.stars == 5 and advanced.banked == 650 and points(advanced) == 625
}
expect {
    quit = command(command(second, "shift"), "quit")
    retried = command(quit, "reset")
    quit.phase == "fallen" and quit.outcome == "forfeit" and quit.losses == 1 and quit.debt == 0
        and buttons(quit) == "Buttons: undo reset"
        and restore(snapshot(quit)) == quit
        and retried.losses == 1 and retried.relief == 1 and retried.debt == 25 and retried.attempts == 1
        and command(quit, "undo").phase == "crossing" and command(quit, "undo").debt == 25
        and command(quit, "undo").losses == 1
}
expect command(initial, "forfeit").notice == "notice-forfeit-early" and command(initial, "forfeit").losses == 0
expect command(welcome, "forfeit").notice == "notice-finished" and command(welcome, "forfeit").losses == 0
expect {
    undone = command(command(second, "east"), "undo")
    command(undone, "reset").debt == 25 and restore(snapshot(undone)) == undone
}
expect grade({ ..begin(12, 11), phase: "complete", tick: 99 }) == "F"
expect grade({ ..begin(12, 13), phase: "complete", tick: 99 }) == "D"
expect grade({ ..begin(12, 16), phase: "complete", tick: 99 }) == "C"
expect grade({ ..begin(12, 21), phase: "complete", tick: 99 }) == "B"
expect grade({ ..begin(12, 26), phase: "complete", tick: 99 }) == "A"
expect grade({ ..begin(12, 32), phase: "complete", tick: 99 }) == "S"
expect snapshot(initial) == "{\"version\":1,\"tick\":0,\"player_x\":2,\"stitch_active\":0,\"stitch_expires_at\":0,\"phase\":\"crossing\",\"outcome\":\"ready\"}"
expect {
    legacy_text = "{\"version\":1,\"tick\":3,\"player_x\":4,\"stitch_active\":1,\"stitch_expires_at\":5,\"phase\":\"crossing\",\"outcome\":\"stitched\"}"
    legacy = restore(legacy_text)
    junked = command(legacy, "[east]")
    hinted = command(legacy, "hint")
    forfeited = command(legacy, "forfeit")
    snapshot(legacy) == legacy_text
        and junked.notice == "notice-unknown" and junked.tick == 3 and junked.player_x == 4
        and restore(snapshot(junked)) == junked
        and hinted.notice == "hint-perch" and hinted.debt == 25 and hinted.tick == 3
        and restore(snapshot(hinted)) == hinted
        and forfeited.outcome == "forfeit" and forfeited.losses == 1
        and restore(snapshot(forfeited)) == forfeited
}
expect restore("{\"version\":2,\"stage\":2,\"stars\":10000000000000000000,\"path\":\"\"}") == initial
expect restore("{\"version\":2,\"stage\":10000000000000000000,\"stars\":0,\"path\":\"\"}") == initial
expect restore("{\"version\":1,\"tick\":10000000000000000000,\"player_x\":4,\"stitch_active\":1,\"stitch_expires_at\":10000000000000000001,\"phase\":\"crossing\",\"outcome\":\"waited\"}") == initial
expect restore("{\"version\":3,\"stage\":2,\"stars\":3,\"path\":\"\",\"banked\":10000000000000000000,\"journey\":10000000000000000000,\"storm\":0,\"notice\":\"\"}") == initial
expect restore("{\"version\":4,\"stage\":2,\"stars\":3,\"path\":\"\",\"banked\":350,\"journey\":1,\"storm\":0,\"notice\":\"\",\"debt\":0,\"losses\":0,\"attempts\":0,\"relief\":2,\"forfeit\":0}") == initial
expect restore("{\"version\":4,\"stage\":1,\"stars\":0,\"path\":\"\",\"banked\":0,\"journey\":1,\"storm\":0,\"notice\":\"hint-stitch\",\"debt\":0,\"losses\":0,\"attempts\":0,\"relief\":0,\"forfeit\":0}") == initial
expect restore("{\"version\":4,\"stage\":2,\"stars\":3,\"path\":\"a\",\"banked\":350,\"journey\":1,\"storm\":0,\"notice\":\"\",\"debt\":0,\"losses\":0,\"attempts\":0,\"relief\":0,\"forfeit\":1}") == initial
expect restore("{\"version\":4,\"stage\":1,\"stars\":0,\"path\":\"\",\"banked\":0,\"journey\":1,\"storm\":0,\"notice\":\"\",\"debt\":10000,\"losses\":0,\"attempts\":0,\"relief\":0,\"forfeit\":0}") == initial
expect {
    capped = command({ ..begin(12, 33), phase: "complete", gold: gems(12), tick: sky(12).par, journey: 99, banked: 534600 }, "next")
    capped.journey == 99 and capped.banked == 534600 and capped.stage == 1
        and restore(snapshot(capped)) == capped
}
expect {
    bridged = play_path(initial, "swww")
    bridged.tick == 4 and bridged.stitch_active
        and command(bridged, "hint").notice == "hint-stitch"
        and command(bridged, "east").phase == "fallen"
}
expect {
    retried = command(play_path(initial, Str.repeat("w", 48)), "reset")
    eased_night = play_path(retried, Str.repeat("w", 52))
    eased_night.phase == "fallen" and eased_night.outcome == "nightfall" and eased_night.tick == 52
        and Str.count_utf8_bytes(eased_night.path) == 52
        and restore(snapshot(eased_night)) == eased_night
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
