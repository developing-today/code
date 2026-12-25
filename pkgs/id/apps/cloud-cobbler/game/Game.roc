import lib.RocJson
import lib.Screen

# Cloud Cobbler: cross twelve two-lane skies with dissolving bridges.
# Every accepted action advances one deterministic tick. A stitch stores its
# absolute expiry tick so saving near expiry cannot extend its lifetime.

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

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

# Later journeys escalate: par tightens and nightfall comes sooner.
effective_par : Model -> U64
effective_par = |m| {
    par = sky(m.stage).par
    penalty = if par > 6 and m.journey > 1 { min_u64(2 * (m.journey - 1), par - 6) } else { 0 }
    par - penalty
}

nightfall_limit : Model -> U64
nightfall_limit = |m| if m.journey > 1 { 48 - min_u64(4 * (m.journey - 1), 16) } else { 48 }

stage_earnings : Model -> U64
stage_earnings = |m| medals(m) * 100 + m.gold * 25 + if m.phase == "complete" { 50 } else { 0 }

# Banked earnings survive `next`, so the score never drops when a sky is
# banked; retrying a sky only forfeits that sky's unbanked earnings.
points : Model -> U64
points = |m| m.banked + stage_earnings(m)

medals : Model -> U64
medals = |m|
    if m.phase != "complete" { 0 }
    else if m.gold == gems(m.stage) and m.tick <= effective_par(m) { 3 }
    else if m.gold == gems(m.stage) or m.tick <= effective_par(m) { 2 }
    else { 1 }

grade : Model -> Str
grade = |m|
    if m.stage != 12 or m.phase != "complete" { "" }
    else if m.stars + medals(m) >= 33 { "S" }
    else if m.stars + medals(m) >= 27 { "A" }
    else if m.stars + medals(m) >= 18 { "B" }
    else if m.stars + medals(m) >= 12 { "C" }
    else { "D" }

begin : U64, U64 -> Model
begin = |stage, stars| { ..initial, stage, stars, banked: stars * 100 }

# Retry / advance / undo preserve the setup: banked score, journey and
# storm phase are never dropped by a reset.
begin_from : Model, U64, U64 -> Model
begin_from = |m, stage, stars| { ..initial, stage, stars, banked: m.banked, journey: m.journey, storm: m.storm }

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 { model } else { command(model, ev) }

# Canonicalise before the tape: case, brackets, deck labels and aliases
# all collapse to one verb, so "EAST", "[D east]" and "East" are the same
# command and a capitalised word can never decompose into single keys.
normalize : Str -> Str
normalize = |text| {
    bytes = List.keep_if(
        List.map(Str.to_utf8(text), |c| if c >= 65 and c <= 90 { c + 32 } else { c }),
        |c| (c >= 97 and c <= 122) or (c >= 48 and c <= 57) or c == 46,
    )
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
    if word == "stitch" or word == "s" or word == "bridge" or word == "sew" or word == "sstitch" {
        "stitch"
    } else if word == "east" or word == "d" or word == "right" or word == "moveeast" or word == "goeast" or word == "forward" or word == "arrowright" or word == "deast" {
        "east"
    } else if word == "wait" or word == "w" or word == "hold" or word == "wwait" or word == "." {
        "wait"
    } else if word == "shift" or word == "a" or word == "switch" or word == "switchlane" or word == "lane" or word == "up" or word == "down" or word == "arrowup" or word == "arrowdown" or word == "ashift" {
        "shift"
    } else if word == "undo" or word == "u" or word == "back" or word == "uundo" {
        "undo"
    } else if word == "next" or word == "n" or word == "enter" or word == "continue" or word == "nextsky" or word == "nnext" {
        "next"
    } else if word == "reset" or word == "r" or word == "retry" or word == "restart" or word == "rematch" or word == "rreset" {
        "reset"
    } else {
        ""
    }
}

# A rejection never advances the tick and never touches the tape; it only
# sets a notice the view and records surface verbatim.
reject : Model, Str -> Model
reject = |m, code| { ..m, notice: code }

command : Model, Str -> Model
command = |m, text| {
    act = decode_action(text)
    if act == "" {
        reject(m, "notice-unknown")
    } else if act == "reset" {
        begin_from(m, m.stage, m.stars)
    } else if act == "next" and m.phase == "complete" and m.stage < 12 {
        { ..begin_from(m, m.stage + 1, m.stars + medals(m)), banked: m.banked + stage_earnings(m) }
    } else if act == "next" and m.phase == "complete" {
        # Journey complete: rematch as a harder journey. Stars restart so
        # they cannot be farmed past 36; banked score and storm carry over.
        { ..begin_from(m, 1, 0), banked: m.banked + stage_earnings(m), journey: m.journey + 1 }
    } else if act == "next" {
        reject(m, "notice-next-early")
    } else if act == "undo" and m.path != "" and m.tick > 0 {
        replay_full(begin_from(m, m.stage, m.stars), m.path, m.tick - 1)
    } else if act == "undo" {
        reject(m, "notice-undo-empty")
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
    if m.notice == "notice-unknown" { "Unknown command. Use a button below." }
    else if m.notice == "notice-next-early" { "Reach the perch before next." }
    else if m.notice == "notice-undo-empty" { "Nothing to undo yet." }
    else if m.notice == "notice-shift-stage1" { "One lane only on sky 1: stitch, then east." }
    else if m.notice == "notice-finished" and m.phase == "complete" { "Sky complete: next, undo or reset." }
    else if m.notice == "notice-finished" { "You fell: undo or reset." }
    else if m.phase == "complete" and m.stage == 12 { "Journey complete! Grade ${grade(m)}. Next starts a harder journey." }
    else if m.phase == "complete" { "Reached the perch! Next, or reset to retry for stars." }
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

# State-aware deck: every listed button is a live command right now, and
# the label is the command itself, so deck, text box and terminal agree.
buttons : Model -> Str
buttons = |m|
    if m.phase == "complete" {
        if m.path != "" { "Buttons: [next] [undo] [reset]" } else { "Buttons: [next] [reset]" }
    } else if m.phase == "fallen" {
        if m.path != "" { "Buttons: [undo] [reset]" } else { "Buttons: [reset]" }
    } else if m.stage == 1 {
        if m.path != "" { "Buttons: [stitch] [east] [wait] [undo] [reset]" } else { "Buttons: [stitch] [east] [wait] [reset]" }
    } else if m.path != "" {
        "Buttons: [stitch] [east] [shift] [wait] [undo] [reset]"
    } else {
        "Buttons: [stitch] [east] [shift] [wait] [reset]"
    }

view : Model -> Str
view = |m| {
    course = sky(m.stage)
    frame = Screen.boxed(Screen.new(72, 12), 0, 0, 72, 12, "cloud-cobbler")
    title = "Sky ${m.stage.to_str()}/12: ${course.name}  Journey ${m.journey.to_str()}"
    headline = Screen.put_text(frame, 2, 1, title, plain)
    goal = "GOAL: Reach P; collect every * and finish by par ${effective_par(m).to_str()} for 3 stars."
    with_goal = Screen.put_text(headline, 2, 2, goal, plain)
    strike_at = (3 - m.storm) % 3
    danger = "DANGER: ~ needs a stitch; ! strikes when tick%3=${strike_at.to_str()}; night at tick ${nightfall_limit(m).to_str()}."
    with_danger = Screen.put_text(with_goal, 2, 3, danger, plain)
    upper = Screen.put_text(with_danger, 2, 4, lane_line(m, 0), plain)
    board = if m.stage == 1 { upper } else { Screen.put_text(upper, 2, 5, lane_line(m, 1), plain) }
    tally = m.stars + medals(m)
    weather = if (m.tick + 1 + m.storm) % 3 == 0 { "Thunder next!" } else { "Clear" }
    status = "Tick ${m.tick.to_str()}/${effective_par(m).to_str()}  ${weather}"
    grade_text = if grade(m) == "" { "-" } else { grade(m) }
    prizes = "Stars ${tally.to_str()}/36  Gems ${m.gold.to_str()}/${gems(m.stage).to_str()}  Score ${points(m).to_str()}  Grade ${grade_text}"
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
records = |model| encode_or_crash(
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

snapshot : Model -> Str
snapshot = |model|
    if model.stage == 1 and model.path == "" and model.stars == 0 and model.banked == 0 and model.journey == 1 and model.storm == 0 and model.notice == "" {
        legacy_snapshot(model)
    } else if model.banked == model.stars * 100 and model.journey == 1 and model.storm == 0 and model.notice == "" {
        "{\"version\":2,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"path\":\"${model.path}\"}"
    } else {
        "{\"version\":3,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"path\":\"${model.path}\",\"banked\":${model.banked.to_str()},\"journey\":${model.journey.to_str()},\"storm\":${model.storm.to_str()},\"notice\":\"${model.notice}\"}"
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

# A version 1 save must at least be internally consistent: no forged
# perch, no stitch that outlives its four ticks, no impossible outcome.
legacy_ok : U64, U64, U64, Bool, Str, Str -> Bool
legacy_ok = |tick, player_x, expiry, active, phase, outcome| {
    expiry_ok = if active { expiry > tick and expiry <= tick + stitch_lifetime } else { expiry == 0 or expiry <= tick }
    phase_ok =
        if phase == "complete" { player_x == 5 and tick >= 4 and tick <= 48 and outcome == "reached-perch" }
        else if phase == "fallen" {
            player_x >= 2 and player_x <= 4 and tick >= 1 and tick <= 48
                and (outcome == "fell-through-gap" or (outcome == "nightfall" and tick >= 48))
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
restore = |text|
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
                active = number_field(doc, "stitch_active") == 1
                raw_phase = RocJson.get_string_or(doc, "phase", "")
                phase = if raw_phase == "complete" or raw_phase == "fallen" { raw_phase } else { "crossing" }
                outcome = RocJson.get_string_or(doc, "outcome", "")
                stage = number_field(doc, "stage")
                stars = number_field(doc, "stars")
                path = RocJson.get_string_or(doc, "path", "")
                if version == 2 or version == 3 {
                    banked = if version == 2 { stars * 100 } else { number_field(doc, "banked") }
                    journey = if version == 2 { 1 } else { number_field(doc, "journey") }
                    storm = if version == 2 { 0 } else { number_field(doc, "storm") }
                    notice = if version == 2 { "" } else { RocJson.get_string_or(doc, "notice", "") }
                    if stage < 1 or stage > 12 or (stage >= 1 and stars > 3 * (stage - 1)) or Str.count_utf8_bytes(path) > 48
                        or journey < 1 or journey > 99 or storm > 2 or banked > 5400 * journey or !notice_ok(notice) {
                        initial
                    } else {
                        template = { ..initial, stage, stars, banked, journey, storm }
                        candidate = { ..replay_full(template, path, 48), notice }
                        if snapshot(candidate) == text { candidate } else { initial }
                    }
                } else if version != 1 or !legacy_ok(tick, player_x, expiry, active, phase, outcome) {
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
expect command(command(second, "east"), "undo") == second
expect command(command(take_gem, "shift"), "undo") == take_gem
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
expect command(initial, "[S stitch]") == command(initial, "stitch")
expect command(initial, "EAST").phase == "fallen" and command(initial, "East ->") == command(initial, "east")
expect command(second, "Switch lane").lane == 1 and command(second, "Retry") == second
expect command(initial, "{\"kind\":\"MoveEast\"}").phase == "fallen"
expect {
    bad = command(initial, "frobnicate")
    bad.notice == "notice-unknown" and bad.tick == 0 and bad.path == ""
}
expect command(initial, "next").notice == "notice-next-early"
expect command(initial, "shift").notice == "notice-shift-stage1"
expect command(initial, "undo").notice == "notice-undo-empty"
expect command(welcome, "east").notice == "notice-finished"
expect buttons(initial) == "Buttons: [stitch] [east] [wait] [reset]"
expect buttons(second) == "Buttons: [stitch] [east] [shift] [wait] [reset]"
expect buttons(welcome) == "Buttons: [next] [undo] [reset]"
expect buttons(command(initial, "east")) == "Buttons: [undo] [reset]"
expect points(second) == 350 and restore(snapshot(second)) == second
expect command(second, "reset").banked == 350 and command(second, "reset").stars == 3
expect init(0) == initial and init(1).storm == 1 and init(4).storm == 1
expect play_path({ ..begin(5, 0), storm: 1 }, "eee").phase == "crossing"
expect restore("{\"version\":1,\"tick\":0,\"player_x\":2,\"stitch_active\":0,\"stitch_expires_at\":0,\"phase\":\"complete\",\"outcome\":\"reached-perch\"}") == initial
expect restore("{\"version\":2,\"stage\":2,\"stars\":4,\"path\":\"\"}") == initial
expect restore(snapshot(command(initial, "next"))) == command(initial, "next")
expect {
    night = play_path(initial, Str.repeat("w", 48))
    night.phase == "fallen" and night.outcome == "nightfall" and night.tick == 48
        and command(night, "undo").phase == "crossing" and command(night, "reset") == initial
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
