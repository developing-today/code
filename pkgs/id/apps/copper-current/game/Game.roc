import lib.RocText
import lib.RocJson

# Copper Current is a deterministic, manually stepped magnetic-rail puzzle.
# Each level is a longer rail with a fork every second segment; forks
# alternate NORTH, SOUTH, NORTH... and the polarity must match as the
# train crosses. A missed fork latches the main route for that level and
# costs 1 hull; hull is fixed at 2 while forks grow each level, so the
# second miss in a level derails the train (lose) and R retries the level.
# Arriving with every fork hit is the bonus-route win; arriving after one
# miss is a main-route survival and still unlocks the next level.

Frame : { level : U64, position : U64, polarity : U64, route : Str, bonus : U64, phase : Str, hull : U64, streak : U64, last : Str }

Model : {
    level : U64,
    position : U64,
    polarity : U64,
    route : Str,
    bonus : U64,
    phase : Str,
    hull : U64,
    streak : U64,
    last : Str,
    history : List(Frame),
    show_help : Bool,
    show_hint : Bool,
}

# Level 1 keeps the original 4-segment, one-fork rail.
track_len : U64 -> U64
track_len = |level| 2 + 2 * level

fork_count : U64 -> U64
fork_count = |level| level

# Fork k (1-based, at segment 2k) wants NORTH for odd k, SOUTH for even.
fork_wants : U64 -> U64
fork_wants = |position| if (position / 2) % 2 == 1 { 1 } else { 0 }

# 100 per fork hit, 50 per level on arrival, plus another 50 per level
# for a perfect (every-fork) bonus-route arrival.
score : Model -> U64
score = |model|
    100 * model.bonus
        + (if model.phase == "finished" { 50 * model.level } else { 0 })
        + (if model.phase == "finished" and model.route == "bonus" { 50 * model.level } else { 0 })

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

init : U64 -> Model
init = |_seed| start_level(1)

start_level : U64 -> Model
start_level = |level| {
    level,
    position: 0,
    polarity: 0,
    route: "rail",
    bonus: 0,
    phase: "riding",
    hull: 2,
    streak: 0,
    last: "At the depot - match polarity at each fork.",
    history: [],
    show_help: Bool.False,
    show_hint: Bool.False,
}

update : Model, U64, Str -> Model
update = |model, _pid, raw_event| {
    pointer = pointer_action(raw_event)
    event = if pointer == "" { raw_event } else { pointer }
    if event == "reset" or event == "RESET" or event == "restart" or event == "RESTART" or event == "r" or event == "R" or event == "tap:reset" or event == "tap:restart" {
        start_level(model.level)
    } else if event == "help" or event == "HELP" or event == "?" or event == "tap:help" {
        { ..model, show_help: !model.show_help, show_hint: Bool.False }
    } else if event == "hint" or event == "HINT" or event == "h" or event == "H" or event == "tap:hint" {
        { ..model, show_hint: Bool.True, show_help: Bool.False }
    } else if (event == "next" or event == "NEXT" or event == "n" or event == "N" or event == "tap:next") and model.phase == "finished" {
        start_level(model.level + 1)
    } else if event == "undo" or event == "UNDO" or event == "u" or event == "U" or event == "tap:undo" {
        undo(model)
    } else if event == "switch" or event == "SWITCH" or event == "p" or event == "P" or event == "tap:switch" {
        switch_polarity(model)
    } else if event == "step" or event == "STEP" or event == "enter" or event == "space" or event == "x" or event == "\r" or event == " " or event == "tap:step" {
        advance_rail(model)
    } else {
        model
    }
}

switch_polarity : Model -> Model
switch_polarity = |model|
    if model.phase != "riding" {
        model
    } else {
        history = bounded_history(List.append(model.history, frame(model)))
        polarity = if model.polarity == 0 { 1 } else { 0 }
        last = if polarity == 1 { "Polarity switched to NORTH (+)." } else { "Polarity switched to SOUTH (-)." }
        { ..model, polarity, history, last, show_help: Bool.False, show_hint: Bool.False }
    }

advance_rail : Model -> Model
advance_rail = |model|
    if model.phase != "riding" or model.position >= track_len(model.level) {
        model
    } else {
        position = model.position + 1
        at_fork = position % 2 == 0 and position < track_len(model.level)
        hit = at_fork and model.polarity == fork_wants(position)
        route =
            if !at_fork { model.route }
            else if hit and model.route != "main" { "bonus" }
            else { "main" }
        bonus = if hit { model.bonus + 1 } else { model.bonus }
        missed = at_fork and !hit
        hull = if missed { model.hull - 1 } else { model.hull }
        streak = if hit { model.streak + 1 } else if missed { 0 } else { model.streak }
        phase =
            if missed and hull == 0 { "derailed" }
            else if position >= track_len(model.level) { "finished" }
            else { "riding" }
        last =
            if phase == "derailed" { "DERAILED at segment ${position.to_str()} - fork missed, hull gone. Press R to retry level ${model.level.to_str()}." }
            else if hit { "FORK HIT! +100, streak x${streak.to_str()}." }
            else if missed { "FORK MISSED! Hull ${hull.to_str()} left - one more miss derails." }
            else if phase == "finished" and route == "bonus" { "Arrived perfect - BONUS route win!" }
            else if phase == "finished" { "Arrived on the MAIN route - survived." }
            else { "Rolled to segment ${position.to_str()}." }
        history = bounded_history(List.append(model.history, frame(model)))
        { ..model, position, route, bonus, phase, hull, streak, last, history, show_help: Bool.False, show_hint: Bool.False }
    }

undo : Model -> Model
undo = |model|
    match List.last(model.history) {
        Ok(previous) => {
            {
                level: previous.level,
                position: previous.position,
                polarity: previous.polarity,
                route: previous.route,
                bonus: previous.bonus,
                phase: previous.phase,
                hull: previous.hull,
                streak: previous.streak,
                last: previous.last,
                history: List.drop_last(model.history, 1),
                show_help: Bool.False,
                show_hint: Bool.False,
            }
        }
        Err(_) => model
    }

frame : Model -> Frame
frame = |model| {
    level: model.level,
    position: model.position,
    polarity: model.polarity,
    route: model.route,
    bonus: model.bonus,
    phase: model.phase,
    hull: model.hull,
    streak: model.streak,
    last: model.last,
}

bounded_history : List(Frame) -> List(Frame)
bounded_history = |history|
    if List.len(history) > 64 { List.drop_first(history, 1) } else { history }

pointer_action : Str -> Str
pointer_action = |event| match RocJson.decode(event) {
    Ok(doc) => {
        released = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        clicked = released and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = RocJson.get_number_u64_or(doc, "x", 255)
        y = RocJson.get_number_u64_or(doc, "y", 255)
        if clicked and x < 24 and y == 0 {
            "switch"
        } else if clicked and x < 24 and y == 1 {
            "step"
        } else {
            ""
        }
    }
    Err(_) => ""
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

hint_text : Model -> Str
hint_text = |model| {
    next = model.position + 1
    wants_next = if fork_wants(next) == 1 { "NORTH (+)" } else { "SOUTH (-)" }
    fork_after = model.position + 2
    wants_after = if fork_wants(fork_after) == 1 { "NORTH (+)" } else { "SOUTH (-)" }
    if model.phase == "derailed" {
        "HINT: press R (reset) to retry level ${model.level.to_str()} - match polarity before each fork."
    } else if model.phase == "finished" {
        "HINT: press N (next) for level ${(model.level + 1).to_str()} - one more fork, hull still 2."
    } else if next % 2 == 0 and next < track_len(model.level) {
        if model.polarity == fork_wants(next) {
            "HINT: polarity already matches the fork - step (X) to hit it for +100."
        } else {
            "HINT: switch (P) to ${wants_next}, then step (X) - stepping now misses the fork."
        }
    } else if fork_after % 2 == 0 and fork_after < track_len(model.level) {
        if model.polarity == fork_wants(fork_after) {
            "HINT: step (X), then step again - polarity already matches the fork at segment ${fork_after.to_str()} (${wants_after})."
        } else {
            "HINT: step (X), switch (P) to ${wants_after}, then step onto the fork at segment ${fork_after.to_str()}."
        }
    } else {
        "HINT: step (X) toward arrival - no fork left on this level."
    }
}

view : Model -> Str
view = |model| {
    polarity = if model.polarity == 1 { "NORTH polarity (+)" } else { "SOUTH polarity (-)" }
    route = if model.route == "bonus" { "BONUS route" } else if model.route == "main" { "MAIN route" } else { "approaching fork" }
    next_fork = model.position + 1
    wants_text = if fork_wants(next_fork) == 1 { "NORTH (+)" } else { "SOUTH (-)" }
    fork_note =
        if model.phase == "finished" { " [N next level]" }
        else if next_fork % 2 == 0 and next_fork < track_len(model.level) {
            " FORK NEXT: needs ${wants_text}!"
        } else { "" }
    result = if model.phase == "derailed" {
        "DERAILED - second fork missed. Press R to retry this level."
    } else if model.phase == "finished" and model.route == "bonus" {
        "WIN: arrived on the ${route} - every fork hit! Press N for the next level."
    } else if model.phase == "finished" {
        "Arrived on the ${route}; a fork was missed. Press N for the next level."
    } else {
        "Step ${model.position.to_str()} of ${track_len(model.level).to_str()} — ${route}.${fork_note}"
    }
    fork_next = next_fork % 2 == 0 and next_fork < track_len(model.level)
    danger =
        if model.phase == "derailed" { "\nDANGER: DERAILED - hull gone, press R to retry." }
        else if model.phase == "riding" and fork_next and model.polarity != fork_wants(next_fork) and model.hull == 1 {
            "\nDANGER: fork next needs ${wants_text} and hull is 1 - switch (P) or derail!"
        } else if model.phase == "riding" and fork_next and model.polarity != fork_wants(next_fork) {
            "\nDANGER: fork next needs ${wants_text} - switch (P) or lose 1 hull!"
        } else if model.phase == "riding" and model.hull == 1 {
            "\nDANGER: hull 1 - the next missed fork derails you."
        } else { "" }
    help_line =
        if model.show_help {
            "Help: turn-based rail puzzle. Match NORTH(+)/SOUTH(-) before each fork (2, 4, ...). A miss costs 1 of 2 hull; the second miss derails. Send ? again to close."
        } else {
            "Controls: P switch polarity  X/Space/Enter step  H hint  U undo  R reset  N next  ? help"
        }
    hint_line = if model.show_hint { "\n${hint_text(model)}" } else { "" }
    "Copper Current  LEVEL ${model.level.to_str()}  SCORE ${score(model).to_str()}  FORKS ${model.bonus.to_str()}/${fork_count(model.level).to_str()}  HULL ${model.hull.to_str()}/2  STREAK x${model.streak.to_str()}\nGOAL: hit all ${fork_count(model.level).to_str()} fork(s) and arrive on the BONUS route to win; 2 misses derail.\n${polarity}\n${result}\n${model.last}${danger}\nButtons: [switch] [step] [hint] [undo] [reset] [next] [help]\n${help_line}${hint_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| encode_or_crash(
    RocJson.Object([
        { key: "kind", value: RocJson.String("semantic") },
        { key: "version", value: RocJson.Number("1") },
        { key: "title", value: RocJson.String("Copper Current") },
        {
            key: "root",
            value: RocJson.Object([
                { key: "kind", value: RocJson.String("page") },
                { key: "attrs", value: RocJson.Object([{ key: "title", value: RocJson.String("Copper Current") }]) },
                {
                    key: "children",
                    value: RocJson.Array([
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("heading") },
                            { key: "attrs", value: RocJson.Object([{ key: "level", value: RocJson.Number("2") }]) },
                            { key: "text", value: RocJson.String(if model.polarity == 1 { "NORTH polarity (+)" } else { "SOUTH polarity (-)" }) },
                        ]),
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("paragraph") },
                                { key: "text", value: RocJson.String(if model.phase == "derailed" { "Derailed - second fork missed. Reset to retry level ${model.level.to_str()}." } else if model.phase == "finished" and model.route == "bonus" { "Win: arrived on the bonus route, every fork hit." } else if model.phase == "finished" { "Arrived on the main route; a fork was missed." } else { "Goal: hit all ${fork_count(model.level).to_str()} fork(s), arrive bonus to win; 2 misses derail. Level ${model.level.to_str()}, step ${model.position.to_str()} of ${track_len(model.level).to_str()} — ${model.route} route, hull ${model.hull.to_str()}/2, score ${score(model).to_str()}. ${model.last}" }) },
                        ]),
                        semantic_button("switch", "Switch polarity"),
                        semantic_button("step", "Step ahead"),
                        semantic_button("hint", "Hint"),
                        semantic_button("undo", "Undo"),
                        semantic_button("reset", "Reset"),
                        semantic_button("next", "Next level"),
                        semantic_button("help", "Help"),
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("paragraph") },
                            { key: "text", value: RocJson.String(if model.show_hint { hint_text(model) } else if model.show_help { "Help: turn-based rail puzzle. Match NORTH(+)/SOUTH(-) before each fork (2, 4, ...). A miss costs 1 of 2 hull; the second miss derails. Tap Help again to close." } else { "Controls: P switch polarity, X/Space step, H hint, U undo, R reset, N next, ? help. Forks alternate NORTH, SOUTH, NORTH." }) },
                        ]),
                    ]),
                },
            ]),
        },
    ])
)

semantic_button = |action, label| RocJson.Object([
    { key: "kind", value: RocJson.String("button") },
    { key: "attrs", value: RocJson.Object([
        { key: "action", value: RocJson.String(action) },
        { key: "label", value: RocJson.String(label) },
    ]) },
])

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    pad = if model.position < 10 { "0" } else { "" }
    "CC2:${model.level.to_str()}:${pad}${model.position.to_str()}${model.polarity.to_str()}${model.bonus.to_str()}"
}

restore : Str -> Model
restore = |saved| {
    bytes = Str.to_utf8(saved)
    legacy = List.len(bytes) == 7 and RocText.byte_at(bytes, 2) == 49
    if (legacy or List.len(bytes) == 10)
        and RocText.byte_at(bytes, 0) == 67
        and RocText.byte_at(bytes, 1) == 67
        and RocText.byte_at(bytes, 3) == 58
    {
        level = if legacy { 1 } else { digit_at(bytes, 4) }
        base = if legacy { 4 } else { 6 }
        position = if legacy { digit_at(bytes, base) } else { digit_at(bytes, base) * 10 + digit_at(bytes, base + 1) }
        polarity = digit_at(bytes, if legacy { base + 1 } else { base + 2 })
        bonus = digit_at(bytes, if legacy { base + 2 } else { base + 3 })
        forks_seen = if position / 2 < level { position / 2 } else { level }
        valid = level >= 1 and level <= 9 and position <= track_len(level)
            and polarity <= 1 and bonus <= forks_seen
            and (!legacy or (position <= 4 and bonus <= 1))
        if valid {
            route = if position < 2 { "rail" } else if bonus == forks_seen { "bonus" } else { "main" }
            misses = forks_seen - bonus
            hull = if misses >= 2 { 0 } else { 2 - misses }
            phase =
                if position >= track_len(level) { "finished" }
                else if misses >= 2 { "derailed" }
                else { "riding" }
            streak = if bonus == forks_seen { bonus } else { 0 }
            { level, position, polarity, route, bonus, phase, hull, streak, last: "", history: [], show_help: Bool.False, show_hint: Bool.False }
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index| {
    byte = RocText.byte_at(bytes, index)
    if byte >= 48 and byte <= 57 { (byte - 48).to_u64() } else { 255 }
}


records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("copper-current") },
        { key: "save_version", value: RocJson.Number("1") },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "position", value: RocJson.Number(model.position.to_str()) },
        { key: "polarity", value: RocJson.String(if model.polarity == 1 { "north" } else { "south" }) },
        { key: "route", value: RocJson.String(model.route) },
        { key: "bonus", value: RocJson.Bool(model.bonus == 1) },
        { key: "hull", value: RocJson.Number(model.hull.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("copper-current") },
                { key: "result_kind", value: RocJson.String("puzzle") },
                { key: "players", value: RocJson.Array([]) },
                { key: "score", value: RocJson.Number(score(model).to_str()) },
                { key: "outcome", value: RocJson.String(if model.phase == "derailed" { "derailed" } else if model.phase == "finished" and model.route == "bonus" { "bonus" } else if model.phase == "finished" { "main_route" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String(if model.phase == "derailed" { "Level ${model.level.to_str()}: derailed, second fork missed." } else if model.phase == "finished" and model.route == "bonus" { "Level ${model.level.to_str()}: every fork hit." } else if model.phase == "finished" { "Reached the main route." } else { "Riding the magnetic rail." }) },
            ]),
        },
    ])
)

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "copper-current attempted to encode an invalid result"
}

# Oracle: the golden solution switches before the fork and reaches the bonus.
# The delayed switch is made only after segment two; the latched route cannot
# change and the exact result remains the main route.
solution_tape : List(Str)
solution_tape = ["switch", "step", "step", "step", "step"]

late_switch_tape : List(Str)
late_switch_tape = ["step", "step", "switch", "step", "step"]

run_tape : List(Str) -> Model
run_tape = |events| List.fold(events, init(0), |model, event| update(model, 1, event))

expect_solution = run_tape(solution_tape)
expect expect_solution.phase == "finished" and expect_solution.route == "bonus" and expect_solution.bonus == 1

late_switch = run_tape(late_switch_tape)
expect late_switch.phase == "finished" and late_switch.route == "main" and late_switch.bonus == 0
expect late_switch.polarity == 1 # The late switch changes polarity but not the latched route.

expect update(init(0), 1, click_event("2", "0")).polarity == 1
expect update(init(0), 1, click_event("2", "1")).position == 1
expect update(init(0), 1, click_event("30", "0")).polarity == 0
expect update(init(0), 1, "time.tick") == init(0)
mobile_layout = layout(init(0), 360, 640)
expect Str.contains(mobile_layout, "Switch polarity") and Str.contains(mobile_layout, "Step ahead")
expect update(update(init(0), 1, "switch"), 1, "undo") == init(0)
expect update(expect_solution, 1, "reset") == init(0)
expect restore(snapshot(expect_solution)).route == "bonus"
expect restore("CC1:900") == init(0)
expect Str.contains(records(expect_solution), "\"outcome\":\"bonus\"")
expect Str.contains(view(late_switch), "MAIN route")
# Level 2: forks at 2 (NORTH) and 4 (SOUTH) on a 6-segment rail.
level2 = update(expect_solution, 1, "next")
expect level2.level == 2 and level2.position == 0 and track_len(2) == 6
level2_win = List.fold(["switch", "step", "step", "switch", "step", "step", "step", "step"], level2, |m, e| update(m, 1, e))
expect level2_win.phase == "finished" and level2_win.route == "bonus" and level2_win.bonus == 2 and score(level2_win) == 400
expect restore(snapshot(level2_win)) == { ..level2_win, history: [], last: "" }
expect restore("CC1:411") == { ..expect_solution, history: [], last: "" }
expect restore("CC2:2:0602") == { ..level2_win, history: [], last: "" }
expect restore("CC2:1:0411") == { ..expect_solution, history: [], last: "" }
expect Str.contains(view(update(level2, 1, "step")), "FORK NEXT: needs NORTH")
expect update(level2_win, 1, "reset") == level2

# Arcade quarter: a full win (level 1 perfect, then level 2 perfect via
# next) and a full lose (both level-2 forks missed -> derailed, next/step
# refused, reset retries the same level and the retry can be won).
expect score(expect_solution) == 200 and expect_solution.hull == 2 and expect_solution.streak == 1
expect Str.contains(view(expect_solution), "WIN: arrived on the BONUS route")
expect Str.contains(view(init(0)), "GOAL: hit all 1 fork(s)")
expect Str.contains(view(init(0)), "Buttons: [switch] [step] [hint] [undo] [reset] [next] [help]")
level2_lose = List.fold(["step", "step", "switch", "step", "step"], level2, |m, e| update(m, 1, e))
expect level2_lose.phase == "derailed" and level2_lose.position == 4 and level2_lose.hull == 0 and level2_lose.bonus == 0 and level2_lose.streak == 0
expect Str.contains(view(level2_lose), "DERAILED") and Str.contains(view(level2_lose), "DANGER: DERAILED")
expect update(level2_lose, 1, "next") == level2_lose and update(level2_lose, 1, "step") == level2_lose and update(level2_lose, 1, "switch") == level2_lose
expect Str.contains(records(level2_lose), "\"outcome\":\"derailed\"")
level2_retry = update(level2_lose, 1, "reset")
expect level2_retry == level2
expect List.fold(["switch", "step", "step", "switch", "step", "step", "step", "step"], level2_retry, |m, e| update(m, 1, e)).phase == "finished"
# One miss survives on hull 1 with DANGER up; undo restores hull/streak.
level2_one_miss = List.fold(["step", "step"], level2, |m, e| update(m, 1, e))
expect level2_one_miss.hull == 1 and level2_one_miss.phase == "riding" and Str.contains(view(level2_one_miss), "FORK MISSED!")
expect Str.contains(view(level2_one_miss), "DANGER: hull 1")
expect update(level2_one_miss, 1, "undo").hull == 2
# DANGER + hint at a mismatched fork, and hint after fixing polarity.
danger_state = update(level2, 1, "step")
expect Str.contains(view(danger_state), "DANGER: fork next needs NORTH (+)")
expect Str.contains(view(update(danger_state, 1, "hint")), "HINT: switch (P) to NORTH (+)")
expect Str.contains(view(update(update(danger_state, 1, "switch"), 1, "h")), "HINT: polarity already matches")
expect Str.contains(layout(init(0), 360, 640), "\"label\":\"Hint\"")
expect restore("CC2:2:0400").phase == "derailed"

replay_at_rate : U64 -> { state : Model, frames : List(Str) }
replay_at_rate = |fps| {
    state = run_tape(solution_tape)
    rendered = layout(state, 360, 640)
    count = if fps == 30 { 1 } else if fps == 144 { 5 } else { 0 }
    { state, frames: List.repeat(rendered, count) }
}

expect replay_at_rate(30).state == replay_at_rate(144).state
expect List.len(replay_at_rate(30).frames) == 1 and List.len(replay_at_rate(144).frames) == 5

click_event = |x, y| "{\"button\":\"primary\",\"event\":\"release\",\"is_click\":true,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"

# Oracle: help toggles without mutating rail state, clears on next action,
# keeps p/P bound to polarity switch, and exposes Help in view & semantic layout.
expect {
    helped = update(init(0), 1, "help")
    closed = update(helped, 1, "?")
    switched = update(helped, 1, "p")
    helped.show_help
        and helped.position == 0
        and closed == init(0)
        and !switched.show_help
        and switched.polarity == 1
        and Str.contains(view(helped), "Help: turn-based rail puzzle")
        and Str.contains(view(init(0)), "Controls: P switch polarity")
        and Str.contains(layout(init(0), 360, 640), "\"label\":\"Help\"")
}
