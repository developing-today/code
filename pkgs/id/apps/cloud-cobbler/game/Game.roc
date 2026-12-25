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
}

init : U64 -> Model
init = |_seed| initial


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

points : Model -> U64
points = |m| (m.stars + medals(m)) * 100 + m.gold * 25 + if m.phase == "complete" { 50 } else { 0 }

medals : Model -> U64
medals = |m|
    if m.phase != "complete" { 0 }
    else if m.gold == gems(m.stage) and m.tick <= sky(m.stage).par { 3 }
    else if m.gold == gems(m.stage) or m.tick <= sky(m.stage).par { 2 }
    else { 1 }

begin : U64, U64 -> Model
begin = |stage, stars| { ..initial, stage, stars }

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 { model } else { command(model, ev) }

decode_action : Str -> Str
decode_action = |text|
    if text == "d" or text == "right" {
        "east"
    } else if text == "s" {
        "stitch"
    } else if text == "w" {
        "wait"
    } else if text == "a" {
        "shift"
    } else if text == "u" {
        "undo"
    } else if text == "n" {
        "next"
    } else if text == "r" {
        "reset"
    } else if text == "stitch" or text == "east" or text == "wait" or text == "shift" or text == "reset" or text == "next" or text == "undo" {
        text
    } else {
        match RocJson.decode(text) {
            Err(_) => ""
            Ok(cmd) => match RocJson.get_string_or(cmd, "kind", "") {
                "Reset" => "reset"
                "MoveEast" => "east"
                "Stitch" => "stitch"
                "Wait" => "wait"
                "Shift" => "shift"
                "Next" => "next"
                "Undo" => "undo"
                _ => ""
            }
        }
    }

command : Model, Str -> Model
command = |m, text| {
    act = decode_action(text)
    if act == "reset" {
        begin(m.stage, m.stars)
    } else if act == "next" and m.phase == "complete" and m.stage < 12 {
        begin(m.stage + 1, m.stars + medals(m))
    } else if act == "next" and m.phase == "complete" {
        begin(1, m.stars + medals(m))
    } else if act == "undo" and m.path != "" {
        replay(m.stage, m.stars, m.path, m.tick - 1)
    } else if m.phase != "crossing" {
        m
    } else if act == "east" {
        logged(m, move_east(m), "e")
    } else if act == "stitch" {
        logged(m, stitch(m), "s")
    } else if act == "wait" {
        logged(m, advance(m), "w")
    } else if act == "shift" and m.stage > 1 {
        logged(m, landing(m, m.player_x, 1 - m.lane), "a")
    } else {
        m
    }
}

logged : Model, Model, Str -> Model
logged = |old, next, symbol| {
    # A legacy save starts partway through the first sky. Keep its
    # original absolute-tick format until the player retries or advances.
    path = if old.tick == 0 or old.path != "" { Str.concat(old.path, symbol) } else { "" }
    if next.tick >= 48 and next.phase == "crossing" {
        { ..next, path, phase: "fallen", outcome: "nightfall" }
    } else {
        { ..next, path }
    }
}

replay : U64, U64, Str, U64 -> Model
replay = |stage, stars, path, limit|
    List.fold(Str.to_utf8(path), begin(stage, stars), |m, key|
        if m.tick >= limit { m }
        else if key == 101 { command(m, "east") }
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
    } else if target == 33 and next.tick % 3 == 0 {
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

view : Model -> Str
view = |m| {
    course = sky(m.stage)
    frame = Screen.boxed(Screen.new(42, 11), 0, 0, 42, 11, "cloud-cobbler")
    title = "Sky ${m.stage.to_str()}: ${course.name}"
    headline = Screen.put_text(frame, 2, 1, title, plain)
    upper = Screen.put_text(headline, 2, 2, lane_line(m, 0), plain)
    board = if m.stage == 1 { upper } else { Screen.put_text(upper, 2, 3, lane_line(m, 1), plain) }
    tally = m.stars + medals(m)
    msg = if m.phase == "complete" {
        if m.stage == 12 { "Journey complete!" } else { "Reached the perch! Try next." }
    } else if m.phase == "fallen" {
        "Fell! Use undo or reset."
    } else if m.stitch_active {
        "Bridge expires at tick ${m.stitch_expires_at.to_str()}"
    } else if m.stage == 1 {
        "Stitch a bridge across the gap (~)."
    } else {
        "Gap ~  Wall #  Gem *  Thunder !"
    }
    weather = if (m.tick + 1) % 3 == 0 { "Thunder next!" } else { "Clear" }
    status = "Tick ${m.tick.to_str()}/${course.par.to_str()}  ${weather}"
    prizes = "Stars ${tally.to_str()}  Gems ${m.gold.to_str()}/${gems(m.stage).to_str()}  Score ${points(m).to_str()}"
    with_status = Screen.put_text(board, 2, 4, status, plain)
    with_prizes = Screen.put_text(with_status, 2, 5, prizes, plain)
    with_hint = Screen.put_text(with_prizes, 2, 6, msg, plain)
    controls = Screen.put_text(with_hint, 2, 8, "[S stitch] [D east] [W wait] [A shift]", plain)
    Screen.render_json(Screen.put_text(controls, 2, 9, "[U undo] [R reset] [N next]", plain))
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
    if model.stage == 1 and model.path == "" and model.stars == 0 {
        legacy_snapshot(model)
    } else {
        "{\"version\":2,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"path\":\"${model.path}\"}"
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
                if version == 2 {
                    stage = number_field(doc, "stage")
                    stars = number_field(doc, "stars")
                    path = RocJson.get_string_or(doc, "path", "")
                    if stage < 1 or stage > 12 or stars > 999 or Str.count_utf8_bytes(path) > 48 {
                        initial
                    } else {
                        candidate = replay(stage, stars, path, 48)
                        if snapshot(candidate) == text { candidate } else { initial }
                    }
                } else if version != 1 or tick > 1000000000 or player_x < 2 or player_x > 5 or expiry > 1000000000 {
                    initial
                } else {
                    {
                        ..initial,
                        player_x: player_x,
                        tick: tick,
                        stitch_active: active and tick < expiry,
                        stitch_expires_at: expiry,
                        phase: phase,
                        outcome: RocJson.get_string_or(doc, "outcome", ""),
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
    again.stage == 1 and again.stars == 33 and restore(snapshot(again)) == again
}

# Each hand-built lane is bounded by the same finish. A column has
# at most one sunstone, so switching between lanes cannot farm points.
expect List.all([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |n| {
    course = sky(n)
    Str.count_utf8_bytes(course.top) == Str.count_utf8_bytes(course.bottom)
        and finish(n) <= 15
        and List.all([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |x| cell(n, 0, x) != 42 or cell(n, 1, x) != 42)
})
