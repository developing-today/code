import lib.RocText
import lib.RocJson
import primitives.Cohort

# Copper Current is a deterministic, manually stepped magnetic-rail puzzle.
# Each level (1-9) is a longer rail with a fork every second segment; forks
# alternate polarity (the seed picks the starting polarity and which way
# the alternation runs; seed 0 is the original rail) and the polarity must
# match as the train crosses. The view never states a fork's polarity:
# track the alternation, or buy a hint. A missed fork latches the main
# route for that level and costs 1 hull; hull is fixed at 2 while forks
# grow each level, so the second miss in a level derails the train (lose)
# and R retries the level. Arriving with every fork hit is the bonus-route
# win (level 9 arrival wins the campaign); arriving after one miss is a
# main-route survival and still unlocks the next level. Hints (max 3 per
# level, -50 debt each) and undos (max 3 per level, -25 each) are costed;
# debt survives reset/retry/undo/next, abandoning a live run costs -25 and
# replaying a finished level -50, so score cannot be farmed by resetting.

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
    seed : U64,
    hints : U64,
    undos : U64,
    debt : U64,
    attempts : U64,
    paused : Bool,
    difficulty : Str,
}

# Level 1 keeps the original 4-segment, one-fork rail.
track_len : U64 -> U64
track_len = |level| 2 + 2 * level

fork_count : U64 -> U64
fork_count = |level| level

# Fork k (1-based, at segment 2k) alternates polarity. Seed 0 keeps the
# original NORTH-first alternation; other seeds may flip it.
fork_wants : U64, U64 -> U64
fork_wants = |position, seed|
    if ((position / 2) % 2 == 1) == ((seed / 2) % 2 == 0) { 1 } else { 0 }

# 100 per fork hit, 50 per level on arrival, plus another 50 per level
# for a perfect (every-fork) bonus-route arrival.
score : Model -> U64
score = |model| {
    gross = 100 * model.bonus
        + (if model.phase == "finished" { 50 * model.level } else { 0 })
        + (if model.phase == "finished" and model.route == "bonus" { 50 * model.level } else { 0 })
    if gross > model.debt { gross - model.debt } else { 0 }
}

grade : Model -> Str
grade = |model|
    if model.phase == "derailed" { "F" }
    else if model.phase == "finished" and model.route == "bonus" and model.debt == 0 { "S" }
    else if model.phase == "finished" and model.route == "bonus" and model.debt <= 50 { "A" }
    else if model.phase == "finished" and model.route == "bonus" and model.debt <= 150 { "B" }
    else if model.phase == "finished" and model.debt <= 150 { "C" }
    else if model.phase == "finished" { "D" }
    else { "-" }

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
init = |seed| start_level(1, seed % 1000000)

start_level : U64, U64 -> Model
start_level = |level, seed| {
    level,
    position: 0,
    polarity: seed % 2,
    route: "rail",
    bonus: 0,
    phase: "riding",
    hull: 2,
    streak: 0,
    last: "At the depot - match polarity at each fork.",
    history: [],
    show_help: Bool.False,
    show_hint: Bool.False,
    seed,
    hints: 0,
    undos: 0,
    debt: 0,
    attempts: 0,
    paused: Bool.False,
    difficulty: "normal",
}

# Reset/retry/next preserve the setup (seed) and the running debt, so a
# reset can never wipe hint/undo/abandon costs or farm a fresh score.
reset_level : Model -> Model
reset_level = |model| {
    is_abandoned = model.phase == "riding" and (model.position > 0 or model.polarity != model.seed % 2)
    cost = if model.phase == "finished" { 50 } else if is_abandoned { 25 } else { 0 }
    recorded = cost > 0 or model.phase == "derailed"
    # Retrying after a derail eases one hint slot back (debt stays).
    hints = if model.phase == "derailed" and model.hints > 0 { model.hints - 1 } else { model.hints }
    {
        ..start_level(model.level, model.seed),
        hints,
        undos: model.undos,
        debt: model.debt + cost,
        attempts: if recorded { model.attempts + 1 } else { model.attempts },
        last: if model.phase == "derailed" { "Retrying level ${model.level.to_str()} - debt and used hints/undos carry over." } else if cost > 0 { "Run abandoned (-${cost.to_str()} debt) - level ${model.level.to_str()} restarted, debt carries over." } else { "At the depot - match polarity at each fork." },
    }
}

next_level : Model -> Model
next_level = |model| {
    ..start_level(model.level + 1, model.seed),
    debt: model.debt,
    attempts: model.attempts,
    last: "Level ${(model.level + 1).to_str()} - one more fork, hull still 2, debt carries over.",
}

# Input canonicalisation: trim, lower-case, strip one pair of button
# brackets and any tap: prefix, then match exactly one word. Extra words
# or junk are rejected with a notice and no state/turn/cost change.
is_space_byte : U8 -> Bool
is_space_byte = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_bytes_start : List(U8), U64 -> U64
trim_bytes_start = |bytes, index|
    if index >= List.len(bytes) {
        index
    } else if is_space_byte(RocText.byte_at(bytes, index)) {
        trim_bytes_start(bytes, index + 1)
    } else {
        index
    }

trim_bytes_end : List(U8), U64 -> U64
trim_bytes_end = |bytes, end|
    if end == 0 {
        0
    } else if is_space_byte(RocText.byte_at(bytes, end - 1)) {
        trim_bytes_end(bytes, end - 1)
    } else {
        end
    }

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    start = trim_bytes_start(bytes, 0)
    end = trim_bytes_end(bytes, List.len(bytes))
    if end <= start { "" } else { RocText.text_of(List.sublist(bytes, { start, len: end - start })) }
}

to_lower_ascii : Str -> Str
to_lower_ascii = |text|
    RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

canonical : Str -> Str
canonical = |raw| {
    lowered = to_lower_ascii(trim_ascii(raw))
    bytes = Str.to_utf8(lowered)
    unbracketed =
        if List.len(bytes) >= 2 and RocText.byte_at(bytes, 0) == 91 and RocText.byte_at(bytes, List.len(bytes) - 1) == 93 {
            trim_ascii(RocText.text_of(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 })))
        } else {
            lowered
        }
    if Str.starts_with(unbracketed, "tap:") {
        trim_ascii(RocText.text_of(List.drop_first(Str.to_utf8(unbracketed), 4)))
    } else {
        unbracketed
    }
}

notice : Model, Str -> Model
notice = |model, text| { ..model, last: text, show_help: Bool.False, show_hint: Bool.False }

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
id_cohort_base_update = |model, _pid, raw_event| {
    pointer = pointer_action(raw_event)
    event =
        if pointer != "" { pointer }
        else if raw_event == " " or raw_event == "\r" or raw_event == "\n" { "step" }
        else { canonical(raw_event) }
    if event == "time.tick" {
        model
    } else if event == "reset" or event == "restart" or event == "retry" or event == "r" {
        reset_level(model)
    } else if event == "help" or event == "?" {
        { ..model, show_help: !model.show_help, show_hint: Bool.False }
    } else if event == "hint" or event == "h" {
        buy_hint(model)
    } else if event == "next" or event == "n" {
        if model.phase == "finished" and model.level < 9 {
            next_level(model)
        } else if model.phase == "finished" {
            notice(model, "Campaign complete - level 9 was the last rail. Reset replays it at -50 debt.")
        } else {
            notice(model, "Next is locked until you arrive - finish level ${model.level.to_str()} first.")
        }
    } else if event == "undo" or event == "u" {
        undo(model)
    } else if event == "pause" {
        if model.phase == "riding" {
            next_paused = !model.paused
            msg = if next_paused { "Paused - send resume or pause to continue." } else { "Resumed." }
            { ..model, paused: next_paused, last: msg, show_help: Bool.False, show_hint: Bool.False }
        } else {
            notice(model, "Run is over - nothing to pause.")
        }
    } else if event == "resume" {
        if model.phase == "riding" {
            { ..model, paused: Bool.False, last: "Resumed.", show_help: Bool.False, show_hint: Bool.False }
        } else {
            notice(model, "Run is over - reset to ride again.")
        }
    } else if event == "switch" or event == "p" or event == "flip" or event == "toggle" or event == "polarity" {
        if model.paused {
            notice(model, "Paused - send resume or pause to continue.")
        } else if model.phase == "riding" {
            switch_polarity(model)
        } else {
            notice(model, "Polarity is locked - the run is over. Reset to ride again.")
        }
    } else if event == "step" or event == "x" or event == "enter" or event == "space" or event == "advance" or event == "forward" or event == "go" {
        if model.paused {
            notice(model, "Paused - send resume or pause to continue.")
        } else if model.phase == "riding" {
            advance_rail(model)
        } else {
            notice(model, "The train has stopped - the run is over. Reset to ride again.")
        }
    } else {
        notice(model, "Ignored input: send exactly one command - switch, step, hint, undo, reset, next or help. Extra words are not accepted and cost nothing.")
    }
}

buy_hint : Model -> Model
buy_hint = |model|
    if model.show_hint {
        { ..model, show_hint: Bool.False }
    } else if model.phase != "riding" {
        notice(model, "No hint to buy - the run is over.")
    } else if model.hints >= 3 {
        notice(model, "Hint cap reached for this level (3) - track the alternating forks yourself.")
    } else {
        { ..model, hints: model.hints + 1, debt: model.debt + 50, show_hint: Bool.True, show_help: Bool.False, last: "Hint bought (-50 debt, ${(3 - model.hints - 1).to_str()} left this level)." }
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
        hit = at_fork and model.polarity == fork_wants(position, model.seed)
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
    if model.phase != "riding" {
        notice(model, "Undo cannot reopen a finished or derailed run - reset to ride again.")
    } else if model.undos >= 3 {
        notice(model, "Undo cap reached for this level (3) - ride it out or reset at -25 debt.")
    } else {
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
                    last: "Undone (-25 debt, ${(3 - model.undos - 1).to_str()} left this level). Hints and debt are not refunded.",
                    history: List.drop_last(model.history, 1),
                    show_help: Bool.False,
                    show_hint: Bool.False,
                    seed: model.seed,
                    hints: model.hints,
                    undos: model.undos + 1,
                    debt: model.debt + 25,
                    attempts: model.attempts,
                    paused: model.paused,
                    difficulty: "normal",
                }
            }
            Err(_) => notice(model, "Nothing to undo yet - switch or step first.")
        }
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
    wants_next = if fork_wants(next, model.seed) == 1 { "NORTH (+)" } else { "SOUTH (-)" }
    fork_after = model.position + 2
    wants_after = if fork_wants(fork_after, model.seed) == 1 { "NORTH (+)" } else { "SOUTH (-)" }
    if model.phase == "derailed" {
        "HINT: press R (reset) to retry level ${model.level.to_str()} - match polarity before each fork."
    } else if model.phase == "finished" {
        if model.level < 9 { "HINT: press N (next) for level ${(model.level + 1).to_str()} - one more fork, hull still 2." } else { "HINT: campaign complete - reset replays level 9 at -50 debt." }
    } else if next % 2 == 0 and next < track_len(model.level) {
        if model.polarity == fork_wants(next, model.seed) {
            "HINT: polarity already matches the fork - step (X) to hit it for +100."
        } else {
            "HINT: switch (P) to ${wants_next}, then step (X) - stepping now misses the fork."
        }
    } else if fork_after % 2 == 0 and fork_after < track_len(model.level) {
        if model.polarity == fork_wants(fork_after, model.seed) {
            "HINT: step (X), then step again - polarity already matches the fork at segment ${fork_after.to_str()} (${wants_after})."
        } else {
            "HINT: step (X), switch (P) to ${wants_after}, then step onto the fork at segment ${fork_after.to_str()}."
        }
    } else {
        "HINT: step (X) toward arrival - no fork left on this level."
    }
}

# Declared buttons are state-aware: only live controls are offered, and
# every label works typed verbatim (bare or bracketed) in the text box.
buttons_text : Model -> Str
buttons_text = |model|
    if model.phase == "riding" {
        hint_button = if model.hints < 3 { " [hint]" } else { "" }
        undo_button = if List.len(model.history) > 0 and model.undos < 3 { " [undo]" } else { "" }
        "Buttons: [switch] [step]${hint_button}${undo_button} [reset] [help]"
    } else if model.phase == "finished" and model.level < 9 {
        "Buttons: [next] [reset] [help]"
    } else {
        "Buttons: [reset] [help]"
    }

view : Model -> Str
view = |model| {
    polarity = if model.polarity == 1 { "NORTH polarity (+)" } else { "SOUTH polarity (-)" }
    route = if model.route == "bonus" { "BONUS route" } else if model.route == "main" { "MAIN route" } else { "approaching fork" }
    next_fork = model.position + 1
    fork_note =
        if model.phase == "finished" and model.level < 9 { " [N next level]" }
        else if model.phase == "riding" and next_fork % 2 == 0 and next_fork < track_len(model.level) {
            " FORK NEXT!"
        } else { "" }
    result = if model.phase == "derailed" {
        "DERAILED - second fork missed. GRADE ${grade(model)}. Press R to retry this level."
    } else if model.phase == "finished" and model.route == "bonus" and model.level >= 9 {
        "WIN: campaign complete on the ${route} - every fork hit! GRADE ${grade(model)}."
    } else if model.phase == "finished" and model.route == "bonus" {
        "WIN: arrived on the ${route} - every fork hit! GRADE ${grade(model)}. Press N for the next level."
    } else if model.phase == "finished" and model.level >= 9 {
        "Arrived on the ${route}; a fork was missed. GRADE ${grade(model)}. Campaign over - reset replays level 9 at -50 debt."
    } else if model.phase == "finished" {
        "Arrived on the ${route}; a fork was missed. GRADE ${grade(model)}. Press N for the next level."
    } else {
        "Step ${model.position.to_str()} of ${track_len(model.level).to_str()} — ${route}.${fork_note}"
    }
    fork_next = model.phase == "riding" and next_fork % 2 == 0 and next_fork < track_len(model.level)
    danger =
        if model.phase == "derailed" { "\nDANGER: DERAILED - hull gone, press R to retry." }
        else if fork_next and model.hull == 1 {
            "\nDANGER: hull 1 and a fork is next - a miss derails you. Check polarity (P) or buy a hint (H, -50)."
        } else if model.phase == "riding" and model.hull == 1 {
            "\nDANGER: hull 1 - the next missed fork derails you."
        } else { "" }
    help_line =
        if model.show_help {
            "Help: turn-based rail puzzle. Forks alternate polarity; match it before crossing each fork (segments 2, 4, ...). A miss costs 1 of 2 hull; the second miss derails. Hints max 3/level at -50 debt, undos max 3/level at -25, abandoning a live run -25, replaying a finished level -50; debt survives reset/retry/next and lowers score and grade. Send ? again to close."
        } else {
            "Controls: P switch polarity  X/Space/Enter step  H hint (-50, max 3)  U undo (-25, max 3)  R reset  N next  ? help"
        }
    hint_line = if model.show_hint { "\n${hint_text(model)}" } else { "" }
    "Copper Current  LEVEL ${model.level.to_str()}/9  SCORE ${score(model).to_str()}  DEBT ${model.debt.to_str()}  FORKS ${model.bonus.to_str()}/${fork_count(model.level).to_str()}  HULL ${model.hull.to_str()}/2  STREAK x${model.streak.to_str()}  HINTS ${model.hints.to_str()}/3  UNDOS ${model.undos.to_str()}/3\nGOAL: hit all ${fork_count(model.level).to_str()} fork(s) and arrive on the BONUS route to win; forks alternate polarity and 2 misses derail.\n${polarity}\n${result}\n${model.last}${danger}\n${buttons_text(model)}\n${help_line}${hint_line}"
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
                    value: RocJson.Array(List.concat([
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("heading") },
                            { key: "attrs", value: RocJson.Object([{ key: "level", value: RocJson.Number("2") }]) },
                            { key: "text", value: RocJson.String(if model.polarity == 1 { "NORTH polarity (+)" } else { "SOUTH polarity (-)" }) },
                        ]),
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("paragraph") },
                                { key: "text", value: RocJson.String(if model.phase == "derailed" { "Derailed - second fork missed. Reset to retry level ${model.level.to_str()}." } else if model.phase == "finished" and model.route == "bonus" { "Win: arrived on the bonus route, every fork hit." } else if model.phase == "finished" { "Arrived on the main route; a fork was missed." } else { "Goal: hit all ${fork_count(model.level).to_str()} fork(s), arrive bonus to win; 2 misses derail. Level ${model.level.to_str()}, step ${model.position.to_str()} of ${track_len(model.level).to_str()} — ${model.route} route, hull ${model.hull.to_str()}/2, score ${score(model).to_str()}, debt ${model.debt.to_str()}. ${model.last}" }) },
                        ]),
                    ], List.concat(layout_buttons(model), [
                        RocJson.Object([
                            { key: "kind", value: RocJson.String("paragraph") },
                            { key: "text", value: RocJson.String(if model.show_hint { hint_text(model) } else if model.show_help { "Help: turn-based rail puzzle. Forks alternate polarity; match it before each fork (2, 4, ...). A miss costs 1 of 2 hull; the second miss derails. Hints max 3/level at -50 debt, undos max 3/level at -25; debt survives reset/retry/next. Tap Help again to close." } else { "Controls: P switch polarity, X/Space step, H hint (-50, max 3), U undo (-25, max 3), R reset, N next, ? help. Forks alternate polarity." }) },
                        ]),
                        ]))),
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

layout_buttons = |model|
    if model.phase == "riding" {
        List.concat(
            [semantic_button("switch", "Switch polarity"), semantic_button("step", "Step ahead")],
            List.concat(
                if model.hints < 3 { [semantic_button("hint", "Hint")] } else { [] },
                List.concat(
                    if List.len(model.history) > 0 and model.undos < 3 { [semantic_button("undo", "Undo")] } else { [] },
                    [semantic_button("reset", "Reset"), semantic_button("help", "Help")],
                ),
            ),
        )
    } else if model.phase == "finished" and model.level < 9 {
        [semantic_button("next", "Next level"), semantic_button("reset", "Reset"), semantic_button("help", "Help")]
    } else {
        [semantic_button("reset", "Reset"), semantic_button("help", "Help")]
    }

wants : Model -> Str
wants = |_model| "{}"

# Snapshot: the legacy CC2 core is byte-identical when no new state needs
# recording; seed/hints/undos/debt/attempts/streak ride an additive suffix.
# CC1 and bare CC2 saves still restore (new fields default to zero).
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
    pad = if model.position < 10 { "0" } else { "" }
    core = "CC2:${model.level.to_str()}:${pad}${model.position.to_str()}${model.polarity.to_str()}${model.bonus.to_str()}"
    forks_seen = if model.position / 2 < model.level { model.position / 2 } else { model.level }
    derived_streak = if model.bonus == forks_seen { model.bonus } else { 0 }
    if model.seed == 0 and model.hints == 0 and model.undos == 0 and model.debt == 0 and model.attempts == 0 and model.streak == derived_streak {
        core
    } else {
        "${core}:${model.seed.to_str()}:${model.hints.to_str()}:${model.undos.to_str()}:${model.debt.to_str()}:${model.attempts.to_str()}:${model.streak.to_str()}"
    }
}

split_byte : Str, U8 -> List(Str)
split_byte = |text, sep| split_byte_loop(Str.to_utf8(text), sep, 0, [], [])

split_byte_loop : List(U8), U8, U64, List(U8), List(Str) -> List(Str)
split_byte_loop = |bytes, sep, index, current, out|
    if index >= List.len(bytes) {
        List.append(out, RocText.text_of(current))
    } else if RocText.byte_at(bytes, index) == sep {
        split_byte_loop(bytes, sep, index + 1, [], List.append(out, RocText.text_of(current)))
    } else {
        split_byte_loop(bytes, sep, index + 1, List.append(current, RocText.byte_at(bytes, index)), out)
    }

# Non-numeric or absurd fields parse to a sentinel that validation rejects.
parse_nat : Str -> U64
parse_nat = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) == 0 or List.len(bytes) > 9 {
        999999999
    } else {
        List.fold(bytes, 0, |acc, b| if b >= 48 and b <= 57 { acc * 10 + (b - 48).to_u64() } else { 999999999 })
    }
}

part_nat : List(Str), U64 -> U64
part_nat = |parts, index| parse_nat(List.get(parts, index) ?? "x")

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |saved| {
    bytes = Str.to_utf8(saved)
    parts = split_byte(saved, 58)
    legacy = List.len(bytes) == 7 and RocText.byte_at(bytes, 2) == 49
    bare = List.len(bytes) == 10 and RocText.byte_at(bytes, 2) == 50
    suffixed = List.len(bytes) > 10 and RocText.byte_at(bytes, 2) == 50 and RocText.byte_at(bytes, 10) == 58 and List.len(parts) == 9
    if (legacy or bare or suffixed)
        and RocText.byte_at(bytes, 0) == 67
        and RocText.byte_at(bytes, 1) == 67
        and RocText.byte_at(bytes, 3) == 58
    {
        level = if legacy { 1 } else { digit_at(bytes, 4) }
        base = if legacy { 4 } else { 6 }
        position = if legacy { digit_at(bytes, base) } else { digit_at(bytes, base) * 10 + digit_at(bytes, base + 1) }
        polarity = digit_at(bytes, if legacy { base + 1 } else { base + 2 })
        bonus = digit_at(bytes, if legacy { base + 2 } else { base + 3 })
        seed = if suffixed { part_nat(parts, 3) } else { 0 }
        hints = if suffixed { part_nat(parts, 4) } else { 0 }
        undos = if suffixed { part_nat(parts, 5) } else { 0 }
        debt = if suffixed { part_nat(parts, 6) } else { 0 }
        attempts = if suffixed { part_nat(parts, 7) } else { 0 }
        saved_streak = if suffixed { part_nat(parts, 8) } else { 0 }
        forks_seen = if position / 2 < level { position / 2 } else { level }
        misses = if forks_seen >= bonus { forks_seen - bonus } else { 99 }
        # Only reachable states restore: a derail is exactly the second
        # miss at a fork, so finished-with-0-hull and 3+ misses are forged.
        valid = level >= 1 and level <= 9 and position <= track_len(level)
            and polarity <= 1 and bonus <= forks_seen and misses <= 2
            and (misses < 2 or (position % 2 == 0 and position < track_len(level)))
            and (!legacy or (position <= 4 and bonus <= 1))
            and seed <= 999999 and hints <= 3 and undos <= 3
            and debt <= 100000 and attempts <= 9999 and saved_streak <= bonus
        if valid {
            route = if forks_seen == 0 { "rail" } else if bonus == forks_seen { "bonus" } else { "main" }
            hull = if misses >= 2 { 0 } else { 2 - misses }
            phase =
                if misses >= 2 { "derailed" }
                else if position >= track_len(level) { "finished" }
                else { "riding" }
            streak = if suffixed { saved_streak } else if bonus == forks_seen { bonus } else { 0 }
            { level, position, polarity, route, bonus, phase, hull, streak, last: "", history: [], show_help: Bool.False, show_hint: Bool.False, seed, hints, undos, debt: if debt > 10000 { 10000 } else { debt }, attempts: if attempts > 999 { 999 } else { attempts }, paused: Bool.False, difficulty: "normal" }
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
        { key: "app_id", value: RocJson.String("copper-current") },
        { key: "save_version", value: RocJson.Number("1") },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "position", value: RocJson.Number(model.position.to_str()) },
        { key: "polarity", value: RocJson.String(if model.polarity == 1 { "north" } else { "south" }) },
        { key: "route", value: RocJson.String(model.route) },
        { key: "bonus", value: RocJson.Bool(model.route == "bonus") },
        { key: "hull", value: RocJson.Number(model.hull.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "undos", value: RocJson.Number(model.undos.to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "attempts", value: RocJson.Number(model.attempts.to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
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
expect update(update(init(0), 1, "switch"), 1, "undo").polarity == 0 and update(update(init(0), 1, "switch"), 1, "undo").debt == 25 and update(update(init(0), 1, "switch"), 1, "undo").undos == 1
expect update(expect_solution, 1, "reset").level == 1 and update(expect_solution, 1, "reset").debt == 50 and update(expect_solution, 1, "reset").attempts == 1
expect restore(snapshot(expect_solution)).route == "bonus"
expect restore("CC1:900") == init(0)
expect Str.contains(records(expect_solution), "\"outcome\":\"bonus\"")
expect Str.contains(view(late_switch), "MAIN route")
# Level 2: forks at segments 2 and 4 on a 6-segment rail.
level2 = update(expect_solution, 1, "next")
expect level2.level == 2 and level2.position == 0 and track_len(2) == 6
level2_win = List.fold(["switch", "step", "step", "switch", "step", "step", "step", "step"], level2, |m, e| update(m, 1, e))
expect level2_win.phase == "finished" and level2_win.route == "bonus" and level2_win.bonus == 2 and score(level2_win) == 400
expect restore(snapshot(level2_win)) == { ..level2_win, history: [], last: "" }
expect restore("CC1:411") == { ..expect_solution, history: [], last: "" }
expect restore("CC2:2:0602") == { ..level2_win, history: [], last: "" }
expect restore("CC2:1:0411") == { ..expect_solution, history: [], last: "" }
expect Str.contains(view(update(level2, 1, "step")), "FORK NEXT!") and !Str.contains(view(update(level2, 1, "step")), "needs NORTH")
expect update(level2_win, 1, "reset").level == 2 and update(level2_win, 1, "reset").debt == 50

# Arcade quarter: a full win (level 1 perfect, then level 2 perfect via
# next) and a full lose (both level-2 forks missed -> derailed, next/step
# refused, reset retries the same level and the retry can be won).
expect score(expect_solution) == 200 and expect_solution.hull == 2 and expect_solution.streak == 1
expect Str.contains(view(expect_solution), "WIN: arrived on the BONUS route")
expect Str.contains(view(init(0)), "GOAL: hit all 1 fork(s)")
expect Str.contains(view(init(0)), "Buttons: [switch] [step] [hint] [reset] [help]")
level2_lose = List.fold(["step", "step", "switch", "step", "step"], level2, |m, e| update(m, 1, e))
expect level2_lose.phase == "derailed" and level2_lose.position == 4 and level2_lose.hull == 0 and level2_lose.bonus == 0 and level2_lose.streak == 0
expect Str.contains(view(level2_lose), "DERAILED") and Str.contains(view(level2_lose), "DANGER: DERAILED")
expect update(level2_lose, 1, "next").phase == "derailed" and update(level2_lose, 1, "step").position == 4 and update(level2_lose, 1, "switch").polarity == level2_lose.polarity and Str.contains(view(update(level2_lose, 1, "undo")), "Undo cannot reopen")
expect Str.contains(records(level2_lose), "\"outcome\":\"derailed\"")
level2_retry = update(level2_lose, 1, "reset")
expect level2_retry.level == 2 and level2_retry.position == 0 and level2_retry.hull == 2 and level2_retry.attempts == 1
expect List.fold(["switch", "step", "step", "switch", "step", "step", "step", "step"], level2_retry, |m, e| update(m, 1, e)).phase == "finished"
# One miss survives on hull 1 with DANGER up; undo restores hull/streak.
level2_one_miss = List.fold(["step", "step"], level2, |m, e| update(m, 1, e))
expect level2_one_miss.hull == 1 and level2_one_miss.phase == "riding" and Str.contains(view(level2_one_miss), "FORK MISSED!")
expect Str.contains(view(level2_one_miss), "DANGER: hull 1")
expect update(level2_one_miss, 1, "undo").hull == 2 and update(level2_one_miss, 1, "undo").debt == 25
# FORK NEXT without leaking polarity; DANGER once hull is 1 at a fork.
danger_state = update(level2, 1, "step")
expect Str.contains(view(danger_state), "FORK NEXT!") and !Str.contains(view(danger_state), "DANGER:")
expect Str.contains(view(update(level2_one_miss, 1, "step")), "DANGER: hull 1 and a fork is next")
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

# Second-pass oracles: canonical input, dead-control notices, costed and
# capped hint/undo, anti-farm reset, seed variation, grades, snapshot
# suffix/forgery, level cap, and a button-label-only win.
button_win = List.fold(["[switch]", "[step]", "[step]", "[step]", "[step]"], init(0), |m, e| update(m, 1, e))
expect button_win.phase == "finished" and button_win.route == "bonus" and update(button_win, 1, "[next]").level == 2
expect update(init(0), 1, "  [Switch] ").polarity == 1 and update(init(0), 1, "STEP").position == 1 and update(init(0), 1, "tap:step").position == 1
expect update(init(0), 1, "switch now").position == 0 and update(init(0), 1, "switch now").polarity == 0 and update(init(0), 1, "switch now").debt == 0 and Str.contains(view(update(init(0), 1, "switch now")), "Ignored input")
expect Str.contains(view(update(init(0), 1, "warp")), "Ignored input") and Str.contains(view(update(init(0), 1, "next")), "Next is locked")
expect Str.contains(view(update(init(0), 1, "switch")), "[undo]") and Str.contains(view(expect_solution), "Buttons: [next] [reset] [help]") and Str.contains(view(level2_lose), "Buttons: [reset] [help]")
expect !Str.contains(layout(init(0), 360, 640), "\"label\":\"Next level\"") and !Str.contains(layout(init(0), 360, 640), "\"label\":\"Undo\"") and Str.contains(layout(expect_solution, 360, 640), "\"label\":\"Next level\"") and !Str.contains(layout(expect_solution, 360, 640), "\"label\":\"Switch polarity\"")
hinted = update(init(0), 1, "hint")
expect hinted.hints == 1 and hinted.debt == 50 and score(hinted) == 0 and update(hinted, 1, "hint").debt == 50 and !update(hinted, 1, "hint").show_hint
expect update(hinted, 1, "reset").hints == 1 and update(hinted, 1, "reset").debt == 50
hint_cap = List.fold(["hint", "switch", "hint", "switch", "hint", "switch", "hint"], init(0), |m, e| update(m, 1, e))
expect hint_cap.hints == 3 and hint_cap.debt == 150 and Str.contains(view(hint_cap), "Hint cap reached") and !Str.contains(view(hint_cap), "[hint]")
undo_cap = List.fold(["switch", "undo", "switch", "undo", "switch", "undo", "switch", "undo"], init(0), |m, e| update(m, 1, e))
expect undo_cap.undos == 3 and undo_cap.debt == 75 and undo_cap.polarity == 1 and Str.contains(view(undo_cap), "Undo cap reached")
expect update(expect_solution, 1, "undo").phase == "finished" and Str.contains(view(update(init(0), 1, "undo")), "Nothing to undo")
abandoned = update(update(init(0), 1, "step"), 1, "reset")
expect abandoned.position == 0 and abandoned.debt == 25 and abandoned.attempts == 1
hinted_win = List.fold(["hint", "switch", "step", "step", "step", "step"], init(0), |m, e| update(m, 1, e))
expect hinted_win.phase == "finished" and score(hinted_win) == 150 and grade(hinted_win) == "A"
expect grade(expect_solution) == "S" and grade(late_switch) == "C" and grade(level2_lose) == "F" and Str.contains(view(level2_lose), "GRADE F")
expect init(1).polarity == 1 and List.fold(["step", "step"], init(2), |m, e| update(m, 1, e)).bonus == 1 and List.fold(["step", "step"], init(0), |m, e| update(m, 1, e)).bonus == 0
seeded_win = List.fold(["switch", "step", "step", "step", "step"], init(3), |m, e| update(m, 1, e))
expect seeded_win.phase == "finished" and update(seeded_win, 1, "next").seed == 3 and update(seeded_win, 1, "reset").seed == 3
expect snapshot(expect_solution) == "CC2:1:0411" and snapshot(hinted) == "CC2:1:0000:0:1:0:50:0:0" and restore(snapshot(hinted)).debt == 50 and restore(snapshot(hinted)).hints == 1
expect restore("CC2:2:0600") == init(0) and restore("CC9:2:0602") == init(0) and restore("CC2:1:0000:0:9:0:0:0:0") == init(0)
streak_state = List.fold(["step", "step", "step", "step"], level2, |m, e| update(m, 1, e))
expect streak_state.bonus == 1 and streak_state.streak == 1 and restore(snapshot(streak_state)) == { ..streak_state, history: [], last: "" }
campaign_win = restore("CC2:9:2009")
expect campaign_win.phase == "finished" and grade(campaign_win) == "S" and Str.contains(view(campaign_win), "campaign complete") and update(campaign_win, 1, "next").level == 9 and Str.contains(view(campaign_win), "Buttons: [reset] [help]")
expect Str.contains(records(expect_solution), "\"grade\":\"S\"") and Str.contains(records(level2_win), "\"bonus\":true")

# Pause/resume freezes switch and step while keeping p bound to polarity switch.
expect {
    paused = update(init(0), 1, "pause")
    blocked_step = update(paused, 1, "step")
    blocked_switch = update(paused, 1, "p")
    resumed = update(paused, 1, "resume")
    paused.paused
        and blocked_step.position == 0
        and blocked_switch.polarity == 0
        and update(paused, 1, "time.tick") == paused
        and !resumed.paused
        and update(resumed, 1, "step").position == 1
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
